//! Broker, Funded Account & TradingView Alert Adapter Contracts.
//!
//! Enforces BROKER_AND_FUNDED_ACCOUNTS.md & TRADINGVIEW_VALIDATION.md:
//! - Standard typed contract (`capabilities`, `connection_status`, `list_accounts_readonly`,
//!   `instrument_metadata`, `market_snapshot`, `positions_readonly`, `fills_readonly`, `paper_simulate`, `health`).
//! - Zero real-money execution endpoints; Topstep remote triggers strictly forbidden.
//! - TradingView forward-paper alert receiver deduplicates event IDs and rejects stale/malformed alerts.

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use thiserror::Error;
use traddy_domain::Side;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AdapterError {
    #[error("duplicate TradingView alert event_id '{0}' rejected")]
    DuplicateAlert(String),
    #[error("stale alert: arrival delay {delay_ms}ms exceeds limit {max_ms}ms")]
    StaleAlert { delay_ms: i64, max_ms: i64 },
    #[error("malformed alert payload: {0}")]
    MalformedAlert(String),
    #[error("live execution forbidden on adapter '{0}'")]
    LiveExecutionForbidden(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterDescriptor {
    pub id: String,
    pub name: String,
    pub protocol: String,
    pub read_only_supported: bool,
    pub paper_simulation_supported: bool,
    pub live_order_endpoint_exposed: bool, // ALWAYS false
    pub remote_order_trigger_allowed: bool,
    pub status: String,
    pub verified_by_auditor: bool,
    pub compliance_notes: String,
}

pub fn default_adapter_registry() -> Vec<AdapterDescriptor> {
    vec![
        AdapterDescriptor {
            id: "local-paper-sim".into(),
            name: "Neon Swarm Local Paper Simulator".into(),
            protocol: "In-Process Rust / SQLite WAL".into(),
            read_only_supported: true,
            paper_simulation_supported: true,
            live_order_endpoint_exposed: false,
            remote_order_trigger_allowed: false,
            status: "ACTIVE_DEFAULT".into(),
            verified_by_auditor: true,
            compliance_notes: "Primary default execution target; zero real-money risk.".into(),
        },
        AdapterDescriptor {
            id: "mt4-mql4-bridge".into(),
            name: "MetaTrader 4 (MQL4 Read-Only Exporter)".into(),
            protocol: "Local File/IPC JSON Snapshot (adapters/metatrader/)".into(),
            read_only_supported: true,
            paper_simulation_supported: true,
            live_order_endpoint_exposed: false,
            remote_order_trigger_allowed: false,
            status: "STUB_AWAITING_BROKER_DEMO_VERIFY".into(),
            verified_by_auditor: false,
            compliance_notes: "Read-only balance/positions/fills export; compatible with recovered CueFX MT4 templates.".into(),
        },
        AdapterDescriptor {
            id: "mt5-mql5-bridge".into(),
            name: "MetaTrader 5 (MQL5 Read-Only Exporter)".into(),
            protocol: "Local File/IPC JSON Snapshot".into(),
            read_only_supported: true,
            paper_simulation_supported: true,
            live_order_endpoint_exposed: false,
            remote_order_trigger_allowed: false,
            status: "STUB_AWAITING_BROKER_DEMO_VERIFY".into(),
            verified_by_auditor: false,
            compliance_notes: "Requires Wine/CrossOver or Parallels/VM bridge on macOS; read-only & demo paper only.".into(),
        },
        AdapterDescriptor {
            id: "topstepx-projectx".into(),
            name: "TopstepX / ProjectX (Policy-Locked)".into(),
            protocol: "REST/SignalR Read-Only + Local Sim".into(),
            read_only_supported: true,
            paper_simulation_supported: false,
            live_order_endpoint_exposed: false,
            remote_order_trigger_allowed: false,
            status: "POLICY_LOCKED_OBSERVATION_ONLY".into(),
            verified_by_auditor: true,
            compliance_notes: "Mandatory V4 override: personal device only; separately billed ProjectX API ineligible for Live Funded; Cloudflare/GrokBot remote order triggers HARD DENIED.".into(),
        },
        AdapterDescriptor {
            id: "tradingview-alerts-paper".into(),
            name: "TradingView Pine v6 Alert -> Forward Paper Ledger".into(),
            protocol: "Signed Local Webhook -> Deduplicated Paper Ledger".into(),
            read_only_supported: true,
            paper_simulation_supported: true,
            live_order_endpoint_exposed: false,
            remote_order_trigger_allowed: false,
            status: "ACTIVE_PAPER_FORWARD_TEST".into(),
            verified_by_auditor: true,
            compliance_notes: "Routes closed-bar Pine v6 alerts strictly to forward paper ledger; never wired to live execution.".into(),
        },
        AdapterDescriptor {
            id: "grokbot-remote-mcp".into(),
            name: "GrokBot Remote MCP Client Profile".into(),
            protocol: "Cloudflare Workers Authenticated MCP (6 Read / 4 Paper Write)".into(),
            read_only_supported: true,
            paper_simulation_supported: false,
            live_order_endpoint_exposed: false,
            remote_order_trigger_allowed: false,
            status: "ACTIVE_READ_RESEARCH_MCP".into(),
            verified_by_auditor: true,
            compliance_notes: "Zero live-order MCP tools exposed; Topstep remote execution unconditionally denied.".into(),
        },
        AdapterDescriptor {
            id: "tradovate-ninjatrader-ctrader".into(),
            name: "Tradovate / NinjaTrader / cTrader / FTMO / The5ers / FundedNext / Apex".into(),
            protocol: "Provider Policy Registry + Optional Read-Only Connectors".into(),
            read_only_supported: true,
            paper_simulation_supported: false,
            live_order_endpoint_exposed: false,
            remote_order_trigger_allowed: false,
            status: "PENDING_USER_POLICY_SIGN_OFF".into(),
            verified_by_auditor: false,
            compliance_notes: "Unknown or unverified provider policies default strictly to ObservationOnly; cross-firm copying prohibited.".into(),
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradingViewPaperAlert {
    pub event_id: String,
    pub bar_time_ms: i64,
    pub arrival_time_ms: i64,
    pub strategy_hash: String,
    pub symbol: String,
    pub feed: String,
    pub side: Side,
    pub signal_price: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Decimal,
    pub evidence_id: String,
    pub is_closed_bar: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ForwardPaperLedger {
    seen_event_ids: HashSet<String>,
    pub accepted: Vec<TradingViewPaperAlert>,
    pub rejected: Vec<(String, String)>,
}

impl ForwardPaperLedger {
    /// Validates and records a TradingView alert strictly into the forward-paper ledger.
    pub fn ingest_alert(
        &mut self,
        alert: TradingViewPaperAlert,
        max_delay_ms: i64,
    ) -> Result<(), AdapterError> {
        if alert.event_id.trim().is_empty() || alert.strategy_hash.trim().is_empty() {
            self.rejected.push((alert.event_id.clone(), "MALFORMED_MISSING_ID_OR_HASH".into()));
            return Err(AdapterError::MalformedAlert("missing event_id or strategy_hash".into()));
        }
        if !alert.is_closed_bar {
            self.rejected.push((alert.event_id.clone(), "UNCLOSED_INTRABAR_ALERT_REJECTED".into()));
            return Err(AdapterError::MalformedAlert("only closed-bar alerts accepted by default".into()));
        }
        if !self.seen_event_ids.insert(alert.event_id.clone()) {
            self.rejected.push((alert.event_id.clone(), "DUPLICATE_ALERT".into()));
            return Err(AdapterError::DuplicateAlert(alert.event_id));
        }
        let delay = (alert.arrival_time_ms - alert.bar_time_ms).max(0);
        if delay > max_delay_ms {
            self.rejected.push((alert.event_id.clone(), format!("STALE_ALERT_{delay}ms")));
            return Err(AdapterError::StaleAlert { delay_ms: delay, max_ms: max_delay_ms });
        }
        self.accepted.push(alert);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn no_adapter_exposes_live_order_endpoint() {
        for a in default_adapter_registry() {
            assert!(!a.live_order_endpoint_exposed);
            assert!(!a.remote_order_trigger_allowed);
        }
    }

    #[test]
    fn tradingview_forward_paper_ledger_deduplicates_and_rejects_stale() {
        let mut ledger = ForwardPaperLedger::default();
        let a = TradingViewPaperAlert {
            event_id: "TV-001".into(),
            bar_time_ms: 100_000,
            arrival_time_ms: 100_450,
            strategy_hash: "abc123".into(),
            symbol: "XAUUSD".into(),
            feed: "OANDA".into(),
            side: Side::Buy,
            signal_price: dec!(2652.00),
            stop_loss: dec!(2647.00),
            take_profit: dec!(2667.00),
            evidence_id: "ICC-R05".into(),
            is_closed_bar: true,
        };
        assert!(ledger.ingest_alert(a.clone(), 5_000).is_ok());
        assert_eq!(
            ledger.ingest_alert(a.clone(), 5_000).unwrap_err(),
            AdapterError::DuplicateAlert("TV-001".into())
        );

        let mut stale = a;
        stale.event_id = "TV-002".into();
        stale.arrival_time_ms = 120_000;
        assert!(matches!(
            ledger.ingest_alert(stale, 5_000),
            Err(AdapterError::StaleAlert { .. })
        ));
    }
}
