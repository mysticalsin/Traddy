//! Enterprise identity & operability surface:
//!
//! - **OIDC JWKS** (`/.well-known/jwks.json`, `/api/v1/auth/jwks*`): kid-addressed Ed25519 key ring
//!   with zero-downtime rotation (ACTIVE -> RETIRING grace window -> RETIRED) and external IdP keys.
//! - **SCIM 2.0** (`/api/v1/scim/v2/Users|Groups`, RFC 7643/7644 subset): tenant-scoped provisioning;
//!   deactivation revokes every credential of the principal and kicks live WebSocket sessions.
//! - **Tenant directory** (`/api/v1/tenants`, `/api/v1/tenants/:id/lifecycle`): SuperAdmin-only
//!   cross-tenant listing and FSM-validated lifecycle transitions.
//! - **Trace spans** (`/api/v1/telemetry/traces`): bounded, tenant-filtered W3C traceparent spans
//!   recorded by the security middleware (no query strings, no bodies => no secret leakage).
//! - **Traddy Copilot** (`/api/v1/copilot/ask`): deterministic, read-only, `$0.00` evidence
//!   synthesizer. It NEVER executes orders, never calls an LLM, and applies DLP redaction.

use crate::enterprise::{EnterpriseContext, EnterpriseRuntime, TenantState};
use crate::{build_live_account_state, lock_state, resolve_canonical_twin_symbol};
use axum::{
    extract::{Path, Query, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use traddy_domain::{DeploymentMode, TenantId};
use traddy_governance::ProposalStatus;
use traddy_memory::{MemoryBank, RecallQuery};
use traddy_tenancy::{
    RequestContext, Role, ScimUserInput, TenancyError, TenantLifecycleState, SCIM_LIST_SCHEMA,
    SCIM_PATCH_SCHEMA,
};

pub const SCIM_BASE_PATH: &str = "/api/v1/scim/v2";
const SCIM_ERROR_SCHEMA: &str = "urn:ietf:params:scim:api:messages:2.0:Error";
const COPILOT_MAX_QUESTION_CHARS: usize = 2_000;

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

// ============================================================================
// Bounded tenant-scoped trace span collector
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TraceSpan {
    pub trace_id: String,
    pub span_id: String,
    pub tenant_id: String,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub duration_us: u64,
    pub started_at_ms: i64,
}

/// Lock-light ring buffer of the most recent HTTP spans (O(1) record, bounded memory).
pub struct TraceSpanCollector {
    inner: Mutex<VecDeque<TraceSpan>>,
    capacity: usize,
    total_recorded: AtomicU64,
}

impl TraceSpanCollector {
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.clamp(16, 65_536);
        Self {
            inner: Mutex::new(VecDeque::with_capacity(capacity)),
            capacity,
            total_recorded: AtomicU64::new(0),
        }
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn total_recorded(&self) -> u64 {
        self.total_recorded.load(Ordering::Relaxed)
    }

    /// Splits a W3C `traceparent` (`00-<trace32>-<span16>-<flags>`) into `(trace_id, span_id)`.
    pub fn split_traceparent(tp: &str) -> (String, String) {
        let mut it = tp.split('-');
        let _ver = it.next();
        let trace = it.next().unwrap_or_default().to_string();
        let span = it.next().unwrap_or_default().to_string();
        (trace, span)
    }

    pub fn record(&self, span: TraceSpan) {
        let mut q = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        if q.len() >= self.capacity {
            q.pop_front();
        }
        q.push_back(span);
        self.total_recorded.fetch_add(1, Ordering::Relaxed);
    }

    /// Newest-first spans strictly filtered to `tenant_id`.
    pub fn recent_for_tenant(&self, tenant_id: &TenantId, limit: usize) -> Vec<TraceSpan> {
        let q = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        q.iter()
            .rev()
            .filter(|s| s.tenant_id == tenant_id.as_str())
            .take(limit.clamp(1, 1_000))
            .cloned()
            .collect()
    }
}

impl Default for TraceSpanCollector {
    fn default() -> Self {
        Self::new(2_048)
    }
}

#[derive(Deserialize)]
pub struct TracesQuery {
    pub limit: Option<usize>,
}

pub async fn get_telemetry_traces(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    Query(q): Query<TracesQuery>,
) -> impl IntoResponse {
    let limit = q.limit.unwrap_or(200);
    let spans = rt.traces.recent_for_tenant(&ctx.tenant_id, limit);
    let mut durations: Vec<u64> = spans.iter().map(|s| s.duration_us).collect();
    durations.sort_unstable();
    let pct = |p: f64| -> u64 {
        if durations.is_empty() {
            return 0;
        }
        let idx = ((durations.len() as f64 - 1.0) * p).round() as usize;
        durations[idx.min(durations.len() - 1)]
    };
    let errors = spans.iter().filter(|s| s.status >= 500).count();
    Json(serde_json::json!({
        "tenant_id": ctx.tenant_id,
        "spans": spans,
        "returned": spans.len(),
        "capacity": rt.traces.capacity(),
        "total_recorded_all_tenants": rt.traces.total_recorded(),
        "p50_us": pct(0.50),
        "p95_us": pct(0.95),
        "p99_us": pct(0.99),
        "server_errors": errors,
    }))
}

// ============================================================================
// Shared helpers
// ============================================================================

fn append_audit(
    rt: &EnterpriseRuntime,
    st: &crate::SharedSupervisor,
    ctx: &RequestContext,
    event_type: &str,
    message: &str,
    payload: serde_json::Value,
    siem_severity: u8,
) {
    let ev = {
        let mut guard = lock_state(st);
        guard.audit.append_for_tenant(
            &ctx.tenant_id,
            now_ms(),
            &ctx.principal_id,
            event_type,
            message,
            &payload,
            &ctx.traceparent,
        )
    };
    if let Ok(event) = ev {
        let _ = rt.siem_outbox.enqueue(&event, siem_severity);
    }
}

fn json_error(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(serde_json::json!({ "error": msg.into() }))).into_response()
}

/// The JWKS key ring is process-global. In multi-tenant pooled SaaS only a SuperAdmin may rotate
/// it; single-tenant deployments (desktop / silo / on-prem) allow the tenant key administrator.
fn may_manage_global_jwks(rt: &EnterpriseRuntime, ctx: &RequestContext) -> bool {
    if ctx.has_role(Role::SuperAdmin) {
        return true;
    }
    rt.deployment_mode != DeploymentMode::SaasPooled && ctx.has_role(Role::TenantAdmin)
}

// ============================================================================
// OIDC JWKS
// ============================================================================

/// Public RFC 7517 JWKS document (ACTIVE + RETIRING keys only; never private material).
pub async fn get_public_jwks(State(rt): State<Arc<EnterpriseRuntime>>) -> Response {
    let doc = rt.auth.jwks().jwks_document(now_ms());
    let mut res = (StatusCode::OK, Json(doc)).into_response();
    res.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("public, max-age=300"),
    );
    res
}

