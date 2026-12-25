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
    if snap.observed_at_ms > now_ms + 5_000 {
        return Err(ObservationError::UnexpectedModalOrAuth(format!(
            "CLOCK_SKEW_FUTURE_TIMESTAMP: observed_at_ms={} exceeds now_ms={} by {}ms",
            snap.observed_at_ms,
            now_ms,
            snap.observed_at_ms - now_ms
        )));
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

/// Semantic W3C ARIA / macOS AXUI accessibility tree node (`OBSERVATION_AND_HOVER.md`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AriaNode {
    pub role: String,
    pub label: Option<String>,
    pub value: Option<String>,
    #[serde(default)]
    pub focused: bool,
    #[serde(default)]
    pub children: Vec<AriaNode>,
}

/// Parses a semantic ARIA / AXUI accessibility tree into a strictly typed `BrokerUiSnapshot`,
/// failing closed on missing semantic labels, lost focus, or unexpected auth/MFA dialogs.
pub fn parse_broker_aria_tree(
    root: &AriaNode,
    backend: ObservationBackend,
    observed_at_ms: i64,
) -> Result<BrokerUiSnapshot, ObservationError> {
    use std::str::FromStr;

    struct AriaAcc {
        account_alias: Option<String>,
        account_type: ObservedAccountType,
        symbol: Option<String>,
        currency: String,
        bid: Option<Decimal>,
        ask: Option<Decimal>,
        open_qty: Decimal,
        window_focused: bool,
        modal: Option<String>,
    }

    fn walk(node: &AriaNode, acc: &mut AriaAcc) {
        if node.focused {
            acc.window_focused = true;
        }
        let role_l = node.role.to_lowercase();
        let label_l = node.label.as_deref().unwrap_or("").to_lowercase();
        let val_s = node.value.as_deref().unwrap_or("").trim();

        if role_l == "dialog"
            || role_l == "alertdialog"
            || label_l.contains("2fa")
            || label_l.contains("mfa")
            || label_l.contains("captcha")
            || label_l.contains("login")
        {
            acc.modal = Some(
                node.label
                    .clone()
                    .unwrap_or_else(|| format!("Unexpected {role_l} modal")),
            );
        }

        if label_l.contains("account alias") || label_l == "account" {
            if !val_s.is_empty() {
                acc.account_alias = Some(val_s.to_string());
            }
        } else if label_l.contains("account type") {
            acc.account_type = match val_s.to_uppercase().as_str() {
                "PAPER_DEMO" | "DEMO" | "PAPER" => ObservedAccountType::PaperDemo,
                "PROP_SIMULATED" | "COMBINE" | "EVAL" => ObservedAccountType::PropSimulated,
                "LIVE_READ_ONLY" | "LIVE" => ObservedAccountType::LiveReadOnly,
                _ => ObservedAccountType::Unknown,
            };
        } else if label_l == "symbol" || label_l.contains("instrument") {
            if !val_s.is_empty() {
                acc.symbol = Some(val_s.to_uppercase());
            }
        } else if label_l == "currency" && !val_s.is_empty() {
            acc.currency = val_s.to_uppercase();
        } else if label_l == "bid" {
            if let Ok(d) = Decimal::from_str(val_s) {
                acc.bid = Some(d);
            }
        } else if label_l == "ask" {
            if let Ok(d) = Decimal::from_str(val_s) {
                acc.ask = Some(d);
            }
        } else if label_l.contains("position qty") || label_l == "position" {
            if let Ok(d) = Decimal::from_str(val_s) {
                acc.open_qty = d;
            }
        }

        for child in &node.children {
            walk(child, acc);
        }
    }

    let mut acc = AriaAcc {
        account_alias: None,
        account_type: ObservedAccountType::Unknown,
        symbol: None,
        currency: "USD".to_string(),
        bid: None,
        ask: None,
        open_qty: Decimal::ZERO,
        window_focused: root.focused,
        modal: None,
    };

    walk(root, &mut acc);

    if let Some(m) = acc.modal {
        return Err(ObservationError::UnexpectedModalOrAuth(m));
    }
    if !acc.window_focused {
        return Err(ObservationError::FocusLostOrDisconnected);
    }
    let Some(alias) = acc.account_alias else {
        return Err(ObservationError::WrongAccount {
            expected: "<semantic account alias>".into(),
            observed: "<missing>".into(),
        });
    };
    let (Some(sym), Some(b), Some(a)) = (acc.symbol, acc.bid, acc.ask) else {
        return Err(ObservationError::UncorroboratedOcr);
    };

    Ok(BrokerUiSnapshot {
        backend,
        observed_at_ms,
        account_alias: alias,
        account_type: acc.account_type,
        symbol: sym,
        currency: acc.currency,
        bid: b,
        ask: a,
        open_position_qty: acc.open_qty,
        window_focused: acc.window_focused,
        modal_or_auth_present: None,
        used_ocr_fallback: false,
        semantic_corroborated: true,
    })
}

