//! Enterprise Multi-Tenant Runtime, Fail-Closed AuthN/RBAC/ABAC Middleware,
//! GCRA Per-Tenant Rate Limiting, Four-Eyes Maker-Checker, Legal Hold, SIEM Outbox,
//! Ed25519 Signed Compliance Attestation Packs, Prometheus Metrics & O(1) K8s Probes.

use crate::{
    extract_query_param, is_allowed_loopback_origin, lock_state, LoopbackAuthConfig,
    SharedSupervisor, SupervisorEngine,
};
use axum::{
    async_trait,
    extract::{FromRequestParts, Path, Query, State},
    http::{header, request::Parts, HeaderName, HeaderValue, Method, Request, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
};
use dashmap::DashMap;
use ed25519_dalek::{SigningKey, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use traddy_audit::{
    constant_time_eq, AppendOnlyFileWormSink, InMemoryWormSink, WormAnchorSink,
};
use traddy_domain::{DeploymentMode, TenantId};
use traddy_governance::{
    authorize, sign_compliance_attestation_pack, ComplianceAttestationPayload, FeatureFlagRule,
    FeatureFlagStore, MakerCheckerStore, Permission, ProposalActionKind, ProposalStatus,
    SiemFormat, SiemOutbox,
};
use traddy_tenancy::{
    normalize_or_generate_traceparent, validate_enterprise_boot_policy, AuthMethod, AuthService,
    DekClass, KmsProvider, LocalEnvelopeKms, RequestContext, Role, TenantDirectory,
    TenantLifecycleState, TenantQuotaPolicy, TenantRateLimiter,
};

/// Extension wrapper injected by `enterprise_security_middleware` so every handler receives
/// the calling tenant's strictly isolated `SupervisorEngine`.
#[derive(Clone)]
pub struct TenantRuntimeHandle(pub SharedSupervisor);

/// Axum extractor that resolves the calling tenant's strictly isolated `SupervisorEngine`.
/// Falls back to default engine only if invoked directly outside the enterprise middleware.
pub struct TenantState(pub SharedSupervisor);

#[async_trait]
impl FromRequestParts<Arc<EnterpriseRuntime>> for TenantState {
    type Rejection = (StatusCode, Json<serde_json::Value>);

    async fn from_request_parts(
        parts: &mut Parts,
        state: &Arc<EnterpriseRuntime>,
    ) -> Result<Self, Self::Rejection> {
        if let Some(handle) = parts.extensions.get::<TenantRuntimeHandle>() {
            return Ok(TenantState(Arc::clone(&handle.0)));
        }
        let default_tid = TenantId::default_local();
        state
            .engine_for_tenant(&default_tid)
            .map(TenantState)
            .map_err(|e| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(serde_json::json!({ "error": format!("tenant runtime resolution failed: {e}") })),
                )
            })
    }
}

/// Axum extractor yielding the server-verified `RequestContext` (tenant_id, principal_id, roles, traceparent).
pub struct EnterpriseContext(pub RequestContext);

#[async_trait]
impl FromRequestParts<Arc<EnterpriseRuntime>> for EnterpriseContext {
    type Rejection = (StatusCode, Json<serde_json::Value>);

    async fn from_request_parts(
        parts: &mut Parts,
        _state: &Arc<EnterpriseRuntime>,
    ) -> Result<Self, Self::Rejection> {
        if let Some(ctx) = parts.extensions.get::<RequestContext>() {
            return Ok(EnterpriseContext(ctx.clone()));
        }
        Err((
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "missing verified RequestContext" })),
        ))
    }
}

/// Carries the revocation epoch captured at WebSocket ticket/bearer auth time (eliminates WS revocation TOCTOU window).
#[derive(Clone, Copy, Debug)]
pub struct WsAuthEpoch(pub u64);

/// Lock-free atomic SRE counters exposed in Prometheus OpenMetrics text format at `GET /metrics`.
#[derive(Default)]
pub struct EnterpriseMetrics {
    pub http_requests_total: AtomicU64,
    pub http_401_total: AtomicU64,
    pub http_403_total: AtomicU64,
    pub http_429_total: AtomicU64,
    pub ws_connections_active: AtomicU64,
    pub ws_revocation_kicks_total: AtomicU64,
    pub proposals_created_total: AtomicU64,
    pub proposals_approved_total: AtomicU64,
    pub proposals_executed_total: AtomicU64,
    pub legal_holds_placed_total: AtomicU64,
    pub audit_verifications_total: AtomicU64,
}

pub struct EnterpriseRuntime {
    pub deployment_mode: DeploymentMode,
    pub silo_tenant_id: Option<TenantId>,
    pub allowed_origins: Vec<String>,
    pub workspace_root: String,
    pub base_data_dir: Option<String>,
    pub started_at: Instant,
    pub draining: Arc<AtomicBool>,
    pub auth: Arc<AuthService>,
    pub kms: Arc<LocalEnvelopeKms>,
    pub rate_limiter: Arc<TenantRateLimiter>,
    pub tenant_directory: Arc<TenantDirectory>,
    pub maker_checker: Arc<MakerCheckerStore>,
    pub siem_outbox: Arc<SiemOutbox>,
    pub feature_flags: Arc<Mutex<FeatureFlagStore>>,
    pub attestation_signing_key: SigningKey,
    pub worm_sink: Arc<dyn WormAnchorSink>,
    pub legacy_auth: LoopbackAuthConfig,
    pub tenants: DashMap<TenantId, SharedSupervisor>,
    pub metrics: Arc<EnterpriseMetrics>,
    /// Bounded, tenant-filtered W3C trace spans recorded by the security middleware.
    pub traces: Arc<crate::enterprise_identity::TraceSpanCollector>,
    /// Process-wide SSRF-guarded public feed cache (`LivePublicFeedClient` in prod, deterministic mock in tests).
    pub feed_cache: Arc<crate::live_intel::PublicFeedCache>,
}

fn derive_deterministic_or_env_signing_key(env_var: &str, domain_tag: &[u8]) -> SigningKey {
    if let Ok(hex_key) = std::env::var(env_var) {
        if let Ok(bytes) = hex::decode(hex_key.trim()) {
            if bytes.len() == 32 {
                let mut arr = [0u8; 32];
                arr.copy_from_slice(&bytes);
                return SigningKey::from_bytes(&arr);
            }
        }
    }
    let mut h = Sha256::new();
    h.update(domain_tag);
    h.update(uuid::Uuid::new_v4().as_bytes());
    let digest = h.finalize();
    let mut seed = [0u8; 32];
    seed.copy_from_slice(&digest[..32]);
    SigningKey::from_bytes(&seed)
}

fn parse_env_silo_tenant_id() -> Result<Option<TenantId>, String> {
    match std::env::var("TRADDY_TENANT_SILO_ID") {
        Ok(raw) if !raw.trim().is_empty() => TenantId::new(raw.trim())
            .map(Some)
            .map_err(|e| format!("invalid TRADDY_TENANT_SILO_ID '{}': {e}", raw.trim())),
        _ => Ok(None),
    }
}

