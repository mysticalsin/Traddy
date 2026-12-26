//! PostgreSQL 16+ Runtime `FORCE ROW LEVEL SECURITY` Pool, Scoped Transactions,
//! Serialized Per-Tenant SEC 17a-4 WORM Hash-Chain Appender, and `EXPLAIN ANALYZE` Verifier.
//!
//! Safety invariants:
//! - Every tenant-scoped operation executes inside a PostgreSQL transaction whose first statement
//!   is `SELECT set_config('app.current_tenant_id', $1, true)` (`is_local = true`), guaranteeing
//!   transaction-local scope with zero cross-checkout session leakage.
//! - Zero `.unwrap()` or `.expect()` calls anywhere in production code.
//! - Zero hand-rolled cryptography (uses `sha2::Sha256` and `constant_time_eq_fixed`).

use crate::context::Role;
use crate::quota::TenantQuotaPolicy;
use crate::constant_time_eq_fixed;
use postgres::types::ToSql;
use postgres::{Client, NoTls, Transaction};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use thiserror::Error;
use traddy_domain::{DeploymentMode, TenantId};

/// Canonical genesis previous-hash anchor for per-tenant SHA-256 WORM hash chains.
pub const PG_AUDIT_GENESIS_HASH: &str = "GENESIS_00000000000000000000000000000000";

/// Typed error surface for PostgreSQL 16 RLS, WORM, migration, and pool operations.
#[derive(Debug, Error)]
pub enum PgRlsError {
    #[error("invalid PostgreSQL pool configuration: {0}")]
    InvalidConfig(String),
    #[error("PostgreSQL connection pool mutex poisoned")]
    PoolPoisoned,
    #[error("PostgreSQL connection pool exhausted (max_size={max_size})")]
    PoolExhausted { max_size: usize },
    #[error("PostgreSQL RLS or privilege denial (sqlstate={sqlstate}): {message}")]
    PermissionOrRlsDenied { sqlstate: String, message: String },
    #[error("SEC 17a-4 WORM violation (code={worm_code}, sqlstate={sqlstate}): {message}")]
    WormViolation {
        worm_code: String,
        sqlstate: String,
        message: String,
    },
    #[error("PostgreSQL database error (sqlstate={sqlstate}): {message}")]
    Database { sqlstate: String, message: String },
    #[error("PostgreSQL transport/connection error: {0}")]
    Transport(String),
    #[error("PostgreSQL migration I/O error ({path}): {reason}")]
    MigrationIo { path: String, reason: String },
    #[error("PostgreSQL data/serialization error: {0}")]
    Serialization(String),
    #[error("audit hash-chain tamper detected for tenant '{tenant_id}' at seq {seq}: {reason}")]
    AuditChainTamper {
        tenant_id: String,
        seq: i64,
        reason: String,
    },
}

impl PgRlsError {
    /// Returns the 5-character PostgreSQL SQLSTATE code when the error originated from PostgreSQL.
    pub fn sqlstate(&self) -> Option<&str> {
        match self {
            PgRlsError::PermissionOrRlsDenied { sqlstate, .. }
            | PgRlsError::WormViolation { sqlstate, .. }
            | PgRlsError::Database { sqlstate, .. } => Some(sqlstate.as_str()),
            _ => None,
        }
    }

    /// Returns the SEC 17a-4 WORM error code (`SEC_17A4_WORM_LEGAL_HOLD_ACTIVE`,
    /// `SEC_17A4_WORM_RETENTION_FLOOR_UNMET`, `SEC_17A4_WORM_IMMUTABLE`, etc.) if applicable.
    pub fn worm_code(&self) -> Option<&str> {
        match self {
            PgRlsError::WormViolation { worm_code, .. } => Some(worm_code.as_str()),
            _ => None,
        }
    }

    fn is_transport(&self) -> bool {
        matches!(self, PgRlsError::Transport(_))
    }
}

impl From<postgres::Error> for PgRlsError {
    fn from(err: postgres::Error) -> Self {
        if let Some(db_err) = err.as_db_error() {
            let sqlstate = db_err.code().code().to_string();
            let message = db_err.message().to_string();
            if message.contains("SEC_17A4_WORM_LEGAL_HOLD_ACTIVE") {
                return PgRlsError::WormViolation {
                    worm_code: "SEC_17A4_WORM_LEGAL_HOLD_ACTIVE".to_string(),
                    sqlstate,
                    message,
                };
            }
            if message.contains("SEC_17A4_WORM_RETENTION_FLOOR_UNMET") {
                return PgRlsError::WormViolation {
                    worm_code: "SEC_17A4_WORM_RETENTION_FLOOR_UNMET".to_string(),
                    sqlstate,
                    message,
                };
            }
            if message.contains("SEC_17A4_WORM_TRUNCATE_FORBIDDEN") {
                return PgRlsError::WormViolation {
                    worm_code: "SEC_17A4_WORM_TRUNCATE_FORBIDDEN".to_string(),
                    sqlstate,
                    message,
                };
            }
            if message.contains("SEC_17A4_WORM_") || message.contains("SEC 17a-4 WORM") {
                return PgRlsError::WormViolation {
                    worm_code: "SEC_17A4_WORM_IMMUTABLE".to_string(),
                    sqlstate,
                    message,
                };
            }
            if sqlstate == "42501" {
                return PgRlsError::PermissionOrRlsDenied { sqlstate, message };
            }
            return PgRlsError::Database { sqlstate, message };
        }
        PgRlsError::Transport(err.to_string())
    }
}