pub async fn get_jwks_summary(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
) -> impl IntoResponse {
    Json(serde_json::json!({
        "tenant_id": ctx.tenant_id,
        "keys": rt.auth.jwks().summary(),
        "static_verifier_configured": rt.auth.has_jwt_verifier(),
        "jwks_uri": "/.well-known/jwks.json",
        "can_rotate": may_manage_global_jwks(&rt, &ctx),
    }))
}

#[derive(Deserialize)]
pub struct JwksRotateReq {
    pub grace_seconds: Option<i64>,
}

pub async fn post_jwks_rotate(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<JwksRotateReq>,
) -> Response {
    if !may_manage_global_jwks(&rt, &ctx) {
        return json_error(
            StatusCode::FORBIDDEN,
            "JWKS rotation in pooled SaaS requires SuperAdmin (key ring is shared across tenants)",
        );
    }
    let grace_ms = req.grace_seconds.unwrap_or(3_600).clamp(0, 30 * 86_400) * 1_000;
    match rt.auth.jwks().rotate(now_ms(), grace_ms) {
        Ok(kid) => {
            append_audit(
                &rt,
                &st,
                &ctx,
                "JWKS_ROTATED",
                &format!("Rotated JWKS signing key -> kid {kid} (grace {grace_ms}ms)"),
                serde_json::json!({ "kid": kid, "grace_ms": grace_ms }),
                8,
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "ROTATED",
                    "active_kid": kid,
                    "grace_ms": grace_ms,
                    "keys": rt.auth.jwks().summary(),
                })),
            )
                .into_response()
        }
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
pub struct JwksRegisterReq {
    pub kid: String,
    pub x: String,
}

pub async fn post_jwks_register_external(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<JwksRegisterReq>,
) -> Response {
    if !may_manage_global_jwks(&rt, &ctx) {
        return json_error(
            StatusCode::FORBIDDEN,
            "registering external IdP keys in pooled SaaS requires SuperAdmin",
        );
    }
    match rt.auth.jwks().register_external(&req.kid, &req.x, now_ms()) {
        Ok(info) => {
            append_audit(
                &rt,
                &st,
                &ctx,
                "JWKS_EXTERNAL_KEY_REGISTERED",
                &format!("Registered external IdP Ed25519 key kid {}", info.kid),
                serde_json::json!({ "kid": info.kid }),
                8,
            );
            (StatusCode::CREATED, Json(serde_json::json!({ "status": "REGISTERED", "key": info })))
                .into_response()
        }
        Err(e) => json_error(StatusCode::BAD_REQUEST, e.to_string()),
    }
}

// ============================================================================
// SCIM 2.0 (RFC 7643 / 7644 subset)
// ============================================================================

fn scim_response(status: StatusCode, body: serde_json::Value) -> Response {
    let mut res = (status, Json(body)).into_response();
    res.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/scim+json"),
    );
    res
}

fn scim_error(status: StatusCode, detail: impl Into<String>, scim_type: Option<&str>) -> Response {
    let mut body = serde_json::json!({
        "schemas": [SCIM_ERROR_SCHEMA],
        "status": status.as_u16().to_string(),
        "detail": detail.into(),
    });
    if let Some(t) = scim_type {
        body["scimType"] = serde_json::Value::String(t.to_string());
    }
    scim_response(status, body)
}

fn scim_error_from(e: TenancyError) -> Response {
    let msg = e.to_string();
    match e {
        TenancyError::AuthFailed(ref m) if m.contains("uniqueness") || m.contains("already") => {
            scim_error(StatusCode::CONFLICT, msg, Some("uniqueness"))
        }
        TenancyError::AuthFailed(ref m) if m.contains("not found") => {
            scim_error(StatusCode::NOT_FOUND, msg, None)
        }
        TenancyError::AuthFailed(_) => scim_error(StatusCode::BAD_REQUEST, msg, Some("invalidValue")),
        _ => scim_error(StatusCode::INTERNAL_SERVER_ERROR, msg, None),
    }
}