fn parse_env_allowed_origins() -> Vec<String> {
    std::env::var("TRADDY_ALLOWED_ORIGINS")
        .ok()
        .map(|raw| {
            raw.split(',')
                .map(|o| o.trim().trim_end_matches('/').to_ascii_lowercase())
                .filter(|o| !o.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

impl EnterpriseRuntime {
    /// Creates an `EnterpriseRuntime` wrapping an existing local desktop `SupervisorEngine`
    /// while preserving full compatibility with `LoopbackAuthConfig` and local tests.
    pub fn for_desktop_local(
        default_engine: SharedSupervisor,
        legacy_auth: LoopbackAuthConfig,
    ) -> Result<Self, String> {
        let (workspace_root, base_data_dir) = {
            let guard = lock_state(&default_engine);
            (guard.workspace_root.clone(), guard.data_dir_path.clone())
        };
        let auth = Arc::new(
            AuthService::open_in_memory("traddy-local", "traddy-api", None, None)
                .map_err(|e| e.to_string())?,
        );
        let kek = LocalEnvelopeKms::derive_master_kek_hkdf(
            b"traddy-desktop-local-ephemeral-kek-not-for-prod-saas",
        )
        .map_err(|e| e.to_string())?;
        let kms = Arc::new(LocalEnvelopeKms::open_in_memory(kek).map_err(|e| e.to_string())?);
        let tenant_directory =
            Arc::new(TenantDirectory::open_in_memory().map_err(|e| e.to_string())?);
        let now_ms = chrono::Utc::now().timestamp_millis();
        let default_tid = TenantId::default_local();
        let _ = tenant_directory.provision_tenant(
            &default_tid,
            "Local Desktop",
            "local",
            TenantQuotaPolicy::default(),
            now_ms,
        );
        let _ = tenant_directory.transition_state(
            &default_tid,
            TenantLifecycleState::Active,
            now_ms,
        );
        // Pre-provision default tenant DEKs so KMS status & GDPR/audit envelope operations are immediately visible
        let _ = kms.encrypt_for_tenant(&default_tid, DekClass::TenantData, b"tenant-init", now_ms);
        let _ = kms.encrypt_for_tenant(&default_tid, DekClass::RegulatoryAudit, b"audit-init", now_ms);
        let maker_checker =
            Arc::new(MakerCheckerStore::open_in_memory().map_err(|e| e.to_string())?);
        let siem_outbox = Arc::new(SiemOutbox::open_in_memory().map_err(|e| e.to_string())?);
        let attestation_signing_key = derive_deterministic_or_env_signing_key(
            "TRADDY_ATTESTATION_ED25519_SEED_HEX",
            b"TRADDY_DESKTOP_ATTESTATION_KEY_V1",
        );
        let worm_sink: Arc<dyn WormAnchorSink> = Arc::new(InMemoryWormSink::new());

        {
            let mut guard = lock_state(&default_engine);
            guard.audit.attach_worm_sink(Arc::clone(&worm_sink));
        }

        let tenants = DashMap::new();
        tenants.insert(default_tid, default_engine);

        Ok(Self {
            deployment_mode: DeploymentMode::DesktopLocal,
            silo_tenant_id: None,
            allowed_origins: parse_env_allowed_origins(),
            workspace_root,
            base_data_dir,
            started_at: Instant::now(),
            draining: Arc::new(AtomicBool::new(false)),
            auth,
            kms,
            rate_limiter: Arc::new(TenantRateLimiter::new(TenantQuotaPolicy {
                requests_per_sec: 500,
                burst_capacity: 1_000,
                max_concurrent_ws: 64,
                max_storage_mb: 2048,
                max_llm_budget_usd_cents: 0,
            })),
            tenant_directory,
            maker_checker,
            siem_outbox,
            feature_flags: Arc::new(Mutex::new(FeatureFlagStore::with_enterprise_defaults())),
            attestation_signing_key,
            worm_sink,
            legacy_auth,
            tenants,
            metrics: Arc::new(EnterpriseMetrics::default()),
            traces: Arc::new(crate::enterprise_identity::TraceSpanCollector::default()),
            feed_cache: Arc::new(crate::live_intel::PublicFeedCache::new_default()?),
        })
    }

    /// Creates a hardened enterprise multi-tenant runtime (`SaasPooled`, `SaasSilo`, or `OnPremAirgapped`)
    /// with FAIL-CLOSED startup validation (`validate_enterprise_boot_policy`).
    #[allow(clippy::too_many_arguments)]
    pub fn for_enterprise(
        deployment_mode: DeploymentMode,
        bind_addr: SocketAddr,
        workspace_root: &str,
        base_data_dir: Option<&str>,
        issuer: &str,
        audience: &str,
        hs256_secret: Option<Vec<u8>>,
        ed25519_verifying_key: Option<VerifyingKey>,
        master_kek_material: Option<&[u8]>,
        quota_policy: Option<TenantQuotaPolicy>,
        default_engine: Option<SharedSupervisor>,
    ) -> Result<Self, String> {
        let auth_configured = hs256_secret.is_some() || ed25519_verifying_key.is_some();
        let kms_configured = master_kek_material.is_some();
        let external_egress_enabled = std::env::var("TRADDY_EXTERNAL_EGRESS_ENABLED")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false);

        validate_enterprise_boot_policy(
            deployment_mode,
            &bind_addr.to_string(),
            auth_configured,
            kms_configured,
            external_egress_enabled,
        )
        .map_err(|e| format!("FAIL-CLOSED ENTERPRISE BOOT GUARD: {e}"))?;

        let silo_tenant_id = parse_env_silo_tenant_id()?;
        let allowed_origins = parse_env_allowed_origins();

        let kek = match master_kek_material {
            Some(mat) => LocalEnvelopeKms::derive_master_kek_hkdf(mat).map_err(|e| e.to_string())?,
            None => LocalEnvelopeKms::derive_master_kek_hkdf(
                b"traddy-desktop-local-ephemeral-kek-not-for-prod-saas",
            )
            .map_err(|e| e.to_string())?,
        };

        let attestation_signing_key = derive_deterministic_or_env_signing_key(
            "TRADDY_ATTESTATION_ED25519_SEED_HEX",
            b"TRADDY_ENTERPRISE_ATTESTATION_KEY_V1",
        );

        let (auth, kms, tenant_directory, maker_checker, siem_outbox, worm_sink) =
            if let Some(dir) = base_data_dir {
            let control_dir = PathBuf::from(dir).join("_control_plane");
            std::fs::create_dir_all(&control_dir)
                .map_err(|e| format!("failed to create control plane dir: {e}"))?;
            let auth_db = control_dir.join("auth.db");
            let kms_db = control_dir.join("kms.db");
            let td_db = control_dir.join("tenants.db");
            let mc_db = control_dir.join("maker_checker.db");
            let siem_db = control_dir.join("siem_outbox.db");
            let worm_log = control_dir.join("worm_anchors.jsonl");

            let a = AuthService::open_sqlite_wal(
                auth_db.to_str().unwrap_or("auth.db"),
                issuer,
                audience,
                hs256_secret,
                ed25519_verifying_key,
            )
            .map_err(|e| e.to_string())?;
            let k = LocalEnvelopeKms::open_sqlite_wal(kms_db.to_str().unwrap_or("kms.db"), kek)
                .map_err(|e| e.to_string())?;
            let td = TenantDirectory::open_sqlite_wal(td_db.to_str().unwrap_or("tenants.db"))
                .map_err(|e| e.to_string())?;
            let mc = MakerCheckerStore::open_sqlite_wal(mc_db.to_str().unwrap_or("maker_checker.db"))
                .map_err(|e| e.to_string())?;
            let siem = SiemOutbox::open_sqlite_wal(siem_db.to_str().unwrap_or("siem_outbox.db"))
                .map_err(|e| e.to_string())?;
            let worm: Arc<dyn WormAnchorSink> = Arc::new(AppendOnlyFileWormSink::new(
                worm_log,
                attestation_signing_key.clone(),
            ));
            (
                Arc::new(a),
                Arc::new(k),
                Arc::new(td),
                Arc::new(mc),
                Arc::new(siem),
                worm,
            )
        } else {
            let a = AuthService::open_in_memory(issuer, audience, hs256_secret, ed25519_verifying_key)
                .map_err(|e| e.to_string())?;
            let k = LocalEnvelopeKms::open_in_memory(kek).map_err(|e| e.to_string())?;
            let td = TenantDirectory::open_in_memory().map_err(|e| e.to_string())?;
            let mc = MakerCheckerStore::open_in_memory().map_err(|e| e.to_string())?;
            let siem = SiemOutbox::open_in_memory().map_err(|e| e.to_string())?;
            let worm: Arc<dyn WormAnchorSink> = Arc::new(InMemoryWormSink::new());
            (
                Arc::new(a),
                Arc::new(k),
                Arc::new(td),
                Arc::new(mc),
                Arc::new(siem),
                worm,
            )
        };

        let tenants = DashMap::new();
        if let Some(eng) = default_engine {
            {
                let mut guard = lock_state(&eng);
                guard.audit.attach_worm_sink(Arc::clone(&worm_sink));
            }
            tenants.insert(TenantId::default_local(), eng);
        }

        let rate_limiter = Arc::new(TenantRateLimiter::new(
            quota_policy.unwrap_or(TenantQuotaPolicy {
                requests_per_sec: 120,
                burst_capacity: 240,
                max_concurrent_ws: 32,
                max_storage_mb: 2048,
                max_llm_budget_usd_cents: 0,
            }),
        ));

        Ok(Self {
            deployment_mode,
            silo_tenant_id,
            allowed_origins,
            workspace_root: workspace_root.to_string(),
            base_data_dir: base_data_dir.map(|s| s.to_string()),
            started_at: Instant::now(),
            draining: Arc::new(AtomicBool::new(false)),
            auth,
            kms,
            rate_limiter,
            tenant_directory,
            maker_checker,
            siem_outbox,
            feature_flags: Arc::new(Mutex::new(FeatureFlagStore::with_enterprise_defaults())),
            attestation_signing_key,
            worm_sink,
            legacy_auth: LoopbackAuthConfig::default(),
            tenants,
            metrics: Arc::new(EnterpriseMetrics::default()),
            traces: Arc::new(crate::enterprise_identity::TraceSpanCollector::default()),
            feed_cache: Arc::new(crate::live_intel::PublicFeedCache::new_default()?),
        })
    }

    pub fn set_feed_adapter_for_testing(
        &mut self,
        adapter: Arc<dyn traddy_market_data::live_feeds::MarketFeedAdapter>,
    ) {
        self.feed_cache.set_adapter(adapter);
    }

    pub fn with_silo_tenant(mut self, tenant_id: TenantId) -> Self {
        self.silo_tenant_id = Some(tenant_id);
        self
    }

    pub fn with_allowed_origins(mut self, origins: Vec<String>) -> Self {
        self.allowed_origins = origins
            .into_iter()
            .map(|o| o.trim().trim_end_matches('/').to_ascii_lowercase())
            .filter(|o| !o.is_empty())
            .collect();
        self
    }

    /// Evaluates WebSocket `Origin` header against `TRADDY_ALLOWED_ORIGINS` in enterprise modes
    /// (falling back to strict loopback/Tauri origins when `TRADDY_ALLOWED_ORIGINS` is unset).
    pub fn is_allowed_ws_origin(&self, origin: &str) -> bool {
        let normalized = origin.trim().trim_end_matches('/').to_ascii_lowercase();
        if !self.allowed_origins.is_empty() {
            if self.allowed_origins.iter().any(|allowed| allowed == &normalized) {
                return true;
            }
            return self.deployment_mode == DeploymentMode::DesktopLocal
                && is_allowed_loopback_origin(origin);
        }
        is_allowed_loopback_origin(origin)
    }

    /// Bootstraps `EnterpriseRuntime` from environment variables for `traddy-supervisor` main binary.
    /// Enforces FAIL-CLOSED policy whenever `TRADDY_DEPLOYMENT_MODE` != `desktop_local` OR bind addr != loopback.
    pub fn from_env(
        bind_addr: SocketAddr,
        workspace_root: &str,
        data_dir: Option<&str>,
    ) -> Result<Self, String> {
        let mode_raw = std::env::var("TRADDY_DEPLOYMENT_MODE")
            .unwrap_or_else(|_| "desktop_local".to_string());
        let deployment_mode = match mode_raw.trim().to_ascii_lowercase().as_str() {
            "desktop_local" | "local" | "" => DeploymentMode::DesktopLocal,
            "saas_pooled" => DeploymentMode::SaasPooled,
            "saas_silo" => DeploymentMode::SaasSilo,
            "on_prem_air_gapped" | "on_prem_airgapped" | "onprem" | "airgapped" => {
                DeploymentMode::OnPremAirGapped
            }
            other => {
                return Err(format!(
                    "invalid TRADDY_DEPLOYMENT_MODE '{other}' (expected desktop_local|saas_pooled|saas_silo|on_prem_air_gapped)"
                ));
            }
        };

        if deployment_mode == DeploymentMode::SaasSilo && parse_env_silo_tenant_id()?.is_none() {
            return Err(
                "FAIL-CLOSED ENTERPRISE BOOT GUARD: DeploymentMode::SaasSilo requires non-empty TRADDY_TENANT_SILO_ID"
                    .to_string(),
            );
        }

        let hs256_secret = std::env::var("TRADDY_JWT_HS256_SECRET")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.into_bytes());
        let kms_kek_env = std::env::var("TRADDY_MASTER_KEK_MATERIAL")
            .ok()
            .filter(|s| !s.trim().is_empty());

        if deployment_mode == DeploymentMode::DesktopLocal && bind_addr.ip().is_loopback() && hs256_secret.is_none() {
            let engine = SupervisorEngine::bootstrap_with_storage(workspace_root, data_dir)?;
            let shared = Arc::new(Mutex::new(engine));
            return Self::for_desktop_local(shared, LoopbackAuthConfig::from_env());
        }

        let issuer = std::env::var("TRADDY_OIDC_ISSUER")
            .unwrap_or_else(|_| "https://auth.traddy.enterprise".to_string());
        let audience = std::env::var("TRADDY_OIDC_AUDIENCE")
            .unwrap_or_else(|_| "traddy-enterprise-api".to_string());

        let default_engine = if deployment_mode == DeploymentMode::DesktopLocal {
            let eng = SupervisorEngine::bootstrap_with_storage(workspace_root, data_dir)?;
            Some(Arc::new(Mutex::new(eng)))
        } else {
            None
        };

        Self::for_enterprise(
            deployment_mode,
            bind_addr,
            workspace_root,
            data_dir,
            &issuer,
            &audience,
            hs256_secret,
            None,
            kms_kek_env.as_deref().map(str::as_bytes),
            None,
            default_engine,
        )
    }

    /// Resolves (or lazily provisions) the strictly isolated `SupervisorEngine` for `tenant_id`.
    pub fn engine_for_tenant(&self, tenant_id: &TenantId) -> Result<SharedSupervisor, String> {
        if let Some(existing) = self.tenants.get(tenant_id) {
            return Ok(Arc::clone(existing.value()));
        }

        let tenant_dir = self.base_data_dir.as_ref().map(|base| {
            PathBuf::from(base)
                .join("tenants")
                .join(tenant_id.as_str())
                .to_string_lossy()
                .to_string()
        });

        let mut engine = SupervisorEngine::bootstrap_for_tenant(
            &self.workspace_root,
            tenant_dir.as_deref(),
            tenant_id.clone(),
        )?;
        engine.audit.attach_worm_sink(Arc::clone(&self.worm_sink));

        // Provision tenant DEKs lazily on first activation
        let now_ms = chrono::Utc::now().timestamp_millis();
        let _ = self
            .kms
            .encrypt_for_tenant(tenant_id, DekClass::TenantData, b"tenant-init", now_ms);
        let _ = self
            .kms
            .encrypt_for_tenant(tenant_id, DekClass::RegulatoryAudit, b"audit-init", now_ms);

        let shared = Arc::new(Mutex::new(engine));
        // Double-check entry so concurrent requests for the same new tenant share one instance
        let entry = self
            .tenants
            .entry(tenant_id.clone())
            .or_insert_with(|| Arc::clone(&shared));
        Ok(Arc::clone(entry.value()))
    }

    /// Ensures a tenant record exists in `TenantDirectory` (auto-provisions Active for verified enterprise JWTs if absent).
    pub fn ensure_tenant_active(&self, tenant_id: &TenantId, now_ms: i64) -> Result<(), String> {
        match self.tenant_directory.get(tenant_id) {
            Ok(Some(rec)) => {
                if !rec.state.allows_traffic() {
                    return Err(format!(
                        "tenant '{}' is in {:?} state and cannot accept traffic",
                        tenant_id, rec.state
                    ));
                }
                Ok(())
            }
            Ok(None) => {
                let _ = self.tenant_directory.provision_tenant(
                    tenant_id,
                    tenant_id.as_str(),
                    "enterprise",
                    TenantQuotaPolicy::default(),
                    now_ms,
                );
                let _ = self.tenant_directory.transition_state(
                    tenant_id,
                    TenantLifecycleState::Active,
                    now_ms,
                );
                Ok(())
            }
            Err(e) => Err(format!("tenant directory error: {e}")),
        }
    }

    /// Graceful shutdown helper: flips `draining = true` (making `/api/readyz` return 503)
    /// and truncates/checkpoints every active tenant SQLite WAL and control-plane WAL.
    pub fn begin_graceful_shutdown(&self) -> Result<usize, String> {
        self.draining.store(true, Ordering::Release);
        let mut checkpointed = 0usize;
        for entry in self.tenants.iter() {
            let guard = lock_state(entry.value());
            let _ = guard.audit.checkpoint_wal();
            let _ = guard.paper_broker.checkpoint_wal();
            let _ = guard.memory.checkpoint_wal();
            let _ = guard.state_store.checkpoint_wal();
            checkpointed += 1;
        }
        let _ = self.auth.checkpoint_wal();
        let _ = self.maker_checker.checkpoint_wal();
        let _ = self.siem_outbox.checkpoint_wal();
        Ok(checkpointed)
    }

    pub fn verifying_key_b64(&self) -> String {
        use base64::engine::general_purpose::STANDARD;
        use base64::Engine;
        STANDARD.encode(self.attestation_signing_key.verifying_key().to_bytes())
    }
}

/// Maps HTTP `(method, path)` to the minimum required RBAC `Permission`.
fn required_permission(method: &Method, path: &str) -> Permission {
    if path.starts_with("/api/v1/governance/legal-holds") {
        return if *method == Method::GET {
            Permission::ReadComplianceAudit
        } else {
            Permission::ManageLegalHold
        };
    }
    if path.starts_with("/api/v1/governance/proposals") {
        if path.ends_with("/approve") || path.ends_with("/reject") || path.ends_with("/execute") {
            return Permission::ApproveFourEyesProposal;
        }
        return if *method == Method::GET {
            Permission::ReadComplianceAudit
        } else {
            Permission::MutateRiskOrPolicy
        };
    }
    if path.starts_with("/api/v1/compliance/") {
        return Permission::ExportCompliancePack;
    }
    if path.starts_with("/api/v1/auth/api-keys") || path.starts_with("/api/v1/auth/revoke") {
        return Permission::ManageApiKeys;
    }
    if path.starts_with("/api/v1/tenants/crypto-shred") {
        return Permission::ManageTenantKeys;
    }
    if path.starts_with("/api/v1/tenants/") && path.ends_with("/lifecycle") {
        return Permission::ManageTenants;
    }
    if path.starts_with("/api/v1/scim/") {
        // SCIM provisioning reads expose the tenant's identity directory: admin-only.
        return Permission::ManageApiKeys;
    }
    if path.starts_with("/api/v1/auth/jwks") {
        return if *method == Method::GET {
            Permission::ReadTelemetry
        } else {
            Permission::ManageTenantKeys
        };
    }
    if path == "/api/v1/copilot/ask" || path == "/api/v1/telemetry/traces" {
        return Permission::ReadTelemetry;
    }
    if path.starts_with("/api/v1/flags") {
        return if *method == Method::GET {
            Permission::ReadTelemetry
        } else {
            Permission::ManageFeatureFlags
        };
    }
    if path == "/api/v1/auth/ws-ticket" || path == "/api/v1/tenants/me" {
        return Permission::ReadTelemetry;
    }
    if *method == Method::GET {
        return Permission::ReadTelemetry;
    }
    // Mutating routes
    if path.starts_with("/api/paper/") {
        return Permission::SubmitPaperOrder;
    }
    if path == "/api/kill-switch" || path.starts_with("/api/funded-accounts/") || path.starts_with("/api/ops/") {
        return Permission::MutateRiskOrPolicy;
    }
    if path == "/api/library/rules/review" || path == "/api/evolution/lifecycle" {
        return Permission::ApproveRuleOrChampion;
    }
    Permission::SubmitPaperOrder
}

fn attach_security_headers(resp: &mut Response, traceparent: &str, request_id: &str, is_api: bool) {
    let headers = resp.headers_mut();
    if let Ok(v) = HeaderValue::from_str(traceparent) {
        headers.insert(HeaderName::from_static("traceparent"), v);
    }
    if let Ok(v) = HeaderValue::from_str(request_id) {
        headers.insert(HeaderName::from_static("x-request-id"), v);
    }
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    if is_api {
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store, max-age=0"),
        );
    }
}

/// Unified Enterprise Security Middleware:
/// 1. W3C `traceparent` propagation & security headers
/// 2. CSWSH Origin protection on `/ws/*`
/// 3. Lock-free fast-path for `/api/livez`, `/api/readyz`, `/api/health`
/// 4. Fail-closed AuthN (Enterprise JWT / Scoped API Key / Single-Use WS Ticket; `?token=` FORBIDDEN in enterprise modes)
/// 5. Tenant Lifecycle enforcement (`TenantDirectory`)
/// 6. GCRA Per-Tenant Rate Limiting (`429 Retry-After`)
/// 7. RBAC + ABAC Authorization (`traddy_governance::authorize`)
/// 8. Strict Tenant Engine Dispatch (`TenantRuntimeHandle` injected into request extensions)
pub async fn enterprise_security_middleware(
    State(runtime): State<Arc<EnterpriseRuntime>>,
    mut req: Request<axum::body::Body>,
    next: Next,
) -> Response {
    runtime
        .metrics
        .http_requests_total
        .fetch_add(1, Ordering::Relaxed);

    let incoming_tp = req
        .headers()
        .get("traceparent")
        .and_then(|v| v.to_str().ok());
    let traceparent = normalize_or_generate_traceparent(incoming_tp);
    let request_id = format!("req_{}", uuid::Uuid::new_v4().simple());

    let path = req.uri().path().to_string();
    let method = req.method().clone();
    let is_ws = path.starts_with("/ws/");
    let is_api = path.starts_with("/api/");
    let is_metrics = path == "/metrics";

    let is_enterprise_mode = runtime.deployment_mode != DeploymentMode::DesktopLocal;

    // 1. Unconditionally block Cross-Site WebSocket Hijacking (CSWSH) from untrusted Origins
    if is_ws {
        if let Some(origin) = req.headers().get(header::ORIGIN) {
            let origin_str = origin.to_str().unwrap_or("");
            if !runtime.is_allowed_ws_origin(origin_str) {
                runtime
                    .metrics
                    .http_403_total
                    .fetch_add(1, Ordering::Relaxed);
                let mut res = (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "error": "WebSocket Origin rejected: untrusted browser origin"
                    })),
                )
                    .into_response();
                attach_security_headers(&mut res, &traceparent, &request_id, true);
                return res;
            }
        }
    }

    // 2. Static UI assets & lock-free O(1) K8s health probes
    // Note: `/api/health` is ONLY unauthenticated in `DesktopLocal`; enterprise modes require AuthN
    // on `/api/health` (preventing unauthenticated lazy `default` tenant creation/leakage) while
    // keeping lock-free O(1) `/api/livez` and `/api/readyz` unauthenticated for K8s probes.
    if path == "/api/livez"
        || path == "/api/readyz"
        || (!is_enterprise_mode && path == "/api/health")
        || (!is_api && !is_ws && !is_metrics)
    {
        let mut res = next.run(req).await;
        attach_security_headers(&mut res, &traceparent, &request_id, is_api || is_metrics);
        return res;
    }

    let now_ms = chrono::Utc::now().timestamp_millis();

    // 3. Extract credentials (Enterprise mode STRICTLY forbids `?token=` in query strings!)
    let auth_header = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let header_bearer = auth_header
        .strip_prefix("Bearer ")
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let ws_ticket = if is_ws {
        extract_query_param(req.uri().query(), "ticket")
    } else {
        None
    };
    let ws_legacy_query_token = if is_ws {
        extract_query_param(req.uri().query(), "token")
    } else {
        None
    };

    if is_enterprise_mode && ws_legacy_query_token.is_some() {
        runtime
            .metrics
            .http_401_total
            .fetch_add(1, Ordering::Relaxed);
        let mut res = (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({
                "error_code": "WS_QUERY_TOKEN_FORBIDDEN",
                "error": "Bearer tokens in WebSocket query strings are forbidden in enterprise mode; exchange via POST /api/v1/auth/ws-ticket and pass ?ticket="
            })),
        )
            .into_response();
        attach_security_headers(&mut res, &traceparent, &request_id, true);
        return res;
    }

    // 4. Authenticate -> derive verified `RequestContext` + revocation epoch captured at auth time
    let (verified_ctx, auth_revocation_epoch): (RequestContext, u64) = if let Some(ticket) = ws_ticket {
        match runtime.auth.consume_ws_ticket(&ticket, now_ms) {
            Ok((mut ctx, epoch)) => {
                ctx.traceparent = traceparent.clone();
                (ctx, epoch)
            }
            Err(e) => {
                runtime
                    .metrics
                    .http_401_total
                    .fetch_add(1, Ordering::Relaxed);
                let mut res = (
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({ "error": format!("invalid or expired WS ticket: {e}") })),
                )
                    .into_response();
                attach_security_headers(&mut res, &traceparent, &request_id, true);
                return res;
            }
        }
    } else if let Some(token) = header_bearer.or(if !is_enterprise_mode {
        ws_legacy_query_token
    } else {
        None
    }) {
        let pre_auth_epoch = runtime.auth.current_revocation_epoch();
        // First check legacy LoopbackAuthConfig tokens when in DesktopLocal mode
        if !is_enterprise_mode && runtime.legacy_auth.is_enforced() {
            if runtime
                .legacy_auth
                .revoked_tokens
                .iter()
                .any(|rev| constant_time_eq(rev.as_bytes(), token.as_bytes()))
            {
                runtime
                    .metrics
                    .http_401_total
                    .fetch_add(1, Ordering::Relaxed);
                let mut res = (
                    StatusCode::UNAUTHORIZED,
                    Json(serde_json::json!({ "error": "token has been revoked" })),
                )
                    .into_response();
                attach_security_headers(&mut res, &traceparent, &request_id, true);
                return res;
            }
            let is_adm = runtime
                .legacy_auth
                .admin_token
                .as_deref()
                .is_some_and(|a| constant_time_eq(a.as_bytes(), token.as_bytes()));
            let is_ro = runtime
                .legacy_auth
                .readonly_token
                .as_deref()
                .is_some_and(|r| constant_time_eq(r.as_bytes(), token.as_bytes()));
            if is_adm {
                (
                    RequestContext::verified(
                        TenantId::default_local(),
                        "loopback-admin",
                        vec![Role::TenantAdmin],
                        AuthMethod::ScopedApiKey,
                        Some(traceparent.as_str()),
                        now_ms,
                        Some("loopback-admin-token".to_string()),
                    ),
                    pre_auth_epoch,
                )
            } else if is_ro {
                (
                    RequestContext::verified(
                        TenantId::default_local(),
                        "loopback-readonly",
                        vec![Role::Viewer],
                        AuthMethod::ScopedApiKey,
                        Some(traceparent.as_str()),
                        now_ms,
                        Some("loopback-readonly-token".to_string()),
                    ),
                    pre_auth_epoch,
                )
            } else {
                // Fall through to Enterprise AuthService (JWT / DB-backed API keys)
                match runtime
                    .auth
                    .authenticate_bearer(&token, now_ms, Some(&traceparent))
                {
                    Ok(ctx) => (ctx, pre_auth_epoch),
                    Err(e) => {
                        runtime
                            .metrics
                            .http_401_total
                            .fetch_add(1, Ordering::Relaxed);
                        let mut res = (
                            StatusCode::UNAUTHORIZED,
                            Json(serde_json::json!({ "error": format!("invalid Bearer token: {e}") })),
                        )
                            .into_response();
                        attach_security_headers(&mut res, &traceparent, &request_id, true);
                        return res;
                    }
                }
            }
        } else {
            // Enterprise AuthN (HS256/Ed25519 JWTs + SQLite-backed API keys + live revocation store)
            match runtime
                .auth
                .authenticate_bearer(&token, now_ms, Some(&traceparent))
            {
                Ok(ctx) => (ctx, pre_auth_epoch),
                Err(e) => {
                    runtime
                        .metrics
                        .http_401_total
                        .fetch_add(1, Ordering::Relaxed);
                    let mut res = (
                        StatusCode::UNAUTHORIZED,
                        Json(serde_json::json!({ "error": format!("authentication failed: {e}") })),
                    )
                        .into_response();
                    attach_security_headers(&mut res, &traceparent, &request_id, true);
                    return res;
                }
            }
        }
    } else if !is_enterprise_mode && !runtime.legacy_auth.is_enforced() && !runtime.auth.has_jwt_verifier() {
        // Frictionless single-user local desktop loopback ONLY (never locks out UI when minting scoped API keys)
        (
            RequestContext::desktop_local(now_ms, Some(&traceparent)),
            runtime.auth.current_revocation_epoch(),
        )
    } else {
        // FAIL CLOSED
        runtime
            .metrics
            .http_401_total
            .fetch_add(1, Ordering::Relaxed);
        let mut res = (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "missing Bearer token or WS ticket for protected endpoint" })),
        )
            .into_response();
        attach_security_headers(&mut res, &traceparent, &request_id, true);
        return res;
    };

    // 5a. Enforce strict single-tenant pinning in `SaasSilo` deployments (fail closed if unconfigured!)
    if runtime.deployment_mode == DeploymentMode::SaasSilo {
        if let Some(ref silo_tid) = runtime.silo_tenant_id {
            if verified_ctx.tenant_id != *silo_tid {
                runtime
                    .metrics
                    .http_403_total
                    .fetch_add(1, Ordering::Relaxed);
                let mut res = (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "error_code": "SILO_TENANT_MISMATCH",
                        "error": format!("tenant '{}' is not permitted on dedicated SaaS Silo '{}'", verified_ctx.tenant_id, silo_tid)
                    })),
                )
                    .into_response();
                attach_security_headers(&mut res, &traceparent, &request_id, true);
                return res;
            }
        } else {
            runtime
                .metrics
                .http_403_total
                .fetch_add(1, Ordering::Relaxed);
            let mut res = (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error_code": "SILO_TENANT_UNCONFIGURED",
                    "error": "SaasSilo deployment requires an explicit pinned silo_tenant_id (TRADDY_TENANT_SILO_ID); failing closed"
                })),
            )
                .into_response();
            attach_security_headers(&mut res, &traceparent, &request_id, true);
            return res;
        }
    }

    // 5b. Reject spoofed `x-tenant-id` header mismatch (ABAC defense-in-depth)
    if let Some(hdr_tid) = req.headers().get("x-tenant-id").and_then(|v| v.to_str().ok()) {
        let trimmed = hdr_tid.trim();
        if !trimmed.is_empty()
            && trimmed != verified_ctx.tenant_id.as_str()
            && !verified_ctx.has_role(Role::SuperAdmin)
        {
            runtime
                .metrics
                .http_403_total
                .fetch_add(1, Ordering::Relaxed);
            let mut res = (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error_code": "CROSS_TENANT_HEADER_MISMATCH",
                    "error": format!("x-tenant-id '{}' does not match verified credential tenant '{}'", trimmed, verified_ctx.tenant_id)
                })),
            )
                .into_response();
            attach_security_headers(&mut res, &traceparent, &request_id, true);
            return res;
        }
    }

    // 6. Tenant Lifecycle Check (`TenantDirectory`)
    if let Err(reason) = runtime.ensure_tenant_active(&verified_ctx.tenant_id, now_ms) {
        runtime
            .metrics
            .http_403_total
            .fetch_add(1, Ordering::Relaxed);
        let mut res = (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error_code": "TENANT_INACTIVE", "error": reason })),
        )
            .into_response();
        attach_security_headers(&mut res, &traceparent, &request_id, true);
        return res;
    }

    // 7. GCRA Per-Tenant Rate Limiter -> HTTP 429 + Retry-After
    let rl = runtime
        .rate_limiter
        .check_and_consume(&verified_ctx.tenant_id, now_ms);
    if !rl.allowed {
        runtime
            .metrics
            .http_429_total
            .fetch_add(1, Ordering::Relaxed);
        let retry_secs = rl.retry_after_ms.max(1000).div_ceil(1000);
        let mut res = (
            StatusCode::TOO_MANY_REQUESTS,
            Json(serde_json::json!({
                "error_code": "TENANT_RATE_LIMITED",
                "error": "per-tenant GCRA rate quota exceeded",
                "retry_after_ms": rl.retry_after_ms,
            })),
        )
            .into_response();
        if let Ok(v) = HeaderValue::from_str(&retry_secs.to_string()) {
            res.headers_mut().insert(header::RETRY_AFTER, v);
        }
        attach_security_headers(&mut res, &traceparent, &request_id, true);
        return res;
    }

    // 8. RBAC + ABAC Authorization Check
    let perm = required_permission(&method, &path);
    if let Err(err) = authorize(&verified_ctx, perm, &verified_ctx.tenant_id) {
        runtime
            .metrics
            .http_403_total
            .fetch_add(1, Ordering::Relaxed);
        let mut res = (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error_code": "RBAC_FORBIDDEN",
                "error": err.to_string(),
                "required_permission": perm,
            })),
        )
            .into_response();
        attach_security_headers(&mut res, &traceparent, &request_id, true);
        return res;
    }

    // 9. Resolve calling tenant's strictly isolated `SupervisorEngine` and inject into extensions
    let tenant_engine = match runtime.engine_for_tenant(&verified_ctx.tenant_id) {
        Ok(eng) => eng,
        Err(e) => {
            let mut res = (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("tenant runtime init failed: {e}") })),
            )
                .into_response();
            attach_security_headers(&mut res, &traceparent, &request_id, true);
            return res;
        }
    };

    req.extensions_mut()
        .insert(TenantRuntimeHandle(tenant_engine));
    req.extensions_mut().insert(WsAuthEpoch(auth_revocation_epoch));

    let span_tenant = verified_ctx.tenant_id.as_str().to_string();
    req.extensions_mut().insert(verified_ctx);

    let span_start = Instant::now();
    let span_started_at_ms = chrono::Utc::now().timestamp_millis();
    let mut res = next.run(req).await;
    let (trace_id, span_id) =
        crate::enterprise_identity::TraceSpanCollector::split_traceparent(&traceparent);
    runtime.traces.record(crate::enterprise_identity::TraceSpan {
        trace_id,
        span_id,
        tenant_id: span_tenant,
        method: method.as_str().to_string(),
        path: path.chars().take(256).collect(),
        status: res.status().as_u16(),
        duration_us: span_start.elapsed().as_micros().min(u128::from(u64::MAX)) as u64,
        started_at_ms: span_started_at_ms,
    });
    attach_security_headers(&mut res, &traceparent, &request_id, is_api || is_metrics);
    res
}

