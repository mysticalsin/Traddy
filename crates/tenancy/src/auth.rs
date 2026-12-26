//! Fail-closed AuthN (HS256 & Ed25519 JWTs, SQLite-backed Scoped API Keys, Live Revocation Store,
//! single-use WebSocket ticket exchange, and Enterprise Deployment Boot Guard).

use crate::context::{AuthMethod, RequestContext, Role};
use crate::{configure_sqlite_connection, constant_time_eq_fixed, TenancyError};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use dashmap::DashMap;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use hmac::{Hmac, Mac};
use rand::RngCore;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use traddy_domain::{DeploymentMode, TenantId};
use uuid::Uuid;
use zeroize::Zeroizing;

type HmacSha256 = Hmac<Sha256>;

/// Standard tenant-bound JWT claims signed with HS256 or Ed25519.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantJwtClaims {
    pub iss: String,
    pub aud: String,
    pub sub: String,
    pub tid: String,
    pub roles: Vec<Role>,
    pub jti: String,
    pub iat: i64,
    #[serde(default)]
    pub nbf: Option<i64>,
    pub exp: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JwtHeader {
    alg: String,
    typ: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kid: Option<String>,
}

/// Metadata for a provisioned scoped API key (secret material is NEVER returned after creation).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiKeyMetadata {
    pub key_id: String,
    pub tenant_id: TenantId,
    pub principal_id: String,
    pub label: String,
    pub roles: Vec<Role>,
    pub created_at_ms: i64,
    pub expires_at_ms: Option<i64>,
    pub revoked_at_ms: Option<i64>,
}

/// Single-use short-lived WebSocket connection ticket replacing insecure `?token=` query params.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WsTicketGrant {
    pub ticket: String,
    pub expires_at_ms: i64,
    pub tenant_id: TenantId,
    pub principal_id: String,
    pub revocation_epoch: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct StoredWsTicket {
    pub(crate) ctx: RequestContext,
    expires_at_ms: i64,
    revocation_epoch: u64,
}

/// Fail-closed deployment boot validator.
/// Refuses non-loopback network binding or enterprise topologies (`saas_pooled`, `saas_silo`,
/// `on_prem_air_gapped`) if AuthN or KMS master key material is absent.
pub fn validate_enterprise_boot_policy(
    mode: DeploymentMode,
    bind_addr: &str,
    auth_configured: bool,
    kms_configured: bool,
    external_egress_enabled: bool,
) -> Result<(), TenancyError> {
    let is_loopback_bind = bind_addr
        .parse::<SocketAddr>()
        .map(|a| a.ip().is_loopback())
        .unwrap_or_else(|_| {
            bind_addr.starts_with("127.0.0.1:")
                || bind_addr.starts_with("[::1]:")
                || bind_addr.starts_with("localhost:")
        });

    if mode.requires_enterprise_controls() || !is_loopback_bind {
        if !auth_configured {
            return Err(TenancyError::FailClosedBoot(format!(
                "refusing to start in mode '{}' bound to '{}' without configured JWT/OIDC or API-key AuthN",
                mode.as_str(),
                bind_addr
            )));
        }
        if !kms_configured {
            return Err(TenancyError::FailClosedBoot(format!(
                "refusing to start in mode '{}' bound to '{}' without configured KMS master key",
                mode.as_str(),
                bind_addr
            )));
        }
    }

    if mode == DeploymentMode::OnPremAirGapped && external_egress_enabled {
        return Err(TenancyError::FailClosedBoot(
            "on_prem_air_gapped mode refuses to boot with external egress enabled".into(),
        ));
    }

    Ok(())
}

/// Enterprise AuthN verifier with live SQLite-backed API keys & token revocations + atomic epoch.
pub struct AuthService {
    pub(crate) conn: Mutex<Connection>,
    issuer: String,
    audience: String,
    hs256_secret: Option<Zeroizing<Vec<u8>>>,
    ed25519_verifying_key: Option<VerifyingKey>,
    pub(crate) revocation_epoch: Arc<AtomicU64>,
    pub(crate) ws_tickets: DashMap<String, StoredWsTicket>,
    /// Rotating Ed25519 JWKS key ring (kid-addressed). Deliberately NOT counted by
    /// `has_jwt_verifier()` so desktop-local frictionless mode is unaffected.
    pub(crate) jwks: crate::identity::JwksKeyRing,
}

