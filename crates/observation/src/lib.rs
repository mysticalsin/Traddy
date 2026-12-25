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
    #[serde(default)]
    pub order_ticket: Option<OrderTicketFields>,
}

/// Read-only observed order-ticket fields from semantic ARIA / Hover / NOCA (`OBSERVATION_AND_HOVER.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OrderTicketFields {
    pub symbol: String,
    pub side: String,
    pub quantity: Decimal,
    pub order_type: String,
    pub stop_loss: Option<Decimal>,
    pub take_profit: Option<Decimal>,
    pub ticket_status: String,
}

/// OCR fallback sample that MUST be corroborated by semantic ARIA/AXUI fields before acceptance.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrTextSample {
    pub observed_account_alias: String,
    pub observed_symbol: String,
    pub observed_bid: Decimal,
    pub observed_ask: Decimal,
    pub ocr_confidence: f64,
}

pub const OBSERVATION_FIXTURE_SCHEMA_VERSION: &str = "1.1.0";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionedObservationFixture {
    pub schema_version: String,
    pub fixture_id: String,
    pub expected_account_alias: String,
    pub observed_at_ms: i64,
    pub aria_tree: AriaNode,
}

/// Corroborates an OCR fallback sample against a semantic accessibility snapshot fail-closed.
/// Rejects low-confidence OCR, symbol/account mismatch, or bid/ask drift exceeding `max_price_diff_bps`.
pub fn corroborate_ocr_with_semantic(
    semantic: &BrokerUiSnapshot,
    ocr: &OcrTextSample,
    max_price_diff_bps: f64,
) -> Result<BrokerUiSnapshot, ObservationError> {
    use rust_decimal::prelude::ToPrimitive;
    if !semantic.semantic_corroborated || ocr.ocr_confidence < 0.85 {
        return Err(ObservationError::UncorroboratedOcr);
    }
    if ocr.observed_account_alias != semantic.account_alias
        || !ocr.observed_symbol.eq_ignore_ascii_case(&semantic.symbol)
    {
        return Err(ObservationError::WrongAccount {
            expected: format!("{}:{}", semantic.account_alias, semantic.symbol),
            observed: format!("{}:{}", ocr.observed_account_alias, ocr.observed_symbol),
        });
    }
    let sb = semantic.bid.to_f64().unwrap_or(0.0);
    let ob = ocr.observed_bid.to_f64().unwrap_or(0.0);
    let sa = semantic.ask.to_f64().unwrap_or(0.0);
    let oa = ocr.observed_ask.to_f64().unwrap_or(0.0);
    if sb <= 0.0 || sa <= 0.0 {
        return Err(ObservationError::UncorroboratedOcr);
    }
    let bid_bps = ((sb - ob).abs() / sb) * 10_000.0;
    let ask_bps = ((sa - oa).abs() / sa) * 10_000.0;
    if bid_bps > max_price_diff_bps || ask_bps > max_price_diff_bps {
        return Err(ObservationError::UncorroboratedOcr);
    }
    let mut out = semantic.clone();
    out.used_ocr_fallback = true;
    out.semantic_corroborated = true;
    Ok(out)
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
        ticket_side: Option<String>,
        ticket_qty: Option<Decimal>,
        ticket_type: Option<String>,
        ticket_sl: Option<Decimal>,
        ticket_tp: Option<Decimal>,
        ticket_status: Option<String>,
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
        } else if label_l == "ticket side" && !val_s.is_empty() {
            acc.ticket_side = Some(val_s.to_uppercase());
        } else if label_l == "ticket qty" {
            if let Ok(d) = Decimal::from_str(val_s) {
                acc.ticket_qty = Some(d);
            }
        } else if label_l == "ticket type" && !val_s.is_empty() {
            acc.ticket_type = Some(val_s.to_uppercase());
        } else if label_l == "ticket stop loss" {
            if let Ok(d) = Decimal::from_str(val_s) {
                acc.ticket_sl = Some(d);
            }
        } else if label_l == "ticket take profit" {
            if let Ok(d) = Decimal::from_str(val_s) {
                acc.ticket_tp = Some(d);
            }
        } else if label_l == "ticket status" && !val_s.is_empty() {
            acc.ticket_status = Some(val_s.to_uppercase());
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
        ticket_side: None,
        ticket_qty: None,
        ticket_type: None,
        ticket_sl: None,
        ticket_tp: None,
        ticket_status: None,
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

    let order_ticket = acc.ticket_side.map(|side| OrderTicketFields {
        symbol: sym.clone(),
        side,
        quantity: acc.ticket_qty.unwrap_or(Decimal::ZERO),
        order_type: acc.ticket_type.unwrap_or_else(|| "LIMIT".into()),
        stop_loss: acc.ticket_sl,
        take_profit: acc.ticket_tp,
        ticket_status: acc.ticket_status.unwrap_or_else(|| "DRAFT_UNSUBMITTED".into()),
    });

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
        order_ticket,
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
            AriaNode {
                role: "group".into(),
                label: Some("Order Ticket (Read-Only Draft)".into()),
                value: None,
                focused: false,
                children: vec![
                    AriaNode { role: "text".into(), label: Some("Ticket Side".into()), value: Some("BUY".into()), focused: false, children: vec![] },
                    AriaNode { role: "text".into(), label: Some("Ticket Qty".into()), value: Some("0.20".into()), focused: false, children: vec![] },
                    AriaNode { role: "text".into(), label: Some("Ticket Type".into()), value: Some("LIMIT".into()), focused: false, children: vec![] },
                    AriaNode { role: "text".into(), label: Some("Ticket Status".into()), value: Some("DRAFT_UNSUBMITTED".into()), focused: false, children: vec![] },
                ],
            },
        ],
    }
}