// ============================================================================
// Enterprise Probes, Prometheus Metrics, Auth, Governance & Compliance Handlers
// ============================================================================

/// Lock-free O(1) Kubernetes liveness probe.
pub async fn get_livez(State(rt): State<Arc<EnterpriseRuntime>>) -> impl IntoResponse {
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "ALIVE",
            "uptime_secs": rt.started_at.elapsed().as_secs(),
            "deployment_mode": rt.deployment_mode,
        })),
    )
}

/// O(1) Kubernetes readiness probe returning 503 during graceful shutdown drain.
pub async fn get_readyz(State(rt): State<Arc<EnterpriseRuntime>>) -> impl IntoResponse {
    let draining = rt.draining.load(Ordering::Acquire);
    let status = if draining {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        StatusCode::OK
    };
    (
        status,
        Json(serde_json::json!({
            "status": if draining { "DRAINING" } else { "READY" },
            "draining": draining,
            "deployment_mode": rt.deployment_mode,
            "active_tenants": rt.tenants.len(),
            "revocation_epoch": rt.auth.current_revocation_epoch(),
        })),
    )
}

/// Prometheus / OpenMetrics text exposition endpoint (`GET /metrics`).
pub async fn get_metrics(State(rt): State<Arc<EnterpriseRuntime>>) -> impl IntoResponse {
    let m = &rt.metrics;
    let body = format!(
        "# HELP traddy_http_requests_total Total HTTP requests processed by Traddy Enterprise.\n\
         # TYPE traddy_http_requests_total counter\n\
         traddy_http_requests_total {}\n\
         # HELP traddy_http_auth_denied_total Total HTTP 401 authentication denials.\n\
         # TYPE traddy_http_auth_denied_total counter\n\
         traddy_http_auth_denied_total {}\n\
         # HELP traddy_http_rbac_forbidden_total Total HTTP 403 authorization/tenant denials.\n\
         # TYPE traddy_http_rbac_forbidden_total counter\n\
         traddy_http_rbac_forbidden_total {}\n\
         # HELP traddy_http_rate_limited_total Total HTTP 429 per-tenant GCRA rejections.\n\
         # TYPE traddy_http_rate_limited_total counter\n\
         traddy_http_rate_limited_total {}\n\
         # HELP traddy_ws_connections_active Current active authenticated WebSocket streams.\n\
         # TYPE traddy_ws_connections_active gauge\n\
         traddy_ws_connections_active {}\n\
         # HELP traddy_ws_revocation_kicks_total WebSocket sessions terminated due to live credential revocation.\n\
         # TYPE traddy_ws_revocation_kicks_total counter\n\
         traddy_ws_revocation_kicks_total {}\n\
         # HELP traddy_active_tenants Current active tenant isolated runtimes in memory.\n\
         # TYPE traddy_active_tenants gauge\n\
         traddy_active_tenants {}\n\
         # HELP traddy_governance_proposals_created_total Four-Eyes governance proposals created.\n\
         # TYPE traddy_governance_proposals_created_total counter\n\
         traddy_governance_proposals_created_total {}\n\
         # HELP traddy_governance_proposals_executed_total Four-Eyes governance proposals atomically executed.\n\
         # TYPE traddy_governance_proposals_executed_total counter\n\
         traddy_governance_proposals_executed_total {}\n\
         # HELP traddy_uptime_seconds Supervisor uptime in seconds.\n\
         # TYPE traddy_uptime_seconds gauge\n\
         traddy_uptime_seconds {}\n",
        m.http_requests_total.load(Ordering::Relaxed),
        m.http_401_total.load(Ordering::Relaxed),
        m.http_403_total.load(Ordering::Relaxed),
        m.http_429_total.load(Ordering::Relaxed),
        m.ws_connections_active.load(Ordering::Relaxed),
        m.ws_revocation_kicks_total.load(Ordering::Relaxed),
        rt.tenants.len(),
        m.proposals_created_total.load(Ordering::Relaxed),
        m.proposals_executed_total.load(Ordering::Relaxed),
        rt.started_at.elapsed().as_secs(),
    );
    (
        StatusCode::OK,
        [(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/plain; version=0.0.4; charset=utf-8"),
        )],
        body,
    )
}

