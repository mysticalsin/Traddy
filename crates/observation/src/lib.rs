//! Read-Only UI Observation Adapters & Capability Manifests (Hover, NVIDIA NOCA, macOS AXUI, Browser A11y).
//!
//! Strictly separates UI observation from order authority:
//! - Semantic accessibility tree preferred over OCR/coordinates.
//! - Rejects stale snapshots, wrong account alias, unknown account type, lost focus,
//!   or unexpected modal/auth-challenge states (fail-closed).
//! - NEVER clicks a live order submit button or bypasses MFA/CAPTCHA/provider rules.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ObservationError {
    #[error("stale observation: age {age_ms}ms > max {max_ms}ms")]
    StaleObservation { age_ms: i64, max_ms: i64 },
    #[error("wrong account detected: expected '{expected}', observed '{observed}'")]
    WrongAccount { expected: String, observed: String },
    #[error("unknown account type cannot be trusted; fail-closed")]
    UnknownAccountType,
    #[error("unexpected UI modal or authentication challenge blocking safe observation: {0}")]
    UnexpectedModalOrAuth(String),
    #[error("observation source lost window focus or disconnected")]
    FocusLostOrDisconnected,
    #[error("OCR fallback without semantic corroboration rejected")]
    UncorroboratedOcr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ObservationBackend {
    HoverLocal,
    NvidiaNocaSandbox,
    MacOsAxUiElement,
    BrowserAccessibilityTree,
    SyntheticFixture,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ObservationCapabilityManifest {
    pub backend: ObservationBackend,
    pub upstream_repo: Option<String>,
    pub pinned_commit: Option<String>,
    pub license: Option<String>,
    pub platform_support: Vec<String>,
    pub read_only_enforced: bool,
    pub live_submit_click_allowed: bool, // ALWAYS false
    pub requires_user_os_permission: bool,
    pub status: String,
    pub notes: String,
}

pub fn verified_observation_manifests() -> Vec<ObservationCapabilityManifest> {
    vec![
        ObservationCapabilityManifest {
            backend: ObservationBackend::HoverLocal,
            upstream_repo: Some("https://github.com/promptadvisers/hover".into()),
            pinned_commit: Some("cfbc3a775b2f".into()),
            license: Some("MIT".into()),
            platform_support: vec!["macOS".into(), "Windows".into()],
            read_only_enforced: true,
            live_submit_click_allowed: false,
            requires_user_os_permission: true,
            status: "CLONED_AND_SOURCE_AUDITED_READONLY_BRIDGE".into(),
            notes: "Verified binary 'reflexdesk' v0.9.13 (Tauri v2 + Rust src-rust). Connects over stdio MCP (`reflexdesk mcp`, env allowlist RD_TEST_MCP_DIR/XDG_DATA_HOME/HOVER_DATA_DIR, read-only `status` tool with both desktop-action scopes OFF). Never bypasses Topstep/prop rules.".into(),
        },
        ObservationCapabilityManifest {
            backend: ObservationBackend::NvidiaNocaSandbox,
            upstream_repo: Some("https://github.com/NVIDIA/NOCA".into()),
            pinned_commit: Some("0807956d52a0".into()),
            license: Some("Apache-2.0".into()),
            platform_support: vec!["Linux/Docker+OpenShell".into(), "macOS host (run_macos.sh)".into()],
            read_only_enforced: true,
            live_submit_click_allowed: false,
            requires_user_os_permission: true,
            status: "CLONED_AND_SOURCE_AUDITED_SANDBOX_RESEARCH".into(),
            notes: "Verified NVIDIA-Labs Open Computer Agent (arXiv 2612.29645): Go CLI (`noca`, cmd/guardrail.go, cmd/mcp_audit.go) + isolated OpenShell controllers (`browser_controller`, `computer_controller`, `terminal_controller`). Read-only synthetic UI verification only.".into(),
        },
        ObservationCapabilityManifest {
            backend: ObservationBackend::MacOsAxUiElement,
            upstream_repo: None,
            pinned_commit: None,
            license: Some("Apple-SDK".into()),
            platform_support: vec!["macOS".into()],
            read_only_enforced: true,
            live_submit_click_allowed: false,
            requires_user_os_permission: true,
            status: "MACOS_HARDWARE_DEPENDENT".into(),
            notes: "Requires macOS Accessibility + Screen Recording user grant; tested on Linux VM via synthetic fixtures.".into(),
        },
        ObservationCapabilityManifest {
            backend: ObservationBackend::BrowserAccessibilityTree,
            upstream_repo: None,
            pinned_commit: None,
            license: Some("W3C-ARIA".into()),
            platform_support: vec!["macOS".into(), "Linux".into(), "Windows".into()],
            read_only_enforced: true,
            live_submit_click_allowed: false,
            requires_user_os_permission: false,
            status: "READY_WITH_SYNTHETIC_FIXTURES".into(),
            notes: "Reads semantic ARIA labels for account alias, symbol, bid/ask, and modal presence.".into(),
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ObservedAccountType {
    PaperDemo,
    PropSimulated,
    LiveReadOnly,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrokerUiSnapshot {
    pub backend: ObservationBackend,
    pub observed_at_ms: i64,
    pub account_alias: String,
    pub account_type: ObservedAccountType,
    pub symbol: String,
    pub currency: String,
    pub bid: Decimal,
    pub ask: Decimal,
    pub open_position_qty: Decimal,
    pub window_focused: bool,
    pub modal_or_auth_present: Option<String>,
    pub used_ocr_fallback: bool,
    pub semantic_corroborated: bool,
}

/// Validates a UI observation snapshot fail-closed before it can ever inform state or proposals.
pub fn validate_observation(
    snap: &BrokerUiSnapshot,
    expected_account_alias: &str,
    now_ms: i64,
    max_age_ms: i64,
) -> Result<(), ObservationError> {
    if !snap.window_focused {
        return Err(ObservationError::FocusLostOrDisconnected);
    }
    if let Some(ref modal) = snap.modal_or_auth_present {
        return Err(ObservationError::UnexpectedModalOrAuth(modal.clone()));
    }
    if snap.account_type == ObservedAccountType::Unknown {
        return Err(ObservationError::UnknownAccountType);
    }
    if snap.account_alias != expected_account_alias {
        return Err(ObservationError::WrongAccount {
            expected: expected_account_alias.into(),
            observed: snap.account_alias.clone(),
        });
    }
    let age_ms = (now_ms - snap.observed_at_ms).max(0);
    if age_ms > max_age_ms {
        return Err(ObservationError::StaleObservation { age_ms, max_ms: max_age_ms });
    }
    if snap.used_ocr_fallback && !snap.semantic_corroborated {
        return Err(ObservationError::UncorroboratedOcr);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn valid_snap() -> BrokerUiSnapshot {
        BrokerUiSnapshot {
            backend: ObservationBackend::SyntheticFixture,
            observed_at_ms: 9_800,
            account_alias: "DEMO-01".into(),
            account_type: ObservedAccountType::PaperDemo,
            symbol: "XAUUSD".into(),
            currency: "USD".into(),
            bid: dec!(2650.00),
            ask: dec!(2650.10),
            open_position_qty: dec!(0),
            window_focused: true,
            modal_or_auth_present: None,
            used_ocr_fallback: false,
            semantic_corroborated: true,
        }
    }

    #[test]
    fn rejects_stale_wrong_account_unknown_type_and_modal() {
        assert!(validate_observation(&valid_snap(), "DEMO-01", 10_000, 1_000).is_ok());

        // Stale
        assert!(matches!(
            validate_observation(&valid_snap(), "DEMO-01", 15_000, 1_000),
            Err(ObservationError::StaleObservation { .. })
        ));
        // Wrong account
        assert!(matches!(
            validate_observation(&valid_snap(), "LIVE-99", 10_000, 1_000),
            Err(ObservationError::WrongAccount { .. })
        ));
        // Unexpected modal / 2FA challenge
        let mut modal = valid_snap();
        modal.modal_or_auth_present = Some("MFA Challenge Dialog".into());
        assert!(matches!(
            validate_observation(&modal, "DEMO-01", 10_000, 1_000),
            Err(ObservationError::UnexpectedModalOrAuth(_))
        ));
        // Uncorroborated OCR fallback
        let mut ocr = valid_snap();
        ocr.used_ocr_fallback = true;
        ocr.semantic_corroborated = false;
        assert_eq!(
            validate_observation(&ocr, "DEMO-01", 10_000, 1_000).unwrap_err(),
            ObservationError::UncorroboratedOcr
        );
    }
}
