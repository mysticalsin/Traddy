//! Enterprise Multi-Tenancy Foundation (`traddy-tenancy`).
//!
//! Provides:
//! - Server-derived `RequestContext` & W3C `traceparent` correlation
//! - Fail-closed JWT (HS256 / Ed25519) & Scoped API Key `AuthService` with live `RevocationStore`
//! - Single-use short-lived WebSocket upgrade ticket exchange
//! - Enterprise Deployment Boot Guard (SaaS Pooled / Silo / On-Prem Air-Gapped)
//! - Audited 2-tier KEK / per-tenant DEK `LocalEnvelopeKms` (AES-256-GCM + Argon2id + HKDF + `zeroize`)
//! - Per-tenant GCRA Rate Limiter & Tenant Lifecycle FSM
//! - Unified SQLite WAL PRAGMA configurator (`configure_sqlite_connection`)

pub mod auth;
pub mod context;
pub mod identity;
pub mod kms;
pub mod pg_rls;
pub mod quota;

pub use auth::{
    validate_enterprise_boot_policy, ApiKeyMetadata, AuthService, TenantJwtClaims, WsTicketGrant,
};
pub use context::{
    is_valid_traceparent, normalize_or_generate_traceparent, AuthMethod, RequestContext, Role,
};
pub use identity::{
    principal_revocation_marker, JwkPublicInfo, JwkStatus, JwksKeyRing, ScimDeactivation,
    ScimGroup, ScimUser, ScimUserInput, SCIM_GROUP_SCHEMA, SCIM_LIST_SCHEMA, SCIM_PATCH_SCHEMA,
    SCIM_USER_SCHEMA,
};
pub use kms::{
    DekClass, EncryptedEnvelope, ExternalKmsAdapterConfig, KmsProvider, LocalEnvelopeKms,
    TenantKeyStatus,
};
pub use pg_rls::{
    canonical_json_string, compute_worm_audit_hash_v2, PgApiKeyRecord, PgPaperOrderSummary,
    PgRlsError, PgTenantPool, PG_AUDIT_GENESIS_HASH,
};
pub use quota::{
    RateLimitDecision, TenantDirectory, TenantLifecycleState, TenantQuotaPolicy, TenantRateLimiter,
    TenantRecord,
};

use rusqlite::Connection;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum TenancyError {
    #[error("authentication failed: {0}")]
    AuthFailed(String),
    #[error("credential revoked: {0}")]
    TokenRevoked(String),
    #[error("cross-tenant access denied (actor tenant '{actor_tenant}' attempted target '{target_tenant}')")]
    CrossTenantDenied {
        actor_tenant: String,
        target_tenant: String,
    },
    #[error("fail-closed boot policy violation: {0}")]
    FailClosedBoot(String),
    #[error("cryptographic error: {0}")]
    Crypto(String),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("tenant not found: {0}")]
    TenantNotFound(String),
    #[error("invalid tenant lifecycle transition: {from} -> {to}")]
    InvalidLifecycleTransition { from: String, to: String },
    #[error("rate limit exceeded (retry after {retry_after_ms}ms)")]
    RateLimited { retry_after_ms: u64 },
}

/// Constant-time comparison resistant to both byte-content AND length timing side-channels.
/// Hashes both inputs into fixed 32-byte SHA-256 digests and compares with `subtle::ConstantTimeEq`,
/// also verifying exact byte equality when lengths match.
pub fn constant_time_eq_fixed(a: &[u8], b: &[u8]) -> bool {
    let ha = Sha256::digest(a);
    let hb = Sha256::digest(b);
    let digest_eq = ha.ct_eq(&hb);
    if a.len() == b.len() {
        bool::from(digest_eq & a.ct_eq(b))
    } else {
        // Still executed constant-time digest compare above; return false without early short-circuit
        let _ = digest_eq;
        false
    }
}

/// Snapshot of active SQLite PRAGMAs for verification & query-plan auditing.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SqlitePragmaSnapshot {
    pub journal_mode: String,
    pub synchronous: i64,
    pub busy_timeout: i64,
    pub foreign_keys: i64,
    pub temp_store: i64,
    pub cache_size: i64,
}