pub async fn get_tenant_me(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
) -> impl IntoResponse {
    let key_status = rt.kms.key_status(&ctx.tenant_id).unwrap_or_default();
    let tenant_rec = rt.tenant_directory.get(&ctx.tenant_id).ok().flatten();
    let (audit_head, active_holds) = {
        let guard = lock_state(&st);
        (
            guard.audit.head_state(),
            guard
                .audit
                .active_legal_holds(&ctx.tenant_id)
                .unwrap_or_default()
                .len(),
        )
    };
    Json(serde_json::json!({
        "tenant_id": ctx.tenant_id,
        "principal_id": ctx.principal_id,
        "roles": ctx.roles,
        "auth_method": ctx.auth_method,
        "traceparent": ctx.traceparent,
        "deployment_mode": rt.deployment_mode,
        "lifecycle": tenant_rec,
        "kms_provider": rt.kms.provider_name(),
        "kms_keys": key_status,
        "audit_head": audit_head,
        "active_legal_holds": active_holds,
        "revocation_epoch": rt.auth.current_revocation_epoch(),
        "attestation_verifying_key_b64": rt.verifying_key_b64(),
    }))
}

pub async fn post_tenant_crypto_shred(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
) -> impl IntoResponse {
    let now_ms = chrono::Utc::now().timestamp_millis();
    match rt.kms.crypto_shred_tenant_data(&ctx.tenant_id, now_ms) {
        Ok(shredded_count) => {
            let audit_dek_still_intact = rt
                .kms
                .encrypt_for_tenant(&ctx.tenant_id, DekClass::RegulatoryAudit, b"sec17a4-probe", now_ms)
                .is_ok();
            let ev = {
                let mut guard = lock_state(&st);
                guard.audit.append_for_tenant(
                    &ctx.tenant_id,
                    now_ms,
                    &ctx.principal_id,
                    "GDPR_CRYPTO_SHRED",
                    &format!("Crypto-shredded {shredded_count} TenantData DEK(s); RegulatoryAudit DEK preserved={audit_dek_still_intact}"),
                    &serde_json::json!({
                        "shredded_deks": shredded_count,
                        "regulatory_audit_dek_preserved": audit_dek_still_intact,
                    }),
                    &ctx.traceparent,
                )
            };
            if let Ok(event) = ev {
                let _ = rt.siem_outbox.enqueue(&event, 9);
            }
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "TENANT_DATA_CRYPTO_SHREDDED",
                    "tenant_id": ctx.tenant_id,
                    "shredded_dek_versions": shredded_count,
                    "regulatory_audit_dek_preserved": audit_dek_still_intact,
                })),
            )
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