fn str_field<'a>(v: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(|x| x.as_str())
}

fn primary_email(v: &serde_json::Value) -> Option<String> {
    let emails = v.get("emails")?.as_array()?;
    emails
        .iter()
        .find(|e| e.get("primary").and_then(|p| p.as_bool()).unwrap_or(false))
        .or_else(|| emails.first())
        .and_then(|e| e.get("value"))
        .and_then(|x| x.as_str())
        .map(str::to_string)
}

/// Parses `userName eq "alice"` (case-insensitive attribute and operator).
pub fn parse_scim_username_filter(filter: &str) -> Option<String> {
    let f = filter.trim();
    let lower = f.to_ascii_lowercase();
    let rest_idx = lower.strip_prefix("username")?.trim_start();
    let rest_idx = rest_idx.strip_prefix("eq")?;
    let offset = f.len() - rest_idx.len();
    let val = f[offset..].trim();
    let val = val.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(val);
    if val.is_empty() {
        None
    } else {
        Some(val.to_string())
    }
}

#[derive(Deserialize)]
pub struct ScimListQuery {
    pub filter: Option<String>,
    #[serde(rename = "startIndex")]
    pub start_index: Option<usize>,
    pub count: Option<usize>,
}

pub async fn scim_list_users(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    Query(q): Query<ScimListQuery>,
) -> Response {
    let user_name_eq = match q.filter.as_deref() {
        None => None,
        Some(f) => match parse_scim_username_filter(f) {
            Some(u) => Some(u),
            None => {
                return scim_error(
                    StatusCode::BAD_REQUEST,
                    "only `userName eq \"value\"` filters are supported",
                    Some("invalidFilter"),
                )
            }
        },
    };
    let start = q.start_index.unwrap_or(1).max(1);
    let count = q.count.unwrap_or(100).clamp(0, 500);
    match rt
        .auth
        .scim_list_users(&ctx.tenant_id, user_name_eq.as_deref(), start, count)
    {
        Ok((total, users)) => scim_response(
            StatusCode::OK,
            serde_json::json!({
                "schemas": [SCIM_LIST_SCHEMA],
                "totalResults": total,
                "startIndex": start,
                "itemsPerPage": users.len(),
                "Resources": users.iter().map(|u| u.to_scim_json(SCIM_BASE_PATH)).collect::<Vec<_>>(),
            }),
        ),
        Err(e) => scim_error_from(e),
    }
}

pub async fn scim_create_user(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let input = ScimUserInput {
        user_name: str_field(&body, "userName").unwrap_or_default().to_string(),
        display_name: str_field(&body, "displayName").map(str::to_string),
        email: primary_email(&body),
        external_id: str_field(&body, "externalId").map(str::to_string),
        active: body.get("active").and_then(|a| a.as_bool()),
    };
    match rt.auth.scim_create_user(&ctx.tenant_id, &input, now_ms()) {
        Ok(user) => {
            append_audit(
                &rt,
                &st,
                &ctx,
                "SCIM_USER_PROVISIONED",
                &format!("SCIM provisioned user {} ({})", user.user_name, user.id),
                serde_json::json!({ "user_id": user.id, "user_name": user.user_name, "active": user.active }),
                6,
            );
            scim_response(StatusCode::CREATED, user.to_scim_json(SCIM_BASE_PATH))
        }
        Err(e) => scim_error_from(e),
    }
}

pub async fn scim_get_user(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    Path(id): Path<String>,
) -> Response {
    match rt.auth.scim_get_user(&ctx.tenant_id, &id) {
        Ok(Some(u)) => scim_response(StatusCode::OK, u.to_scim_json(SCIM_BASE_PATH)),
        Ok(None) => scim_error(StatusCode::NOT_FOUND, format!("User {id} not found"), None),
        Err(e) => scim_error_from(e),
    }
}

/// `(display_name, email, active)` changes extracted from a SCIM user PatchOp.
type UserPatch = (Option<String>, Option<String>, Option<bool>);

/// Extracts `(display_name, email, active)` from a SCIM PatchOp (`replace`/`add` ops).
fn parse_user_patch(body: &serde_json::Value) -> Result<UserPatch, String> {
    let schemas_ok = body
        .get("schemas")
        .and_then(|s| s.as_array())
        .map(|a| a.iter().any(|x| x.as_str() == Some(SCIM_PATCH_SCHEMA)))
        .unwrap_or(false);
    if !schemas_ok {
        return Err("PATCH body must declare the SCIM PatchOp schema".into());
    }
    let ops = body
        .get("Operations")
        .and_then(|o| o.as_array())
        .ok_or_else(|| "PatchOp requires an `Operations` array".to_string())?;
    let (mut display, mut email, mut active) = (None, None, None);
    let as_bool = |v: &serde_json::Value| -> Option<bool> {
        v.as_bool().or_else(|| match v.as_str().map(|s| s.to_ascii_lowercase()) {
            Some(ref s) if s == "true" => Some(true),
            Some(ref s) if s == "false" => Some(false),
            _ => None,
        })
    };
    for op in ops {
        let kind = op.get("op").and_then(|o| o.as_str()).unwrap_or("").to_ascii_lowercase();
        if kind != "replace" && kind != "add" {
            return Err(format!("unsupported user PatchOp op '{kind}'"));
        }
        let value = op.get("value").cloned().unwrap_or(serde_json::Value::Null);
        match op.get("path").and_then(|p| p.as_str()) {
            Some(p) if p.eq_ignore_ascii_case("active") => active = as_bool(&value),
            Some(p) if p.eq_ignore_ascii_case("displayName") => display = value.as_str().map(str::to_string),
            Some(p) if p.to_ascii_lowercase().starts_with("emails") => {
                email = value
                    .as_str()
                    .map(str::to_string)
                    .or_else(|| primary_email(&serde_json::json!({ "emails": value })));
            }
            Some(other) => return Err(format!("unsupported PatchOp path '{other}'")),
            None => {
                if let Some(a) = value.get("active") {
                    active = as_bool(a);
                }
                if let Some(d) = value.get("displayName").and_then(|d| d.as_str()) {
                    display = Some(d.to_string());
                }
                if let Some(e) = primary_email(&value) {
                    email = Some(e);
                }
            }
        }
    }
    Ok((display, email, active))
}