/// Verified API key row returned by `PgTenantPool::lookup_api_key_by_hash`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PgApiKeyRecord {
    pub tenant_id: TenantId,
    pub key_id: String,
    pub principal_id: String,
    pub label: String,
    pub secret_hash: String,
    pub roles: Vec<Role>,
    pub created_at_ms: i64,
    pub expires_at_ms: Option<i64>,
    pub revoked_at_ms: Option<i64>,
}

/// Summary projection returned by unqualified `paper_orders` queries under PostgreSQL `FORCE RLS`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PgPaperOrderSummary {
    pub order_id: String,
    pub tenant_id: String,
    pub symbol: String,
    pub status: String,
}

/// Canonicalizes any `serde_json::Value` with recursively sorted object keys so SHA-256 digests
/// remain 100% invariant across PostgreSQL `JSONB` storage roundtrips regardless of key insertion order.
pub fn canonical_json_string(value: &serde_json::Value) -> Result<String, PgRlsError> {
    fn write_canonical(v: &serde_json::Value, out: &mut String) -> Result<(), PgRlsError> {
        match v {
            serde_json::Value::Null
            | serde_json::Value::Bool(_)
            | serde_json::Value::Number(_)
            | serde_json::Value::String(_) => {
                let s = serde_json::to_string(v)
                    .map_err(|e| PgRlsError::Serialization(e.to_string()))?;
                out.push_str(&s);
                Ok(())
            }
            serde_json::Value::Array(arr) => {
                out.push('[');
                for (idx, item) in arr.iter().enumerate() {
                    if idx > 0 {
                        out.push(',');
                    }
                    write_canonical(item, out)?;
                }
                out.push(']');
                Ok(())
            }
            serde_json::Value::Object(map) => {
                let mut keys: Vec<&String> = map.keys().collect();
                keys.sort();
                out.push('{');
                for (idx, key) in keys.iter().enumerate() {
                    if idx > 0 {
                        out.push(',');
                    }
                    let key_json = serde_json::to_string(key)
                        .map_err(|e| PgRlsError::Serialization(e.to_string()))?;
                    out.push_str(&key_json);
                    out.push(':');
                    if let Some(val) = map.get(*key) {
                        write_canonical(val, out)?;
                    }
                }
                out.push('}');
                Ok(())
            }
        }
    }
    let mut buf = String::new();
    write_canonical(value, &mut buf)?;
    Ok(buf)
}

/// Domain-separated length-prefixed `v2` SHA-256 WORM audit hash matching `traddy-audit` (`TRADDY_AUDIT_V2\0`).
#[allow(clippy::too_many_arguments)]
pub fn compute_worm_audit_hash_v2(
    prev_hash: &str,
    seq: i64,
    timestamp_ms: i64,
    tenant_id: &str,
    actor: &str,
    category: &str,
    summary: &str,
    payload_json_str: &str,
    traceparent: &str,
) -> String {
    fn update_lp(h: &mut Sha256, s: &str) {
        h.update((s.len() as u32).to_be_bytes());
        h.update(s.as_bytes());
    }
    let mut h = Sha256::new();
    h.update(b"TRADDY_AUDIT_V2\0");
    update_lp(&mut h, prev_hash);
    h.update(seq.to_le_bytes());
    h.update(timestamp_ms.to_le_bytes());
    update_lp(&mut h, tenant_id);
    update_lp(&mut h, actor);
    update_lp(&mut h, category);
    update_lp(&mut h, summary);
    update_lp(&mut h, payload_json_str);
    update_lp(&mut h, traceparent);
    hex::encode(h.finalize())
}

struct PooledPgClient<'a> {
    pool: &'a PgTenantPool,
    client: Option<Client>,
    discard: bool,
}

impl Deref for PooledPgClient<'_> {
    type Target = Client;

    fn deref(&self) -> &Self::Target {
        // Struct invariant: `self.client` is always `Some` until `Drop::drop`.
        match self.client.as_ref() {
            Some(c) => c,
            None => unreachable!("PooledPgClient accessed after drop"),
        }
    }
}

impl DerefMut for PooledPgClient<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        match self.client.as_mut() {
            Some(c) => c,
            None => unreachable!("PooledPgClient mutably accessed after drop"),
        }
    }
}