#[derive(Deserialize)]
pub struct CreateApiKeyReq {
    pub label: String,
    pub principal_id: Option<String>,
    pub roles: Vec<Role>,
    pub ttl_seconds: Option<i64>,
}

pub async fn get_api_keys(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
) -> impl IntoResponse {
    match rt.auth.list_api_keys(&ctx.tenant_id) {
        Ok(keys) => (
            StatusCode::OK,
            Json(serde_json::json!({ "tenant_id": ctx.tenant_id, "api_keys": keys })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

pub async fn post_api_key(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<CreateApiKeyReq>,
) -> impl IntoResponse {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let expires_at_ms = req.ttl_seconds.map(|s| now_ms + s.max(60) * 1000);
    let principal = req
        .principal_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&ctx.principal_id);
    // Prevent privilege escalation: non-SuperAdmin cannot mint SuperAdmin keys
    if req.roles.contains(&Role::SuperAdmin) && !ctx.has_role(Role::SuperAdmin) {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "cannot mint SuperAdmin API key without SuperAdmin role" })),
        );
    }
    match rt.auth.create_api_key(
        &ctx.tenant_id,
        principal,
        &req.label,
        req.roles,
        now_ms,
        expires_at_ms,
    ) {
        Ok((plaintext_secret, meta)) => {
            let ev = {
                let mut guard = lock_state(&st);
                guard.audit.append_for_tenant(
                    &ctx.tenant_id,
                    now_ms,
                    &ctx.principal_id,
                    "API_KEY_CREATED",
                    &format!("Minted scoped API key '{}' ({})", meta.label, meta.key_id),
                    &serde_json::json!({ "key_id": meta.key_id, "roles": meta.roles }),
                    &ctx.traceparent,
                )
            };
            if let Ok(event) = ev {
                let _ = rt.siem_outbox.enqueue(&event, 6);
            }
            (
                StatusCode::CREATED,
                Json(serde_json::json!({
                    "status": "CREATED",
                    "api_key": meta,
                    "secret_once": plaintext_secret,
                })),
            )
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

#[derive(Deserialize)]
pub struct RevokeCredentialReq {
    pub token_id: String,
    pub reason: Option<String>,
    pub expires_at_ms: Option<i64>,
}

pub async fn post_auth_revoke(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<RevokeCredentialReq>,
) -> impl IntoResponse {
    let token_id = req.token_id.trim();
    if token_id.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error_code": "INVALID_TOKEN_ID",
                "error": "token_id must be non-empty"
            })),
        );
    }
    let now_ms = chrono::Utc::now().timestamp_millis();
    let retention_ttl_ms = req
        .expires_at_ms
        .map(|abs| abs.saturating_sub(now_ms))
        .unwrap_or(86_400_000 * 30)
        .max(60_000);
    let reason = req
        .reason
        .as_deref()
        .unwrap_or("operator_revocation");
    match rt.auth.revoke_credential(
        &ctx.tenant_id,
        token_id,
        reason,
        now_ms,
        retention_ttl_ms,
    ) {
        Ok(new_epoch) => {
            let ev = {
                let mut guard = lock_state(&st);
                guard.audit.append_for_tenant(
                    &ctx.tenant_id,
                    now_ms,
                    &ctx.principal_id,
                    "CREDENTIAL_REVOKED",
                    &format!("Revoked credential '{token_id}' (revocation_epoch={new_epoch})"),
                    &serde_json::json!({ "token_id": token_id, "reason": reason, "revocation_epoch": new_epoch }),
                    &ctx.traceparent,
                )
            };
            if let Ok(event) = ev {
                let _ = rt.siem_outbox.enqueue(&event, 8);
            }
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "REVOKED",
                    "token_id": req.token_id.trim(),
                    "revocation_epoch": new_epoch,
                })),
            )
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

