//! Deterministic Per-Tenant Feature Flag & Canary Rollout Engine.
//!
//! Safety Invariant: Security & regulatory kill-switches (`automated_live_submission`,
//! `topstep_remote_order_trigger`, `disable_four_eyes`, `bypass_tenant_isolation`,
//! `disable_legal_hold`) are HARD-FORBIDDEN from ever being toggled via feature flags.

use crate::GovernanceError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use traddy_domain::TenantId;

const FORBIDDEN_SAFETY_PATTERNS: &[&str] = &[
    "automated_live",
    "live_submission",
    "topstep_remote",
    "disable_four_eyes",
    "bypass_four_eyes",
    "bypass_tenant",
    "disable_tenant_isolation",
    "disable_legal_hold",
    "bypass_legal_hold",
    "disable_audit",
    "cross_firm_copy",
    "bypass_risk",
    "bypass_auth",
    "disable_kill_switch",
];

fn is_forbidden_safety_flag(normalized: &str) -> bool {
    FORBIDDEN_SAFETY_PATTERNS
        .iter()
        .any(|pat| normalized.contains(pat))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureFlagRule {
    pub key: String,
    pub description: String,
    pub global_enabled: bool,
    /// Deterministic percentage rollout (0..=100) using SHA-256(`flag_key:tenant_id`).
    pub canary_percent: u8,
    pub tenant_overrides: HashMap<String, bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FeatureFlagEvaluation {
    pub key: String,
    pub tenant_id: String,
    pub enabled: bool,
    pub reason: String,
    pub bucket: u8,
}

#[derive(Debug, Clone, Default)]
pub struct FeatureFlagStore {
    rules: HashMap<String, FeatureFlagRule>,
}

impl FeatureFlagStore {
    pub fn with_enterprise_defaults() -> Self {
        let mut store = Self::default();
        for (key, desc, enabled, pct) in [
            ("enterprise_governance_console", "Enterprise Governance & Ops Workspace", true, 100),
            ("siem_cef_streaming", "SIEM CEF/ECS real-time outbox streaming", true, 100),
            ("ws_ticket_strict_mode", "Strict single-use WS ticket exchange", true, 100),
            ("adaptive_chart_prefetch", "Intent-based symbol & workspace hover prefetch", true, 100),
            ("canary_gpu_renderer_v2", "Canary WebGL/wgpu instanced renderer path", false, 10),
        ] {
            let _ = store.upsert_rule(FeatureFlagRule {
                key: key.to_string(),
                description: desc.to_string(),
                global_enabled: enabled,
                canary_percent: pct,
                tenant_overrides: HashMap::new(),
            });
        }
        store
    }

    pub fn upsert_rule(&mut self, mut rule: FeatureFlagRule) -> Result<(), GovernanceError> {
        let normalized = rule.key.trim().to_ascii_lowercase();
        if normalized.is_empty() || is_forbidden_safety_flag(&normalized) {
            return Err(GovernanceError::ForbiddenSafetyFlag(normalized));
        }
        rule.key = normalized.clone();
        rule.canary_percent = rule.canary_percent.min(100);
        self.rules.insert(normalized, rule);
        Ok(())
    }

    pub fn get_rule(&self, key: &str) -> Option<&FeatureFlagRule> {
        let normalized = key.trim().to_ascii_lowercase();
        self.rules.get(&normalized)
    }

    /// Scoped mutation for `Role::TenantAdmin`: updates ONLY `tenant_overrides[tenant_id]`
    /// on an existing non-safety flag without touching `global_enabled`, `canary_percent`, or sibling tenants.
    pub fn set_tenant_override(
        &mut self,
        key: &str,
        tenant_id: &TenantId,
        enabled: bool,
    ) -> Result<(), GovernanceError> {
        let normalized = key.trim().to_ascii_lowercase();
        if normalized.is_empty() || is_forbidden_safety_flag(&normalized) {
            return Err(GovernanceError::ForbiddenSafetyFlag(normalized));
        }
        let Some(existing) = self.rules.get_mut(&normalized) else {
            return Err(GovernanceError::PermissionDenied {
                principal: tenant_id.to_string(),
                permission: format!("create global feature flag '{normalized}' (SuperAdmin required)"),
            });
        };
        existing
            .tenant_overrides
            .insert(tenant_id.as_str().to_string(), enabled);
        Ok(())
    }

    pub fn evaluate(&self, key: &str, tenant_id: &TenantId) -> FeatureFlagEvaluation {
        let normalized = key.trim().to_ascii_lowercase();
        let bucket = deterministic_bucket(&normalized, tenant_id.as_str());
        if is_forbidden_safety_flag(&normalized) {
            return FeatureFlagEvaluation {
                key: normalized,
                tenant_id: tenant_id.to_string(),
                enabled: false,
                reason: "HARD_FORBIDDEN_SAFETY_INVARIANT".into(),
                bucket,
            };
        }
        let Some(rule) = self.rules.get(&normalized) else {
            return FeatureFlagEvaluation {
                key: normalized,
                tenant_id: tenant_id.to_string(),
                enabled: false,
                reason: "UNKNOWN_FLAG_FAIL_CLOSED".into(),
                bucket,
            };
        };
        if let Some(&override_val) = rule.tenant_overrides.get(tenant_id.as_str()) {
            return FeatureFlagEvaluation {
                key: normalized,
                tenant_id: tenant_id.to_string(),
                enabled: override_val,
                reason: "TENANT_OVERRIDE".into(),
                bucket,
            };
        }
        if rule.global_enabled {
            return FeatureFlagEvaluation {
                key: normalized,
                tenant_id: tenant_id.to_string(),
                enabled: true,
                reason: "GLOBAL_ENABLED".into(),
                bucket,
            };
        }
        let enabled = bucket < rule.canary_percent;
        FeatureFlagEvaluation {
            key: normalized,
            tenant_id: tenant_id.to_string(),
            enabled,
            reason: if enabled {
                format!("CANARY_BUCKET_{bucket}_LT_{}", rule.canary_percent)
            } else {
                format!("CANARY_EXCLUDED_{bucket}_GE_{}", rule.canary_percent)
            },
            bucket,
        }
    }

    pub fn list_for_tenant(&self, tenant_id: &TenantId) -> Vec<FeatureFlagEvaluation> {
        let mut keys: Vec<&String> = self.rules.keys().collect();
        keys.sort();
        keys.into_iter().map(|k| self.evaluate(k, tenant_id)).collect()
    }
}

fn deterministic_bucket(flag_key: &str, tenant_id: &str) -> u8 {
    let mut h = Sha256::new();
    h.update(b"TRADDY_FLAG_CANARY_V1:");
    h.update(flag_key.as_bytes());
    h.update(b":");
    h.update(tenant_id.as_bytes());
    let digest = h.finalize();
    let raw = u32::from_be_bytes([digest[0], digest[1], digest[2], digest[3]]);
    (raw % 100) as u8
}