impl Drop for PooledPgClient<'_> {
    fn drop(&mut self) {
        if let Some(client) = self.client.take() {
            let healthy = !self.discard && !client.is_closed();
            if let Ok(mut guard) = self.pool.idle.lock() {
                let active_after = self
                    .pool
                    .checked_out
                    .fetch_sub(1, Ordering::AcqRel)
                    .saturating_sub(1);
                if healthy && guard.len().saturating_add(active_after) < self.pool.max_size {
                    guard.push(client);
                }
                self.pool.available.notify_one();
            } else {
                self.pool.checked_out.fetch_sub(1, Ordering::AcqRel);
            }
        }
    }
}

/// Thread-safe bounded PostgreSQL 16 connection pool enforcing transaction-local
/// `app.current_tenant_id` scoping for `FORCE ROW LEVEL SECURITY`.
pub struct PgTenantPool {
    connect_url: String,
    max_size: usize,
    idle: Mutex<Vec<Client>>,
    checked_out: AtomicUsize,
    available: Condvar,
    acquire_timeout: Duration,
}

impl PgTenantPool {
    /// Creates a bounded PostgreSQL 16 connection pool (`max_size >= 1`).
    /// Connections are established lazily on checkout and recycled into `idle`.
    pub fn new(connect_url: impl Into<String>, max_size: usize) -> Result<Self, PgRlsError> {
        let url = connect_url.into();
        if url.trim().is_empty() {
            return Err(PgRlsError::InvalidConfig(
                "connect_url cannot be empty".to_string(),
            ));
        }
        if max_size == 0 {
            return Err(PgRlsError::InvalidConfig(
                "max_size must be at least 1".to_string(),
            ));
        }
        Ok(Self {
            connect_url: url,
            max_size,
            idle: Mutex::new(Vec::with_capacity(max_size)),
            checked_out: AtomicUsize::new(0),
            available: Condvar::new(),
            acquire_timeout: Duration::from_secs(15),
        })
    }

    pub fn with_acquire_timeout(mut self, timeout: Duration) -> Self {
        self.acquire_timeout = timeout;
        self
    }

    pub fn connect_url(&self) -> &str {
        &self.connect_url
    }

    pub fn max_size(&self) -> usize {
        self.max_size
    }

    pub fn idle_connections(&self) -> Result<usize, PgRlsError> {
        let guard = self.idle.lock().map_err(|_| PgRlsError::PoolPoisoned)?;
        Ok(guard.len())
    }

    pub fn checked_out_connections(&self) -> usize {
        self.checked_out.load(Ordering::Acquire)
    }

    fn acquire_client(&self) -> Result<PooledPgClient<'_>, PgRlsError> {
        let deadline = Instant::now() + self.acquire_timeout;
        let mut guard = self.idle.lock().map_err(|_| PgRlsError::PoolPoisoned)?;