impl AuthService {
    pub fn open_in_memory(
        issuer: impl Into<String>,
        audience: impl Into<String>,
        hs256_secret: Option<Vec<u8>>,
        ed25519_verifying_key: Option<VerifyingKey>,
    ) -> Result<Self, TenancyError> {
        let conn = Connection::open_in_memory()
            .map_err(|e| TenancyError::Storage(format!("auth db open failed: {e}")))?;
        Self::init(conn, issuer.into(), audience.into(), hs256_secret, ed25519_verifying_key)
    }

    pub fn open_sqlite_wal(
        path: &str,
        issuer: impl Into<String>,
        audience: impl Into<String>,
        hs256_secret: Option<Vec<u8>>,
        ed25519_verifying_key: Option<VerifyingKey>,
    ) -> Result<Self, TenancyError> {
        let conn = Connection::open(path)
            .map_err(|e| TenancyError::Storage(format!("auth db open failed: {e}")))?;
        Self::init(conn, issuer.into(), audience.into(), hs256_secret, ed25519_verifying_key)
    }

    fn init(
        conn: Connection,
        issuer: String,
        audience: String,
        hs256_secret: Option<Vec<u8>>,
        ed25519_verifying_key: Option<VerifyingKey>,
    ) -> Result<Self, TenancyError> {
        configure_sqlite_connection(&conn)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS auth_api_keys (
                key_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                principal_id TEXT NOT NULL,
                label TEXT NOT NULL,
                secret_hash TEXT NOT NULL UNIQUE,
                roles_json TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL,
                expires_at_ms INTEGER,
                revoked_at_ms INTEGER
            );
            CREATE INDEX IF NOT EXISTS idx_auth_api_keys_tenant_created
                ON auth_api_keys(tenant_id, created_at_ms DESC);
            CREATE INDEX IF NOT EXISTS idx_auth_api_keys_tenant_active
                ON auth_api_keys(tenant_id, revoked_at_ms);
            CREATE INDEX IF NOT EXISTS idx_auth_api_keys_active
                ON auth_api_keys(revoked_at_ms) WHERE revoked_at_ms IS NULL;

            CREATE TABLE IF NOT EXISTS auth_revoked_tokens (
                tenant_id TEXT NOT NULL,
                token_id TEXT NOT NULL,
                revoked_at_ms INTEGER NOT NULL,
                expires_at_ms INTEGER NOT NULL,
                reason TEXT NOT NULL,
                PRIMARY KEY (tenant_id, token_id)
            );
            CREATE INDEX IF NOT EXISTS idx_auth_revoked_tenant_time
                ON auth_revoked_tokens(tenant_id, revoked_at_ms DESC);
            CREATE INDEX IF NOT EXISTS idx_auth_revoked_exp
                ON auth_revoked_tokens(expires_at_ms);",
        )
        .map_err(|e| TenancyError::Storage(format!("auth schema init failed: {e}")))?;

        // Safe idempotent migration for legacy DBs where auth_revoked_tokens had global `token_id TEXT PRIMARY KEY`
        let revoked_ddl: Option<String> = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'auth_revoked_tokens'",
                [],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        if let Some(ddl) = revoked_ddl {
            if !ddl.contains("PRIMARY KEY (tenant_id, token_id)") {
                conn.execute_batch(
                    "BEGIN IMMEDIATE;
                     CREATE TABLE auth_revoked_tokens_v2 (
                         tenant_id TEXT NOT NULL,
                         token_id TEXT NOT NULL,
                         revoked_at_ms INTEGER NOT NULL,
                         expires_at_ms INTEGER NOT NULL,
                         reason TEXT NOT NULL,
                         PRIMARY KEY (tenant_id, token_id)
                     );
                     INSERT OR IGNORE INTO auth_revoked_tokens_v2 (tenant_id, token_id, revoked_at_ms, expires_at_ms, reason)
                     SELECT tenant_id, token_id, revoked_at_ms, expires_at_ms, reason FROM auth_revoked_tokens;
                     DROP TABLE auth_revoked_tokens;
                     ALTER TABLE auth_revoked_tokens_v2 RENAME TO auth_revoked_tokens;
                     CREATE INDEX IF NOT EXISTS idx_auth_revoked_tenant_time
                         ON auth_revoked_tokens(tenant_id, revoked_at_ms DESC);
                     CREATE INDEX IF NOT EXISTS idx_auth_revoked_exp
                         ON auth_revoked_tokens(expires_at_ms);
                     COMMIT;",
                )
                .map_err(|e| TenancyError::Storage(format!("auth_revoked_tokens v2 migration failed: {e}")))?;
            }
        }