pub async fn scim_patch_user(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let (display, email, active) = match parse_user_patch(&body) {
        Ok(v) => v,
        Err(msg) => return scim_error(StatusCode::BAD_REQUEST, msg, Some("invalidSyntax")),
    };
    match rt.auth.scim_update_user(
        &ctx.tenant_id,
        &id,
        display.as_deref(),
        email.as_deref(),
        active,
        now_ms(),
    ) {
        Ok(out) => {
            let deactivated = active == Some(false);
            append_audit(
                &rt,
                &st,
                &ctx,
                if deactivated { "SCIM_USER_DEACTIVATED" } else { "SCIM_USER_UPDATED" },
                &format!(
                    "SCIM {} user {} (revoked {} API key(s))",
                    if deactivated { "deactivated" } else { "updated" },
                    out.user.user_name,
                    out.revoked_api_keys
                ),
                serde_json::json!({
                    "user_id": out.user.id,
                    "active": out.user.active,
                    "revoked_api_keys": out.revoked_api_keys,
                    "revocation_epoch": out.revocation_epoch,
                }),
                if deactivated { 9 } else { 5 },
            );
            scim_response(StatusCode::OK, out.user.to_scim_json(SCIM_BASE_PATH))
        }
        Err(e) => scim_error_from(e),
    }
}

pub async fn scim_delete_user(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Path(id): Path<String>,
) -> Response {
    match rt.auth.scim_delete_user(&ctx.tenant_id, &id, now_ms()) {
        Ok(out) => {
            append_audit(
                &rt,
                &st,
                &ctx,
                "SCIM_USER_DEPROVISIONED",
                &format!(
                    "SCIM deprovisioned user {} (revoked {} API key(s))",
                    out.user.user_name, out.revoked_api_keys
                ),
                serde_json::json!({
                    "user_id": out.user.id,
                    "revoked_api_keys": out.revoked_api_keys,
                    "revocation_epoch": out.revocation_epoch,
                }),
                9,
            );
            StatusCode::NO_CONTENT.into_response()
        }
        Err(e) => scim_error_from(e),
    }
}

pub async fn scim_list_groups(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
) -> Response {
    match rt.auth.scim_list_groups(&ctx.tenant_id) {
        Ok(groups) => scim_response(
            StatusCode::OK,
            serde_json::json!({
                "schemas": [SCIM_LIST_SCHEMA],
                "totalResults": groups.len(),
                "startIndex": 1,
                "itemsPerPage": groups.len(),
                "Resources": groups.iter().map(|g| g.to_scim_json(SCIM_BASE_PATH)).collect::<Vec<_>>(),
            }),
        ),
        Err(e) => scim_error_from(e),
    }
}

fn member_values(v: &serde_json::Value) -> Vec<String> {
    match v {
        serde_json::Value::Array(items) => items
            .iter()
            .filter_map(|m| m.get("value").and_then(|x| x.as_str()).or_else(|| m.as_str()))
            .map(str::to_string)
            .collect(),
        serde_json::Value::Object(_) => v
            .get("value")
            .and_then(|x| x.as_str())
            .map(|s| vec![s.to_string()])
            .unwrap_or_default(),
        serde_json::Value::String(s) => vec![s.clone()],
        _ => Vec::new(),
    }
}

pub async fn scim_create_group(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let name = str_field(&body, "displayName").unwrap_or_default();
    let now = now_ms();
    let group = match rt.auth.scim_create_group(&ctx.tenant_id, name, now) {
        Ok(g) => g,
        Err(e) => return scim_error_from(e),
    };
    let initial = body.get("members").map(member_values).unwrap_or_default();
    let group = if initial.is_empty() {
        group
    } else {
        match rt
            .auth
            .scim_patch_group_members(&ctx.tenant_id, &group.id, &initial, &[], now)
        {
            Ok(g) => g,
            Err(e) => return scim_error_from(e),
        }
    };
    append_audit(
        &rt,
        &st,
        &ctx,
        "SCIM_GROUP_PROVISIONED",
        &format!("SCIM provisioned group {} ({} members)", group.display_name, group.members.len()),
        serde_json::json!({ "group_id": group.id, "members": group.members.len(), "role": group.role }),
        6,
    );
    scim_response(StatusCode::CREATED, group.to_scim_json(SCIM_BASE_PATH))
}