pub async fn post_auth_ws_ticket(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
) -> impl IntoResponse {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let grant = rt.auth.issue_ws_ticket(&ctx, now_ms, 15_000);
    (StatusCode::OK, Json(grant))
}

#[derive(Deserialize)]
pub struct ListProposalsQuery {
    pub status: Option<ProposalStatus>,
    pub limit: Option<usize>,
}

pub async fn get_governance_proposals(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    Query(q): Query<ListProposalsQuery>,
) -> impl IntoResponse {
    match rt
        .maker_checker
        .list_for_tenant(&ctx.tenant_id, q.status, q.limit.unwrap_or(100))
    {
        Ok(proposals) => (
            StatusCode::OK,
            Json(serde_json::json!({ "tenant_id": ctx.tenant_id, "proposals": proposals })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

#[derive(Deserialize)]
pub struct CreateProposalReq {
    pub action_kind: ProposalActionKind,
    pub target_resource: String,
    pub resource_version: Option<i64>,
    pub payload: serde_json::Value,
    pub ttl_seconds: Option<i64>,
}

pub async fn post_governance_proposal(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<CreateProposalReq>,
) -> impl IntoResponse {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let ttl_ms = req.ttl_seconds.unwrap_or(3600).clamp(60, 86_400 * 7) * 1000;
    match rt.maker_checker.create_proposal(
        &ctx,
        req.action_kind,
        &req.target_resource,
        req.resource_version.unwrap_or(1),
        &req.payload,
        ttl_ms,
        now_ms,
    ) {
        Ok(prop) => {
            rt.metrics
                .proposals_created_total
                .fetch_add(1, Ordering::Relaxed);
            let ev = {
                let mut guard = lock_state(&st);
                guard.audit.append_for_tenant(
                    &ctx.tenant_id,
                    now_ms,
                    &ctx.principal_id,
                    "FOUR_EYES_PROPOSAL_CREATED",
                    &format!("Created {:?} proposal {} for '{}'", prop.action_kind, prop.proposal_id, prop.target_resource),
                    &serde_json::json!({ "proposal_id": prop.proposal_id, "payload_sha256": prop.payload_sha256 }),
                    &ctx.traceparent,
                )
            };
            if let Ok(event) = ev {
                let _ = rt.siem_outbox.enqueue(&event, 5);
            }
            (StatusCode::CREATED, Json(serde_json::json!({ "proposal": prop })))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

#[derive(Deserialize)]
pub struct ApproveProposalReq {
    pub expected_payload_sha256: String,
}

pub async fn post_governance_proposal_approve(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Path(proposal_id): Path<String>,
    Json(req): Json<ApproveProposalReq>,
) -> impl IntoResponse {
    let now_ms = chrono::Utc::now().timestamp_millis();
    match rt.maker_checker.approve_proposal(
        &ctx,
        &proposal_id,
        req.expected_payload_sha256.trim(),
        now_ms,
    ) {
        Ok(prop) => {
            rt.metrics
                .proposals_approved_total
                .fetch_add(1, Ordering::Relaxed);
            let ev = {
                let mut guard = lock_state(&st);
                guard.audit.append_for_tenant(
                    &ctx.tenant_id,
                    now_ms,
                    &ctx.principal_id,
                    "FOUR_EYES_PROPOSAL_APPROVED",
                    &format!("Checker '{}' approved proposal {} (maker='{}')", ctx.principal_id, prop.proposal_id, prop.maker_sub),
                    &serde_json::json!({ "proposal_id": prop.proposal_id, "payload_sha256": prop.payload_sha256 }),
                    &ctx.traceparent,
                )
            };
            if let Ok(event) = ev {
                let _ = rt.siem_outbox.enqueue(&event, 7);
            }
            (StatusCode::OK, Json(serde_json::json!({ "proposal": prop })))
        }
        Err(e) => {
            let status = match e {
                traddy_governance::GovernanceError::SelfApprovalForbidden { .. }
                | traddy_governance::GovernanceError::CrossTenantForbidden { .. }
                | traddy_governance::GovernanceError::PermissionDenied { .. } => StatusCode::FORBIDDEN,
                traddy_governance::GovernanceError::PayloadHashMismatch { .. } => StatusCode::CONFLICT,
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            (status, Json(serde_json::json!({ "error": e.to_string() })))
        }
    }
}

#[derive(Deserialize)]
pub struct RejectProposalReq {
    pub reason: String,
}

pub async fn post_governance_proposal_reject(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Path(proposal_id): Path<String>,
    Json(req): Json<RejectProposalReq>,
) -> impl IntoResponse {
    let now_ms = chrono::Utc::now().timestamp_millis();
    match rt
        .maker_checker
        .reject_proposal(&ctx, &proposal_id, &req.reason, now_ms)
    {
        Ok(prop) => {
            let ev = {
                let mut guard = lock_state(&st);
                guard.audit.append_for_tenant(
                    &ctx.tenant_id,
                    now_ms,
                    &ctx.principal_id,
                    "FOUR_EYES_PROPOSAL_REJECTED",
                    &format!("Proposal {} rejected by '{}': {}", prop.proposal_id, ctx.principal_id, req.reason),
                    &serde_json::json!({ "proposal_id": prop.proposal_id }),
                    &ctx.traceparent,
                )
            };
            if let Ok(event) = ev {
                let _ = rt.siem_outbox.enqueue(&event, 6);
            }
            (StatusCode::OK, Json(serde_json::json!({ "proposal": prop })))
        }
        Err(e) => {
            let status = match e {
                traddy_governance::GovernanceError::CrossTenantForbidden { .. }
                | traddy_governance::GovernanceError::PermissionDenied { .. } => StatusCode::FORBIDDEN,
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            (status, Json(serde_json::json!({ "error": e.to_string() })))
        }
    }
}

#[derive(Deserialize)]
pub struct ExecuteProposalReq {
    pub expected_payload_sha256: String,
    pub current_resource_version: Option<i64>,
}

pub async fn post_governance_proposal_execute(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Path(proposal_id): Path<String>,
    Json(req): Json<ExecuteProposalReq>,
) -> impl IntoResponse {
    let now_ms = chrono::Utc::now().timestamp_millis();
    match rt.maker_checker.execute_approved_proposal(
        &ctx,
        &proposal_id,
        req.current_resource_version.unwrap_or(1),
        req.expected_payload_sha256.trim(),
        now_ms,
    ) {
        Ok(prop) => {
            rt.metrics
                .proposals_executed_total
                .fetch_add(1, Ordering::Relaxed);
            // Apply deterministic domain effect for executed Four-Eyes proposal
            let mut effect_summary = "RECORDED_APPROVED_EXECUTION".to_string();
            match prop.action_kind {
                ProposalActionKind::KillSwitchDisengage => {
                    let mut guard = lock_state(&st);
                    guard.set_kill_switch(false);
                    effect_summary = "KILL_SWITCH_DISENGAGED_VIA_FOUR_EYES".into();
                }
                ProposalActionKind::LegalHoldRelease => {
                    let mut guard = lock_state(&st);
                    if guard
                        .audit
                        .release_legal_hold(&ctx.tenant_id, &prop.target_resource, &prop.proposal_id, now_ms)
                        .is_ok()
                    {
                        effect_summary = format!("LEGAL_HOLD_RELEASED:{}", prop.target_resource);
                    }
                }
                ProposalActionKind::TenantKeyRotation => {
                    if let Ok(ver) = rt
                        .kms
                        .rotate_tenant_dek(&ctx.tenant_id, DekClass::TenantData, now_ms)
                    {
                        effect_summary = format!("TENANT_DEK_ROTATED_V{ver}");
                    }
                }
                _ => {}
            }
            let ev = {
                let mut guard = lock_state(&st);
                guard.audit.append_for_tenant(
                    &ctx.tenant_id,
                    now_ms,
                    &ctx.principal_id,
                    "FOUR_EYES_PROPOSAL_EXECUTED",
                    &format!("Executed Four-Eyes proposal {} ({})", prop.proposal_id, effect_summary),
                    &serde_json::json!({
                        "proposal_id": prop.proposal_id,
                        "maker_sub": prop.maker_sub,
                        "checker_sub": prop.checker_sub,
                        "effect": effect_summary,
                    }),
                    &ctx.traceparent,
                )
            };
            if let Ok(event) = ev {
                let _ = rt.siem_outbox.enqueue(&event, 8);
            }
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "EXECUTED",
                    "effect": effect_summary,
                    "proposal": prop,
                })),
            )
        }
        Err(e) => {
            let status = match e {
                traddy_governance::GovernanceError::CrossTenantForbidden { .. }
                | traddy_governance::GovernanceError::PermissionDenied { .. } => StatusCode::FORBIDDEN,
                traddy_governance::GovernanceError::PayloadHashMismatch { .. }
                | traddy_governance::GovernanceError::ResourceVersionConflict { .. }
                | traddy_governance::GovernanceError::InvalidStateTransition { .. } => StatusCode::CONFLICT,
                _ => StatusCode::UNPROCESSABLE_ENTITY,
            };
            (status, Json(serde_json::json!({ "error": e.to_string() })))
        }
    }
}

#[derive(Deserialize)]
pub struct PlaceLegalHoldReq {
    pub reason: String,
    pub min_retention_days: Option<i64>,
}

pub async fn get_legal_holds(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    match guard.audit.active_legal_holds(&ctx.tenant_id) {
        Ok(holds) => (
            StatusCode::OK,
            Json(serde_json::json!({ "tenant_id": ctx.tenant_id, "active_holds": holds })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

pub async fn post_legal_hold(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<PlaceLegalHoldReq>,
) -> impl IntoResponse {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let hold_id = format!("hold_{}", uuid::Uuid::new_v4().simple());
    let hold_res = {
        let mut guard = lock_state(&st);
        if let Some(days) = req.min_retention_days {
            let _ = guard.audit.set_statutory_retention_floor(
                &ctx.tenant_id,
                days.max(1) * 86_400_000,
                now_ms,
            );
        }
        guard.audit.place_legal_hold(
            &ctx.tenant_id,
            &hold_id,
            &req.reason,
            &ctx.principal_id,
            now_ms,
        )
    };
    match hold_res {
        Ok(hold) => {
            rt.metrics
                .legal_holds_placed_total
                .fetch_add(1, Ordering::Relaxed);
            let ev = {
                let mut guard = lock_state(&st);
                guard.audit.append_for_tenant(
                    &ctx.tenant_id,
                    now_ms,
                    &ctx.principal_id,
                    "LEGAL_HOLD_PLACED",
                    &format!("Placed SEC 17a-4 Legal Hold {} on tenant '{}'", hold.hold_id, ctx.tenant_id),
                    &serde_json::json!({ "hold_id": hold.hold_id, "reason": hold.reason }),
                    &ctx.traceparent,
                )
            };
            if let Ok(event) = ev {
                let _ = rt.siem_outbox.enqueue(&event, 9);
            }
            (StatusCode::CREATED, Json(serde_json::json!({ "legal_hold": hold })))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

#[derive(Deserialize)]
pub struct ReleaseLegalHoldReq {
    pub proposal_id: String,
}

pub async fn post_legal_hold_release(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Path(hold_id): Path<String>,
    Json(req): Json<ReleaseLegalHoldReq>,
) -> impl IntoResponse {
    let now_ms = chrono::Utc::now().timestamp_millis();
    // Direct O(log n) tenant-scoped lookup of the Four-Eyes LegalHoldRelease proposal
    let prop = match rt
        .maker_checker
        .get_proposal_for_tenant(&ctx.tenant_id, req.proposal_id.trim())
    {
        Ok(Some(p))
            if p.action_kind == ProposalActionKind::LegalHoldRelease
                && p.target_resource == hold_id =>
        {
            p
        }
        _ => {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error_code": "FOUR_EYES_PROPOSAL_REQUIRED",
                    "error": "Releasing a Legal Hold requires a tenant-scoped APPROVED Four-Eyes LegalHoldRelease proposal bound to this hold_id"
                })),
            );
        }
    };

    // Atomically consume an APPROVED proposal (enforcing expires_at_ms, SoD checker != maker, RBAC, and single-use).
    // Reject PendingApproval, Rejected, Expired, or already-consumed Executed proposals to prevent replay.
    if prop.status != ProposalStatus::Approved {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error_code": "FOUR_EYES_PROPOSAL_INVALID_STATE",
                "error": format!("Proposal '{}' is in '{}' state; an unconsumed APPROVED proposal is required", prop.proposal_id, prop.status.as_str())
            })),
        );
    }
    if let Err(e) = rt.maker_checker.execute_approved_proposal(
        &ctx,
        &prop.proposal_id,
        prop.resource_version,
        &prop.payload_sha256,
        now_ms,
    ) {
        let status = match e {
            traddy_governance::GovernanceError::CrossTenantForbidden { .. }
            | traddy_governance::GovernanceError::PermissionDenied { .. }
            | traddy_governance::GovernanceError::SelfApprovalForbidden { .. } => StatusCode::FORBIDDEN,
            _ => StatusCode::CONFLICT,
        };
        return (
            status,
            Json(serde_json::json!({
                "error_code": "FOUR_EYES_PROPOSAL_REJECTED",
                "error": e.to_string(),
            })),
        );
    }
    rt.metrics
        .proposals_executed_total
        .fetch_add(1, Ordering::Relaxed);

    let res = {
        let mut guard = lock_state(&st);
        guard
            .audit
            .release_legal_hold(&ctx.tenant_id, &hold_id, &prop.proposal_id, now_ms)
    };
    match res {
        Ok(released) => {
            let ev = {
                let mut guard = lock_state(&st);
                guard.audit.append_for_tenant(
                    &ctx.tenant_id,
                    now_ms,
                    &ctx.principal_id,
                    "LEGAL_HOLD_RELEASED",
                    &format!("Released SEC 17a-4 Legal Hold '{hold_id}' via Four-Eyes proposal '{}'", prop.proposal_id),
                    &serde_json::json!({ "hold_id": hold_id, "proposal_id": prop.proposal_id, "released": released }),
                    &ctx.traceparent,
                )
            };
            if let Ok(event) = ev {
                let _ = rt.siem_outbox.enqueue(&event, 8);
            }
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "LEGAL_HOLD_RELEASED",
                    "released": released,
                    "hold_id": hold_id,
                    "proposal_id": prop.proposal_id,
                })),
            )
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

pub async fn post_compliance_audit_verify(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
) -> impl IntoResponse {
    rt.metrics
        .audit_verifications_total
        .fetch_add(1, Ordering::Relaxed);
    let mut guard = lock_state(&st);
    match guard.audit.verify_chain_and_refresh_cache() {
        Ok(verified_count) => {
            let head = guard.audit.head_state();
            let worm_receipts = guard
                .audit
                .worm_sink()
                .and_then(|s| s.list_receipts(ctx.tenant_id.as_str()).ok())
                .unwrap_or_default();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "VERIFIED",
                    "tenant_id": ctx.tenant_id,
                    "verified_entries": verified_count,
                    "head": head,
                    "worm_anchor_receipts": worm_receipts,
                })),
            )
        }
        Err(e) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "status": "TAMPER_DETECTED",
                "error": e.to_string(),
            })),
        ),
    }
}

