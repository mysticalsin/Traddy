//! Per-Tenant GCRA Rate Limiter, Resource Quotas, and Tenant Lifecycle State Machine.

use crate::{configure_sqlite_connection, TenancyError};
use dashmap::DashMap;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use traddy_domain::TenantId;

/// Strict Tenant Lifecycle FSM:
/// `Provisioning -> Active <-> Suspended -> Offboarding -> CryptoShredded -> Purged`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TenantLifecycleState {
    Provisioning,
    Active,
    Suspended,
    Offboarding,
    CryptoShredded,
    Purged,
}

impl TenantLifecycleState {
    pub fn as_str(self) -> &'static str {
        match self {
            TenantLifecycleState::Provisioning => "PROVISIONING",
            TenantLifecycleState::Active => "ACTIVE",
            TenantLifecycleState::Suspended => "SUSPENDED",
            TenantLifecycleState::Offboarding => "OFFBOARDING",
            TenantLifecycleState::CryptoShredded => "CRYPTO_SHREDDED",
            TenantLifecycleState::Purged => "PURGED",
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s {
            "PROVISIONING" => Some(Self::Provisioning),
            "ACTIVE" => Some(Self::Active),
            "SUSPENDED" => Some(Self::Suspended),
            "OFFBOARDING" => Some(Self::Offboarding),
            "CRYPTO_SHREDDED" => Some(Self::CryptoShredded),
            "PURGED" => Some(Self::Purged),
            _ => None,
        }
    }

    pub fn can_transition_to(self, next: Self) -> bool {
        matches!(
            (self, next),
            (Self::Provisioning, Self::Active)
                | (Self::Active, Self::Suspended)
                | (Self::Suspended, Self::Active)
                | (Self::Active, Self::Offboarding)
                | (Self::Suspended, Self::Offboarding)
                | (Self::Offboarding, Self::CryptoShredded)
                | (Self::CryptoShredded, Self::Purged)
        )
    }

    pub fn allows_traffic(self) -> bool {
        matches!(self, Self::Active)
    }
}

/// Per-tenant noisy-neighbor resource quota policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantQuotaPolicy {
    pub requests_per_sec: u32,
    pub burst_capacity: u32,
    pub max_concurrent_ws: u32,
    pub max_storage_mb: u64,
    pub max_llm_budget_usd_cents: u64,
}