/// Versioned canonical fixture for reproducible UI observation regression tests.
pub fn versioned_observation_fixture(
    account_alias: &str,
    symbol: &str,
    bid: &str,
    ask: &str,
    observed_at_ms: i64,
) -> VersionedObservationFixture {
    VersionedObservationFixture {
        schema_version: OBSERVATION_FIXTURE_SCHEMA_VERSION.into(),
        fixture_id: format!("FIX-{account_alias}-{symbol}-V1_1"),
        expected_account_alias: account_alias.into(),
        observed_at_ms,
        aria_tree: synthetic_broker_aria_fixture(account_alias, symbol, bid, ask),
    }
}

/// Sandboxed read-only stdio JSON-RPC 2.0 adapter for Hover (`reflexdesk mcp`).
/// Enforces read-only method allowlist (`status`, `observe_window`), clean env allowlist,
/// and NEVER invokes mouse/keyboard click or order submission RPCs.
pub struct HoverReadOnlyAdapter {
    pub binary_path: String,
    pub extra_args: Vec<String>,
}

impl HoverReadOnlyAdapter {
    pub fn new(binary_path: impl Into<String>, extra_args: Vec<String>) -> Self {
        Self {
            binary_path: binary_path.into(),
            extra_args,
        }
    }

    /// Invokes a strictly read-only JSON-RPC 2.0 `tools/call` (`status`) on the Hover MCP stdio process
    /// with stripped environment (`env_clear()` + explicit safe allowlist) and parses into `BrokerUiSnapshot`.
    pub fn query_readonly_status(
        &self,
        observed_at_ms: i64,
    ) -> Result<BrokerUiSnapshot, ObservationError> {
        use std::io::Write;
        use std::process::{Command, Stdio};

        let mut cmd = Command::new(&self.binary_path);
        cmd.args(&self.extra_args)
            .env_clear()
            .env("HOVER_READ_ONLY", "1")
            .env("HOVER_DESKTOP_ACTIONS_ENABLED", "0")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for allowed in ["PATH", "HOME", "RD_TEST_MCP_DIR", "XDG_DATA_HOME", "HOVER_DATA_DIR"] {
            if let Ok(v) = std::env::var(allowed) {
                cmd.env(allowed, v);
            }
        }

        let mut child = cmd
            .spawn()
            .map_err(|_| ObservationError::FocusLostOrDisconnected)?;
        let req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "status",
                "arguments": { "read_only": true, "allow_input": false }
            }
        });
        if let Some(mut stdin) = child.stdin.take() {
            let line = format!("{req}\n");
            let _ = stdin.write_all(line.as_bytes());
        }
        let output = child
            .wait_with_output()
            .map_err(|_| ObservationError::FocusLostOrDisconnected)?;
        if !output.status.success() {
            return Err(ObservationError::FocusLostOrDisconnected);
        }
        let stdout_str = String::from_utf8_lossy(&output.stdout);
        let first_line = stdout_str
            .lines()
            .find(|l| l.trim_start().starts_with('{'))
            .ok_or(ObservationError::FocusLostOrDisconnected)?;
        let resp: serde_json::Value =
            serde_json::from_str(first_line).map_err(|_| ObservationError::UncorroboratedOcr)?;
        let tree_val = resp
            .pointer("/result/aria_tree")
            .ok_or(ObservationError::UncorroboratedOcr)?;
        let aria: AriaNode =
            serde_json::from_value(tree_val.clone()).map_err(|_| ObservationError::UncorroboratedOcr)?;
        parse_broker_aria_tree(&aria, ObservationBackend::HoverLocal, observed_at_ms)
    }
}

/// Sandboxed read-only adapter for NVIDIA NOCA (`noca` OpenShell controller).
/// Always hard-forces `NOCA_READ_ONLY=1` and `NOCA_ALLOW_INPUT=0` and parses structured ARIA output fail-closed.
pub struct NocaReadOnlySandboxAdapter {
    pub binary_path: String,
    pub extra_args: Vec<String>,
}

impl NocaReadOnlySandboxAdapter {
    pub fn new(binary_path: impl Into<String>, extra_args: Vec<String>) -> Self {
        Self {
            binary_path: binary_path.into(),
            extra_args,
        }
    }