pub async fn scim_get_group(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    Path(id): Path<String>,
) -> Response {
    match rt.auth.scim_get_group(&ctx.tenant_id, &id) {
        Ok(Some(g)) => scim_response(StatusCode::OK, g.to_scim_json(SCIM_BASE_PATH)),
        Ok(None) => scim_error(StatusCode::NOT_FOUND, format!("Group {id} not found"), None),
        Err(e) => scim_error_from(e),
    }
}

/// Parses group PatchOp member `add` / `remove` operations (incl. `members[value eq "id"]`).
fn parse_group_patch(body: &serde_json::Value) -> Result<(Vec<String>, Vec<String>), String> {
    let ops = body
        .get("Operations")
        .and_then(|o| o.as_array())
        .ok_or_else(|| "PatchOp requires an `Operations` array".to_string())?;
    let (mut add, mut remove) = (Vec::new(), Vec::new());
    for op in ops {
        let kind = op.get("op").and_then(|o| o.as_str()).unwrap_or("").to_ascii_lowercase();
        let path = op.get("path").and_then(|p| p.as_str()).unwrap_or("members");
        let value = op.get("value").cloned().unwrap_or(serde_json::Value::Null);
        let filtered_id = path
            .split_once("[value eq ")
            .and_then(|(_, rest)| rest.strip_suffix(']'))
            .map(|v| v.trim().trim_matches('"').to_string());
        if !path.to_ascii_lowercase().starts_with("members") {
            return Err(format!("unsupported group PatchOp path '{path}'"));
        }
        match kind.as_str() {
            "add" => add.extend(member_values(&value)),
            "remove" => {
                if let Some(id) = filtered_id {
                    remove.push(id);
                } else {
                    remove.extend(member_values(&value));
                }
            }
            other => return Err(format!("unsupported group PatchOp op '{other}'")),
        }
    }
    Ok((add, remove))
}

pub async fn scim_patch_group(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Path(id): Path<String>,
    Json(body): Json<serde_json::Value>,
) -> Response {
    let (add, remove) = match parse_group_patch(&body) {
        Ok(v) => v,
        Err(msg) => return scim_error(StatusCode::BAD_REQUEST, msg, Some("invalidSyntax")),
    };
    match rt
        .auth
        .scim_patch_group_members(&ctx.tenant_id, &id, &add, &remove, now_ms())
    {
        Ok(group) => {
            append_audit(
                &rt,
                &st,
                &ctx,
                "SCIM_GROUP_MEMBERSHIP_CHANGED",
                &format!(
                    "SCIM group {}: +{} / -{} members",
                    group.display_name,
                    add.len(),
                    remove.len()
                ),
                serde_json::json!({ "group_id": group.id, "added": add, "removed": remove }),
                6,
            );
            scim_response(StatusCode::OK, group.to_scim_json(SCIM_BASE_PATH))
        }
        Err(e) => scim_error_from(e),
    }
}

pub async fn scim_delete_group(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Path(id): Path<String>,
) -> Response {
    match rt.auth.scim_delete_group(&ctx.tenant_id, &id) {
        Ok(true) => {
            append_audit(
                &rt,
                &st,
                &ctx,
                "SCIM_GROUP_DEPROVISIONED",
                &format!("SCIM deprovisioned group {id}"),
                serde_json::json!({ "group_id": id }),
                6,
            );
            StatusCode::NO_CONTENT.into_response()
        }
        Ok(false) => scim_error(StatusCode::NOT_FOUND, format!("Group {id} not found"), None),
        Err(e) => scim_error_from(e),
    }
}

// ============================================================================
// Tenant directory
// ============================================================================

pub async fn get_tenants(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
) -> Response {
    let is_super = ctx.has_role(Role::SuperAdmin);
    let rows = if is_super {
        rt.tenant_directory.list_tenants(1_000)
    } else {
        rt.tenant_directory
            .get(&ctx.tenant_id)
            .map(|r| r.into_iter().collect())
    };
    match rows {
        Ok(tenants) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "scope": if is_super { "ALL_TENANTS" } else { "OWN_TENANT" },
                "deployment_mode": rt.deployment_mode,
                "count": tenants.len(),
                "tenants": tenants,
            })),
        )
            .into_response(),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

#[derive(Deserialize)]
pub struct LifecycleReq {
    pub state: String,
}

pub async fn patch_tenant_lifecycle(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Path(target): Path<String>,
    Json(req): Json<LifecycleReq>,
) -> Response {
    if !ctx.has_role(Role::SuperAdmin) {
        return json_error(StatusCode::FORBIDDEN, "tenant lifecycle changes require SuperAdmin");
    }
    let Ok(target_tid) = TenantId::new(&target) else {
        return json_error(StatusCode::BAD_REQUEST, "invalid tenant id");
    };
    if target_tid == ctx.tenant_id {
        return json_error(
            StatusCode::CONFLICT,
            "refusing to change the lifecycle of the caller's own tenant (self-lockout guard)",
        );
    }
    let Some(next) = TenantLifecycleState::parse_str(&req.state.trim().to_ascii_uppercase()) else {
        return json_error(StatusCode::BAD_REQUEST, format!("unknown lifecycle state '{}'", req.state));
    };
    match rt.tenant_directory.transition_state(&target_tid, next, now_ms()) {
        Ok(rec) => {
            append_audit(
                &rt,
                &st,
                &ctx,
                "TENANT_LIFECYCLE_TRANSITION",
                &format!("Tenant {} -> {}", target_tid, next.as_str()),
                serde_json::json!({ "target_tenant": target_tid, "state": next.as_str() }),
                9,
            );
            (StatusCode::OK, Json(serde_json::json!({ "status": "TRANSITIONED", "tenant": rec })))
                .into_response()
        }
        Err(TenancyError::InvalidLifecycleTransition { from, to }) => json_error(
            StatusCode::CONFLICT,
            format!("invalid lifecycle transition {from} -> {to}"),
        ),
        Err(TenancyError::TenantNotFound(t)) => json_error(StatusCode::NOT_FOUND, format!("tenant {t} not found")),
        Err(e) => json_error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

// ============================================================================
// Deterministic Traddy Copilot (read-only, $0.00, DLP-redacted)
// ============================================================================

/// Result of DLP sanitization applied to every Copilot question before any processing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedQuestion {
    pub text: String,
    pub redactions: usize,
    pub truncated: bool,
}

fn looks_like_jwt(word: &str) -> bool {
    let w = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '-' && c != '_' && c != '.');
    w.starts_with("eyJ") && w.matches('.').count() == 2 && w.len() >= 20
}