/// Deterministic synthetic broker ARIA tree fixture for local/CI verification without real broker credentials.
pub fn synthetic_broker_aria_fixture(account_alias: &str, symbol: &str, bid: &str, ask: &str) -> AriaNode {
    AriaNode {
        role: "window".into(),
        label: Some("Synthetic Broker Paper Terminal (Read-Only)".into()),
        value: None,
        focused: true,
        children: vec![
            AriaNode {
                role: "status".into(),
                label: Some("Account Alias".into()),
                value: Some(account_alias.into()),
                focused: false,
                children: vec![],
            },
            AriaNode {
                role: "status".into(),
                label: Some("Account Type".into()),
                value: Some("PAPER_DEMO".into()),
                focused: false,
                children: vec![],
            },
            AriaNode {
                role: "heading".into(),
                label: Some("Symbol".into()),
                value: Some(symbol.into()),
                focused: false,
                children: vec![],
            },
            AriaNode {
                role: "text".into(),
                label: Some("Currency".into()),
                value: Some("USD".into()),
                focused: false,
                children: vec![],
            },
            AriaNode {
                role: "text".into(),
                label: Some("Bid".into()),
                value: Some(bid.into()),
                focused: false,
                children: vec![],
            },
            AriaNode {
                role: "text".into(),
                label: Some("Ask".into()),
                value: Some(ask.into()),
                focused: false,
                children: vec![],
            },
            AriaNode {
                role: "text".into(),
                label: Some("Position Qty".into()),
                value: Some("0.20".into()),
                focused: false,
                children: vec![],
            },
        ],
    }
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

    #[test]
    fn parses_semantic_aria_tree_and_blocks_auth_dialogs_fail_closed() {
        let tree = synthetic_broker_aria_fixture("LOCAL-PAPER-01", "XAUUSD", "2650.10", "2650.30");
        let snap = parse_broker_aria_tree(&tree, ObservationBackend::BrowserAccessibilityTree, 9_900).unwrap();
        assert_eq!(snap.account_alias, "LOCAL-PAPER-01");
        assert_eq!(snap.bid, dec!(2650.10));
        assert_eq!(snap.open_position_qty, dec!(0.20));
        assert!(validate_observation(&snap, "LOCAL-PAPER-01", 10_000, 2_000).is_ok());

        // Inject unexpected 2FA modal -> MUST fail closed
        let mut with_modal = tree.clone();
        with_modal.children.push(AriaNode {
            role: "alertdialog".into(),
            label: Some("2FA Verification Required".into()),
            value: None,
            focused: true,
            children: vec![],
        });
        assert!(matches!(
            parse_broker_aria_tree(&with_modal, ObservationBackend::BrowserAccessibilityTree, 9_900),
            Err(ObservationError::UnexpectedModalOrAuth(_))
        ));

        // Lost focus -> MUST fail closed
        let mut unfocused = tree.clone();
        unfocused.focused = false;
        assert_eq!(
            parse_broker_aria_tree(&unfocused, ObservationBackend::BrowserAccessibilityTree, 9_900).unwrap_err(),
            ObservationError::FocusLostOrDisconnected
        );

        // Future-dated snapshot timestamp -> MUST fail closed (never clamped to 0ms fresh)
        let future_snap = parse_broker_aria_tree(&tree, ObservationBackend::BrowserAccessibilityTree, 50_000).unwrap();
        let err = validate_observation(&future_snap, "LOCAL-PAPER-01", 10_000, 2_000).unwrap_err();
        assert!(err.to_string().contains("CLOCK_SKEW_FUTURE_TIMESTAMP"), "got {err}");
    }
}