/// Applies the mandatory enterprise SQLite WAL configuration across every database handle:
/// - `journal_mode = WAL` (concurrent readers + crash durability)
/// - `synchronous = NORMAL` (safe in WAL mode without per-commit full fsync stalls)
/// - `busy_timeout = 5000` (5s lock wait preventing transient `SQLITE_BUSY` failures)
/// - `foreign_keys = ON` (referential integrity)
/// - `temp_store = MEMORY` (fast temp sorts/indexes)
/// - `cache_size = -64000` (64 MiB page cache)
/// - `wal_autocheckpoint = 1000`
pub fn configure_sqlite_connection(conn: &Connection) -> Result<(), TenancyError> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA busy_timeout = 5000;
         PRAGMA foreign_keys = ON;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -64000;
         PRAGMA wal_autocheckpoint = 1000;",
    )
    .map_err(|e| TenancyError::Storage(format!("SQLite WAL PRAGMA setup failed: {e}")))
}

pub fn sqlite_pragma_snapshot(conn: &Connection) -> Result<SqlitePragmaSnapshot, TenancyError> {
    let journal_mode: String = conn
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .map_err(|e| TenancyError::Storage(e.to_string()))?;
    let synchronous: i64 = conn
        .query_row("PRAGMA synchronous", [], |r| r.get(0))
        .map_err(|e| TenancyError::Storage(e.to_string()))?;
    let busy_timeout: i64 = conn
        .query_row("PRAGMA busy_timeout", [], |r| r.get(0))
        .map_err(|e| TenancyError::Storage(e.to_string()))?;
    let foreign_keys: i64 = conn
        .query_row("PRAGMA foreign_keys", [], |r| r.get(0))
        .map_err(|e| TenancyError::Storage(e.to_string()))?;
    let temp_store: i64 = conn
        .query_row("PRAGMA temp_store", [], |r| r.get(0))
        .map_err(|e| TenancyError::Storage(e.to_string()))?;
    let cache_size: i64 = conn
        .query_row("PRAGMA cache_size", [], |r| r.get(0))
        .map_err(|e| TenancyError::Storage(e.to_string()))?;
    Ok(SqlitePragmaSnapshot {
        journal_mode,
        synchronous,
        busy_timeout,
        foreign_keys,
        temp_store,
        cache_size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use proptest::prelude::*;
    use rand::rngs::OsRng;
    use traddy_domain::{DeploymentMode, TenantId};

    #[test]
    fn fail_closed_boot_guard_rejects_enterprise_or_non_loopback_without_auth_and_kms() {
        // Desktop local loopback allowed without external auth/kms
        assert!(validate_enterprise_boot_policy(
            DeploymentMode::DesktopLocal,
            "127.0.0.1:8787",
            false,
            false,
            false
        )
        .is_ok());

        // Non-loopback bind MUST refuse without auth or kms
        assert!(validate_enterprise_boot_policy(
            DeploymentMode::DesktopLocal,
            "0.0.0.0:8787",
            false,
            true,
            false
        )
        .is_err());
        assert!(validate_enterprise_boot_policy(
            DeploymentMode::SaasPooled,
            "127.0.0.1:8787",
            true,
            false,
            false
        )
        .is_err());
        assert!(validate_enterprise_boot_policy(
            DeploymentMode::SaasSilo,
            "0.0.0.0:8787",
            true,
            true,
            false
        )
        .is_ok());

        // Air-gapped rejects external egress even with auth+kms
        assert!(validate_enterprise_boot_policy(
            DeploymentMode::OnPremAirGapped,
            "127.0.0.1:8787",
            true,
            true,
            true
        )
        .is_err());
    }

    #[test]
    fn jwt_hs256_ed25519_api_keys_live_revocation_and_single_use_ws_tickets() {
        let mut rng = OsRng;
        let signing_key = SigningKey::generate(&mut rng);
        let secret = b"super-high-entropy-bank-hs256-secret-32bytes!".to_vec();
        let auth = AuthService::open_in_memory(
            "https://idp.bank.internal",
            "traddy-enterprise",
            Some(secret.clone()),
            Some(signing_key.verifying_key()),
        )
        .unwrap();

        let now_ms = 1_793_620_800_000i64;
        let now_s = now_ms / 1000;
        let claims = TenantJwtClaims {
            iss: "https://idp.bank.internal".into(),
            aud: "traddy-enterprise".into(),
            sub: "trader.alice".into(),
            tid: "bank_alpha".into(),
            roles: vec![Role::Trader],
            jti: "jti-001".into(),
            iat: now_s - 5,
            nbf: Some(now_s - 5),
            exp: now_s + 3600,
        };

        let hs_tok = AuthService::sign_hs256_jwt(&claims, &secret).unwrap();
        let ctx_hs = auth.authenticate_bearer(&hs_tok, now_ms, None).unwrap();
        assert_eq!(ctx_hs.tenant_id.as_str(), "bank_alpha");
        assert_eq!(ctx_hs.principal_id, "trader.alice");
        assert!(is_valid_traceparent(&ctx_hs.traceparent));

        let ed_tok = AuthService::sign_ed25519_jwt(&claims, &signing_key).unwrap();
        let ctx_ed = auth.authenticate_bearer(&ed_tok, now_ms, None).unwrap();
        assert_eq!(ctx_ed.auth_method, AuthMethod::TenantJwtEd25519);

        // Single-use WS ticket works once, then fails closed on replay!
        let grant = auth.issue_ws_ticket(&ctx_ed, now_ms, 15_000);
        let (ws_ctx, ep) = auth.consume_ws_ticket(&grant.ticket, now_ms + 1000).unwrap();
        assert_eq!(ws_ctx.tenant_id.as_str(), "bank_alpha");
        assert_eq!(ep, 1);
        assert!(auth.consume_ws_ticket(&grant.ticket, now_ms + 1500).is_err());

        // Live revocation immediately rejects JWT AND increments epoch
        let new_epoch = auth
            .revoke_credential(&ctx_ed.tenant_id, "jti-001", "compromised", now_ms + 2000, 3_600_000)
            .unwrap();
        assert_eq!(new_epoch, 2);
        assert!(matches!(
            auth.authenticate_bearer(&ed_tok, now_ms + 2100, None),
            Err(TenancyError::TokenRevoked(_))
        ));

        // Scoped API Key creation, verification, and revocation
        let tid_b = TenantId::new("bank_beta").unwrap();
        let (raw_key, meta) = auth
            .create_api_key(&tid_b, "bot.risk", "Desk Risk Key", vec![Role::RiskOfficer], now_ms, None)
            .unwrap();
        let ctx_key = auth.authenticate_bearer(&raw_key, now_ms + 10, None).unwrap();
        assert_eq!(ctx_key.tenant_id, tid_b);
        assert!(ctx_key.has_role(Role::RiskOfficer));
        auth.revoke_credential(&tid_b, &meta.key_id, "rotated", now_ms + 20, 3_600_000)
            .unwrap();
        assert!(matches!(
            auth.authenticate_bearer(&raw_key, now_ms + 30, None),
            Err(TenancyError::TokenRevoked(_))
        ));
    }

    #[test]
    fn envelope_kms_isolates_tenants_rotates_and_crypto_shreds_without_breaking_audit_dek() {
        let kek = LocalEnvelopeKms::derive_master_kek_hkdf(b"enterprise-hsm-master-kek-material-01").unwrap();
        let kms = LocalEnvelopeKms::open_in_memory(kek).unwrap();
        let t_alpha = TenantId::new("bank_alpha").unwrap();
        let t_beta = TenantId::new("bank_beta").unwrap();

        let env_data = kms
            .encrypt_for_tenant(&t_alpha, DekClass::TenantData, b"alpha client PII", 1_000)
            .unwrap();
        let env_audit = kms
            .encrypt_for_tenant(&t_alpha, DekClass::RegulatoryAudit, b"SEC 17a-4 audit log", 1_000)
            .unwrap();

        // Cross-tenant decrypt MUST fail closed (both tenant_id check AND AAD check)
        assert!(kms.decrypt_for_tenant(&t_beta, &env_data).is_err());

        // Rotate TenantData DEK to v2: old v1 still decrypts before shredding
        let v2 = kms.rotate_tenant_dek(&t_alpha, DekClass::TenantData, 2_000).unwrap();
        assert_eq!(v2, 2);
        assert_eq!(
            kms.decrypt_for_tenant(&t_alpha, &env_data).unwrap(),
            b"alpha client PII"
        );
        let env_v2 = kms
            .encrypt_for_tenant(&t_alpha, DekClass::TenantData, b"alpha v2 data", 2_500)
            .unwrap();
        assert_eq!(env_v2.dek_version, 2);

        // GDPR Art. 17 crypto-shredding destroys TenantData DEKs (v1 & v2) while PRESERVING RegulatoryAudit!
        let shredded = kms.crypto_shred_tenant_data(&t_alpha, 3_000).unwrap();
        assert_eq!(shredded, 2);
        assert!(kms.decrypt_for_tenant(&t_alpha, &env_data).is_err());
        assert!(kms.decrypt_for_tenant(&t_alpha, &env_v2).is_err());
        assert!(
            matches!(
                kms.encrypt_for_tenant(&t_alpha, DekClass::TenantData, b"post-shred write", 3_500),
                Err(TenancyError::Crypto(_))
            ),
            "Crypto-shredded tenant MUST explicitly reject new TenantData DEK creation with Crypto error"
        );
        assert_eq!(
            kms.decrypt_for_tenant(&t_alpha, &env_audit).unwrap(),
            b"SEC 17a-4 audit log",
            "SEC 17a-4 RegulatoryAudit DEK MUST survive GDPR TenantData crypto-shredding"
        );
    }

    #[test]
    fn gcra_rate_limiter_and_tenant_lifecycle_fsm_enforce_bounds() {
        let limiter = TenantRateLimiter::new(TenantQuotaPolicy {
            requests_per_sec: 10,
            burst_capacity: 3,
            ..Default::default()
        });
        let t_a = TenantId::new("tenant_a").unwrap();
        let t_b = TenantId::new("tenant_b").unwrap();

        // Tenant A bursts 3 requests at t=1000ms -> allowed; 4th -> rejected; Tenant B unaffected!
        assert!(limiter.check_and_consume(&t_a, 1000).allowed);
        assert!(limiter.check_and_consume(&t_a, 1000).allowed);
        assert!(limiter.check_and_consume(&t_a, 1000).allowed);
        let denied = limiter.check_and_consume(&t_a, 1000);
        assert!(!denied.allowed);
        assert!(denied.retry_after_ms >= 1);
        assert!(limiter.check_and_consume(&t_b, 1000).allowed);

        // Tenant lifecycle FSM
        let dir = TenantDirectory::open_in_memory().unwrap();
        dir.provision_tenant(&t_a, "Bank A", "saas_silo", TenantQuotaPolicy::default(), 100)
            .unwrap();
        // Cannot skip Provisioning -> Offboarding
        assert!(dir
            .transition_state(&t_a, TenantLifecycleState::Offboarding, 200)
            .is_err());
        dir.transition_state(&t_a, TenantLifecycleState::Active, 200)
            .unwrap();
        dir.transition_state(&t_a, TenantLifecycleState::Offboarding, 300)
            .unwrap();
        dir.transition_state(&t_a, TenantLifecycleState::CryptoShredded, 400)
            .unwrap();
        dir.transition_state(&t_a, TenantLifecycleState::Purged, 500)
            .unwrap();
        // Purged is terminal
        assert!(dir
            .transition_state(&t_a, TenantLifecycleState::Active, 600)
            .is_err());
    }

    proptest! {
        #[test]
        fn envelope_encryption_roundtrips_and_cross_tenant_always_fails(
            plaintext in prop::collection::vec(any::<u8>(), 0..512)
        ) {
            let kek = LocalEnvelopeKms::derive_master_kek_hkdf(b"proptest-kek-material-00001").unwrap();
            let kms = LocalEnvelopeKms::open_in_memory(kek).unwrap();
            let t1 = TenantId::new("bank_one").unwrap();
            let t2 = TenantId::new("bank_two").unwrap();
            let env = kms.encrypt_for_tenant(&t1, DekClass::TenantData, &plaintext, 1000).unwrap();
            let dec = kms.decrypt_for_tenant(&t1, &env).unwrap();
            prop_assert_eq!(dec, plaintext);
            prop_assert!(kms.decrypt_for_tenant(&t2, &env).is_err());
        }

        #[test]
        fn constant_time_eq_fixed_matches_standard_equality(
            a in prop::collection::vec(any::<u8>(), 0..64),
            b in prop::collection::vec(any::<u8>(), 0..64),
        ) {
            prop_assert_eq!(constant_time_eq_fixed(&a, &b), a == b);
        }

        #[test]
        fn gdpr_crypto_shred_destroys_tenant_data_but_preserves_regulatory_audit(
            tenant_suffix in "[a-z0-9]{2,10}",
            data_pt in prop::collection::vec(any::<u8>(), 1..128),
            audit_pt in prop::collection::vec(any::<u8>(), 1..128),
        ) {
            let kek = LocalEnvelopeKms::derive_master_kek_hkdf(b"proptest-gdpr-kek-material-01").unwrap();
            let kms = LocalEnvelopeKms::open_in_memory(kek).unwrap();
            let tid = TenantId::new(format!("gdpr_{tenant_suffix}")).unwrap();
            let data_env = kms.encrypt_for_tenant(&tid, DekClass::TenantData, &data_pt, 1000).unwrap();
            let audit_env = kms.encrypt_for_tenant(&tid, DekClass::RegulatoryAudit, &audit_pt, 1000).unwrap();

            kms.crypto_shred_tenant_data(&tid, 2000).unwrap();
            prop_assert!(kms.decrypt_for_tenant(&tid, &data_env).is_err());
            let recovered_audit = kms.decrypt_for_tenant(&tid, &audit_env).unwrap();
            prop_assert_eq!(recovered_audit, audit_pt);
        }

        #[test]
        fn gcra_rate_limiter_never_exceeds_burst_capacity_at_same_timestamp(
            burst in 1u32..25u32,
            attempts in 1usize..60usize,
        ) {
            let policy = TenantQuotaPolicy {
                requests_per_sec: 10,
                burst_capacity: burst,
                max_concurrent_ws: 4,
                max_storage_mb: 100,
                max_llm_budget_usd_cents: 0,
            };
            let limiter = TenantRateLimiter::new(policy);
            let tid = TenantId::new("burst_tenant").unwrap();
            let mut allowed = 0u32;
            for _ in 0..attempts {
                if limiter.check_and_consume(&tid, 1_000_000).allowed {
                    allowed += 1;
                }
            }
            prop_assert!(allowed <= burst);
            prop_assert_eq!(allowed, burst.min(attempts as u32));
        }

        #[test]
        fn revoked_jwt_is_immediately_rejected_and_advances_epoch(
            jti_suffix in "[a-z0-9]{4,16}",
        ) {
            let secret = b"enterprise-proptest-hs256-secret-32b!";
            let auth = AuthService::open_in_memory("traddy-test", "traddy-api", Some(secret.to_vec()), None).unwrap();
            let tid = TenantId::new("rev_bank").unwrap();
            let claims = TenantJwtClaims {
                sub: "trader@rev.bank".into(),
                tid: tid.to_string(),
                roles: vec![Role::Trader],
                jti: format!("jti_{jti_suffix}"),
                iat: 1_000,
                nbf: None,
                exp: 100_000,
                iss: "traddy-test".into(),
                aud: "traddy-api".into(),
            };
            let jwt = AuthService::sign_hs256_jwt(&claims, secret).unwrap();
            prop_assert!(auth.authenticate_bearer(&jwt, 2_000_000, None).is_ok());
            let before = auth.current_revocation_epoch();
            auth.revoke_credential(&tid, &claims.jti, "compromised", 2_000_500, 86_400_000).unwrap();
            prop_assert!(auth.current_revocation_epoch() > before);
            prop_assert!(auth.authenticate_bearer(&jwt, 2_001_000, None).is_err());
        }
    }
}