fn looks_like_secret(word: &str) -> bool {
    if word.contains("trd_") || looks_like_jwt(word) {
        return true;
    }
    let core: String = word.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    // Long opaque hex / base64-ish blobs (keys, digests, bearer secrets)
    let hex_run = core.len() >= 32 && core.chars().all(|c| c.is_ascii_hexdigit());
    let lower = word.to_ascii_lowercase();
    hex_run || lower.starts_with("bearer:") || lower.starts_with("sk-") && core.len() >= 20
}

/// DLP: strip control characters, cap length, redact credential-shaped tokens.
pub fn sanitize_copilot_question(raw: &str) -> SanitizedQuestion {
    let cleaned: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    let truncated = cleaned.chars().count() > COPILOT_MAX_QUESTION_CHARS;
    let capped: String = cleaned.chars().take(COPILOT_MAX_QUESTION_CHARS).collect();
    let mut redactions = 0usize;
    let words: Vec<String> = capped
        .split_whitespace()
        .map(|w| {
            if looks_like_secret(w) {
                redactions += 1;
                "[REDACTED]".to_string()
            } else {
                w.to_string()
            }
        })
        .collect();
    SanitizedQuestion {
        text: words.join(" "),
        redactions,
        truncated,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CopilotIntent {
    MarketState,
    Risk,
    Research,
    Governance,
    Memory,
}

pub fn classify_copilot_intents(q: &str) -> Vec<CopilotIntent> {
    let l = q.to_ascii_lowercase();
    let has = |keys: &[&str]| keys.iter().any(|k| l.contains(k));
    let mut out = vec![CopilotIntent::MarketState];
    if has(&["risk", "drawdown", "kill", "loss", "exposure", "position", "funded", "cash"]) {
        out.push(CopilotIntent::Risk);
    }
    if has(&["backtest", "dsr", "pbo", "overfit", "sharpe", "walk-forward", "walk forward", "research"]) {
        out.push(CopilotIntent::Research);
    }
    if has(&["governance", "approval", "approve", "four-eyes", "four eyes", "proposal", "maker", "checker"]) {
        out.push(CopilotIntent::Governance);
    }
    if has(&["memory", "similar", "history", "before", "lesson", "journal", "recall"]) {
        out.push(CopilotIntent::Memory);
    }
    if out.len() == 1 {
        out.push(CopilotIntent::Risk);
    }
    out
}

#[derive(Deserialize)]
pub struct CopilotAskReq {
    pub question: String,
    pub symbol: Option<String>,
}

pub async fn post_copilot_ask(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<CopilotAskReq>,
) -> Response {
    let sq = sanitize_copilot_question(&req.question);
    if sq.text.trim().is_empty() {
        return json_error(StatusCode::BAD_REQUEST, "question must contain printable text");
    }
    let intents = classify_copilot_intents(&sq.text);
    let question_sha256 = hex::encode(Sha256::digest(sq.text.as_bytes()));

    let pending = rt
        .maker_checker
        .list_for_tenant(&ctx.tenant_id, Some(ProposalStatus::PendingApproval), 50)
        .unwrap_or_default();

    let (cards, provenance, md) = {
        let guard = lock_state(&st);
        let sym = match resolve_canonical_twin_symbol(&guard, req.symbol.as_deref()) {
            Ok(s) => s,
            Err(err) => return err.into_response(),
        };
        let pipe = guard.evaluate_current_pipeline(&sym);
        let snap = &pipe.snapshot;
        let clock = guard.twins.get(&sym).map(|t| t.virtual_clock_ms).unwrap_or(0);
        let mut cards: Vec<serde_json::Value> = Vec::new();
        let mut provenance: Vec<serde_json::Value> = Vec::new();
        let mut md: Vec<String> = Vec::new();

        // Market state (always)
        let posture = serde_json::to_value(snap.confluence.posture).unwrap_or_default();
        let posture_str = posture.as_str().unwrap_or("UNKNOWN").to_string();
        let micro = snap.microstructure.as_ref().map(|m| serde_json::to_value(m).unwrap_or_default());
        cards.push(serde_json::json!({
            "kind": "market_state",
            "symbol": sym,
            "last_price": snap.last_price,
            "session": snap.session,
            "htf_bias": snap.htf_bias,
            "wave_state": snap.wave_state,
            "posture": posture,
            "diagnostic_score": snap.confluence.diagnostic_score,
            "diagnostic_score_is_probability": false,
            "independent_supporting_groups": snap.confluence.independent_supporting_groups,
            "abstention_reasons": snap.confluence.abstention_reasons.iter().take(4).collect::<Vec<_>>(),
            "contrary_evidence": snap.confluence.contrary_evidence.iter().take(4).collect::<Vec<_>>(),
            "is_synthetic": snap.is_synthetic,
            "data_quality_ok": snap.data_quality_ok,
            "microstructure": micro,
            "microstructure_label": "RESEARCH_HYPOTHESIS",
        }));
        provenance.push(serde_json::json!({
            "source": "SupervisorEngine::evaluate_current_pipeline",
            "snapshot_id": snap.snapshot_id,
            "virtual_clock_ms": clock,
            "data_source": snap.source,
        }));
        md.push(format!(
            "**{sym}** at `{}` — posture **{}**, diagnostic score {:.2} (not a probability), {} independent supporting group(s). Data: {}{}.",
            snap.last_price,
            posture_str,
            snap.confluence.diagnostic_score,
            snap.confluence.independent_supporting_groups,
            if snap.is_synthetic { "SYNTHETIC" } else { "REAL OHLCV" },
            if snap.data_quality_ok { "" } else { " (data-quality gate FAILED)" },
        ));
        if let Some(first) = snap.confluence.abstention_reasons.first() {
            md.push(format!("Primary abstention reason: {first}."));
        }

        if intents.contains(&CopilotIntent::Risk) {
            let metrics = guard.paper_broker.account_metrics_for(&guard.active_account_id);
            let positions = guard.paper_broker.list_positions();
            let acc = build_live_account_state(&guard, &guard.active_account_id, clock);
            let health = guard
                .funded_accounts
                .get(&guard.active_account_id)
                .map(|pol| traddy_risk::evaluate_funded_account_health(&acc, pol));
            cards.push(serde_json::json!({
                "kind": "risk",
                "account_id": guard.active_account_id,
                "kill_switch_engaged": guard.kill_switch_engaged,
                "execution_mode": "PAPER_ONLY",
                "cash_usd": metrics.cash_usd,
                "realized_pnl_usd": metrics.realized_pnl_usd,
                "daily_realized_pnl_usd": metrics.daily_realized_pnl_usd,
                "open_positions": positions.len(),
                "funded_health": health.as_ref().map(|h| serde_json::to_value(h).unwrap_or_default()),
            }));
            provenance.push(serde_json::json!({ "source": "PaperBroker + FundedAccountRegistry", "account_id": guard.active_account_id }));
            md.push(format!(
                "Risk: kill switch **{}**, paper cash {} USD, realized P&L {} USD, {} open position(s). Execution is PAPER ONLY.",
                if guard.kill_switch_engaged { "ENGAGED" } else { "off" },
                metrics.cash_usd,
                metrics.realized_pnl_usd,
                positions.len()
            ));
        }

        if intents.contains(&CopilotIntent::Research) {
            cards.push(serde_json::json!({
                "kind": "research_validation",
                "status": "RUN_IN_BACKTEST_WORKSPACE",
                "methodology": [
                    "Nested walk-forward with purged/embargoed folds",
                    "Deflated Sharpe Ratio (trials = all evaluated candidates)",
                    "CSCV Probability of Backtest Overfitting (S=8 partitions)",
                    "Monte Carlo equity cones (p5/p25/p50/p75/p95)",
                ],
                "note": "The Copilot does not fabricate backtest statistics; it only reports values computed by the replay engine.",
            }));
            md.push("Research: DSR / PBO / walk-forward stability are computed by the replay engine in the Backtest workspace; the Copilot will not invent them.".into());
        }

        if intents.contains(&CopilotIntent::Governance) {
            cards.push(serde_json::json!({
                "kind": "governance",
                "pending_four_eyes": pending.len(),
                "pending": pending.iter().take(5).map(|p| serde_json::json!({
                    "proposal_id": p.proposal_id,
                    "action_kind": p.action_kind,
                    "target_resource": p.target_resource,
                    "maker_sub": p.maker_sub,
                    "expires_at_ms": p.expires_at_ms,
                })).collect::<Vec<_>>(),
            }));
            provenance.push(serde_json::json!({ "source": "MakerCheckerStore", "status_filter": "PENDING_APPROVAL" }));
            md.push(format!("Governance: {} Four-Eyes proposal(s) awaiting an independent checker.", pending.len()));
        }

        if intents.contains(&CopilotIntent::Memory) {
            let hits = guard.memory.recall(&RecallQuery {
                text: sq.text.clone(),
                banks: vec![
                    MemoryBank::ApprovedRules,
                    MemoryBank::WaveExamples,
                    MemoryBank::Counterexamples,
                    MemoryBank::PaperTrades,
                    MemoryBank::RejectedSetups,
                    MemoryBank::ResearchHypotheses,
                ],
                instrument: Some(sym.clone()),
                timeframe: None,
                regime: None,
                as_of_ms: clock,
                top_k: 3,
            });
            cards.push(serde_json::json!({
                "kind": "memory",
                "as_of_ms": clock,
                "hits": hits.iter().map(|h| serde_json::json!({
                    "id": h.record.id,
                    "bank": h.record.bank,
                    "score": (h.combined_score * 1000.0).round() / 1000.0,
                    "excerpt": h.record.content.chars().take(220).collect::<String>(),
                    "comparability": h.comparability_reason,
                })).collect::<Vec<_>>(),
            }));
            provenance.push(serde_json::json!({ "source": "HindsightMemory::recall", "as_of_ms": clock, "temporal_cutoff": "STRICT" }));
            md.push(format!("Memory: {} comparable record(s) available as of the replay clock (no future leakage).", hits.len()));
        }

        let live_summary = crate::live_intel::build_live_intel_summary(&guard);
        cards.push(serde_json::json!({
            "kind": "live_intel_summary",
            "summary": live_summary,
        }));

        let head = guard.audit.head_state();
        provenance.push(serde_json::json!({
            "source": "AuditLedger",
            "head_hash": head.head_hash,
            "verified": head.last_verified_ok,
        }));
        (cards, provenance, md)
    };

    append_audit(
        &rt,
        &st,
        &ctx,
        "COPILOT_QUERY",
        &format!("Copilot answered {} intent(s); {} redaction(s)", intents.len(), sq.redactions),
        serde_json::json!({
            "question_sha256": question_sha256,
            "intents": intents,
            "redactions": sq.redactions,
            "truncated": sq.truncated,
        }),
        3,
    );

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "answer_markdown": md.join("\n\n"),
            "cards": cards,
            "intents": intents,
            "provenance": provenance,
            "engine": "DETERMINISTIC_EVIDENCE_V1",
            "llm_cost_usd": "0.00",
            "executes_orders": false,
            "dlp": {
                "redactions": sq.redactions,
                "truncated": sq.truncated,
                "max_chars": COPILOT_MAX_QUESTION_CHARS,
                "question_sha256": question_sha256,
            },
            "disclaimer": "Research decision-support only. Not investment advice. No orders are placed.",
        })),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dlp_redacts_api_keys_jwts_and_control_chars() {
        let q = "why\u{0007} is risk high? my key trd_bank_a_ABCDEF and token eyJhbGciOi.eyJzdWIiOiJ4In0.c2lnbmF0dXJl";
        let s = sanitize_copilot_question(q);
        assert_eq!(s.redactions, 2, "{s:?}");
        assert!(!s.text.contains("trd_"));
        assert!(!s.text.contains("eyJ"));
        assert!(!s.text.chars().any(|c| c.is_control()));
    }

    #[test]
    fn dlp_caps_length() {
        let long = "a ".repeat(5_000);
        let s = sanitize_copilot_question(&long);
        assert!(s.truncated);
        assert!(s.text.chars().count() <= COPILOT_MAX_QUESTION_CHARS);
    }

    #[test]
    fn scim_filter_parser() {
        assert_eq!(parse_scim_username_filter("userName eq \"alice\""), Some("alice".into()));
        assert_eq!(parse_scim_username_filter("USERNAME EQ bob"), Some("bob".into()));
        assert_eq!(parse_scim_username_filter("displayName eq \"x\""), None);
    }

    #[test]
    fn trace_collector_is_bounded_and_tenant_filtered() {
        let c = TraceSpanCollector::new(16);
        for i in 0..40u16 {
            c.record(TraceSpan {
                trace_id: format!("{i:032x}"),
                span_id: format!("{i:016x}"),
                tenant_id: if i % 2 == 0 { "bank_a".into() } else { "bank_b".into() },
                method: "GET".into(),
                path: "/api/overview".into(),
                status: 200,
                duration_us: u64::from(i),
                started_at_ms: i64::from(i),
            });
        }
        assert_eq!(c.total_recorded(), 40);
        let a = TenantId::new("bank_a").expect("tid");
        let spans = c.recent_for_tenant(&a, 100);
        assert_eq!(spans.len(), 8);
        assert!(spans.iter().all(|s| s.tenant_id == "bank_a"));
        assert_eq!(spans[0].started_at_ms, 38, "newest first");
    }

    #[test]
    fn traceparent_split() {
        let (t, s) = TraceSpanCollector::split_traceparent("00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01");
        assert_eq!(t, "0af7651916cd43dd8448eb211c80319c");
        assert_eq!(s, "b7ad6b7169203331");
    }

    #[test]
    fn intents_always_include_market_state() {
        let i = classify_copilot_intents("what is the overfit risk of this backtest?");
        assert_eq!(i[0], CopilotIntent::MarketState);
        assert!(i.contains(&CopilotIntent::Research));
        assert!(i.contains(&CopilotIntent::Risk));
    }

    #[test]
    fn user_patch_parses_okta_and_azure_shapes() {
        let okta = serde_json::json!({"schemas":[SCIM_PATCH_SCHEMA],"Operations":[{"op":"replace","value":{"active":false}}]});
        assert_eq!(parse_user_patch(&okta).expect("okta").2, Some(false));
        let azure = serde_json::json!({"schemas":[SCIM_PATCH_SCHEMA],"Operations":[{"op":"Replace","path":"active","value":"False"}]});
        assert_eq!(parse_user_patch(&azure).expect("azure").2, Some(false));
        let bad = serde_json::json!({"Operations":[]});
        assert!(parse_user_patch(&bad).is_err());
    }

    #[test]
    fn group_patch_parses_filtered_remove() {
        let body = serde_json::json!({"schemas":[SCIM_PATCH_SCHEMA],"Operations":[
            {"op":"add","path":"members","value":[{"value":"u1"},{"value":"u2"}]},
            {"op":"remove","path":"members[value eq \"u3\"]"}
        ]});
        let (add, remove) = parse_group_patch(&body).expect("parse");
        assert_eq!(add, vec!["u1".to_string(), "u2".to_string()]);
        assert_eq!(remove, vec!["u3".to_string()]);
    }
}