#[derive(Deserialize)]
pub struct SiemExportQuery {
    pub format: Option<SiemFormat>,
    pub only_undelivered: Option<bool>,
    pub limit: Option<usize>,
}

pub async fn get_compliance_siem_export(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    Query(q): Query<SiemExportQuery>,
) -> impl IntoResponse {
    let format = q.format.unwrap_or(SiemFormat::EcsJsonl);
    match rt.siem_outbox.export_for_tenant(
        &ctx.tenant_id,
        format,
        q.only_undelivered.unwrap_or(false),
        q.limit.unwrap_or(100).min(1000),
    ) {
        Ok(lines) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "tenant_id": ctx.tenant_id,
                "format": format,
                "count": lines.len(),
                "records": lines,
            })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

pub async fn get_compliance_attestation_pack(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
) -> impl IntoResponse {
    let now_ms = chrono::Utc::now().timestamp_millis();
    let (audit_head, verified_chain_count, active_legal_holds, worm_anchor_receipts) = {
        let mut guard = lock_state(&st);
        let verified = guard.audit.verify_chain_and_refresh_cache().unwrap_or(0);
        let head = guard.audit.head_state();
        let holds = guard
            .audit
            .active_legal_holds(&ctx.tenant_id)
            .unwrap_or_default();
        let receipts = guard
            .audit
            .worm_sink()
            .and_then(|s| s.list_receipts(ctx.tenant_id.as_str()).ok())
            .unwrap_or_default();
        (head, verified, holds, receipts)
    };
    let recent_governance_proposals = rt
        .maker_checker
        .list_for_tenant(&ctx.tenant_id, None, 50)
        .unwrap_or_default();
    let payload = ComplianceAttestationPayload {
        schema_version: "traddy.attestation.v2".into(),
        tenant_id: ctx.tenant_id.clone(),
        generated_at_ms: now_ms,
        generated_by: ctx.principal_id.clone(),
        deployment_mode: format!("{:?}", rt.deployment_mode),
        audit_head,
        verified_chain_count,
        active_legal_holds,
        recent_governance_proposals,
        worm_anchor_receipts,
        frameworks: vec![
            "SEC_17A4_F".into(),
            "FINRA_4511".into(),
            "MIFID_II_RTS_6".into(),
            "SOC2_TYPE_II".into(),
            "ISO_27001".into(),
            "GDPR_ART_17".into(),
        ],
    };
    match sign_compliance_attestation_pack(payload, &rt.attestation_signing_key) {
        Ok(signed) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "verifying_key_b64": rt.verifying_key_b64(),
                "attestation_pack": signed,
            })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