impl Default for TenantQuotaPolicy {
    fn default() -> Self {
        Self {
            requests_per_sec: 120,
            burst_capacity: 240,
            max_concurrent_ws: 32,
            max_storage_mb: 1024,
            max_llm_budget_usd_cents: 0, // Default $0.00 incremental spend
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantRecord {
    pub tenant_id: TenantId,
    pub display_name: String,
    pub tier: String,
    pub state: TenantLifecycleState,
    pub quota: TenantQuotaPolicy,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
}

/// Exact Generic Cell Rate Algorithm (GCRA) per-tenant rate limiter preventing noisy-neighbor starvation.
pub struct TenantRateLimiter {
    /// Stores theoretical arrival time (TAT) in microseconds per tenant.
    tat_us: DashMap<TenantId, i64>,
    policies: DashMap<TenantId, TenantQuotaPolicy>,
    default_policy: TenantQuotaPolicy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateLimitDecision {
    pub allowed: bool,
    pub retry_after_ms: u64,
}

impl TenantRateLimiter {
    pub fn new(default_policy: TenantQuotaPolicy) -> Self {
        Self {
            tat_us: DashMap::new(),
            policies: DashMap::new(),
            default_policy,
        }
    }

    pub fn set_policy(&self, tenant_id: TenantId, policy: TenantQuotaPolicy) {
        self.policies.insert(tenant_id, policy);
    }

    /// Evaluates one request at `now_ms` against the tenant's GCRA emission interval & burst tolerance.
    pub fn check_and_consume(&self, tenant_id: &TenantId, now_ms: i64) -> RateLimitDecision {
        let policy = self
            .policies
            .get(tenant_id)
            .map(|p| p.clone())
            .unwrap_or_else(|| self.default_policy.clone());
        let rps = policy.requests_per_sec.max(1) as i64;
        let burst = policy.burst_capacity.max(1) as i64;
        let emission_us = 1_000_000i64 / rps;
        let delay_tolerance_us = emission_us.saturating_mul(burst.saturating_sub(1));
        let now_us = now_ms.saturating_mul(1_000);

        let mut entry = self.tat_us.entry(tenant_id.clone()).or_insert(now_us);
        let tat = (*entry).max(now_us);
        let allow_at = tat.saturating_sub(delay_tolerance_us);
        if now_us < allow_at {
            let wait_us = allow_at - now_us;
            return RateLimitDecision {
                allowed: false,
                retry_after_ms: ((wait_us + 999) / 1000).max(1) as u64,
            };
        }
        *entry = tat.saturating_add(emission_us);
        RateLimitDecision {
            allowed: true,
            retry_after_ms: 0,
        }
    }
}

/// Durable SQLite registry of tenants, quotas, and lifecycle states.
pub struct TenantDirectory {
    conn: Mutex<Connection>,
}

impl TenantDirectory {
    pub fn open_in_memory() -> Result<Self, TenancyError> {
        let conn = Connection::open_in_memory()
            .map_err(|e| TenancyError::Storage(format!("tenant directory open failed: {e}")))?;
        Self::init(conn)
    }

    pub fn open_sqlite_wal(path: &str) -> Result<Self, TenancyError> {
        let conn = Connection::open(path)
            .map_err(|e| TenancyError::Storage(format!("tenant directory open failed: {e}")))?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, TenancyError> {
        configure_sqlite_connection(&conn)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS tenants (
                tenant_id TEXT PRIMARY KEY,
                display_name TEXT NOT NULL,
                tier TEXT NOT NULL,
                state TEXT NOT NULL,
                quota_json TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_tenants_state_updated
                ON tenants(state, updated_at_ms DESC);",
        )
        .map_err(|e| TenancyError::Storage(e.to_string()))?;

        // Ensure default local tenant exists in ACTIVE state for desktop compatibility.
        let default_quota = serde_json::to_string(&TenantQuotaPolicy::default())
            .map_err(|e| TenancyError::Storage(e.to_string()))?;
        conn.execute(
            "INSERT OR IGNORE INTO tenants (tenant_id, display_name, tier, state, quota_json, created_at_ms, updated_at_ms)
             VALUES ('default', 'Default Local Organization', 'desktop_local', 'ACTIVE', ?1, 0, 0)",
            params![default_quota],
        )
        .map_err(|e| TenancyError::Storage(e.to_string()))?;

        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn provision_tenant(
        &self,
        tenant_id: &TenantId,
        display_name: &str,
        tier: &str,
        quota: TenantQuotaPolicy,
        now_ms: i64,
    ) -> Result<TenantRecord, TenancyError> {
        let quota_json =
            serde_json::to_string(&quota).map_err(|e| TenancyError::Storage(e.to_string()))?;
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .execute(
                "INSERT INTO tenants (tenant_id, display_name, tier, state, quota_json, created_at_ms, updated_at_ms)
                 VALUES (?1, ?2, ?3, 'PROVISIONING', ?4, ?5, ?5)",
                params![tenant_id.as_str(), display_name.trim(), tier.trim(), quota_json, now_ms],
            )
            .map_err(|e| TenancyError::Storage(e.to_string()))?;
        Ok(TenantRecord {
            tenant_id: tenant_id.clone(),
            display_name: display_name.trim().to_string(),
            tier: tier.trim().to_string(),
            state: TenantLifecycleState::Provisioning,
            quota,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
        })
    }

    pub fn transition_state(
        &self,
        tenant_id: &TenantId,
        next_state: TenantLifecycleState,
        now_ms: i64,
    ) -> Result<TenantRecord, TenancyError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| TenancyError::Storage(e.to_string()))?;

        let tx_res = (|| -> Result<TenantRecord, TenancyError> {
            let current = Self::get_locked(&guard, tenant_id)?.ok_or_else(|| {
                TenancyError::TenantNotFound(tenant_id.to_string())
            })?;
            if !current.state.can_transition_to(next_state) {
                return Err(TenancyError::InvalidLifecycleTransition {
                    from: current.state.as_str().to_string(),
                    to: next_state.as_str().to_string(),
                });
            }
            guard
                .execute(
                    "UPDATE tenants SET state = ?1, updated_at_ms = ?2 WHERE tenant_id = ?3",
                    params![next_state.as_str(), now_ms, tenant_id.as_str()],
                )
                .map_err(|e| TenancyError::Storage(e.to_string()))?;
            let mut updated = current;
            updated.state = next_state;
            updated.updated_at_ms = now_ms;
            Ok(updated)
        })();

        match tx_res {
            Ok(rec) => {
                guard
                    .execute_batch("COMMIT;")
                    .map_err(|e| TenancyError::Storage(e.to_string()))?;
                Ok(rec)
            }
            Err(e) => {
                let _ = guard.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    pub fn get(&self, tenant_id: &TenantId) -> Result<Option<TenantRecord>, TenancyError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        Self::get_locked(&guard, tenant_id)
    }

    /// Lists every provisioned tenant (bounded by `limit`), ordered by tenant_id.
    /// Callers MUST enforce SuperAdmin authorization before exposing cross-tenant rows.
    pub fn list_tenants(&self, limit: usize) -> Result<Vec<TenantRecord>, TenancyError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let ids: Vec<String> = {
            let mut stmt = guard
                .prepare("SELECT tenant_id FROM tenants ORDER BY tenant_id LIMIT ?1")
                .map_err(|e| TenancyError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![limit.min(10_000) as i64], |r| r.get::<_, String>(0))
                .map_err(|e| TenancyError::Storage(e.to_string()))?;
            rows.collect::<Result<Vec<_>, _>>()
                .map_err(|e| TenancyError::Storage(e.to_string()))?
        };
        let mut out = Vec::with_capacity(ids.len());
        for raw in ids {
            let tid = TenantId::new(&raw).map_err(|e| TenancyError::Storage(e.to_string()))?;
            if let Some(rec) = Self::get_locked(&guard, &tid)? {
                out.push(rec);
            }
        }
        Ok(out)
    }

    fn get_locked(
        conn: &Connection,
        tenant_id: &TenantId,
    ) -> Result<Option<TenantRecord>, TenancyError> {
        let row: Option<(String, String, String, String, String, i64, i64)> = conn
            .query_row(
                "SELECT tenant_id, display_name, tier, state, quota_json, created_at_ms, updated_at_ms
                 FROM tenants WHERE tenant_id = ?1",
                params![tenant_id.as_str()],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| TenancyError::Storage(e.to_string()))?;

        let Some((tid, display_name, tier, state_str, quota_json, created_at_ms, updated_at_ms)) = row
        else {
            return Ok(None);
        };
        let state = TenantLifecycleState::parse_str(&state_str).ok_or_else(|| {
            TenancyError::Storage(format!("corrupt tenant state '{state_str}'"))
        })?;
        let quota: TenantQuotaPolicy = serde_json::from_str(&quota_json).unwrap_or_default();
        Ok(Some(TenantRecord {
            tenant_id: TenantId::new(&tid).map_err(|e| TenancyError::Storage(e.to_string()))?,
            display_name,
            tier,
            state,
            quota,
            created_at_ms,
            updated_at_ms,
        }))
    }
}