        Self::init_identity_schema(&conn)?;

        Ok(Self {
            conn: Mutex::new(conn),
            issuer,
            audience,
            hs256_secret: hs256_secret.map(Zeroizing::new),
            ed25519_verifying_key,
            revocation_epoch: Arc::new(AtomicU64::new(1)),
            ws_tickets: DashMap::new(),
            jwks: crate::identity::JwksKeyRing::new(),
        })
    }

    /// Returns true if an OIDC/JWT signing verifier (HS256 or Ed25519) is configured.
    pub fn has_jwt_verifier(&self) -> bool {
        self.hs256_secret.is_some() || self.ed25519_verifying_key.is_some()
    }

    pub fn is_configured(&self) -> bool {
        if self.has_jwt_verifier() {
            return true;
        }
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let active_keys: i64 = guard
            .query_row(
                "SELECT COUNT(*) FROM auth_api_keys WHERE revoked_at_ms IS NULL",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        active_keys > 0
    }

    pub fn revocation_epoch(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.revocation_epoch)
    }

    pub fn current_revocation_epoch(&self) -> u64 {
        self.revocation_epoch.load(Ordering::Acquire)
    }

    pub fn checkpoint_wal(&self) -> Result<(), TenancyError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .map_err(|e| TenancyError::Storage(format!("auth wal checkpoint failed: {e}")))
    }

    pub fn with_connection<F, T>(&self, f: F) -> T
    where
        F: FnOnce(&Connection) -> T,
    {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        f(&guard)
    }

    /// Signs a tenant-bound HS256 JWT (for internal/testing/OIDC parity).
    pub fn sign_hs256_jwt(claims: &TenantJwtClaims, secret: &[u8]) -> Result<String, TenancyError> {
        let header = JwtHeader {
            alg: "HS256".into(),
            typ: "JWT".into(),
            kid: None,
        };
        let header_b64 = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&header).map_err(|e| TenancyError::AuthFailed(e.to_string()))?,
        );
        let payload_b64 = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(claims).map_err(|e| TenancyError::AuthFailed(e.to_string()))?,
        );
        let signing_input = format!("{header_b64}.{payload_b64}");
        let mut mac = <HmacSha256 as Mac>::new_from_slice(secret)
            .map_err(|_| TenancyError::Crypto("invalid HS256 key length".into()))?;
        mac.update(signing_input.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(mac.finalize().into_bytes());
        Ok(format!("{signing_input}.{sig_b64}"))
    }

    /// Signs a tenant-bound EdDSA (Ed25519) JWT (asymmetric verification for banks/OIDC).
    pub fn sign_ed25519_jwt(
        claims: &TenantJwtClaims,
        signing_key: &SigningKey,
    ) -> Result<String, TenancyError> {
        let header = JwtHeader {
            alg: "EdDSA".into(),
            typ: "JWT".into(),
            kid: None,
        };
        let header_b64 = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(&header).map_err(|e| TenancyError::AuthFailed(e.to_string()))?,
        );
        let payload_b64 = URL_SAFE_NO_PAD.encode(
            serde_json::to_vec(claims).map_err(|e| TenancyError::AuthFailed(e.to_string()))?,
        );
        let signing_input = format!("{header_b64}.{payload_b64}");
        let sig = signing_key.sign(signing_input.as_bytes());
        let sig_b64 = URL_SAFE_NO_PAD.encode(sig.to_bytes());
        Ok(format!("{signing_input}.{sig_b64}"))
    }

    /// Provisions a tenant-scoped API key returning `(raw_secret_once, metadata)`.
    pub fn create_api_key(
        &self,
        tenant_id: &TenantId,
        principal_id: &str,
        label: &str,
        roles: Vec<Role>,
        now_ms: i64,
        expires_at_ms: Option<i64>,
    ) -> Result<(String, ApiKeyMetadata), TenancyError> {
        if principal_id.trim().is_empty() || roles.is_empty() {
            return Err(TenancyError::AuthFailed(
                "API key requires non-empty principal_id and at least one role".into(),
            ));
        }
        let key_id = format!("tk_{}", Uuid::new_v4().simple());
        let mut raw_bytes = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut raw_bytes);
        let raw_token = format!("trd_{}_{}", tenant_id.as_str(), URL_SAFE_NO_PAD.encode(raw_bytes));
        let secret_hash = hash_api_key(&raw_token);
        let roles_json =
            serde_json::to_string(&roles).map_err(|e| TenancyError::Storage(e.to_string()))?;

        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .execute(
                "INSERT INTO auth_api_keys
                 (key_id, tenant_id, principal_id, label, secret_hash, roles_json, created_at_ms, expires_at_ms, revoked_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, NULL)",
                params![
                    key_id,
                    tenant_id.as_str(),
                    principal_id.trim(),
                    label.trim(),
                    secret_hash,
                    roles_json,
                    now_ms,
                    expires_at_ms
                ],
            )
            .map_err(|e| TenancyError::Storage(e.to_string()))?;

        Ok((
            raw_token,
            ApiKeyMetadata {
                key_id,
                tenant_id: tenant_id.clone(),
                principal_id: principal_id.trim().to_string(),
                label: label.trim().to_string(),
                roles,
                created_at_ms: now_ms,
                expires_at_ms,
                revoked_at_ms: None,
            },
        ))
    }

    pub fn list_api_keys(&self, tenant_id: &TenantId) -> Result<Vec<ApiKeyMetadata>, TenancyError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let mut stmt = guard
            .prepare(
                "SELECT key_id, tenant_id, principal_id, label, roles_json, created_at_ms, expires_at_ms, revoked_at_ms
                 FROM auth_api_keys WHERE tenant_id = ?1 ORDER BY created_at_ms DESC",
            )
            .map_err(|e| TenancyError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![tenant_id.as_str()], |r| {
                let tid_raw: String = r.get(1)?;
                let roles_raw: String = r.get(4)?;
                Ok((
                    r.get::<_, String>(0)?,
                    tid_raw,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    roles_raw,
                    r.get::<_, i64>(5)?,
                    r.get::<_, Option<i64>>(6)?,
                    r.get::<_, Option<i64>>(7)?,
                ))
            })
            .map_err(|e| TenancyError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            let (key_id, tid_raw, principal_id, label, roles_raw, created_at_ms, expires_at_ms, revoked_at_ms) =
                row.map_err(|e| TenancyError::Storage(e.to_string()))?;
            let roles: Vec<Role> = serde_json::from_str(&roles_raw).unwrap_or_default();
            let tid = TenantId::new(&tid_raw).map_err(|e| TenancyError::Storage(e.to_string()))?;
            out.push(ApiKeyMetadata {
                key_id,
                tenant_id: tid,
                principal_id,
                label,
                roles,
                created_at_ms,
                expires_at_ms,
                revoked_at_ms,
            });
        }
        Ok(out)
    }

    /// Immediately revokes a JWT `jti` or API `key_id`, increments `revocation_epoch`, and purges matching WS tickets.
    pub fn revoke_credential(
        &self,
        tenant_id: &TenantId,
        token_or_key_id: &str,
        reason: &str,
        now_ms: i64,
        retention_ttl_ms: i64,
    ) -> Result<u64, TenancyError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| TenancyError::Storage(e.to_string()))?;

        let tx_res = (|| -> Result<(), TenancyError> {
            guard
                .execute(
                    "UPDATE auth_api_keys SET revoked_at_ms = ?1
                     WHERE key_id = ?2 AND tenant_id = ?3 AND revoked_at_ms IS NULL",
                    params![now_ms, token_or_key_id, tenant_id.as_str()],
                )
                .map_err(|e| TenancyError::Storage(e.to_string()))?;
            guard
                .execute(
                    "INSERT OR REPLACE INTO auth_revoked_tokens
                     (tenant_id, token_id, revoked_at_ms, expires_at_ms, reason)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        tenant_id.as_str(),
                        token_or_key_id,
                        now_ms,
                        now_ms.saturating_add(retention_ttl_ms.max(60_000)),
                        reason
                    ],
                )
                .map_err(|e| TenancyError::Storage(e.to_string()))?;
            Ok(())
        })();

        match tx_res {
            Ok(()) => {
                guard
                    .execute_batch("COMMIT;")
                    .map_err(|e| TenancyError::Storage(e.to_string()))?;
            }
            Err(e) => {
                let _ = guard.execute_batch("ROLLBACK;");
                return Err(e);
            }
        }
        drop(guard);

        let new_epoch = self.revocation_epoch.fetch_add(1, Ordering::SeqCst) + 1;
        // Evict any pending single-use WS tickets tied to this revoked credential
        self.ws_tickets.retain(|_, v| {
            v.ctx.token_id.as_deref() != Some(token_or_key_id)
                || v.ctx.tenant_id != *tenant_id
        });
        Ok(new_epoch)
    }

    pub fn is_token_revoked(&self, tenant_id: &TenantId, token_id: &str) -> bool {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let exists: Option<i64> = guard
            .query_row(
                "SELECT 1 FROM auth_revoked_tokens WHERE tenant_id = ?1 AND token_id = ?2 LIMIT 1",
                params![tenant_id.as_str(), token_id],
                |r| r.get(0),
            )
            .optional()
            .unwrap_or(None);
        exists.is_some()
    }

    /// Verifies a `Bearer <token>` (JWT HS256, JWT EdDSA, or tenant-scoped API key `trd_...`) fail-closed.
    pub fn authenticate_bearer(
        &self,
        raw_token: &str,
        now_ms: i64,
        traceparent: Option<&str>,
    ) -> Result<RequestContext, TenancyError> {
        let token = raw_token.trim();
        if token.is_empty() {
            return Err(TenancyError::AuthFailed("empty bearer credential".into()));
        }
        if token.starts_with("trd_") {
            return self.verify_api_key(token, now_ms, traceparent);
        }
        self.verify_jwt(token, now_ms, traceparent)
    }

    fn verify_api_key(
        &self,
        raw_token: &str,
        now_ms: i64,
        traceparent: Option<&str>,
    ) -> Result<RequestContext, TenancyError> {
        struct ApiKeyVerifyRow {
            key_id: String,
            tid_raw: String,
            principal_id: String,
            stored_hash: String,
            roles_json: String,
            expires_at_ms: Option<i64>,
            revoked_at_ms: Option<i64>,
        }
        let digest = hash_api_key(raw_token);
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let row = guard
            .query_row(
                "SELECT key_id, tenant_id, principal_id, secret_hash, roles_json, expires_at_ms, revoked_at_ms
                 FROM auth_api_keys WHERE secret_hash = ?1 LIMIT 1",
                params![digest],
                |r| {
                    Ok(ApiKeyVerifyRow {
                        key_id: r.get(0)?,
                        tid_raw: r.get(1)?,
                        principal_id: r.get(2)?,
                        stored_hash: r.get(3)?,
                        roles_json: r.get(4)?,
                        expires_at_ms: r.get(5)?,
                        revoked_at_ms: r.get(6)?,
                    })
                },
            )
            .optional()
            .map_err(|e| TenancyError::Storage(e.to_string()))?;

        let Some(ApiKeyVerifyRow {
            key_id,
            tid_raw,
            principal_id,
            stored_hash,
            roles_json,
            expires_at_ms,
            revoked_at_ms,
        }) = row
        else {
            return Err(TenancyError::AuthFailed("unknown API key".into()));
        };

        if !constant_time_eq_fixed(stored_hash.as_bytes(), digest.as_bytes()) {
            return Err(TenancyError::AuthFailed("API key digest mismatch".into()));
        }
        if revoked_at_ms.is_some() {
            return Err(TenancyError::TokenRevoked(key_id));
        }
        if let Some(exp) = expires_at_ms {
            if now_ms >= exp {
                return Err(TenancyError::AuthFailed("API key expired".into()));
            }
        }
        let tenant_id = TenantId::new(&tid_raw)
            .map_err(|e| TenancyError::AuthFailed(format!("invalid tenant_id in key: {e}")))?;
        let roles: Vec<Role> = serde_json::from_str(&roles_json)
            .map_err(|e| TenancyError::AuthFailed(format!("corrupt roles_json: {e}")))?;
        if roles.is_empty() {
            return Err(TenancyError::AuthFailed("API key has no roles".into()));
        }
        drop(guard);

        if self.is_token_revoked(&tenant_id, &key_id) {
            return Err(TenancyError::TokenRevoked(key_id));
        }
        if self.is_principal_deactivated(&tenant_id, &principal_id) {
            return Err(TenancyError::TokenRevoked(key_id));
        }

        Ok(RequestContext::verified(
            tenant_id,
            principal_id,
            roles,
            AuthMethod::ScopedApiKey,
            traceparent,
            now_ms,
            Some(key_id),
        ))
    }

    fn verify_jwt(
        &self,
        jwt: &str,
        now_ms: i64,
        traceparent: Option<&str>,
    ) -> Result<RequestContext, TenancyError> {
        let parts: Vec<&str> = jwt.split('.').collect();
        if parts.len() != 3 {
            return Err(TenancyError::AuthFailed("malformed JWT structure".into()));
        }
        let header_bytes = URL_SAFE_NO_PAD
            .decode(parts[0])
            .map_err(|_| TenancyError::AuthFailed("invalid JWT header base64".into()))?;
        let header: JwtHeader = serde_json::from_slice(&header_bytes)
            .map_err(|_| TenancyError::AuthFailed("invalid JWT header JSON".into()))?;

        let signing_input = format!("{}.{}", parts[0], parts[1]);
        let sig_bytes = URL_SAFE_NO_PAD
            .decode(parts[2])
            .map_err(|_| TenancyError::AuthFailed("invalid JWT signature base64".into()))?;

        let auth_method = match header.alg.as_str() {
            "HS256" => {
                let secret = self.hs256_secret.as_ref().ok_or_else(|| {
                    TenancyError::AuthFailed("HS256 verifier not configured".into())
                })?;
                let mut mac = <HmacSha256 as Mac>::new_from_slice(secret.as_slice())
                    .map_err(|_| TenancyError::Crypto("invalid HS256 secret".into()))?;
                mac.update(signing_input.as_bytes());
                let expected = mac.finalize().into_bytes();
                if !constant_time_eq_fixed(&expected, &sig_bytes) {
                    return Err(TenancyError::AuthFailed("HS256 signature invalid".into()));
                }
                AuthMethod::TenantJwtHs256
            }
            "EdDSA" => {
                let vk: VerifyingKey = match header.kid.as_deref() {
                    Some(kid) => self.jwks.verifier_for(kid, now_ms).ok_or_else(|| {
                        TenancyError::AuthFailed("unknown or retired JWKS kid".into())
                    })?,
                    None => *self.ed25519_verifying_key.as_ref().ok_or_else(|| {
                        TenancyError::AuthFailed("Ed25519 verifier not configured".into())
                    })?,
                };
                let sig_arr: [u8; 64] = sig_bytes
                    .try_into()
                    .map_err(|_| TenancyError::AuthFailed("invalid Ed25519 signature length".into()))?;
                let sig = Signature::from_bytes(&sig_arr);
                vk.verify(signing_input.as_bytes(), &sig)
                    .map_err(|_| TenancyError::AuthFailed("Ed25519 signature invalid".into()))?;
                AuthMethod::TenantJwtEd25519
            }
            other => {
                return Err(TenancyError::AuthFailed(format!(
                    "unsupported or unsafe JWT alg '{other}'"
                )));
            }
        };

        let payload_bytes = URL_SAFE_NO_PAD
            .decode(parts[1])
            .map_err(|_| TenancyError::AuthFailed("invalid JWT payload base64".into()))?;
        let claims: TenantJwtClaims = serde_json::from_slice(&payload_bytes)
            .map_err(|e| TenancyError::AuthFailed(format!("invalid JWT claims: {e}")))?;

        if claims.iss != self.issuer {
            return Err(TenancyError::AuthFailed("JWT issuer mismatch".into()));
        }
        if claims.aud != self.audience {
            return Err(TenancyError::AuthFailed("JWT audience mismatch".into()));
        }
        let now_secs = now_ms / 1000;
        if now_secs >= claims.exp {
            return Err(TenancyError::AuthFailed("JWT expired".into()));
        }
        if let Some(nbf) = claims.nbf {
            if now_secs < nbf - 30 {
                return Err(TenancyError::AuthFailed("JWT not yet valid (nbf)".into()));
            }
        }
        if claims.sub.trim().is_empty() || claims.jti.trim().is_empty() || claims.roles.is_empty() {
            return Err(TenancyError::AuthFailed(
                "JWT missing required sub, jti, or roles".into(),
            ));
        }
        let tenant_id = TenantId::new(&claims.tid)
            .map_err(|e| TenancyError::AuthFailed(format!("invalid tid claim: {e}")))?;
        if self.is_token_revoked(&tenant_id, &claims.jti) {
            return Err(TenancyError::TokenRevoked(claims.jti));
        }
        if self.is_principal_deactivated(&tenant_id, &claims.sub) {
            return Err(TenancyError::TokenRevoked(claims.jti));
        }

        Ok(RequestContext::verified(
            tenant_id,
            claims.sub,
            claims.roles,
            auth_method,
            traceparent,
            now_ms,
            Some(claims.jti),
        ))
    }

    /// Issues a 15-second single-use WebSocket upgrade ticket bound to the caller's verified `RequestContext`.
    pub fn issue_ws_ticket(&self, ctx: &RequestContext, now_ms: i64, ttl_ms: i64) -> WsTicketGrant {
        // Opportunistically clean expired tickets
        self.ws_tickets.retain(|_, v| v.expires_at_ms > now_ms);

        let mut bytes = [0u8; 24];
        rand::rngs::OsRng.fill_bytes(&mut bytes);
        let ticket = format!("wst_{}", URL_SAFE_NO_PAD.encode(bytes));
        let clamped_ttl = ttl_ms.clamp(1_000, 60_000);
        let expires_at_ms = now_ms.saturating_add(clamped_ttl);
        let epoch = self.current_revocation_epoch();

        let mut ws_ctx = ctx.clone();
        ws_ctx.auth_method = AuthMethod::WsSingleUseTicket;
        self.ws_tickets.insert(
            ticket.clone(),
            StoredWsTicket {
                ctx: ws_ctx,
                expires_at_ms,
                revocation_epoch: epoch,
            },
        );
        WsTicketGrant {
            ticket,
            expires_at_ms,
            tenant_id: ctx.tenant_id.clone(),
            principal_id: ctx.principal_id.clone(),
            revocation_epoch: epoch,
        }
    }

    /// Atomically consumes a single-use WebSocket ticket. Fails closed if replayed, expired, or revoked.
    pub fn consume_ws_ticket(
        &self,
        ticket: &str,
        now_ms: i64,
    ) -> Result<(RequestContext, u64), TenancyError> {
        let Some((_, stored)) = self.ws_tickets.remove(ticket) else {
            return Err(TenancyError::AuthFailed(
                "invalid or already-consumed WebSocket ticket".into(),
            ));
        };
        if now_ms > stored.expires_at_ms {
            return Err(TenancyError::AuthFailed("WebSocket ticket expired".into()));
        }
        if let Some(ref tid) = stored.ctx.token_id {
            if self.is_token_revoked(&stored.ctx.tenant_id, tid) {
                return Err(TenancyError::TokenRevoked(tid.clone()));
            }
        }
        Ok((stored.ctx, stored.revocation_epoch))
    }
}

fn hash_api_key(raw: &str) -> String {
    let mut h = Sha256::new();
    h.update(b"TRADDY_API_KEY_HASH_V2\0");
    h.update(raw.as_bytes());
    hex::encode(h.finalize())
}