pub async fn get_feature_flags(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
) -> impl IntoResponse {
    let store = rt
        .feature_flags
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    Json(serde_json::json!({
        "tenant_id": ctx.tenant_id,
        "flags": store.list_for_tenant(&ctx.tenant_id),
    }))
}

pub async fn post_feature_flag(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    Json(rule): Json<FeatureFlagRule>,
) -> impl IntoResponse {
    let mut store = rt
        .feature_flags
        .lock()
        .unwrap_or_else(|p| p.into_inner());

    // Strict Multi-Tenant Isolation:
    // - Only `Role::SuperAdmin` may create/modify global flag definitions (`global_enabled`, `canary_percent`, or foreign `tenant_overrides`).
    // - `Role::TenantAdmin` may ONLY toggle `tenant_overrides[ctx.tenant_id]` on existing non-safety flags.
    let res = if ctx.has_role(Role::SuperAdmin) {
        store.upsert_rule(rule)
    } else {
        let foreign_override = rule
            .tenant_overrides
            .keys()
            .find(|k| k.as_str() != ctx.tenant_id.as_str());
        if let Some(target) = foreign_override {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error_code": "CROSS_TENANT_FLAG_MUTATION_FORBIDDEN",
                    "error": format!("TenantAdmin '{}' cannot modify feature flag override for sibling tenant '{}'", ctx.tenant_id, target),
                })),
            );
        }
        let Some(existing) = store.get_rule(&rule.key).cloned() else {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error_code": "GLOBAL_FLAG_MUTATION_REQUIRES_SUPERADMIN",
                    "error": format!("Creating global feature flag '{}' requires Role::SuperAdmin", rule.key),
                })),
            );
        };
        let requested_enabled = if let Some(&v) = rule.tenant_overrides.get(ctx.tenant_id.as_str()) {
            v
        } else if rule.tenant_overrides.is_empty() && rule.global_enabled != existing.global_enabled {
            // In enterprise mode, reject mutating global_enabled/canary_percent without explicit tenant_override
            if rt.deployment_mode != DeploymentMode::DesktopLocal {
                return (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "error_code": "GLOBAL_FLAG_MUTATION_REQUIRES_SUPERADMIN",
                        "error": "TenantAdmin cannot mutate global_enabled or canary_percent; supply tenant_overrides[own_tenant_id] instead",
                    })),
                );
            }
            rule.global_enabled
        } else if rule.tenant_overrides.is_empty() && rule.canary_percent != existing.canary_percent {
            if rt.deployment_mode != DeploymentMode::DesktopLocal {
                return (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "error_code": "GLOBAL_FLAG_MUTATION_REQUIRES_SUPERADMIN",
                        "error": "TenantAdmin cannot mutate canary_percent; supply tenant_overrides[own_tenant_id] instead",
                    })),
                );
            }
            rule.global_enabled
        } else {
            rule.global_enabled
        };
        store.set_tenant_override(&rule.key, &ctx.tenant_id, requested_enabled)
    };

    match res {
        Ok(()) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "UPDATED",
                "flags": store.list_for_tenant(&ctx.tenant_id),
            })),
        ),
        Err(e) => (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error_code": "SAFETY_CRITICAL_FLAG_FORBIDDEN",
                "error": e.to_string(),
            })),
        ),
    }
}