    pub fn observe_sandbox_json(
        &self,
        observed_at_ms: i64,
    ) -> Result<BrokerUiSnapshot, ObservationError> {
        use std::process::{Command, Stdio};

        let mut cmd = Command::new(&self.binary_path);
        cmd.args(&self.extra_args)
            .env_clear()
            .env("NOCA_READ_ONLY", "1")
            .env("NOCA_ALLOW_INPUT", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Ok(path) = std::env::var("PATH") {
            cmd.env("PATH", path);
        }
        let output = cmd
            .output()
            .map_err(|_| ObservationError::FocusLostOrDisconnected)?;
        if !output.status.success() {
            return Err(ObservationError::FocusLostOrDisconnected);
        }
        let val: serde_json::Value = serde_json::from_slice(&output.stdout)
            .map_err(|_| ObservationError::UncorroboratedOcr)?;
        if val.get("read_only").and_then(|v| v.as_bool()) != Some(true) {
            return Err(ObservationError::UnexpectedModalOrAuth(
                "NOCA_SANDBOX_NOT_READ_ONLY".into(),
            ));
        }
        let tree_val = val
            .get("aria_tree")
            .ok_or(ObservationError::UncorroboratedOcr)?;
        let aria: AriaNode =
            serde_json::from_value(tree_val.clone()).map_err(|_| ObservationError::UncorroboratedOcr)?;
        parse_broker_aria_tree(&aria, ObservationBackend::NvidiaNocaSandbox, observed_at_ms)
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
            order_ticket: None,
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
        assert_eq!(snap.order_ticket.as_ref().unwrap().side, "BUY");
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

    #[test]
    fn wave16_hover_stdio_noca_sandbox_ocr_corroboration_and_cross_adapter_parity() {
        let fix = versioned_observation_fixture("LOCAL-PAPER-01", "XAUUSD", "2650.10", "2650.30", 9_900);
        assert_eq!(fix.schema_version, OBSERVATION_FIXTURE_SCHEMA_VERSION);
        let aria_snap = parse_broker_aria_tree(
            &fix.aria_tree,
            ObservationBackend::BrowserAccessibilityTree,
            fix.observed_at_ms,
        )
        .unwrap();

        // 1. OCR corroboration accepts matching prices & rejects drift/low confidence
        let good_ocr = OcrTextSample {
            observed_account_alias: "LOCAL-PAPER-01".into(),
            observed_symbol: "XAUUSD".into(),
            observed_bid: dec!(2650.12),
            observed_ask: dec!(2650.31),
            ocr_confidence: 0.96,
        };
        let corrob = corroborate_ocr_with_semantic(&aria_snap, &good_ocr, 10.0).unwrap();
        assert!(corrob.used_ocr_fallback && corrob.semantic_corroborated);

        let drifted_ocr = OcrTextSample {
            observed_bid: dec!(2665.00),
            ..good_ocr.clone()
        };
        assert_eq!(
            corroborate_ocr_with_semantic(&aria_snap, &drifted_ocr, 10.0).unwrap_err(),
            ObservationError::UncorroboratedOcr
        );

        // 2. Real sandboxed stdio JSON-RPC Hover mock process + NOCA read-only mock process -> Cross-adapter parity!
        let tree_json = serde_json::to_string(&fix.aria_tree).unwrap();
        let hover_py = format!(
            "import sys, os, json\nassert os.environ.get('HOVER_READ_ONLY')=='1'\nassert os.environ.get('HOVER_DESKTOP_ACTIONS_ENABLED')=='0'\nreq=json.loads(sys.stdin.readline())\nassert req['method']=='tools/call' and req['params']['name']=='status'\ntree=json.loads({tree_json:?})\nprint(json.dumps({{'jsonrpc':'2.0','id':req['id'],'result':{{'aria_tree': tree}}}}))\n"
        );
        let hover = HoverReadOnlyAdapter::new("python3", vec!["-c".into(), hover_py]);
        let hover_snap = hover.query_readonly_status(fix.observed_at_ms).unwrap();

        let noca_py = format!(
            "import os, json\nassert os.environ.get('NOCA_READ_ONLY')=='1' and os.environ.get('NOCA_ALLOW_INPUT')=='0'\ntree=json.loads({tree_json:?})\nprint(json.dumps({{'read_only': True, 'aria_tree': tree}}))\n"
        );
        let noca = NocaReadOnlySandboxAdapter::new("python3", vec!["-c".into(), noca_py]);
        let noca_snap = noca.observe_sandbox_json(fix.observed_at_ms).unwrap();

        // Cross-adapter semantic parity across Browser A11y, Hover stdio MCP, and NOCA sandbox!
        assert_eq!(hover_snap.account_alias, aria_snap.account_alias);
        assert_eq!(noca_snap.account_alias, aria_snap.account_alias);
        assert_eq!(hover_snap.bid, aria_snap.bid);
        assert_eq!(noca_snap.bid, aria_snap.bid);
        assert_eq!(hover_snap.ask, aria_snap.ask);
        assert_eq!(noca_snap.ask, aria_snap.ask);
        assert_eq!(hover_snap.order_ticket, aria_snap.order_ticket);
        assert_eq!(noca_snap.order_ticket, aria_snap.order_ticket);
    }
}