        loop {
            while let Some(client) = guard.pop() {
                if !client.is_closed() {
                    self.checked_out.fetch_add(1, Ordering::AcqRel);
                    drop(guard);
                    return Ok(PooledPgClient {
                        pool: self,
                        client: Some(client),
                        discard: false,
                    });
                }
            }

            let active = self.checked_out.load(Ordering::Acquire);
            if active < self.max_size {
                self.checked_out.fetch_add(1, Ordering::AcqRel);
                drop(guard);
                match Client::connect(&self.connect_url, NoTls) {
                    Ok(client) => {
                        return Ok(PooledPgClient {
                            pool: self,
                            client: Some(client),
                            discard: false,
                        });
                    }
                    Err(err) => {
                        if let Ok(_g) = self.idle.lock() {
                            self.checked_out.fetch_sub(1, Ordering::AcqRel);
                            self.available.notify_one();
                        } else {
                            self.checked_out.fetch_sub(1, Ordering::AcqRel);
                        }
                        return Err(PgRlsError::from(err));
                    }
                }
            }

            let now = Instant::now();
            if now >= deadline {
                return Err(PgRlsError::PoolExhausted {
                    max_size: self.max_size,
                });
            }
            let wait_dur = deadline.saturating_duration_since(now);
            let (new_guard, wait_res) = self
                .available
                .wait_timeout(guard, wait_dur)
                .map_err(|_| PgRlsError::PoolPoisoned)?;
            guard = new_guard;
            if wait_res.timed_out()
                && guard.is_empty()
                && self.checked_out.load(Ordering::Acquire) >= self.max_size
            {
                return Err(PgRlsError::PoolExhausted {
                    max_size: self.max_size,
                });
            }
        }
    }

    /// Verifies live PostgreSQL 16 TCP connectivity and query execution (`SELECT 1`).
    pub fn ping(&self) -> Result<(), PgRlsError> {
        let mut client = self.acquire_client()?;
        let res = client.query_one("SELECT 1::INT4", &[]);
        match res {
            Ok(row) => {
                let v: i32 = row.try_get(0)?;
                if v == 1 {
                    Ok(())
                } else {
                    Err(PgRlsError::Serialization(format!(
                        "unexpected ping response {v}"
                    )))
                }
            }
            Err(e) => {
                let mapped = PgRlsError::from(e);
                if mapped.is_transport() {
                    client.discard = true;
                }
                Err(mapped)
            }
        }
    }

    /// Applies all `*.sql` migration scripts in `dir` (`0001..0004.sql`) in strict lexicographic
    /// filename order idempotently, returning the ordered list of applied migration filenames.
    pub fn apply_migrations_dir(&self, dir: &Path) -> Result<Vec<String>, PgRlsError> {
        let entries = std::fs::read_dir(dir).map_err(|e| PgRlsError::MigrationIo {
            path: dir.display().to_string(),
            reason: e.to_string(),
        })?;

        let mut sql_files: Vec<(String, std::path::PathBuf)> = Vec::new();
        for entry_res in entries {
            let entry = entry_res.map_err(|e| PgRlsError::MigrationIo {
                path: dir.display().to_string(),
                reason: e.to_string(),
            })?;
            let path = entry.path();
            if path.is_file() && path.extension().and_then(|s| s.to_str()) == Some("sql") {
                if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                    sql_files.push((fname.to_string(), path));
                }
            }
        }

        sql_files.sort_by(|a, b| a.0.cmp(&b.0));
        if sql_files.is_empty() {
            return Err(PgRlsError::MigrationIo {
                path: dir.display().to_string(),
                reason: "no .sql migration files found".to_string(),
            });
        }

        let mut client = self.acquire_client()?;
        let mut applied = Vec::with_capacity(sql_files.len());
        for (fname, path) in sql_files {
            let sql = std::fs::read_to_string(&path).map_err(|e| PgRlsError::MigrationIo {
                path: path.display().to_string(),
                reason: e.to_string(),
            })?;
            if let Err(e) = client.batch_execute(&sql) {
                let mapped = PgRlsError::from(e);
                if mapped.is_transport() {
                    client.discard = true;
                }
                return Err(mapped);
            }
            applied.push(fname);
        }
        Ok(applied)
    }

    /// Core RLS primitive: checks out a pooled `postgres::Client`, starts a SQL transaction,
    /// sets transaction-local `app.current_tenant_id` (`is_local = true`), runs `f(&mut tx)`,
    /// and commits (rolling back automatically if `f` errors or panics).
    pub fn with_tenant_tx<T, F>(&self, tenant_id: &TenantId, f: F) -> Result<T, PgRlsError>
    where
        F: FnOnce(&mut Transaction<'_>) -> Result<T, PgRlsError>,
    {
        let mut client = self.acquire_client()?;
        let res = (|| -> Result<T, PgRlsError> {
            let mut tx = client.transaction()?;
            tx.query_one(
                "SELECT set_config('app.current_tenant_id', $1, true)",
                &[&tenant_id.as_str()],
            )?;
            let out = f(&mut tx)?;
            tx.commit()?;
            Ok(out)
        })();
        if let Err(ref err) = res {
            if err.is_transport() {
                client.discard = true;
            }
        }
        res
    }

    /// Executes `f(&mut tx)` inside a transaction where `app.current_tenant_id` is explicitly
    /// cleared (`''`), verifying fail-closed zero-row `FORCE ROW LEVEL SECURITY` behavior
    /// and pre-authentication `SECURITY DEFINER` entrypoints.
    pub fn with_unscoped_tx<T, F>(&self, f: F) -> Result<T, PgRlsError>
    where
        F: FnOnce(&mut Transaction<'_>) -> Result<T, PgRlsError>,
    {
        let mut client = self.acquire_client()?;
        let res = (|| -> Result<T, PgRlsError> {
            let mut tx = client.transaction()?;
            tx.query_one("SELECT set_config('app.current_tenant_id', '', true)", &[])?;
            let out = f(&mut tx)?;
            tx.commit()?;
            Ok(out)
        })();
        if let Err(ref err) = res {
            if err.is_transport() {
                client.discard = true;
            }
        }
        res
    }

    /// Returns the number of public tenant tables violating `ENABLE` + `FORCE ROW LEVEL SECURITY`
    /// according to `v_rls_coverage_violations` (must equal `0`).
    pub fn rls_coverage_violation_count(&self) -> Result<i64, PgRlsError> {
        self.with_unscoped_tx(|tx| {
            let row = tx.query_one("SELECT count(*) FROM v_rls_coverage_violations", &[])?;
            let count: i64 = row.try_get(0)?;
            Ok(count)
        })
    }

    /// Provisions or updates an `ACTIVE` tenant row in the global `tenants` control-plane table.
    pub fn provision_tenant_row(
        &self,
        tenant_id: &TenantId,
        display_name: &str,
        mode: DeploymentMode,
        now_ms: i64,
    ) -> Result<(), PgRlsError> {
        let quota_val = serde_json::to_value(TenantQuotaPolicy::default())
            .map_err(|e| PgRlsError::Serialization(e.to_string()))?;
        let tier = mode.as_str();
        let clean_name = display_name.trim();
        self.with_tenant_tx(tenant_id, |tx| {
            tx.execute(
                "INSERT INTO tenants (tenant_id, display_name, tier, state, quota_json, created_at_ms, updated_at_ms)
                 VALUES ($1, $2, $3, 'ACTIVE', $4, $5, $5)
                 ON CONFLICT (tenant_id) DO UPDATE SET
                     display_name = EXCLUDED.display_name,
                     tier = EXCLUDED.tier,
                     updated_at_ms = EXCLUDED.updated_at_ms",
                &[&tenant_id.as_str(), &clean_name, &tier, &quota_val, &now_ms],
            )?;
            Ok(())
        })
    }

    /// Stores a tenant-scoped API key metadata & SHA-256 secret hash under `FORCE RLS`.
    #[allow(clippy::too_many_arguments)]
    pub fn store_api_key(
        &self,
        tenant_id: &TenantId,
        key_id: &str,
        principal_id: &str,
        label: &str,
        secret_hash: &str,
        roles: &[Role],
        created_at_ms: i64,
        expires_at_ms: Option<i64>,
    ) -> Result<(), PgRlsError> {
        if key_id.trim().is_empty()
            || principal_id.trim().is_empty()
            || secret_hash.trim().is_empty()
            || roles.is_empty()
        {
            return Err(PgRlsError::InvalidConfig(
                "store_api_key requires non-empty key_id, principal_id, secret_hash, and roles"
                    .to_string(),
            ));
        }
        let roles_val =
            serde_json::to_value(roles).map_err(|e| PgRlsError::Serialization(e.to_string()))?;
        self.with_tenant_tx(tenant_id, |tx| {
            tx.execute(
                "INSERT INTO auth_api_keys
                    (tenant_id, key_id, principal_id, label, secret_hash, roles_json, created_at_ms, expires_at_ms, revoked_at_ms)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, NULL)
                 ON CONFLICT (tenant_id, key_id) DO UPDATE SET
                    principal_id = EXCLUDED.principal_id,
                    label = EXCLUDED.label,
                    secret_hash = EXCLUDED.secret_hash,
                    roles_json = EXCLUDED.roles_json,
                    expires_at_ms = EXCLUDED.expires_at_ms",
                &[
                    &tenant_id.as_str(),
                    &key_id.trim(),
                    &principal_id.trim(),
                    &label.trim(),
                    &secret_hash.trim(),
                    &roles_val,
                    &created_at_ms,
                    &expires_at_ms,
                ],
            )?;
            Ok(())
        })
    }

    /// Authenticates an API key digest via `traddy_lookup_api_key_by_hash(TEXT)` (`SECURITY DEFINER`)
    /// inside an unscoped transaction (`app.current_tenant_id` unset), verifying constant-time hash equality.
    pub fn lookup_api_key_by_hash(
        &self,
        secret_hash: &str,
    ) -> Result<Option<PgApiKeyRecord>, PgRlsError> {
        let trimmed = secret_hash.trim();
        if trimmed.is_empty() {
            return Ok(None);
        }
        self.with_unscoped_tx(|tx| {
            let opt_row = tx.query_opt(
                "SELECT tenant_id, key_id, principal_id, label, secret_hash, roles_json, created_at_ms, expires_at_ms, revoked_at_ms
                 FROM traddy_lookup_api_key_by_hash($1)",
                &[&trimmed],
            )?;
            let Some(row) = opt_row else {
                return Ok(None);
            };
            let tid_raw: String = row.try_get(0)?;
            let key_id: String = row.try_get(1)?;
            let principal_id: String = row.try_get(2)?;
            let label: String = row.try_get(3)?;
            let stored_hash: String = row.try_get(4)?;
            let roles_val: serde_json::Value = row.try_get(5)?;
            let created_at_ms: i64 = row.try_get(6)?;
            let expires_at_ms: Option<i64> = row.try_get(7)?;
            let revoked_at_ms: Option<i64> = row.try_get(8)?;

            if !constant_time_eq_fixed(stored_hash.as_bytes(), trimmed.as_bytes()) {
                return Ok(None);
            }
            let tenant_id = TenantId::new(&tid_raw)
                .map_err(|e| PgRlsError::Serialization(format!("invalid tenant_id: {e}")))?;
            let roles: Vec<Role> = serde_json::from_value(roles_val)
                .map_err(|e| PgRlsError::Serialization(format!("invalid roles_json: {e}")))?;

            Ok(Some(PgApiKeyRecord {
                tenant_id,
                key_id,
                principal_id,
                label,
                secret_hash: stored_hash,
                roles,
                created_at_ms,
                expires_at_ms,
                revoked_at_ms,
            }))
        })
    }

    /// Revokes a JWT `jti` or API `key_id` for `tenant_id` under `FORCE RLS`.
    pub fn revoke_token(
        &self,
        tenant_id: &TenantId,
        token_id: &str,
        reason: &str,
        now_ms: i64,
        expires_at_ms: i64,
    ) -> Result<(), PgRlsError> {
        self.with_tenant_tx(tenant_id, |tx| {
            tx.execute(
                "UPDATE auth_api_keys
                 SET revoked_at_ms = $1
                 WHERE tenant_id = $2 AND key_id = $3 AND revoked_at_ms IS NULL",
                &[&now_ms, &tenant_id.as_str(), &token_id],
            )?;
            tx.execute(
                "INSERT INTO auth_revoked_tokens (tenant_id, token_id, revoked_at_ms, expires_at_ms, reason)
                 VALUES ($1, $2, $3, $4, $5)
                 ON CONFLICT (tenant_id, token_id) DO UPDATE SET
                     revoked_at_ms = EXCLUDED.revoked_at_ms,
                     expires_at_ms = EXCLUDED.expires_at_ms,
                     reason = EXCLUDED.reason",
                &[&tenant_id.as_str(), &token_id, &now_ms, &expires_at_ms, &reason],
            )?;
            Ok(())
        })
    }

    /// Checks whether `token_id` is currently actively revoked (`expires_at_ms > now_ms`) for `tenant_id`.
    pub fn is_token_revoked(
        &self,
        tenant_id: &TenantId,
        token_id: &str,
        now_ms: i64,
    ) -> Result<bool, PgRlsError> {
        self.with_tenant_tx(tenant_id, |tx| {
            let row = tx.query_opt(
                "SELECT 1::INT4
                 FROM auth_revoked_tokens
                 WHERE tenant_id = $1 AND token_id = $2 AND expires_at_ms > $3
                 LIMIT 1",
                &[&tenant_id.as_str(), &token_id, &now_ms],
            )?;
            Ok(row.is_some())
        })
    }

    /// Appends an immutable SEC 17a-4 WORM audit event for `tenant_id`, serializing per-tenant
    /// sequence & SHA-256 hash-chain progression via `SELECT ... FROM tenant_audit_heads FOR UPDATE`.
    ///
    /// Returns `(seq, prev_hash, entry_hash)`.
    pub fn append_worm_audit_event(
        &self,
        tenant_id: &TenantId,
        timestamp_ms: i64,
        actor: &str,
        category: &str,
        summary: &str,
        payload_json: &serde_json::Value,
    ) -> Result<(i64, String, String), PgRlsError> {
        let payload_str = canonical_json_string(payload_json)?;
        let genesis = PG_AUDIT_GENESIS_HASH;

        self.with_tenant_tx(tenant_id, |tx| {
            tx.execute(
                "INSERT INTO tenant_audit_heads (tenant_id, last_seq, last_hash, updated_at_ms)
                 VALUES ($1, 0, $2, $3)
                 ON CONFLICT (tenant_id) DO NOTHING",
                &[&tenant_id.as_str(), &genesis, &timestamp_ms],
            )?;

            let head_row = tx.query_one(
                "SELECT last_seq, last_hash
                 FROM tenant_audit_heads
                 WHERE tenant_id = $1
                 FOR UPDATE",
                &[&tenant_id.as_str()],
            )?;
            let last_seq: i64 = head_row.try_get(0)?;
            let prev_hash: String = head_row.try_get(1)?;
            let next_seq = last_seq
                .checked_add(1)
                .ok_or_else(|| PgRlsError::Serialization("audit_events seq overflow".to_string()))?;

            let entry_hash = compute_worm_audit_hash_v2(
                &prev_hash,
                next_seq,
                timestamp_ms,
                tenant_id.as_str(),
                actor,
                category,
                summary,
                &payload_str,
                "",
            );

            tx.execute(
                "INSERT INTO audit_events
                    (tenant_id, seq, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash, traceparent, hash_version)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, '', 2)",
                &[
                    &tenant_id.as_str(),
                    &next_seq,
                    &timestamp_ms,
                    &actor,
                    &category,
                    &summary,
                    &payload_json,
                    &prev_hash,
                    &entry_hash,
                ],
            )?;

            tx.execute(
                "UPDATE tenant_audit_heads
                 SET last_seq = $2, last_hash = $3, updated_at_ms = $4
                 WHERE tenant_id = $1",
                &[&tenant_id.as_str(), &next_seq, &entry_hash, &timestamp_ms],
            )?;

            Ok((next_seq, prev_hash, entry_hash))
        })
    }

    /// Walks all `audit_events` rows for `tenant_id` in ascending sequence order and verifies
    /// contiguous sequencing, `prev_hash -> entry_hash` SHA-256 links, and `tenant_audit_heads` consistency.
    pub fn verify_tenant_audit_chain(&self, tenant_id: &TenantId) -> Result<usize, PgRlsError> {
        self.with_tenant_tx(tenant_id, |tx| {
            // Note: cast JSONB payload_json is re-serialized canonically on comparison if needed,
            // or verified via `payload_json` Value roundtrip.
            let rows = tx.query(
                "SELECT seq, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash, traceparent
                 FROM audit_events
                 ORDER BY seq ASC",
                &[],
            )?;

            let mut expected_seq = 1i64;
            let mut expected_prev = PG_AUDIT_GENESIS_HASH.to_string();
            for row in &rows {
                let seq: i64 = row.try_get(0)?;
                let ts: i64 = row.try_get(1)?;
                let actor: String = row.try_get(2)?;
                let category: String = row.try_get(3)?;
                let summary: String = row.try_get(4)?;
                let payload_val: serde_json::Value = row.try_get(5)?;
                let prev_hash: String = row.try_get(6)?;
                let entry_hash: String = row.try_get(7)?;
                let traceparent: String = row.try_get(8)?;

                if seq != expected_seq {
                    return Err(PgRlsError::AuditChainTamper {
                        tenant_id: tenant_id.to_string(),
                        seq,
                        reason: format!("expected contiguous seq {expected_seq}, got {seq}"),
                    });
                }
                if !constant_time_eq_fixed(prev_hash.as_bytes(), expected_prev.as_bytes()) {
                    return Err(PgRlsError::AuditChainTamper {
                        tenant_id: tenant_id.to_string(),
                        seq,
                        reason: "prev_hash link mismatch".to_string(),
                    });
                }
                let payload_str = canonical_json_string(&payload_val)?;
                let recomputed = compute_worm_audit_hash_v2(
                    &prev_hash,
                    seq,
                    ts,
                    tenant_id.as_str(),
                    &actor,
                    &category,
                    &summary,
                    &payload_str,
                    &traceparent,
                );
                if !constant_time_eq_fixed(entry_hash.as_bytes(), recomputed.as_bytes()) {
                    return Err(PgRlsError::AuditChainTamper {
                        tenant_id: tenant_id.to_string(),
                        seq,
                        reason: "entry_hash digest mismatch".to_string(),
                    });
                }
                expected_prev = entry_hash;
                expected_seq = expected_seq.saturating_add(1);
            }

            if !rows.is_empty() {
                if let Some(head) = tx.query_opt(
                    "SELECT last_seq, last_hash FROM tenant_audit_heads",
                    &[],
                )? {
                    let head_seq: i64 = head.try_get(0)?;
                    let head_hash: String = head.try_get(1)?;
                    if head_seq != expected_seq.saturating_sub(1)
                        || !constant_time_eq_fixed(head_hash.as_bytes(), expected_prev.as_bytes())
                    {
                        return Err(PgRlsError::AuditChainTamper {
                            tenant_id: tenant_id.to_string(),
                            seq: head_seq,
                            reason: "tenant_audit_heads diverged from audit_events tail".to_string(),
                        });
                    }
                }
            }
            Ok(rows.len())
        })
    }

    /// Places an active SEC 17a-4 legal hold on `tenant_id`, preventing any audit event deletion
    /// even after statutory retention expiration and even by database superusers.
    pub fn place_legal_hold(
        &self,
        tenant_id: &TenantId,
        hold_id: &str,
        reason: &str,
        placed_by: &str,
        now_ms: i64,
    ) -> Result<(), PgRlsError> {
        self.with_tenant_tx(tenant_id, |tx| {
            tx.execute(
                "INSERT INTO audit_legal_holds (tenant_id, hold_id, reason, placed_by, placed_at_ms, active)
                 VALUES ($1, $2, $3, $4, $5, TRUE)
                 ON CONFLICT (tenant_id, hold_id) DO UPDATE SET
                     reason = EXCLUDED.reason,
                     placed_by = EXCLUDED.placed_by,
                     placed_at_ms = EXCLUDED.placed_at_ms,
                     released_at_ms = NULL,
                     active = TRUE",
                &[&tenant_id.as_str(), &hold_id, &reason, &placed_by, &now_ms],
            )?;
            Ok(())
        })
    }

    /// Sets the statutory audit retention policy (`retention_days` and `min_retention_ms`) for `tenant_id`.
    pub fn set_retention_policy(
        &self,
        tenant_id: &TenantId,
        retention_days: i32,
        min_retention_ms: i64,
        now_ms: i64,
    ) -> Result<(), PgRlsError> {
        self.with_tenant_tx(tenant_id, |tx| {
            tx.execute(
                "INSERT INTO audit_retention_policy (tenant_id, min_retention_ms, retention_days, updated_at_ms)
                 VALUES ($1, $2, $3, $4)
                 ON CONFLICT (tenant_id) DO UPDATE SET
                     min_retention_ms = EXCLUDED.min_retention_ms,
                     retention_days = EXCLUDED.retention_days,
                     updated_at_ms = EXCLUDED.updated_at_ms",
                &[&tenant_id.as_str(), &min_retention_ms, &retention_days, &now_ms],
            )?;
            Ok(())
        })
    }

    /// Upserts a tenant-scoped `paper_orders` record under `FORCE RLS`.
    #[allow(clippy::too_many_arguments)]
    pub fn upsert_paper_order(
        &self,
        tenant_id: &TenantId,
        order_id: &str,
        idempotency_key: &str,
        account_id: &str,
        symbol: &str,
        status: &str,
        payload_json: &serde_json::Value,
        updated_at_ms: i64,
    ) -> Result<(), PgRlsError> {
        self.with_tenant_tx(tenant_id, |tx| {
            tx.execute(
                "INSERT INTO paper_orders
                    (tenant_id, order_id, idempotency_key, account_id, symbol, status, payload_json, updated_at_ms)
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                 ON CONFLICT (tenant_id, order_id) DO UPDATE SET
                    status = EXCLUDED.status,
                    symbol = EXCLUDED.symbol,
                    payload_json = EXCLUDED.payload_json,
                    updated_at_ms = EXCLUDED.updated_at_ms",
                &[
                    &tenant_id.as_str(),
                    &order_id,
                    &idempotency_key,
                    &account_id,
                    &symbol,
                    &status,
                    &payload_json,
                    &updated_at_ms,
                ],
            )?;
            Ok(())
        })
    }

    /// Deliberately executes `SELECT order_id, tenant_id, symbol, status FROM paper_orders ORDER BY updated_at_ms DESC LIMIT $1`
    /// with **NO `WHERE tenant_id` clause** to prove PostgreSQL `FORCE ROW LEVEL SECURITY` enforces isolation
    /// at the storage engine level.
    pub fn list_paper_orders_unqualified(
        &self,
        tenant_id: &TenantId,
    ) -> Result<Vec<PgPaperOrderSummary>, PgRlsError> {
        self.list_paper_orders_unqualified_limit(tenant_id, 10_000)
    }

    /// Same unqualified query as [`Self::list_paper_orders_unqualified`] with explicit `LIMIT $1`.
    pub fn list_paper_orders_unqualified_limit(
        &self,
        tenant_id: &TenantId,
        limit: i64,
    ) -> Result<Vec<PgPaperOrderSummary>, PgRlsError> {
        self.with_tenant_tx(tenant_id, |tx| {
            let rows = tx.query(
                "SELECT order_id, tenant_id, symbol, status FROM paper_orders ORDER BY updated_at_ms DESC LIMIT $1",
                &[&limit],
            )?;
            let mut out = Vec::with_capacity(rows.len());
            for r in rows {
                out.push(PgPaperOrderSummary {
                    order_id: r.try_get(0)?,
                    tenant_id: r.try_get(1)?,
                    symbol: r.try_get(2)?,
                    status: r.try_get(3)?,
                });
            }
            Ok(out)
        })
    }

    /// Executes `EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) <sql>` inside a tenant-scoped RLS transaction
    /// and returns the structured JSON plan tree for index-scan verification.
    pub fn explain_analyze_json(
        &self,
        tenant_id: &TenantId,
        sql: &str,
        params: &[&(dyn ToSql + Sync)],
    ) -> Result<serde_json::Value, PgRlsError> {
        let trimmed = sql.trim().trim_end_matches(';');
        if trimmed.is_empty() {
            return Err(PgRlsError::InvalidConfig(
                "explain_analyze_json requires non-empty SQL".to_string(),
            ));
        }
        let explain_sql = format!("EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) {trimmed}");
        self.with_tenant_tx(tenant_id, |tx| {
            let row = tx.query_one(&explain_sql, params)?;
            let plan: serde_json::Value = row.try_get(0)?;
            Ok(plan)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_validation_and_hash_chain_determinism() -> Result<(), PgRlsError> {
        assert!(PgTenantPool::new("", 4).is_err());
        assert!(PgTenantPool::new("   ", 4).is_err());
        assert!(PgTenantPool::new("postgres://localhost:5432/traddy", 0).is_err());

        let pool = PgTenantPool::new("postgres://localhost:5432/traddy", 4)?;
        assert_eq!(pool.max_size(), 4);
        assert_eq!(pool.idle_connections()?, 0);
        assert_eq!(pool.checked_out_connections(), 0);

        let h1 = compute_worm_audit_hash_v2(
            PG_AUDIT_GENESIS_HASH,
            1,
            1_700_000_000_000,
            "bank_alpha",
            "trader.alice",
            "ORDER_SUBMITTED",
            "Submitted MNQ buy",
            "{\"qty\":1}",
            "",
        );
        let h2 = compute_worm_audit_hash_v2(
            PG_AUDIT_GENESIS_HASH,
            1,
            1_700_000_000_000,
            "bank_beta",
            "trader.alice",
            "ORDER_SUBMITTED",
            "Submitted MNQ buy",
            "{\"qty\":1}",
            "",
        );
        assert_eq!(h1.len(), 64);
        assert_ne!(h1, h2, "tenant_id MUST be cryptographically bound into WORM v2 hash");
        Ok(())
    }
}
