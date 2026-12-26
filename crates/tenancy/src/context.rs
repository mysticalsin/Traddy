//! Server-derived request context, roles, and W3C `traceparent` correlation.

use serde::{Deserialize, Serialize};
use traddy_domain::TenantId;
use uuid::Uuid;

/// Institutional RBAC roles. Roles are ALWAYS derived server-side from verified tokens/keys,
/// never from client-supplied headers or JSON body fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Viewer,
    Trader,
    RiskOfficer,
    ComplianceAuditor,
    TenantAdmin,
    SuperAdmin,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Viewer => "viewer",
            Role::Trader => "trader",
            Role::RiskOfficer => "risk_officer",
            Role::ComplianceAuditor => "compliance_auditor",
            Role::TenantAdmin => "tenant_admin",
            Role::SuperAdmin => "super_admin",
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "viewer" | "readonly" | "read_only" => Some(Role::Viewer),
            "trader" => Some(Role::Trader),
            "risk_officer" | "risk" => Some(Role::RiskOfficer),
            "compliance_auditor" | "auditor" | "compliance" => Some(Role::ComplianceAuditor),
            "tenant_admin" | "admin" => Some(Role::TenantAdmin),
            "super_admin" | "superadmin" => Some(Role::SuperAdmin),
            _ => None,
        }
    }
}

/// How the caller's identity was cryptographically established.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthMethod {
    LocalDesktopLoopback,
    TenantJwtHs256,
    TenantJwtEd25519,
    ScopedApiKey,
    WsSingleUseTicket,
    MtlsProxyHeader,
}

/// Verified server-side identity & tenant boundary attached to every authenticated operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequestContext {
    pub tenant_id: TenantId,
    pub principal_id: String,
    pub roles: Vec<Role>,
    pub auth_method: AuthMethod,
    pub traceparent: String,
    pub request_id: String,
    pub issued_at_ms: i64,
    pub token_id: Option<String>,
}

impl RequestContext {
    pub fn has_role(&self, role: Role) -> bool {
        self.roles.contains(&role)
    }

    pub fn has_any_role(&self, allowed: &[Role]) -> bool {
        self.roles.iter().any(|r| allowed.contains(r))
    }

    /// Creates a loopback-only local desktop context (strictly forbidden outside `DesktopLocal` loopback).
    pub fn desktop_local(now_ms: i64, traceparent: Option<&str>) -> Self {
        Self {
            tenant_id: TenantId::default_local(),
            principal_id: "local-desktop-operator".to_string(),
            roles: vec![Role::TenantAdmin, Role::Trader, Role::RiskOfficer],
            auth_method: AuthMethod::LocalDesktopLoopback,
            traceparent: normalize_or_generate_traceparent(traceparent),
            request_id: Uuid::new_v4().to_string(),
            issued_at_ms: now_ms,
            token_id: None,
        }
    }

    /// Helper for creating an authenticated context with explicit server-verified fields.
    pub fn verified(
        tenant_id: TenantId,
        principal_id: impl Into<String>,
        roles: Vec<Role>,
        auth_method: AuthMethod,
        traceparent: Option<&str>,
        now_ms: i64,
        token_id: Option<String>,
    ) -> Self {
        Self {
            tenant_id,
            principal_id: principal_id.into(),
            roles,
            auth_method,
            traceparent: normalize_or_generate_traceparent(traceparent),
            request_id: Uuid::new_v4().to_string(),
            issued_at_ms: now_ms,
            token_id,
        }
    }
}

/// Validates a W3C Trace Context `traceparent` header (`00-<32hex>-<16hex>-<2hex>`).
/// If missing or malformed, generates a fresh valid W3C `traceparent`.
pub fn normalize_or_generate_traceparent(header: Option<&str>) -> String {
    if let Some(raw) = header {
        let trimmed = raw.trim();
        if is_valid_traceparent(trimmed) {
            return trimmed.to_ascii_lowercase();
        }
    }
    let trace_id = Uuid::new_v4().simple().to_string(); // 32 hex chars
    let span_uuid = Uuid::new_v4().simple().to_string();
    let span_id = &span_uuid[0..16]; // 16 hex chars
    format!("00-{trace_id}-{span_id}-01")
}

pub fn is_valid_traceparent(s: &str) -> bool {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() != 4 {
        return false;
    }
    let (ver, trace_id, span_id, flags) = (parts[0], parts[1], parts[2], parts[3]);
    if ver.len() != 2 || trace_id.len() != 32 || span_id.len() != 16 || flags.len() != 2 {
        return false;
    }
    let is_hex = |v: &str| v.bytes().all(|b| b.is_ascii_hexdigit());
    if !is_hex(ver) || !is_hex(trace_id) || !is_hex(span_id) || !is_hex(flags) {
        return false;
    }
    if ver.eq_ignore_ascii_case("ff") {
        return false;
    }
    if trace_id.bytes().all(|b| b == b'0') || span_id.bytes().all(|b| b == b'0') {
        return false;
    }
    true
}
