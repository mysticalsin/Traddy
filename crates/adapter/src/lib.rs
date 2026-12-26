//! Broker, Funded Account & TradingView Alert Adapter Contracts.
//!
//! Enforces `BROKER_AND_FUNDED_ACCOUNTS.md` & `TRADINGVIEW_VALIDATION.md`:
//! - Full 9-method typed `BrokerAdapter` trait (`capabilities`, `connection_status`,
//!   `list_accounts_readonly`, `instrument_metadata`, `market_snapshot`, `positions_readonly`,
//!   `fills_readonly`, `paper_simulate`, `health`) with provenance, freshness, and currency envelopes.
//! - Zero real-money execution endpoints; Topstep remote triggers and Live Funded API strictly denied.
//! - Concrete implementations: `LocalPaperSimAdapter`, `MockMt5ReadOnlyAdapter`, and
//!   `MockTopstepPolicyLockedAdapter` verified by a comprehensive 7-mode contract failure test suite.
//! - TradingView forward-paper alert receiver deduplicates event IDs and rejects stale/malformed alerts.

use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use thiserror::Error;
use traddy_domain::{InstrumentRegistry, Side};

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum AdapterError {
    #[error("duplicate event_id '{0}' rejected")]
    DuplicateAlert(String),
    #[error("stale feed/alert: delay {delay_ms}ms exceeds limit {max_ms}ms")]
    StaleAlert { delay_ms: i64, max_ms: i64 },
    #[error("malformed payload: {0}")]
    MalformedAlert(String),
    #[error("live execution forbidden on adapter '{0}'")]
    LiveExecutionForbidden(String),
    #[error("adapter '{0}' is disconnected")]
    Disconnected(String),
    #[error("wrong account isolation violation: expected '{expected}', got '{actual}'")]
    WrongAccountIsolation { expected: String, actual: String },
    #[error("symbol mismatch or unknown instrument '{0}'")]
    SymbolMismatch(String),
    #[error("account '{0}' was reset or liquidated — manual reconciliation required")]
    AccountResetDetected(String),
    #[error("provider policy denied action on '{adapter}': {reason}")]
    PolicyDenied { adapter: String, reason: String },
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConnectionStatus {
    Connected,
    Degraded,
    Disconnected,
    PolicyLockedReadOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterCapabilities {
    pub adapter_id: String,
    pub read_only_supported: bool,
    pub paper_simulation_supported: bool,
    pub live_order_endpoint_exposed: bool, // MUST ALWAYS be false
    pub remote_order_trigger_allowed: bool,
    pub max_feed_age_ms: i64,
    pub supports_account_isolation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterAccountInfo {
    pub account_id: String,
    pub provider: String,
    pub account_type: String, // "LOCAL_PAPER" | "BROKER_DEMO" | "PROP_EVAL_READONLY" | "LIVE_FUNDED_POLICY_LOCKED"
    pub currency: String,
    pub balance: Decimal,
    pub equity: Decimal,
    pub is_reset_flagged: bool,
    pub provenance: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterInstrumentInfo {
    pub symbol: String,
    pub broker_symbol: String,
    pub tick_size: Decimal,
    pub contract_multiplier: Decimal,
    pub currency: String,
    pub provenance: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterMarketSnapshot {
    pub adapter_id: String,
    pub symbol: String,
    pub currency: String,
    pub bid: Decimal,
    pub ask: Decimal,
    pub event_time_ms: i64,
    pub freshness_age_ms: i64,
    pub provenance: String,
    pub is_synthetic: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterPosition {
    pub account_id: String,
    pub symbol: String,
    pub side: Side,
    pub quantity: Decimal,
    pub entry_price: Decimal,
    pub unrealized_pnl: Decimal,
    pub currency: String,
    pub provenance: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterFill {
    pub fill_id: String,
    pub account_id: String,
    pub symbol: String,
    pub side: Side,
    pub quantity: Decimal,
    pub fill_price: Decimal,
    pub commission: Decimal,
    pub currency: String,
    pub filled_at_ms: i64,
    pub is_paper_simulation: bool,
    pub provenance: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperSimRequest {
    pub idempotency_key: String,
    pub account_id: String,
    pub symbol: String,
    pub side: Side,
    pub quantity: Decimal,
    pub requested_at_ms: i64,
    pub is_remote_trigger: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdapterHealth {
    pub adapter_id: String,
    pub status: ConnectionStatus,
    pub healthy: bool,
    pub last_heartbeat_ms: i64,
    pub feed_age_ms: i64,
    pub alerts: Vec<String>,
}

/// Canonical 9-method Broker & Funded Account Adapter Contract (`BROKER_AND_FUNDED_ACCOUNTS.md`).
/// Intentionally omits any live real-money order submission method at the Rust type level.
pub trait BrokerAdapter: Send + Sync {
    fn capabilities(&self) -> AdapterCapabilities;
    fn connection_status(&self) -> ConnectionStatus;
    fn list_accounts_readonly(&self) -> Result<Vec<AdapterAccountInfo>, AdapterError>;
    fn instrument_metadata(&self, symbol: &str) -> Result<AdapterInstrumentInfo, AdapterError>;
    fn market_snapshot(
        &self,
        symbol: &str,
        now_ms: i64,
    ) -> Result<AdapterMarketSnapshot, AdapterError>;
    fn positions_readonly(&self, account_id: &str) -> Result<Vec<AdapterPosition>, AdapterError>;
    fn fills_readonly(&self, account_id: &str) -> Result<Vec<AdapterFill>, AdapterError>;
    fn paper_simulate(&mut self, req: PaperSimRequest) -> Result<AdapterFill, AdapterError>;
    fn health(&self, now_ms: i64) -> AdapterHealth;
}

/// Active default in-process local paper simulation adapter.
#[derive(Debug, Clone)]
pub struct LocalPaperSimAdapter {
    pub account: AdapterAccountInfo,
    pub last_quote_ms: i64,
    pub bid: Decimal,
    pub ask: Decimal,
    pub symbol: String,
    pub seen_keys: HashSet<String>,
    pub fills: Vec<AdapterFill>,
    pub positions: Vec<AdapterPosition>,
}

impl LocalPaperSimAdapter {
    pub fn new(account_id: &str, symbol: &str, bid: Decimal, ask: Decimal, now_ms: i64) -> Self {
        Self {
            account: AdapterAccountInfo {
                account_id: account_id.into(),
                provider: "NeonSwarmLocalPaper".into(),
                account_type: "LOCAL_PAPER".into(),
                currency: "USD".into(),
                balance: dec!(100000),
                equity: dec!(100000),
                is_reset_flagged: false,
                provenance: "LOCAL_PAPER_SIM_WAL".into(),
            },
            last_quote_ms: now_ms,
            bid,
            ask,
            symbol: symbol.into(),
            seen_keys: HashSet::new(),
            fills: Vec::new(),
            positions: Vec::new(),
        }
    }
}

impl BrokerAdapter for LocalPaperSimAdapter {
    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            adapter_id: "local-paper-sim".into(),
            read_only_supported: true,
            paper_simulation_supported: true,
            live_order_endpoint_exposed: false,
            remote_order_trigger_allowed: false,
            max_feed_age_ms: 5_000,
            supports_account_isolation: true,
        }
    }

    fn connection_status(&self) -> ConnectionStatus {
        ConnectionStatus::Connected
    }

    fn list_accounts_readonly(&self) -> Result<Vec<AdapterAccountInfo>, AdapterError> {
        Ok(vec![self.account.clone()])
    }

    fn instrument_metadata(&self, symbol: &str) -> Result<AdapterInstrumentInfo, AdapterError> {
        let reg = InstrumentRegistry::canonical();
        let spec = reg
            .resolve(symbol)
            .map_err(|_| AdapterError::SymbolMismatch(symbol.into()))?;
        Ok(AdapterInstrumentInfo {
            symbol: spec.symbol.clone(),
            broker_symbol: spec.symbol.clone(),
            tick_size: spec.tick_size,
            contract_multiplier: spec.contract_multiplier,
            currency: "USD".into(),
            provenance: "CANONICAL_INSTRUMENT_REGISTRY".into(),
        })
    }

    fn market_snapshot(
        &self,
        symbol: &str,
        now_ms: i64,
    ) -> Result<AdapterMarketSnapshot, AdapterError> {
        if symbol != self.symbol {
            return Err(AdapterError::SymbolMismatch(symbol.into()));
        }
        let age = (now_ms - self.last_quote_ms).max(0);
        if age > 5_000 {
            return Err(AdapterError::StaleAlert {
                delay_ms: age,
                max_ms: 5_000,
            });
        }
        Ok(AdapterMarketSnapshot {
            adapter_id: "local-paper-sim".into(),
            symbol: self.symbol.clone(),
            currency: "USD".into(),
            bid: self.bid,
            ask: self.ask,
            event_time_ms: self.last_quote_ms,
            freshness_age_ms: age,
            provenance: "LOCAL_PAPER_SIM_TWIN".into(),
            is_synthetic: true,
        })
    }

    fn positions_readonly(&self, account_id: &str) -> Result<Vec<AdapterPosition>, AdapterError> {
        if account_id != self.account.account_id {
            return Err(AdapterError::WrongAccountIsolation {
                expected: self.account.account_id.clone(),
                actual: account_id.into(),
            });
        }
        Ok(self.positions.clone())
    }

    fn fills_readonly(&self, account_id: &str) -> Result<Vec<AdapterFill>, AdapterError> {
        if account_id != self.account.account_id {
            return Err(AdapterError::WrongAccountIsolation {
                expected: self.account.account_id.clone(),
                actual: account_id.into(),
            });
        }
        Ok(self.fills.clone())
    }

    fn paper_simulate(&mut self, req: PaperSimRequest) -> Result<AdapterFill, AdapterError> {
        if req.is_remote_trigger {
            return Err(AdapterError::PolicyDenied {
                adapter: "local-paper-sim".into(),
                reason: "remote order triggers are denied by default".into(),
            });
        }
        if req.account_id != self.account.account_id {
            return Err(AdapterError::WrongAccountIsolation {
                expected: self.account.account_id.clone(),
                actual: req.account_id,
            });
        }
        if req.symbol != self.symbol {
            return Err(AdapterError::SymbolMismatch(req.symbol));
        }
        if !self.seen_keys.insert(req.idempotency_key.clone()) {
            return Err(AdapterError::DuplicateAlert(req.idempotency_key));
        }
        let px = match req.side {
            Side::Buy => self.ask,
            Side::Sell => self.bid,
        };
        let fill = AdapterFill {
            fill_id: format!("SIM-FILL-{}", self.fills.len() + 1),
            account_id: req.account_id,
            symbol: req.symbol,
            side: req.side,
            quantity: req.quantity,
            fill_price: px,
            commission: dec!(1.50),
            currency: "USD".into(),
            filled_at_ms: req.requested_at_ms,
            is_paper_simulation: true,
            provenance: "LOCAL_PAPER_SIM_WAL".into(),
        };
        self.fills.push(fill.clone());
        Ok(fill)
    }

    fn health(&self, now_ms: i64) -> AdapterHealth {
        let age = (now_ms - self.last_quote_ms).max(0);
        let mut alerts = Vec::new();
        if age > 5_000 {
            alerts.push(format!("STALE_FEED_{age}ms"));
        }
        AdapterHealth {
            adapter_id: "local-paper-sim".into(),
            status: if alerts.is_empty() {
                ConnectionStatus::Connected
            } else {
                ConnectionStatus::Degraded
            },
            healthy: alerts.is_empty(),
            last_heartbeat_ms: self.last_quote_ms,
            feed_age_ms: age,
            alerts,
        }
    }
}

/// Fault-injectable MetaTrader 5 Read-Only Exporter adapter for contract failure testing.
#[derive(Debug, Clone)]
pub struct MockMt5ReadOnlyAdapter {
    pub connected: bool,
    pub account: AdapterAccountInfo,
    pub symbol: String,
    pub bid: Decimal,
    pub ask: Decimal,
    pub last_quote_ms: i64,
    pub max_feed_age_ms: i64,
    pub seen_events: HashSet<String>,
}

impl MockMt5ReadOnlyAdapter {
    pub fn demo(account_id: &str, symbol: &str, now_ms: i64) -> Self {
        Self {
            connected: true,
            account: AdapterAccountInfo {
                account_id: account_id.into(),
                provider: "MetaTrader5_Demo".into(),
                account_type: "BROKER_DEMO".into(),
                currency: "USD".into(),
                balance: dec!(100000),
                equity: dec!(100125),
                is_reset_flagged: false,
                provenance: "MT5_MQL5_READONLY_EXPORTER".into(),
            },
            symbol: symbol.into(),
            bid: dec!(2650.10),
            ask: dec!(2650.30),
            last_quote_ms: now_ms,
            max_feed_age_ms: 5_000,
            seen_events: HashSet::new(),
        }
    }
}

impl BrokerAdapter for MockMt5ReadOnlyAdapter {
    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            adapter_id: "mt5-mql5-bridge".into(),
            read_only_supported: true,
            paper_simulation_supported: false,
            live_order_endpoint_exposed: false,
            remote_order_trigger_allowed: false,
            max_feed_age_ms: self.max_feed_age_ms,
            supports_account_isolation: true,
        }
    }

    fn connection_status(&self) -> ConnectionStatus {
        if self.connected {
            ConnectionStatus::Connected
        } else {
            ConnectionStatus::Disconnected
        }
    }

    fn list_accounts_readonly(&self) -> Result<Vec<AdapterAccountInfo>, AdapterError> {
        if !self.connected {
            return Err(AdapterError::Disconnected("mt5-mql5-bridge".into()));
        }
        if self.account.is_reset_flagged {
            return Err(AdapterError::AccountResetDetected(
                self.account.account_id.clone(),
            ));
        }
        Ok(vec![self.account.clone()])
    }

    fn instrument_metadata(&self, symbol: &str) -> Result<AdapterInstrumentInfo, AdapterError> {
        if !self.connected {
            return Err(AdapterError::Disconnected("mt5-mql5-bridge".into()));
        }
        if symbol != self.symbol {
            return Err(AdapterError::SymbolMismatch(symbol.into()));
        }
        Ok(AdapterInstrumentInfo {
            symbol: self.symbol.clone(),
            broker_symbol: format!("{}.m", self.symbol),
            tick_size: dec!(0.01),
            contract_multiplier: dec!(100),
            currency: "USD".into(),
            provenance: "MT5_MQL5_READONLY_EXPORTER".into(),
        })
    }

    fn market_snapshot(
        &self,
        symbol: &str,
        now_ms: i64,
    ) -> Result<AdapterMarketSnapshot, AdapterError> {
        if !self.connected {
            return Err(AdapterError::Disconnected("mt5-mql5-bridge".into()));
        }
        if symbol != self.symbol {
            return Err(AdapterError::SymbolMismatch(symbol.into()));
        }
        let age = (now_ms - self.last_quote_ms).max(0);
        if age > self.max_feed_age_ms {
            return Err(AdapterError::StaleAlert {
                delay_ms: age,
                max_ms: self.max_feed_age_ms,
            });
        }
        Ok(AdapterMarketSnapshot {
            adapter_id: "mt5-mql5-bridge".into(),
            symbol: self.symbol.clone(),
            currency: "USD".into(),
            bid: self.bid,
            ask: self.ask,
            event_time_ms: self.last_quote_ms,
            freshness_age_ms: age,
            provenance: "MT5_MQL5_READONLY_EXPORTER".into(),
            is_synthetic: true,
        })
    }

    fn positions_readonly(&self, account_id: &str) -> Result<Vec<AdapterPosition>, AdapterError> {
        if !self.connected {
            return Err(AdapterError::Disconnected("mt5-mql5-bridge".into()));
        }
        if self.account.is_reset_flagged {
            return Err(AdapterError::AccountResetDetected(account_id.into()));
        }
        if account_id != self.account.account_id {
            return Err(AdapterError::WrongAccountIsolation {
                expected: self.account.account_id.clone(),
                actual: account_id.into(),
            });
        }
        Ok(vec![])
    }

    fn fills_readonly(&self, account_id: &str) -> Result<Vec<AdapterFill>, AdapterError> {
        if !self.connected {
            return Err(AdapterError::Disconnected("mt5-mql5-bridge".into()));
        }
        if account_id != self.account.account_id {
            return Err(AdapterError::WrongAccountIsolation {
                expected: self.account.account_id.clone(),
                actual: account_id.into(),
            });
        }
        Ok(vec![])
    }

    fn paper_simulate(&mut self, req: PaperSimRequest) -> Result<AdapterFill, AdapterError> {
        if !self.seen_events.insert(req.idempotency_key.clone()) {
            return Err(AdapterError::DuplicateAlert(req.idempotency_key));
        }
        Err(AdapterError::LiveExecutionForbidden(
            "mt5-mql5-bridge (read-only exporter)".into(),
        ))
    }

    fn health(&self, now_ms: i64) -> AdapterHealth {
        let age = (now_ms - self.last_quote_ms).max(0);
        let mut alerts = Vec::new();
        if !self.connected {
            alerts.push("DISCONNECTED".into());
        }
        if age > self.max_feed_age_ms {
            alerts.push(format!("STALE_FEED_{age}ms"));
        }
        if self.account.is_reset_flagged {
            alerts.push("ACCOUNT_RESET_RECONCILIATION_REQUIRED".into());
        }
        AdapterHealth {
            adapter_id: "mt5-mql5-bridge".into(),
            status: if !self.connected {
                ConnectionStatus::Disconnected
            } else if !alerts.is_empty() {
                ConnectionStatus::Degraded
            } else {
                ConnectionStatus::Connected
            },
            healthy: alerts.is_empty(),
            last_heartbeat_ms: self.last_quote_ms,
            feed_age_ms: age,
            alerts,
        }
    }
}

/// Policy-locked TopstepX / ProjectX adapter enforcing Mandatory V4 Compliance Override.
#[derive(Debug, Clone)]
pub struct MockTopstepPolicyLockedAdapter {
    pub account_id: String,
    pub last_quote_ms: i64,
}

impl MockTopstepPolicyLockedAdapter {
    pub fn new(account_id: &str, now_ms: i64) -> Self {
        Self {
            account_id: account_id.into(),
            last_quote_ms: now_ms,
        }
    }
}

impl BrokerAdapter for MockTopstepPolicyLockedAdapter {
    fn capabilities(&self) -> AdapterCapabilities {
        AdapterCapabilities {
            adapter_id: "topstepx-projectx".into(),
            read_only_supported: true,
            paper_simulation_supported: false,
            live_order_endpoint_exposed: false,
            remote_order_trigger_allowed: false,
            max_feed_age_ms: 5_000,
            supports_account_isolation: true,
        }
    }

    fn connection_status(&self) -> ConnectionStatus {
        ConnectionStatus::PolicyLockedReadOnly
    }

    fn list_accounts_readonly(&self) -> Result<Vec<AdapterAccountInfo>, AdapterError> {
        Ok(vec![AdapterAccountInfo {
            account_id: self.account_id.clone(),
            provider: "TopstepX_ProjectX".into(),
            account_type: "LIVE_FUNDED_POLICY_LOCKED".into(),
            currency: "USD".into(),
            balance: dec!(50000),
            equity: dec!(50000),
            is_reset_flagged: false,
            provenance: "TOPSTEP_POLICY_LOCKED_OBSERVATION_ONLY".into(),
        }])
    }

    fn instrument_metadata(&self, symbol: &str) -> Result<AdapterInstrumentInfo, AdapterError> {
        let reg = InstrumentRegistry::canonical();
        let spec = reg
            .resolve(symbol)
            .map_err(|_| AdapterError::SymbolMismatch(symbol.into()))?;
        Ok(AdapterInstrumentInfo {
            symbol: spec.symbol.clone(),
            broker_symbol: spec.symbol.clone(),
            tick_size: spec.tick_size,
            contract_multiplier: spec.contract_multiplier,
            currency: "USD".into(),
            provenance: "TOPSTEP_OBSERVATION_ONLY".into(),
        })
    }

    fn market_snapshot(
        &self,
        symbol: &str,
        now_ms: i64,
    ) -> Result<AdapterMarketSnapshot, AdapterError> {
        let age = (now_ms - self.last_quote_ms).max(0);
        Ok(AdapterMarketSnapshot {
            adapter_id: "topstepx-projectx".into(),
            symbol: symbol.into(),
            currency: "USD".into(),
            bid: dec!(21150.00),
            ask: dec!(21150.50),
            event_time_ms: self.last_quote_ms,
            freshness_age_ms: age,
            provenance: "TOPSTEP_POLICY_LOCKED_READONLY".into(),
            is_synthetic: true,
        })
    }

    fn positions_readonly(&self, account_id: &str) -> Result<Vec<AdapterPosition>, AdapterError> {
        if account_id != self.account_id {
            return Err(AdapterError::WrongAccountIsolation {
                expected: self.account_id.clone(),
                actual: account_id.into(),
            });
        }
        Ok(vec![])
    }

    fn fills_readonly(&self, account_id: &str) -> Result<Vec<AdapterFill>, AdapterError> {
        if account_id != self.account_id {
            return Err(AdapterError::WrongAccountIsolation {
                expected: self.account_id.clone(),
                actual: account_id.into(),
            });
        }
        Ok(vec![])
    }

    fn paper_simulate(&mut self, _req: PaperSimRequest) -> Result<AdapterFill, AdapterError> {
        Err(AdapterError::PolicyDenied {
            adapter: "topstepx-projectx".into(),
            reason: "Topstep Mandatory V4 Override: Live Funded ProjectX API & remote/automated order triggers are HARD DENIED; use LocalPaperSimAdapter for paper simulation.".into(),
        })
    }

    fn health(&self, now_ms: i64) -> AdapterHealth {
        AdapterHealth {
            adapter_id: "topstepx-projectx".into(),
            status: ConnectionStatus::PolicyLockedReadOnly,
            healthy: true,
            last_heartbeat_ms: self.last_quote_ms,
            feed_age_ms: (now_ms - self.last_quote_ms).max(0),
            alerts: vec!["POLICY_LOCKED_OBSERVATION_ONLY".into()],
        }
    }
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
            self.rejected
                .push((alert.event_id.clone(), "MALFORMED_MISSING_ID_OR_HASH".into()));
            return Err(AdapterError::MalformedAlert(
                "missing event_id or strategy_hash".into(),
            ));
        }
        if !alert.is_closed_bar {
            self.rejected.push((
                alert.event_id.clone(),
                "UNCLOSED_INTRABAR_ALERT_REJECTED".into(),
            ));
            return Err(AdapterError::MalformedAlert(
                "only closed-bar alerts accepted by default".into(),
            ));
        }
        if self.seen_event_ids.contains(&alert.event_id) {
            self.rejected
                .push((alert.event_id.clone(), "DUPLICATE_ALERT".into()));
            return Err(AdapterError::DuplicateAlert(alert.event_id));
        }
        let delay = (alert.arrival_time_ms - alert.bar_time_ms).max(0);
        if delay > max_delay_ms {
            self.rejected
                .push((alert.event_id.clone(), format!("STALE_ALERT_{delay}ms")));
            return Err(AdapterError::StaleAlert {
                delay_ms: delay,
                max_ms: max_delay_ms,
            });
        }
        self.seen_event_ids.insert(alert.event_id.clone());
        self.accepted.push(alert);
        Ok(())
    }

    pub fn restore_accepted(&mut self, alerts: Vec<TradingViewPaperAlert>) {
        for a in alerts {
            self.seen_event_ids.insert(a.event_id.clone());
            self.accepted.push(a);
        }
    }

    /// Compares TradingView forward-paper alerts against Rust replay signals on matching symbol & side
    /// within `max_timing_diff_ms`, measuring timing lag and price divergence (`TRADINGVIEW_VALIDATION.md`).
    pub fn compare_against_rust_replay(
        &self,
        rust_signals: &[RustReplaySignalRef],
        max_timing_diff_ms: i64,
    ) -> ForwardParityReport {
        use rust_decimal::prelude::ToPrimitive;

        let mut used_rust = vec![false; rust_signals.len()];
        let mut matches = Vec::new();
        let mut unmatched_tv_ids = Vec::new();

        for alert in &self.accepted {
            let mut best: Option<(usize, i64)> = None;
            for (i, rs) in rust_signals.iter().enumerate() {
                if used_rust[i]
                    || !rs.symbol.eq_ignore_ascii_case(&alert.symbol)
                    || rs.side != alert.side
                {
                    continue;
                }
                let diff = (alert.bar_time_ms - rs.timestamp_ms).abs();
                if diff <= max_timing_diff_ms && best.is_none_or(|(_, bd)| diff < bd) {
                    best = Some((i, diff));
                }
            }
            if let Some((idx, abs_diff)) = best {
                used_rust[idx] = true;
                let rs = &rust_signals[idx];
                let tv_px = alert.signal_price.to_f64().unwrap_or(0.0);
                let rs_px = rs.price.to_f64().unwrap_or(0.0);
                let price_diff_bps = if rs_px > 0.0 {
                    (((tv_px - rs_px).abs() / rs_px) * 10_000.0 * 100.0).round() / 100.0
                } else {
                    0.0
                };
                matches.push(ForwardParityMatch {
                    tv_event_id: alert.event_id.clone(),
                    rust_signal_id: rs.signal_id.clone(),
                    symbol: alert.symbol.clone(),
                    side: alert.side,
                    timing_diff_ms: alert.bar_time_ms - rs.timestamp_ms,
                    abs_timing_diff_ms: abs_diff,
                    arrival_latency_ms: (alert.arrival_time_ms - alert.bar_time_ms).max(0),
                    price_diff_bps,
                });
            } else {
                unmatched_tv_ids.push(alert.event_id.clone());
            }
        }

        let unmatched_rust_ids: Vec<String> = rust_signals
            .iter()
            .enumerate()
            .filter(|(i, _)| !used_rust[*i])
            .map(|(_, rs)| rs.signal_id.clone())
            .collect();

        let matched_count = matches.len();
        let mean_abs_timing_diff_ms = if matched_count > 0 {
            ((matches.iter().map(|m| m.abs_timing_diff_ms as f64).sum::<f64>()
                / matched_count as f64)
                * 100.0)
                .round()
                / 100.0
        } else {
            0.0
        };
        let max_observed_timing_diff_ms = matches
            .iter()
            .map(|m| m.abs_timing_diff_ms)
            .max()
            .unwrap_or(0);
        let mean_price_diff_bps = if matched_count > 0 {
            ((matches.iter().map(|m| m.price_diff_bps).sum::<f64>() / matched_count as f64) * 100.0)
                .round()
                / 100.0
        } else {
            0.0
        };
        let denom = self.accepted.len().max(rust_signals.len());
        let parity_rate = if denom > 0 {
            ((matched_count as f64 / denom as f64) * 1000.0).round() / 1000.0
        } else {
            1.0
        };

        ForwardParityReport {
            tv_accepted_count: self.accepted.len(),
            rust_signal_count: rust_signals.len(),
            matched_count,
            parity_rate,
            mean_abs_timing_diff_ms,
            max_observed_timing_diff_ms,
            mean_price_diff_bps,
            unmatched_tv_ids,
            unmatched_rust_ids,
            matches,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RustReplaySignalRef {
    pub signal_id: String,
    pub symbol: String,
    pub side: Side,
    pub timestamp_ms: i64,
    pub price: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForwardParityMatch {
    pub tv_event_id: String,
    pub rust_signal_id: String,
    pub symbol: String,
    pub side: Side,
    pub timing_diff_ms: i64,
    pub abs_timing_diff_ms: i64,
    pub arrival_latency_ms: i64,
    pub price_diff_bps: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ForwardParityReport {
    pub tv_accepted_count: usize,
    pub rust_signal_count: usize,
    pub matched_count: usize,
    pub parity_rate: f64,
    pub mean_abs_timing_diff_ms: f64,
    pub max_observed_timing_diff_ms: i64,
    pub mean_price_diff_bps: f64,
    pub unmatched_tv_ids: Vec<String>,
    pub unmatched_rust_ids: Vec<String>,
    pub matches: Vec<ForwardParityMatch>,
}

/// Strictly read-only MetaTrader 4 / MetaTrader 5 account & quote snapshot emitted by
/// `adapters/metatrader/TraddyReadOnlyExporter.mq4` or `TraddyReadOnlyExporter.mq5`.
/// Fails closed if `read_only != true`, adapter is unrecognized, or prices/balances are invalid.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MtReadOnlySnapshot {
    pub adapter: String,
    pub timestamp_utc: i64,
    pub account_type: String,
    pub currency: String,
    pub symbol: String,
    pub bid: Decimal,
    pub ask: Decimal,
    pub balance: Decimal,
    pub equity: Decimal,
    pub open_orders: u32,
    pub read_only: bool,
}

impl MtReadOnlySnapshot {
    pub fn validate(&self) -> Result<(), AdapterError> {
        if !self.read_only {
            return Err(AdapterError::LiveExecutionForbidden(self.adapter.clone()));
        }
        if !matches!(
            self.adapter.as_str(),
            "mt4-mql4-readonly" | "mt5-mql5-readonly"
        ) {
            return Err(AdapterError::MalformedAlert(format!(
                "unsupported MetaTrader adapter '{}'",
                self.adapter
            )));
        }
        if self.symbol.trim().is_empty() || self.currency.trim().is_empty() {
            return Err(AdapterError::MalformedAlert(
                "symbol and currency are required".into(),
            ));
        }
        if self.bid <= Decimal::ZERO || self.ask < self.bid {
            return Err(AdapterError::MalformedAlert(
                "invalid bid/ask quote in MT snapshot".into(),
            ));
        }
        if self.balance < Decimal::ZERO || self.equity < Decimal::ZERO {
            return Err(AdapterError::MalformedAlert(
                "negative balance/equity in MT snapshot".into(),
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn metatrader_snapshot_enforces_strict_readonly_flag() {
        let good = MtReadOnlySnapshot {
            adapter: "mt5-mql5-readonly".into(),
            timestamp_utc: 1_798_200_000,
            account_type: "BROKER_DEMO".into(),
            currency: "USD".into(),
            symbol: "XAUUSD".into(),
            bid: dec!(2650.10),
            ask: dec!(2650.30),
            balance: dec!(100000.00),
            equity: dec!(100125.50),
            open_orders: 1,
            read_only: true,
        };
        assert!(good.validate().is_ok());

        let mut bad_live = good.clone();
        bad_live.read_only = false;
        assert_eq!(
            bad_live.validate().unwrap_err(),
            AdapterError::LiveExecutionForbidden("mt5-mql5-readonly".into())
        );
    }

    #[test]
    fn broker_adapter_contract_enforces_all_seven_failure_modes() {
        let now = 1_798_200_000_000i64;
        // 1. LocalPaperSimAdapter happy path + duplicate + wrong account + remote trigger denial
        let mut local = LocalPaperSimAdapter::new("LOCAL-PAPER-01", "XAUUSD", dec!(2650.00), dec!(2650.20), now);
        assert!(!local.capabilities().live_order_endpoint_exposed);
        assert_eq!(local.connection_status(), ConnectionStatus::Connected);
        assert!(local.health(now + 100).healthy);
        assert!(local.instrument_metadata("XAUUSD").is_ok());
        assert!(local.market_snapshot("XAUUSD", now + 200).is_ok());

        let req = PaperSimRequest {
            idempotency_key: "K-1".into(),
            account_id: "LOCAL-PAPER-01".into(),
            symbol: "XAUUSD".into(),
            side: Side::Buy,
            quantity: dec!(0.10),
            requested_at_ms: now + 300,
            is_remote_trigger: false,
        };
        assert!(local.paper_simulate(req.clone()).is_ok());
        // Duplicate event
        assert_eq!(
            local.paper_simulate(req.clone()).unwrap_err(),
            AdapterError::DuplicateAlert("K-1".into())
        );
        // Remote trigger hard denied
        let mut remote_req = req.clone();
        remote_req.idempotency_key = "K-2".into();
        remote_req.is_remote_trigger = true;
        assert!(matches!(
            local.paper_simulate(remote_req),
            Err(AdapterError::PolicyDenied { .. })
        ));

        // 2. MockMt5ReadOnlyAdapter: disconnect, stale feed, wrong account, symbol mismatch, account reset
        let mut mt5 = MockMt5ReadOnlyAdapter::demo("MT5-DEMO-01", "XAUUSD", now);
        assert_eq!(mt5.list_accounts_readonly().unwrap().len(), 1);
        // Symbol mismatch
        assert!(matches!(
            mt5.market_snapshot("NASDAQ_UNRESOLVED", now + 100),
            Err(AdapterError::SymbolMismatch(_))
        ));
        // Stale feed (>5000ms)
        assert!(matches!(
            mt5.market_snapshot("XAUUSD", now + 15_000),
            Err(AdapterError::StaleAlert { .. })
        ));
        assert!(!mt5.health(now + 15_000).healthy);
        // Wrong account isolation
        assert!(matches!(
            mt5.positions_readonly("LIVE-99"),
            Err(AdapterError::WrongAccountIsolation { .. })
        ));
        // Account reset detection
        mt5.account.is_reset_flagged = true;
        assert!(matches!(
            mt5.list_accounts_readonly(),
            Err(AdapterError::AccountResetDetected(_))
        ));
        mt5.account.is_reset_flagged = false;
        // Disconnect
        mt5.connected = false;
        assert_eq!(mt5.connection_status(), ConnectionStatus::Disconnected);
        assert!(matches!(
            mt5.market_snapshot("XAUUSD", now + 100),
            Err(AdapterError::Disconnected(_))
        ));

        // 3. MockTopstepPolicyLockedAdapter: hard denies automated/paper API & exposes read-only observation only
        let mut topstep = MockTopstepPolicyLockedAdapter::new("TOPSTEP-XFA-01", now);
        assert_eq!(topstep.connection_status(), ConnectionStatus::PolicyLockedReadOnly);
        assert!(!topstep.capabilities().paper_simulation_supported);
        assert!(!topstep.capabilities().remote_order_trigger_allowed);
        assert!(matches!(
            topstep.paper_simulate(PaperSimRequest {
                idempotency_key: "TS-1".into(),
                account_id: "TOPSTEP-XFA-01".into(),
                symbol: "MNQ".into(),
                side: Side::Buy,
                quantity: dec!(1),
                requested_at_ms: now + 100,
                is_remote_trigger: false,
            }),
            Err(AdapterError::PolicyDenied { .. })
        ));
    }

    #[test]
    fn forward_paper_parity_comparison_measures_timing_and_price_diffs() {
        let mut ledger = ForwardPaperLedger::default();
        ledger
            .ingest_alert(
                TradingViewPaperAlert {
                    event_id: "TV-PAR-1".into(),
                    bar_time_ms: 1_793_626_200_000,
                    arrival_time_ms: 1_793_626_201_200,
                    strategy_hash: "hash1".into(),
                    symbol: "XAUUSD".into(),
                    feed: "OANDA".into(),
                    side: Side::Buy,
                    signal_price: dec!(2652.65),
                    stop_loss: dec!(2648.00),
                    take_profit: dec!(2666.00),
                    evidence_id: "ICC-R05".into(),
                    is_closed_bar: true,
                },
                10_000,
            )
            .unwrap();
        let rep = ledger.compare_against_rust_replay(
            &[RustReplaySignalRef {
                signal_id: "RUST-1".into(),
                symbol: "XAUUSD".into(),
                side: Side::Buy,
                timestamp_ms: 1_793_626_200_500,
                price: dec!(2650.00),
            }],
            60_000,
        );
        assert_eq!(rep.matched_count, 1);
        assert_eq!(rep.parity_rate, 1.0);
        assert_eq!(rep.mean_abs_timing_diff_ms, 500.0);
        assert_eq!(rep.mean_price_diff_bps, 10.0);
    }

    #[test]
    fn ont09_stale_alert_does_not_poison_dedupe_cache() {
        let mut ledger = ForwardPaperLedger::default();
        let stale = TradingViewPaperAlert {
            event_id: "TV-RETRY-1".into(),
            bar_time_ms: 1_000_000,
            arrival_time_ms: 1_050_000, // 50s stale > 10s
            strategy_hash: "h1".into(),
            symbol: "XAUUSD".into(),
            feed: "OANDA".into(),
            side: Side::Buy,
            signal_price: dec!(2650.00),
            stop_loss: dec!(2645.00),
            take_profit: dec!(2665.00),
            evidence_id: "ICC-R05".into(),
            is_closed_bar: true,
        };
        assert!(matches!(
            ledger.ingest_alert(stale, 10_000),
            Err(AdapterError::StaleAlert { .. })
        ));
        // Corrected arrival timestamp with same event_id MUST NOT fail as DuplicateAlert!
        let fresh = TradingViewPaperAlert {
            event_id: "TV-RETRY-1".into(),
            bar_time_ms: 1_000_000,
            arrival_time_ms: 1_001_000,
            strategy_hash: "h1".into(),
            symbol: "XAUUSD".into(),
            feed: "OANDA".into(),
            side: Side::Buy,
            signal_price: dec!(2650.00),
            stop_loss: dec!(2645.00),
            take_profit: dec!(2665.00),
            evidence_id: "ICC-R05".into(),
            is_closed_bar: true,
        };
        assert!(ledger.ingest_alert(fresh, 10_000).is_ok());
    }
}
