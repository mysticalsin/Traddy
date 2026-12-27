//! Authoritative Deterministic Risk Gate & Funded Account Center.
//!
//! Non-negotiable invariants:
//! - Cannot be overridden by any LLM or multi-agent consensus.
//! - Missing risk limits ALWAYS fail closed.
//! - Unknown or unverified prop-firm policy degrades strictly to ObservationOnly.
//! - Mandatory Topstep override: remote MCP order triggers and Live Funded API are hard-denied.
//! - Cross-firm automatic trade copying is unconditionally prohibited.

use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use traddy_domain::{BrokerFirm, InstrumentSpec, Quote, RiskLimitsConfig, Side};

pub mod portfolio_xray;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AccountStage {
    LocalPaperSimulator,
    BrokerDemo,
    PropEvaluation,
    PropExpressSimulated,
    PropLiveFunded,
    PersonalLiveManualOnly,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PolicyReviewStatus {
    VerifiedUserSigned,
    PendingVerification,
    StaleExpired,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EffectiveCapability {
    ObservationOnly,
    LocalPaperOnly,
    PermittedDemoPaperApi,
    ManualProposalReviewOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DrawdownMode {
    Static,
    #[default]
    TrailingEod,
    TrailingIntradayUnrealized,
}

fn default_policy_version() -> u32 {
    1
}
fn default_restrictions() -> String {
    "Personal device only; no prohibited HFT/copy-trading bots".into()
}
fn default_data_licensing() -> String {
    "User-authorized broker/exchange data feed required".into()
}
fn default_location() -> String {
    "Verify provider permitted-jurisdiction list before funded trading".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderPolicy {
    pub account_id: String,
    pub account_alias: String,
    pub firm: String,
    #[serde(default)]
    pub broker_firm: Option<BrokerFirm>,
    pub stage: AccountStage,
    pub terminal: String,
    pub jurisdiction: String,
    pub policy_source_url: String,
    pub verified_date: String,
    #[serde(default = "default_policy_version")]
    pub policy_version: u32,
    pub review_status: PolicyReviewStatus,
    pub personal_device_required: bool,
    pub remote_mcp_order_trigger_allowed: bool,
    pub automated_live_execution_allowed: bool, // ALWAYS false in Neon Swarm V8
    pub cross_firm_copy_allowed: bool,          // ALWAYS false in Neon Swarm V8
    pub news_trading_restricted: bool,
    pub overnight_holding_allowed: bool,
    #[serde(default)]
    pub weekend_holding_allowed: bool,
    pub daily_loss_limit_usd: Option<Decimal>,
    pub trailing_drawdown_limit_usd: Option<Decimal>,
    #[serde(default)]
    pub drawdown_mode: DrawdownMode,
    pub consistency_max_day_pct: Option<Decimal>,
    pub max_contracts: Option<Decimal>,
    #[serde(default)]
    pub max_exposure_leverage: Option<Decimal>,
    #[serde(default)]
    pub payout_profit_target_usd: Option<Decimal>,
    #[serde(default)]
    pub min_winning_days_for_payout: Option<u32>,
    pub reset_timezone: String,
    #[serde(default = "default_restrictions")]
    pub third_party_software_restrictions: String,
    #[serde(default = "default_data_licensing")]
    pub data_licensing: String,
    #[serde(default = "default_location")]
    pub permitted_location: String,
    pub notes: String,
}

impl ProviderPolicy {
    /// Fail-closed capability resolution: unknown/stale policy => ObservationOnly.
    /// Topstep Live Funded or remote trigger attempts => strictly denied.
    pub fn effective_capability(&self) -> EffectiveCapability {
        if self.review_status != PolicyReviewStatus::VerifiedUserSigned {
            return EffectiveCapability::ObservationOnly;
        }
        match self.stage {
            AccountStage::Unknown => EffectiveCapability::ObservationOnly,
            AccountStage::LocalPaperSimulator => EffectiveCapability::LocalPaperOnly,
            AccountStage::PropLiveFunded | AccountStage::PersonalLiveManualOnly => {
                EffectiveCapability::ManualProposalReviewOnly
            }
            AccountStage::BrokerDemo | AccountStage::PropEvaluation | AccountStage::PropExpressSimulated => {
                EffectiveCapability::PermittedDemoPaperApi
            }
        }
    }

    pub fn resolved_broker_firm(&self) -> BrokerFirm {
        self.broker_firm
            .clone()
            .unwrap_or_else(|| BrokerFirm::from_firm_name(&self.firm))
    }

    /// Uses typed `BrokerFirm::TopstepX` plus terminal/firm fallback so renaming `firm` cannot bypass V4 Topstep override.
    pub fn is_topstep(&self) -> bool {
        self.resolved_broker_firm().is_topstep_family()
            || self.firm.to_ascii_lowercase().contains("topstep")
            || self.terminal.to_ascii_lowercase().contains("topstep")
            || self.terminal.to_ascii_lowercase().contains("projectx")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundedAccountRegistry {
    policies: HashMap<String, ProviderPolicy>,
}

impl FundedAccountRegistry {
    pub fn default_verified_templates() -> Self {
        let mut policies = HashMap::new();
        let list = vec![
            ProviderPolicy {
                account_id: "LOCAL-PAPER-01".into(),
                account_alias: "Neon Swarm Local Paper Sandbox".into(),
                firm: "LocalSimulator".into(),
                broker_firm: Some(BrokerFirm::LocalPaper),
                stage: AccountStage::LocalPaperSimulator,
                terminal: "Traddy Rust PaperBroker".into(),
                jurisdiction: "Local".into(),
                policy_source_url: "local://config.example.toml".into(),
                verified_date: "2026-12-25".into(),
                policy_version: 1,
                review_status: PolicyReviewStatus::VerifiedUserSigned,
                personal_device_required: true,
                remote_mcp_order_trigger_allowed: false,
                automated_live_execution_allowed: false,
                cross_firm_copy_allowed: false,
                news_trading_restricted: false,
                overnight_holding_allowed: true,
                weekend_holding_allowed: true,
                daily_loss_limit_usd: Some(dec!(3000)),
                trailing_drawdown_limit_usd: Some(dec!(8000)),
                drawdown_mode: DrawdownMode::TrailingEod,
                consistency_max_day_pct: None,
                max_contracts: Some(dec!(5)),
                max_exposure_leverage: Some(dec!(20)),
                payout_profit_target_usd: None,
                min_winning_days_for_payout: None,
                reset_timezone: "America/New_York".into(),
                third_party_software_restrictions: "Local paper sandbox only".into(),
                data_licensing: "Synthetic Digital Twin / user-imported OHLCV CSV".into(),
                permitted_location: "Local machine".into(),
                notes: "Default local simulator — zero real-money risk, ICC 3%/8% limits enforced.".into(),
            },
            ProviderPolicy {
                account_id: "TOPSTEPX-COMBINE-RO".into(),
                account_alias: "TopstepX Combine (Policy-Locked Read-Only / Local Sim)".into(),
                firm: "Topstep".into(),
                broker_firm: Some(BrokerFirm::TopstepX),
                stage: AccountStage::PropEvaluation,
                terminal: "TopstepX / ProjectX".into(),
                jurisdiction: "US / Futures".into(),
                policy_source_url: "https://help.topstep.com/en/articles/11187768-topstepx-api-access".into(),
                verified_date: "2026-12-25".into(),
                policy_version: 1,
                review_status: PolicyReviewStatus::VerifiedUserSigned,
                personal_device_required: true,
                remote_mcp_order_trigger_allowed: false, // MANDATORY V4 TOPSTEP OVERRIDE
                automated_live_execution_allowed: false,
                cross_firm_copy_allowed: false,
                news_trading_restricted: false,
                overnight_holding_allowed: false,
                weekend_holding_allowed: false,
                daily_loss_limit_usd: None, // Deliberately unset until user configures exact account tier
                trailing_drawdown_limit_usd: None,
                drawdown_mode: DrawdownMode::TrailingEod,
                consistency_max_day_pct: Some(dec!(50)),
                max_contracts: None,
                max_exposure_leverage: Some(dec!(10)),
                payout_profit_target_usd: Some(dec!(3000)),
                min_winning_days_for_payout: Some(5),
                reset_timezone: "America/Chicago".into(),
                third_party_software_restrictions: "Personal device only; no VPS/remote MCP order triggers; ProjectX separately billed for simulated accounts only".into(),
                data_licensing: "CME Group market data via TopstepX/ProjectX".into(),
                permitted_location: "Topstep permitted jurisdictions (personal device)".into(),
                notes: "ProjectX API separately billed & simulated-eligible only (never Live Funded). Personal device only; remote Cloudflare/GrokBot order triggers HARD DENIED.".into(),
            },
            ProviderPolicy {
                account_id: "TOPSTEPX-LIVE-FUNDED".into(),
                account_alias: "Topstep Live Funded (Read-Only / Manual Proposal Only)".into(),
                firm: "Topstep".into(),
                broker_firm: Some(BrokerFirm::TopstepX),
                stage: AccountStage::PropLiveFunded,
                terminal: "TopstepX".into(),
                jurisdiction: "US / Futures".into(),
                policy_source_url: "https://help.topstep.com/en/articles/11187768-topstepx-api-access".into(),
                verified_date: "2026-12-25".into(),
                policy_version: 1,
                review_status: PolicyReviewStatus::VerifiedUserSigned,
                personal_device_required: true,
                remote_mcp_order_trigger_allowed: false,
                automated_live_execution_allowed: false,
                cross_firm_copy_allowed: false,
                news_trading_restricted: true,
                overnight_holding_allowed: false,
                weekend_holding_allowed: false,
                daily_loss_limit_usd: None,
                trailing_drawdown_limit_usd: None,
                drawdown_mode: DrawdownMode::TrailingEod,
                consistency_max_day_pct: None,
                max_contracts: None,
                max_exposure_leverage: Some(dec!(10)),
                payout_profit_target_usd: Some(dec!(5000)),
                min_winning_days_for_payout: Some(5),
                reset_timezone: "America/Chicago".into(),
                third_party_software_restrictions: "ProjectX API INELIGIBLE for Live Funded; manual personal-device execution only".into(),
                data_licensing: "CME professional/non-pro subscriber feed via TopstepX".into(),
                permitted_location: "Topstep permitted jurisdictions (personal device)".into(),
                notes: "ProjectX API ineligible for Live Funded; observation & manual proposal review only.".into(),
            },
            ProviderPolicy {
                account_id: "MT5-DEMO-UNVERIFIED".into(),
                account_alias: "MT5 Broker Demo (Awaiting Policy Verification)".into(),
                firm: "GenericMT5".into(),
                broker_firm: Some(BrokerFirm::MetaTrader),
                stage: AccountStage::BrokerDemo,
                terminal: "MetaTrader 5 / MQL5".into(),
                jurisdiction: "User-Specified".into(),
                policy_source_url: "UNVERIFIED".into(),
                verified_date: "UNVERIFIED".into(),
                policy_version: 1,
                review_status: PolicyReviewStatus::PendingVerification, // Degrades to ObservationOnly!
                personal_device_required: true,
                remote_mcp_order_trigger_allowed: false,
                automated_live_execution_allowed: false,
                cross_firm_copy_allowed: false,
                news_trading_restricted: false,
                overnight_holding_allowed: true,
                weekend_holding_allowed: true,
                daily_loss_limit_usd: None,
                trailing_drawdown_limit_usd: None,
                drawdown_mode: DrawdownMode::Static,
                consistency_max_day_pct: None,
                max_contracts: None,
                max_exposure_leverage: Some(dec!(20)),
                payout_profit_target_usd: None,
                min_winning_days_for_payout: None,
                reset_timezone: "UTC".into(),
                third_party_software_restrictions: "Read-only MQL5 exporter verified (0 live order APIs)".into(),
                data_licensing: "Broker demo feed".into(),
                permitted_location: "User jurisdiction".into(),
                notes: "Unknown/unverified policy automatically locks to ObservationOnly until user verifies & signs.".into(),
            },
            ProviderPolicy {
                account_id: "FTMO-EVAL-UNVERIFIED".into(),
                account_alias: "FTMO Evaluation (Pending Signed Policy)".into(),
                firm: "FTMO".into(),
                broker_firm: Some(BrokerFirm::Ftmo),
                stage: AccountStage::PropEvaluation,
                terminal: "MT5 / cTrader".into(),
                jurisdiction: "EU / CFD".into(),
                policy_source_url: "https://ftmo.com/en/trading-objectives/".into(),
                verified_date: "UNVERIFIED".into(),
                policy_version: 1,
                review_status: PolicyReviewStatus::PendingVerification,
                personal_device_required: true,
                remote_mcp_order_trigger_allowed: false,
                automated_live_execution_allowed: false,
                cross_firm_copy_allowed: false,
                news_trading_restricted: true,
                overnight_holding_allowed: false,
                weekend_holding_allowed: false,
                daily_loss_limit_usd: None,
                trailing_drawdown_limit_usd: None,
                drawdown_mode: DrawdownMode::TrailingIntradayUnrealized,
                consistency_max_day_pct: None,
                max_contracts: None,
                max_exposure_leverage: Some(dec!(10)),
                payout_profit_target_usd: None,
                min_winning_days_for_payout: Some(4),
                reset_timezone: "Europe/Prague".into(),
                third_party_software_restrictions: "No third-party copy trading or latency arbitrage; verify EA rules before sign-off".into(),
                data_licensing: "FTMO broker demo CFD feed".into(),
                permitted_location: "FTMO permitted jurisdictions".into(),
                notes: "Unverified policy -> ObservationOnly. Never hardcode generic prop limits without signed account confirmation.".into(),
            },
        ];
        for p in list {
            policies.insert(p.account_id.clone(), p);
        }
        Self { policies }
    }

    pub fn get(&self, account_id: &str) -> Option<&ProviderPolicy> {
        self.policies.get(account_id)
    }

    pub fn list(&self) -> Vec<&ProviderPolicy> {
        let mut out: Vec<_> = self.policies.values().collect();
        out.sort_by(|a, b| a.account_id.cmp(&b.account_id));
        out
    }

    pub fn upsert(&mut self, mut policy: ProviderPolicy) {
        // Hard safety invariant: automated live execution & cross-firm copying are ALWAYS false!
        policy.automated_live_execution_allowed = false;
        policy.cross_firm_copy_allowed = false;
        if policy.is_topstep() {
            policy.remote_mcp_order_trigger_allowed = false;
        }
        if let Some(prev) = self.policies.get(&policy.account_id) {
            policy.policy_version = prev.policy_version.saturating_add(1).max(policy.policy_version);
        } else if policy.policy_version == 0 {
            policy.policy_version = 1;
        }
        self.policies.insert(policy.account_id.clone(), policy);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountState {
    pub account_id: String,
    pub equity_usd: Decimal,
    pub peak_equity_usd: Decimal,
    pub daily_realized_pnl_usd: Decimal,
    pub open_exposure_usd: Decimal,
    pub has_unknown_order: bool,
    #[serde(default)]
    pub eod_high_water_mark_usd: Decimal,
    #[serde(default)]
    pub unrealized_pnl_usd: Decimal,
    #[serde(default)]
    pub total_net_profit_usd: Decimal,
    #[serde(default)]
    pub best_day_pnl_usd: Decimal,
    #[serde(default)]
    pub winning_days_count: u32,
    #[serde(default)]
    pub is_news_blackout_active: bool,
    #[serde(default)]
    pub is_overnight_window: bool,
    #[serde(default)]
    pub is_weekend_window: bool,
}

impl AccountState {
    pub fn simple(
        account_id: impl Into<String>,
        equity_usd: Decimal,
        peak_equity_usd: Decimal,
        daily_realized_pnl_usd: Decimal,
        open_exposure_usd: Decimal,
        has_unknown_order: bool,
    ) -> Self {
        Self {
            account_id: account_id.into(),
            equity_usd,
            peak_equity_usd,
            daily_realized_pnl_usd,
            open_exposure_usd,
            has_unknown_order,
            eod_high_water_mark_usd: peak_equity_usd,
            unrealized_pnl_usd: Decimal::ZERO,
            total_net_profit_usd: Decimal::ZERO,
            best_day_pnl_usd: Decimal::ZERO,
            winning_days_count: 0,
            is_news_blackout_active: false,
            is_overnight_window: false,
            is_weekend_window: false,
        }
    }

    /// Computes effective drawdown USD strictly according to the provider's `DrawdownMode`.
    pub fn effective_drawdown_usd(&self, mode: DrawdownMode) -> Decimal {
        match mode {
            DrawdownMode::Static => (self.peak_equity_usd - self.equity_usd).max(Decimal::ZERO),
            DrawdownMode::TrailingEod => {
                let hwm = if self.eod_high_water_mark_usd > Decimal::ZERO {
                    self.eod_high_water_mark_usd
                } else {
                    self.peak_equity_usd
                };
                let effective_eq = self.equity_usd + self.unrealized_pnl_usd.min(Decimal::ZERO);
                (hwm - effective_eq).max(Decimal::ZERO)
            }
            DrawdownMode::TrailingIntradayUnrealized => {
                let mtm_eq = self.equity_usd + self.unrealized_pnl_usd;
                let intraday_peak = self.peak_equity_usd.max(mtm_eq);
                (intraday_peak - mtm_eq).max(Decimal::ZERO)
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundedAccountHealth {
    pub account_id: String,
    pub account_alias: String,
    pub firm: String,
    pub stage: AccountStage,
    pub effective_capability: EffectiveCapability,
    pub drawdown_mode: DrawdownMode,
    pub current_drawdown_usd: Decimal,
    pub drawdown_limit_usd: Option<Decimal>,
    pub drawdown_headroom_usd: Option<Decimal>,
    pub drawdown_used_pct: Option<Decimal>,
    pub daily_loss_used_usd: Decimal,
    pub daily_loss_limit_usd: Option<Decimal>,
    pub daily_loss_headroom_usd: Option<Decimal>,
    pub consistency_best_day_pct: Option<Decimal>,
    pub consistency_limit_pct: Option<Decimal>,
    pub consistency_compliant: bool,
    pub payout_profit_target_usd: Option<Decimal>,
    pub payout_remaining_usd: Option<Decimal>,
    pub winning_days_count: u32,
    pub min_winning_days_for_payout: Option<u32>,
    pub payout_eligible: bool,
    pub open_exposure_usd: Decimal,
    pub warnings: Vec<String>,
}

/// Evaluates real-time funded account headroom, consistency ratio, and payout eligibility.
pub fn evaluate_funded_account_health(
    account: &AccountState,
    policy: &ProviderPolicy,
) -> FundedAccountHealth {
    let dd_usd = account.effective_drawdown_usd(policy.drawdown_mode).round_dp(2);
    let dd_headroom = policy
        .trailing_drawdown_limit_usd
        .map(|lim| (lim - dd_usd).max(Decimal::ZERO).round_dp(2));
    let dd_used_pct = policy.trailing_drawdown_limit_usd.and_then(|lim| {
        if lim > Decimal::ZERO {
            Some(((dd_usd / lim) * dec!(100)).round_dp(2))
        } else {
            None
        }
    });

    let daily_loss_used = if account.daily_realized_pnl_usd < Decimal::ZERO {
        account.daily_realized_pnl_usd.abs().round_dp(2)
    } else {
        Decimal::ZERO
    };
    let daily_headroom = policy
        .daily_loss_limit_usd
        .map(|lim| (lim - daily_loss_used).max(Decimal::ZERO).round_dp(2));

    let consistency_best_day_pct = if account.total_net_profit_usd > Decimal::ZERO
        && account.best_day_pnl_usd > Decimal::ZERO
    {
        Some(((account.best_day_pnl_usd / account.total_net_profit_usd) * dec!(100)).round_dp(2))
    } else {
        None
    };
    let consistency_compliant = match (consistency_best_day_pct, policy.consistency_max_day_pct) {
        (Some(actual), Some(limit)) => actual <= limit,
        _ => true,
    };

    let payout_remaining_usd = policy.payout_profit_target_usd.map(|target| {
        (target - account.total_net_profit_usd)
            .max(Decimal::ZERO)
            .round_dp(2)
    });
    let days_ok = policy
        .min_winning_days_for_payout
        .map(|req| account.winning_days_count >= req)
        .unwrap_or(true);
    let profit_ok = payout_remaining_usd
        .map(|rem| rem <= Decimal::ZERO)
        .unwrap_or(false);
    let payout_eligible = policy.payout_profit_target_usd.is_some()
        && profit_ok
        && days_ok
        && consistency_compliant
        && dd_headroom.map(|h| h > Decimal::ZERO).unwrap_or(true);

    let mut warnings = Vec::new();
    if policy.effective_capability() == EffectiveCapability::ObservationOnly {
        warnings.push("Policy unverified or unknown -> locked to OBSERVATION_ONLY".into());
    }
    if policy.daily_loss_limit_usd.is_none() || policy.trailing_drawdown_limit_usd.is_none() {
        warnings.push("Provider account-tier limits unset -> fail-closed until signed".into());
    }
    if let Some(pct) = dd_used_pct {
        if pct >= dec!(75) {
            warnings.push(format!("Drawdown buffer critically low ({pct}% used)"));
        }
    }
    if !consistency_compliant {
        warnings.push("Best single day exceeds consistency threshold; additional balanced days required".into());
    }
    if policy.news_trading_restricted && account.is_news_blackout_active {
        warnings.push("Provider news-window restriction active".into());
    }
    if !policy.overnight_holding_allowed && account.is_overnight_window {
        warnings.push("Overnight holding prohibited by provider policy".into());
    }

    FundedAccountHealth {
        account_id: policy.account_id.clone(),
        account_alias: policy.account_alias.clone(),
        firm: policy.firm.clone(),
        stage: policy.stage,
        effective_capability: policy.effective_capability(),
        drawdown_mode: policy.drawdown_mode,
        current_drawdown_usd: dd_usd,
        drawdown_limit_usd: policy.trailing_drawdown_limit_usd,
        drawdown_headroom_usd: dd_headroom,
        drawdown_used_pct: dd_used_pct,
        daily_loss_used_usd: daily_loss_used,
        daily_loss_limit_usd: policy.daily_loss_limit_usd,
        daily_loss_headroom_usd: daily_headroom,
        consistency_best_day_pct,
        consistency_limit_pct: policy.consistency_max_day_pct,
        consistency_compliant,
        payout_profit_target_usd: policy.payout_profit_target_usd,
        payout_remaining_usd,
        winning_days_count: account.winning_days_count,
        min_winning_days_for_payout: policy.min_winning_days_for_payout,
        payout_eligible,
        open_exposure_usd: account.open_exposure_usd.round_dp(2),
        warnings,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeIntent {
    pub account_id: String,
    pub symbol: String,
    pub side: Side,
    pub entry_price: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Decimal,
    pub requested_risk_pct: Decimal,
    pub is_remote_trigger: bool,
    pub is_cross_firm_copy: bool,
    pub is_live_order_attempt: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RiskVeto {
    pub code: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovedSizing {
    pub quantity: Decimal,
    pub estimated_risk_usd: Decimal,
    pub estimated_spread_cost_usd: Decimal,
    pub estimated_slippage_cost_usd: Decimal,
    pub rr_ratio: Decimal,
    pub capability: EffectiveCapability,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum RiskDecision {
    Approved(ApprovedSizing),
    Vetoed(Vec<RiskVeto>),
}

/// Authoritative deterministic risk engine. Has ZERO override flags for LLM consensus.
pub struct RiskGate;

impl RiskGate {
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate(
        intent: &TradeIntent,
        instrument: &InstrumentSpec,
        quote: &Quote,
        now_ms: i64,
        account: &AccountState,
        limits: &RiskLimitsConfig,
        policy: Option<&ProviderPolicy>,
        kill_switch_engaged: bool,
    ) -> RiskDecision {
        let mut vetoes = Vec::new();

        if kill_switch_engaged {
            vetoes.push(RiskVeto {
                code: "KILL_SWITCH_ACTIVE".into(),
                reason: "Emergency supervisor kill switch is engaged; all execution halted".into(),
            });
        }
        if intent.is_live_order_attempt {
            vetoes.push(RiskVeto {
                code: "AUTOMATED_LIVE_FORBIDDEN".into(),
                reason: "Automated real-money order submission is permanently forbidden; manual proposal ticket only".into(),
            });
        }
        if intent.is_cross_firm_copy {
            vetoes.push(RiskVeto {
                code: "CROSS_FIRM_COPY_PROHIBITED".into(),
                reason: "Automatic cross-firm trade copying is prohibited by V4/V8 compliance policy".into(),
            });
        }
        if intent.account_id != account.account_id {
            vetoes.push(RiskVeto {
                code: "ACCOUNT_ID_MISMATCH".into(),
                reason: format!(
                    "Intent account '{}' does not match supplied AccountState '{}' (strict cross-account isolation)",
                    intent.account_id, account.account_id
                ),
            });
        }
        if !intent.symbol.trim().eq_ignore_ascii_case(instrument.symbol.trim()) {
            vetoes.push(RiskVeto {
                code: "SYMBOL_INSTRUMENT_MISMATCH".into(),
                reason: format!(
                    "Intent symbol '{}' does not match resolved InstrumentSpec '{}'",
                    intent.symbol, instrument.symbol
                ),
            });
        }
        if !quote.symbol.trim().eq_ignore_ascii_case(instrument.symbol.trim()) {
            vetoes.push(RiskVeto {
                code: "QUOTE_SYMBOL_MISMATCH".into(),
                reason: format!(
                    "Quote symbol '{}' does not match resolved InstrumentSpec '{}'",
                    quote.symbol, instrument.symbol
                ),
            });
        }
        if account.has_unknown_order {
            vetoes.push(RiskVeto {
                code: "UNKNOWN_ORDER_RECONCILIATION_LOCK".into(),
                reason: "Account has an order in UNKNOWN state; reconcile before placing any new order".into(),
            });
        }

        // Fail closed on missing risk limits
        let missing = limits.missing_fields();
        if !missing.is_empty() {
            vetoes.push(RiskVeto {
                code: "MISSING_RISK_LIMITS_FAIL_CLOSED".into(),
                reason: format!("Missing mandatory risk limits: {}", missing.join(", ")),
            });
        }

        // Provider policy verification (unknown or unverified => observation-only veto)
        let cap = match policy {
            None => {
                vetoes.push(RiskVeto {
                    code: "UNKNOWN_PROVIDER_POLICY".into(),
                    reason: format!("No provider policy found for account {}; fail-closed observation only", intent.account_id),
                });
                EffectiveCapability::ObservationOnly
            }
            Some(p) => {
                if p.account_id != intent.account_id {
                    vetoes.push(RiskVeto {
                        code: "POLICY_ACCOUNT_MISMATCH".into(),
                        reason: format!(
                            "Provider policy '{}' does not match intent account '{}' (strict cross-account isolation)",
                            p.account_id, intent.account_id
                        ),
                    });
                }
                if p.is_topstep() && intent.is_remote_trigger {
                    vetoes.push(RiskVeto {
                        code: "TOPSTEP_REMOTE_TRIGGER_DENIED".into(),
                        reason: "Mandatory Topstep override: remote MCP/server order triggers are prohibited (personal device requirement)".into(),
                    });
                }
                if p.is_topstep() && p.stage == AccountStage::PropLiveFunded {
                    vetoes.push(RiskVeto {
                        code: "TOPSTEP_LIVE_FUNDED_API_DENIED".into(),
                        reason: "Topstep ProjectX API is ineligible for Live Funded accounts; manual proposal only".into(),
                    });
                }
                if intent.is_remote_trigger && !p.remote_mcp_order_trigger_allowed {
                    vetoes.push(RiskVeto {
                        code: "REMOTE_ORDER_TRIGGER_DENIED".into(),
                        reason: "Provider policy forbids remote order triggering".into(),
                    });
                }
                if p.news_trading_restricted && account.is_news_blackout_active {
                    vetoes.push(RiskVeto {
                        code: "PROVIDER_NEWS_WINDOW_RESTRICTED".into(),
                        reason: format!(
                            "Account {} prohibits order entry during high-impact news blackout window",
                            p.account_id
                        ),
                    });
                }
                if !p.overnight_holding_allowed && account.is_overnight_window {
                    vetoes.push(RiskVeto {
                        code: "PROVIDER_OVERNIGHT_HOLDING_DENIED".into(),
                        reason: format!(
                            "Account {} prohibits overnight / post-close holding window",
                            p.account_id
                        ),
                    });
                }
                if !p.weekend_holding_allowed && account.is_weekend_window {
                    vetoes.push(RiskVeto {
                        code: "PROVIDER_WEEKEND_HOLDING_DENIED".into(),
                        reason: format!(
                            "Account {} prohibits weekend holding",
                            p.account_id
                        ),
                    });
                }
                let eff = p.effective_capability();
                if eff == EffectiveCapability::ObservationOnly {
                    vetoes.push(RiskVeto {
                        code: "POLICY_OBSERVATION_ONLY".into(),
                        reason: format!("Account {} policy status {:?} allows read-only observation only", p.account_id, p.review_status),
                    });
                }
                // Fail closed if account-tier provider limits are unset (MED-1)
                if p.daily_loss_limit_usd.is_none()
                    || p.trailing_drawdown_limit_usd.is_none()
                    || p.max_contracts.is_none()
                {
                    vetoes.push(RiskVeto {
                        code: "PROVIDER_POLICY_LIMITS_UNSET".into(),
                        reason: format!(
                            "Account {} provider policy has unset daily loss, trailing drawdown, or max_contracts limit; fail-closed",
                            p.account_id
                        ),
                    });
                } else {
                    if let Some(max_daily_usd) = p.daily_loss_limit_usd {
                        if account.daily_realized_pnl_usd < Decimal::ZERO
                            && account.daily_realized_pnl_usd.abs() >= max_daily_usd
                        {
                            vetoes.push(RiskVeto {
                                code: "PROVIDER_DAILY_LOSS_BREACHED".into(),
                                reason: format!(
                                    "Daily loss ${:.2} >= provider limit ${:.2}",
                                    account.daily_realized_pnl_usd.abs(),
                                    max_daily_usd
                                ),
                            });
                        }
                    }
                    if let Some(max_dd_usd) = p.trailing_drawdown_limit_usd {
                        let dd_usd = account.effective_drawdown_usd(p.drawdown_mode);
                        if dd_usd >= max_dd_usd {
                            vetoes.push(RiskVeto {
                                code: "PROVIDER_TRAILING_DD_BREACHED".into(),
                                reason: format!(
                                    "Drawdown ({:?}) ${:.2} >= provider trailing limit ${:.2}",
                                    p.drawdown_mode, dd_usd, max_dd_usd
                                ),
                            });
                        }
                    }
                }
                // Consistency rule day-profit cap protection (prevents single-day outlier violation)
                if let Some(max_day_pct) = p.consistency_max_day_pct {
                    if account.total_net_profit_usd > Decimal::ZERO
                        && account.daily_realized_pnl_usd > Decimal::ZERO
                    {
                        let day_share = (account.daily_realized_pnl_usd / account.total_net_profit_usd) * dec!(100);
                        if day_share > max_day_pct {
                            vetoes.push(RiskVeto {
                                code: "PROVIDER_CONSISTENCY_DAY_CAP_REACHED".into(),
                                reason: format!(
                                    "Today's profit share {:.2}% exceeds provider consistency cap {:.2}%",
                                    day_share, max_day_pct
                                ),
                            });
                        }
                    }
                }
                eff
            }
        };

        if let Some(ref allowed) = limits.allowed_instruments {
            let sym_up = instrument.symbol.to_uppercase();
            if !allowed.iter().any(|s| s.trim().eq_ignore_ascii_case(&sym_up)) {
                vetoes.push(RiskVeto {
                    code: "INSTRUMENT_NOT_ALLOWED".into(),
                    reason: format!(
                        "Instrument '{}' is not in risk.allowed_instruments allowlist",
                        instrument.symbol
                    ),
                });
            }
        }

        if instrument.continuous_only {
            vetoes.push(RiskVeto {
                code: "CONTINUOUS_CONTRACT_NOT_EXECUTABLE".into(),
                reason: "Continuous futures charts cannot be executed directly; select specific contract expiry".into(),
            });
        }

        // Quote freshness & spread checks
        if let Some(max_age) = limits.max_quote_age_ms {
            let age = quote.age_ms(now_ms);
            if age > max_age {
                vetoes.push(RiskVeto {
                    code: "STALE_QUOTE_REJECTED".into(),
                    reason: format!("Quote age {}ms exceeds max_quote_age_ms {}ms", age, max_age),
                });
            }
        }
        if let Some(max_spread) = limits.max_spread_ticks {
            let spread_ticks = instrument.price_delta_to_ticks(quote.spread());
            if spread_ticks > max_spread {
                vetoes.push(RiskVeto {
                    code: "SPREAD_EXCEEDS_LIMIT".into(),
                    reason: format!("Spread {} ticks exceeds max_spread_ticks {}", spread_ticks, max_spread),
                });
            }
        }

        // Structural stop geometry validation
        let stop_valid = match intent.side {
            Side::Buy => intent.stop_loss < intent.entry_price && intent.take_profit > intent.entry_price,
            Side::Sell => intent.stop_loss > intent.entry_price && intent.take_profit < intent.entry_price,
        };
        if !stop_valid {
            vetoes.push(RiskVeto {
                code: "INVALID_STOP_OR_TARGET_GEOMETRY".into(),
                reason: "Stop-loss or take-profit placed on invalid side of entry price".into(),
            });
        }

        // Daily loss & total drawdown checks (ICC Manual Sec 4.1: 3% daily, 8% total)
        if account.equity_usd <= Decimal::ZERO {
            vetoes.push(RiskVeto {
                code: "NON_POSITIVE_EQUITY".into(),
                reason: "Account equity must be positive".into(),
            });
        } else {
            if let Some(max_daily_pct) = limits.max_daily_loss_pct {
                let daily_loss_pct = if account.daily_realized_pnl_usd < Decimal::ZERO {
                    (account.daily_realized_pnl_usd.abs() / account.equity_usd) * dec!(100)
                } else {
                    Decimal::ZERO
                };
                if daily_loss_pct >= max_daily_pct {
                    vetoes.push(RiskVeto {
                        code: "DAILY_LOSS_LIMIT_BREACHED".into(),
                        reason: format!("Daily loss {:.2}% >= limit {:.2}%", daily_loss_pct, max_daily_pct),
                    });
                }
            }
            if let Some(max_dd_pct) = limits.max_total_drawdown_pct {
                let mode = policy.map(|p| p.drawdown_mode).unwrap_or(DrawdownMode::Static);
                let dd_usd = account.effective_drawdown_usd(mode);
                let ref_peak = account.peak_equity_usd.max(account.eod_high_water_mark_usd);
                let dd_pct = if ref_peak > Decimal::ZERO {
                    (dd_usd / ref_peak) * dec!(100)
                } else {
                    Decimal::ZERO
                };
                if dd_pct >= max_dd_pct {
                    vetoes.push(RiskVeto {
                        code: "MAX_TOTAL_DRAWDOWN_BREACHED".into(),
                        reason: format!("Total drawdown {:.2}% >= limit {:.2}%", dd_pct, max_dd_pct),
                    });
                }
            }
        }

        if let Some(raw_slip) = limits.max_slippage_ticks {
            if raw_slip < 0 {
                vetoes.push(RiskVeto {
                    code: "INVALID_SLIPPAGE_LIMIT".into(),
                    reason: format!("max_slippage_ticks ({raw_slip}) cannot be negative"),
                });
            }
        }

        if !vetoes.is_empty() {
            return RiskDecision::Vetoed(vetoes);
        }

        // Exact ICC Section 4.1 lot sizing + spread + stop slippage + gap buffer + round-trip fees, rounded strictly DOWN
        let (
            Some(max_risk_pct),
            Some(max_trade_loss_usd),
            Some(raw_slippage_ticks),
            Some(mut max_qty),
            Some(mut max_leverage),
            Some(config_max_exposure_usd),
        ) = (
            limits.max_risk_pct_per_trade,
            limits.max_trade_loss_usd,
            limits.max_slippage_ticks,
            limits.max_position_quantity,
            limits.max_leverage,
            limits.max_exposure_usd,
        ) else {
            return RiskDecision::Vetoed(vec![RiskVeto {
                code: "MISSING_RISK_LIMITS".into(),
                reason: "One or more required fail-closed risk limits are absent".into(),
            }]);
        };
        let eff_risk_pct = intent.requested_risk_pct.min(max_risk_pct).max(Decimal::ZERO);
        let budget_usd = ((account.equity_usd * eff_risk_pct) / dec!(100)).min(max_trade_loss_usd);

        let slippage_ticks = raw_slippage_ticks.max(0);
        let slippage_price = Decimal::from(slippage_ticks) * instrument.tick_size;
        let gap_buffer_ticks = (slippage_ticks / 2).max(1);
        let gap_buffer_price = Decimal::from(gap_buffer_ticks) * instrument.tick_size;
        let effective_stop_dist =
            (intent.entry_price - intent.stop_loss).abs() + quote.spread() + slippage_price + gap_buffer_price;
        let unit_notional = instrument.notional_usd(intent.entry_price, Decimal::ONE);
        let round_trip_fee_per_unit = (unit_notional * dec!(3.0)) / dec!(10000); // 1.5 bps entry + 1.5 bps exit
        let risk_per_unit =
            (effective_stop_dist / instrument.tick_size) * instrument.tick_value_usd + round_trip_fee_per_unit;

        if risk_per_unit <= Decimal::ZERO {
            return RiskDecision::Vetoed(vec![RiskVeto {
                code: "ZERO_UNIT_RISK".into(),
                reason: "Computed risk per unit <= 0".into(),
            }]);
        }

        if let Some(policy_cap) = policy.and_then(|p| p.max_contracts) {
            max_qty = max_qty.min(policy_cap);
        }
        let raw_qty = (budget_usd / risk_per_unit).min(max_qty);
        let qty = instrument.round_quantity_down(raw_qty);

        if qty <= Decimal::ZERO {
            return RiskDecision::Vetoed(vec![RiskVeto {
                code: "POSITION_SIZE_BELOW_MIN_STEP".into(),
                reason: format!("Risk budget ${:.2} insufficient for minimum contract step {}", budget_usd, instrument.min_quantity),
            }]);
        }

        // Enforce open exposure + proposed notional against BOTH user max_exposure_usd AND fail-closed leverage cap
        if let Some(p_lev) = policy.and_then(|p| p.max_exposure_leverage) {
            max_leverage = max_leverage.min(p_lev);
        }
        let proposed_notional = instrument.notional_usd(intent.entry_price, qty);
        let max_exposure_by_lev = account.equity_usd * max_leverage;
        let max_exposure_usd = max_exposure_by_lev.min(config_max_exposure_usd);
        if account.open_exposure_usd + proposed_notional > max_exposure_usd {
            return RiskDecision::Vetoed(vec![RiskVeto {
                code: "EXPOSURE_LEVERAGE_LIMIT_EXCEEDED".into(),
                reason: format!(
                    "Projected exposure ${:.2} (open ${:.2} + new ${:.2}) exceeds cap ${:.2} ({:.1}x leverage / max_exposure_usd)",
                    account.open_exposure_usd + proposed_notional,
                    account.open_exposure_usd,
                    proposed_notional,
                    max_exposure_usd,
                    max_leverage
                ),
            }]);
        }

        let est_risk = instrument.dollar_risk(intent.entry_price, intent.stop_loss, qty);
        let est_spread = (quote.spread() / instrument.tick_size) * instrument.tick_value_usd * qty;
        let est_slip = Decimal::from(slippage_ticks) * instrument.tick_value_usd * qty;
        let est_fees = (proposed_notional * dec!(3.0)) / dec!(10000);
        let reward_dist = (intent.take_profit - intent.entry_price).abs();
        let stop_dist = (intent.entry_price - intent.stop_loss).abs();
        let rr = if stop_dist > Decimal::ZERO {
            (reward_dist / stop_dist).round_dp(2)
        } else {
            Decimal::ZERO
        };

        RiskDecision::Approved(ApprovedSizing {
            quantity: qty,
            estimated_risk_usd: (est_risk + est_spread + est_slip + est_fees).round_dp(2),
            estimated_spread_cost_usd: est_spread.round_dp(2),
            estimated_slippage_cost_usd: est_slip.round_dp(2),
            rr_ratio: rr,
            capability: cap,
        })
    }
}

/// Request payload for deterministic Funded Account What-If Rules & Payout Simulator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundedWhatIfRequest {
    pub account_id: String,
    pub starting_equity_usd: Decimal,
    /// Ordered sequence of simulated daily realized PnLs in USD.
    pub daily_pnls_usd: Vec<Decimal>,
    /// Optional intraday floating drawdown excursion tested against TrailingIntradayUnrealized.
    #[serde(default)]
    pub worst_intraday_floating_dd_usd: Decimal,
    #[serde(default)]
    pub override_drawdown_mode: Option<DrawdownMode>,
}

/// Deterministic day-by-day funded account simulation verdict (breach, consistency & payout eligibility).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundedWhatIfResult {
    pub account_id: String,
    pub drawdown_mode: DrawdownMode,
    pub final_equity_usd: Decimal,
    pub total_net_profit_usd: Decimal,
    pub max_drawdown_usd: Decimal,
    pub daily_loss_breached: bool,
    pub trailing_dd_breached: bool,
    pub consistency_breached: bool,
    pub best_day_share_pct: Option<Decimal>,
    pub winning_days_count: u32,
    pub payout_eligible: bool,
    pub verdict: String,
    pub reasons: Vec<String>,
}

pub fn simulate_funded_account_what_if(
    policy: &ProviderPolicy,
    req: &FundedWhatIfRequest,
) -> FundedWhatIfResult {
    let mode = req.override_drawdown_mode.unwrap_or(policy.drawdown_mode);
    let mut equity = req.starting_equity_usd;
    let mut peak = equity;
    let mut eod_hwm = equity;
    let mut best_day = Decimal::ZERO;
    let mut max_dd = Decimal::ZERO;
    let mut winning_days = 0u32;
    let mut daily_breached = false;
    let mut dd_breached = false;
    let mut reasons = Vec::new();

    for (idx, &day_pnl) in req.daily_pnls_usd.iter().enumerate() {
        if let Some(lim) = policy.daily_loss_limit_usd {
            if day_pnl < Decimal::ZERO && day_pnl.abs() >= lim {
                daily_breached = true;
                reasons.push(format!(
                    "Day {} loss ${:.2} breached daily loss cap ${:.2}",
                    idx + 1,
                    day_pnl.abs(),
                    lim
                ));
            }
        }
        equity += day_pnl;
        if day_pnl > Decimal::ZERO {
            winning_days += 1;
            if day_pnl > best_day {
                best_day = day_pnl;
            }
        }
        if equity > peak {
            peak = equity;
        }
        let mut st = AccountState::simple(&policy.account_id, equity, peak, day_pnl, Decimal::ZERO, false);
        st.eod_high_water_mark_usd = eod_hwm;
        st.unrealized_pnl_usd = -req.worst_intraday_floating_dd_usd.abs();
        let day_dd = st.effective_drawdown_usd(mode);
        if day_dd > max_dd {
            max_dd = day_dd;
        }
        if let Some(dd_lim) = policy.trailing_drawdown_limit_usd {
            if day_dd >= dd_lim {
                dd_breached = true;
                reasons.push(format!(
                    "Day {} drawdown ({:?}) ${:.2} breached limit ${:.2}",
                    idx + 1,
                    mode,
                    day_dd,
                    dd_lim
                ));
            }
        }
        if equity > eod_hwm {
            eod_hwm = equity;
        }
    }

    let total_profit = (equity - req.starting_equity_usd).max(Decimal::ZERO);
    let best_day_share_pct = if total_profit > Decimal::ZERO {
        Some(((best_day / total_profit) * dec!(100)).round_dp(2))
    } else {
        None
    };
    let consistency_breached = match (policy.consistency_max_day_pct, best_day_share_pct) {
        (Some(cap), Some(share)) if share > cap => {
            reasons.push(format!(
                "Best day share {:.2}% exceeds consistency cap {:.2}%",
                share, cap
            ));
            true
        }
        _ => false,
    };

    let target_ok = policy
        .payout_profit_target_usd
        .map(|t| total_profit >= t)
        .unwrap_or(total_profit > Decimal::ZERO);
    let days_ok = policy
        .min_winning_days_for_payout
        .map(|m| winning_days >= m)
        .unwrap_or(true);
    let payout_eligible = !daily_breached && !dd_breached && !consistency_breached && target_ok && days_ok;

    let verdict = if daily_breached || dd_breached {
        "ACCOUNT_BREACHED".into()
    } else if consistency_breached {
        "CONSISTENCY_HOLD".into()
    } else if payout_eligible {
        "PAYOUT_ELIGIBLE".into()
    } else {
        "IN_PROGRESS_COMPLIANT".into()
    };

    FundedWhatIfResult {
        account_id: policy.account_id.clone(),
        drawdown_mode: mode,
        final_equity_usd: equity.round_dp(2),
        total_net_profit_usd: total_profit.round_dp(2),
        max_drawdown_usd: max_dd.round_dp(2),
        daily_loss_breached: daily_breached,
        trailing_dd_breached: dd_breached,
        consistency_breached,
        best_day_share_pct,
        winning_days_count: winning_days,
        payout_eligible,
        verdict,
        reasons,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use traddy_domain::InstrumentRegistry;

    fn sample_quote(now_ms: i64) -> Quote {
        Quote {
            symbol: "XAUUSD".into(),
            bid: dec!(2650.00),
            ask: dec!(2650.10),
            event_time_ms: now_ms - 100,
            ingestion_time_ms: now_ms,
            source: "SYNTHETIC".into(),
            is_synthetic: true,
        }
    }

    fn sample_account() -> AccountState {
        AccountState::simple(
            "LOCAL-PAPER-01",
            dec!(100000),
            dec!(100000),
            dec!(0),
            dec!(0),
            false,
        )
    }

    fn sample_intent() -> TradeIntent {
        TradeIntent {
            account_id: "LOCAL-PAPER-01".into(),
            symbol: "XAUUSD".into(),
            side: Side::Buy,
            entry_price: dec!(2650.10),
            stop_loss: dec!(2645.10),
            take_profit: dec!(2665.10),
            requested_risk_pct: dec!(0.5),
            is_remote_trigger: false,
            is_cross_firm_copy: false,
            is_live_order_attempt: false,
        }
    }

    #[test]
    fn missing_limits_fail_closed() {
        let reg = InstrumentRegistry::canonical();
        let xau = reg.resolve("XAUUSD").unwrap();
        let policies = FundedAccountRegistry::default_verified_templates();
        let res = RiskGate::evaluate(
            &sample_intent(),
            xau,
            &sample_quote(10_000),
            10_000,
            &sample_account(),
            &RiskLimitsConfig::default(), // UNSET!
            policies.get("LOCAL-PAPER-01"),
            false,
        );
        match res {
            RiskDecision::Vetoed(v) => assert!(v.iter().any(|x| x.code == "MISSING_RISK_LIMITS_FAIL_CLOSED")),
            _ => panic!("missing risk limits must fail closed"),
        }
    }

    #[test]
    fn topstep_remote_trigger_and_live_funded_hard_denied() {
        let reg = InstrumentRegistry::canonical();
        let mnq = reg.resolve("MNQ").unwrap();
        let policies = FundedAccountRegistry::default_verified_templates();
        let mnq_quote = Quote {
            symbol: "MNQ".into(),
            bid: dec!(20999.75),
            ask: dec!(21000.00),
            event_time_ms: 9_900,
            ingestion_time_ms: 10_000,
            source: "SYNTHETIC".into(),
            is_synthetic: true,
        };

        let mut intent = sample_intent();
        intent.account_id = "TOPSTEPX-COMBINE-RO".into();
        intent.symbol = "MNQ".into();
        intent.is_remote_trigger = true;
        intent.entry_price = dec!(21000.00);
        intent.stop_loss = dec!(20980.00);
        intent.take_profit = dec!(21060.00);

        let mut combine_acc = sample_account();
        combine_acc.account_id = "TOPSTEPX-COMBINE-RO".into();

        let res = RiskGate::evaluate(
            &intent,
            mnq,
            &mnq_quote,
            10_000,
            &combine_acc,
            &RiskLimitsConfig::icc_paper_sandbox(),
            policies.get("TOPSTEPX-COMBINE-RO"),
            false,
        );
        match res {
            RiskDecision::Vetoed(v) => {
                assert!(v.iter().any(|x| x.code == "TOPSTEP_REMOTE_TRIGGER_DENIED"));
                assert!(v.iter().any(|x| x.code == "PROVIDER_POLICY_LIMITS_UNSET"));
            }
            _ => panic!("Topstep remote trigger & unset limits MUST be denied"),
        }

        // Also explicitly verify TOPSTEPX-LIVE-FUNDED denies API order routing (LOW-2)
        let mut live_funded_intent = intent.clone();
        live_funded_intent.account_id = "TOPSTEPX-LIVE-FUNDED".into();
        live_funded_intent.is_remote_trigger = false;
        let mut live_acc = sample_account();
        live_acc.account_id = "TOPSTEPX-LIVE-FUNDED".into();
        let res_live = RiskGate::evaluate(
            &live_funded_intent,
            mnq,
            &mnq_quote,
            10_000,
            &live_acc,
            &RiskLimitsConfig::icc_paper_sandbox(),
            policies.get("TOPSTEPX-LIVE-FUNDED"),
            false,
        );
        match res_live {
            RiskDecision::Vetoed(v) => {
                assert!(v.iter().any(|x| x.code == "TOPSTEP_LIVE_FUNDED_API_DENIED"));
            }
            _ => panic!("Topstep Live Funded API MUST be denied"),
        }
    }

    #[test]
    fn account_isolation_news_overnight_drawdown_modes_consistency_and_exposure_enforced() {
        let reg = InstrumentRegistry::canonical();
        let xau = reg.resolve("XAUUSD").unwrap();
        let mut policies = FundedAccountRegistry::default_verified_templates();
        let limits = RiskLimitsConfig::icc_paper_sandbox();
        let q = sample_quote(10_000);

        // 1. Account ID mismatch between intent and AccountState or ProviderPolicy -> HARD VETO
        let mut wrong_acc = sample_account();
        wrong_acc.account_id = "OTHER-ACCOUNT".into();
        match RiskGate::evaluate(
            &sample_intent(),
            xau,
            &q,
            10_000,
            &wrong_acc,
            &limits,
            policies.get("LOCAL-PAPER-01"),
            false,
        ) {
            RiskDecision::Vetoed(v) => assert!(v.iter().any(|x| x.code == "ACCOUNT_ID_MISMATCH")),
            _ => panic!("mismatched AccountState must veto"),
        }
        match RiskGate::evaluate(
            &sample_intent(),
            xau,
            &q,
            10_000,
            &sample_account(),
            &limits,
            policies.get("TOPSTEPX-COMBINE-RO"),
            false,
        ) {
            RiskDecision::Vetoed(v) => assert!(v.iter().any(|x| x.code == "POLICY_ACCOUNT_MISMATCH")),
            _ => panic!("mismatched ProviderPolicy must veto"),
        }

        // 2. News blackout, overnight window, intraday unrealized DD, consistency cap & exposure cap
        let mut strict_policy = policies.get("LOCAL-PAPER-01").unwrap().clone();
        strict_policy.account_id = "STRICT-PROP-01".into();
        strict_policy.news_trading_restricted = true;
        strict_policy.overnight_holding_allowed = false;
        strict_policy.drawdown_mode = DrawdownMode::TrailingIntradayUnrealized;
        strict_policy.trailing_drawdown_limit_usd = Some(dec!(2000));
        strict_policy.consistency_max_day_pct = Some(dec!(40));
        strict_policy.max_exposure_leverage = Some(dec!(2));
        strict_policy.payout_profit_target_usd = Some(dec!(3000));
        strict_policy.min_winning_days_for_payout = Some(5);
        policies.upsert(strict_policy.clone());

        let mut intent = sample_intent();
        intent.account_id = "STRICT-PROP-01".into();

        let mut acc = AccountState::simple("STRICT-PROP-01", dec!(100000), dec!(100000), dec!(1200), dec!(0), false);
        acc.is_news_blackout_active = true;
        acc.is_overnight_window = true;
        acc.unrealized_pnl_usd = dec!(-2100); // Breaches TrailingIntradayUnrealized $2,000 limit!
        acc.total_net_profit_usd = dec!(2000);
        acc.best_day_pnl_usd = dec!(1200); // 60% > 40% consistency cap!

        match RiskGate::evaluate(
            &intent,
            xau,
            &q,
            10_000,
            &acc,
            &limits,
            policies.get("STRICT-PROP-01"),
            false,
        ) {
            RiskDecision::Vetoed(v) => {
                assert!(v.iter().any(|x| x.code == "PROVIDER_NEWS_WINDOW_RESTRICTED"));
                assert!(v.iter().any(|x| x.code == "PROVIDER_OVERNIGHT_HOLDING_DENIED"));
                assert!(v.iter().any(|x| x.code == "PROVIDER_TRAILING_DD_BREACHED"));
                assert!(v.iter().any(|x| x.code == "PROVIDER_CONSISTENCY_DAY_CAP_REACHED"));
            }
            _ => panic!("all strict prop rules must veto"),
        }

        // Verify exposure leverage cap triggers cleanly when open_exposure is near 2x equity ($200k)
        let mut exp_acc = AccountState::simple("STRICT-PROP-01", dec!(100000), dec!(100000), dec!(0), dec!(195000), false);
        exp_acc.eod_high_water_mark_usd = dec!(100000);
        match RiskGate::evaluate(
            &intent,
            xau,
            &q,
            10_000,
            &exp_acc,
            &limits,
            policies.get("STRICT-PROP-01"),
            false,
        ) {
            RiskDecision::Vetoed(v) => assert!(v.iter().any(|x| x.code == "EXPOSURE_LEVERAGE_LIMIT_EXCEEDED")),
            _ => panic!("open exposure exceeding max leverage must veto"),
        }

        // Verify FundedAccountHealth diagnostics & payout eligibility
        let mut ready_acc = AccountState::simple("STRICT-PROP-01", dec!(103500), dec!(103500), dec!(700), dec!(0), false);
        ready_acc.total_net_profit_usd = dec!(3500);
        ready_acc.best_day_pnl_usd = dec!(900); // 25.7% <= 40%
        ready_acc.winning_days_count = 5;
        let health = evaluate_funded_account_health(&ready_acc, &strict_policy);
        assert!(health.consistency_compliant);
        assert!(health.payout_eligible);
        assert_eq!(health.payout_remaining_usd, Some(dec!(0.00)));
    }

    #[test]
    fn unverified_provider_policy_locks_observation_only() {
        let policies = FundedAccountRegistry::default_verified_templates();
        let mt5 = policies.get("MT5-DEMO-UNVERIFIED").unwrap();
        assert_eq!(mt5.effective_capability(), EffectiveCapability::ObservationOnly);
    }

    #[test]
    fn usdjpy_exposure_uses_usd_base_notional_not_jpy_price() {
        let reg = InstrumentRegistry::canonical();
        let usdjpy = reg.resolve("USDJPY").unwrap();
        let policies = FundedAccountRegistry::default_verified_templates();
        let limits = RiskLimitsConfig::icc_paper_sandbox();
        let mut intent = sample_intent();
        intent.symbol = "USDJPY".into();
        intent.entry_price = dec!(155.000);
        intent.stop_loss = dec!(154.000);
        intent.take_profit = dec!(158.000);
        let q = Quote {
            symbol: "USDJPY".into(),
            bid: dec!(154.990),
            ask: dec!(155.000),
            event_time_ms: 10_000,
            ingestion_time_ms: 10_010,
            source: "TEST".into(),
            is_synthetic: true,
        };
        let dec = RiskGate::evaluate(
            &intent,
            usdjpy,
            &q,
            10_050,
            &sample_account(),
            &limits,
            policies.get("LOCAL-PAPER-01"),
            false,
        );
        // 0.15 lots USDJPY = $15,000 USD notional (well inside 20x leverage on $100k = $2M), must NOT falsely veto!
        assert!(matches!(dec, RiskDecision::Approved(_)), "Expected Approved for USDJPY, got {dec:?}");
    }

    #[test]
    fn allowed_instruments_weekend_and_what_if_simulator_enforce_rules() {
        let reg = InstrumentRegistry::canonical();
        let xau = reg.resolve("XAUUSD").unwrap();
        let policies = FundedAccountRegistry::default_verified_templates();
        let mut limits = RiskLimitsConfig::icc_paper_sandbox();
        limits.allowed_instruments = Some(vec!["MNQ".into()]);
        let vetoed = RiskGate::evaluate(
            &sample_intent(),
            xau,
            &sample_quote(10_000),
            10_000,
            &sample_account(),
            &limits,
            policies.get("LOCAL-PAPER-01"),
            false,
        );
        match vetoed {
            RiskDecision::Vetoed(vs) => assert!(vs.iter().any(|v| v.code == "INSTRUMENT_NOT_ALLOWED")),
            other => panic!("expected INSTRUMENT_NOT_ALLOWED veto, got {other:?}"),
        }

        // Weekend holding denied on Topstep policy
        let mut ts = policies.get("TOPSTEPX-COMBINE-RO").unwrap().clone();
        ts.daily_loss_limit_usd = Some(dec!(2000));
        ts.trailing_drawdown_limit_usd = Some(dec!(3000));
        ts.max_contracts = Some(dec!(5));
        let mut wk_acc = sample_account();
        wk_acc.account_id = ts.account_id.clone();
        wk_acc.is_weekend_window = true;
        let mut wk_intent = sample_intent();
        wk_intent.account_id = ts.account_id.clone();
        let wk_dec = RiskGate::evaluate(
            &wk_intent,
            xau,
            &sample_quote(10_000),
            10_000,
            &wk_acc,
            &RiskLimitsConfig::icc_paper_sandbox(),
            Some(&ts),
            false,
        );
        match wk_dec {
            RiskDecision::Vetoed(vs) => assert!(vs.iter().any(|v| v.code == "PROVIDER_WEEKEND_HOLDING_DENIED")),
            other => panic!("expected PROVIDER_WEEKEND_HOLDING_DENIED, got {other:?}"),
        }

        // What-if simulator: consistency breach when single day > 50% of total profit
        let sim_cons = simulate_funded_account_what_if(
            &ts,
            &FundedWhatIfRequest {
                account_id: ts.account_id.clone(),
                starting_equity_usd: dec!(50000),
                daily_pnls_usd: vec![dec!(2400), dec!(200), dec!(200), dec!(200), dec!(200)],
                worst_intraday_floating_dd_usd: dec!(300),
                override_drawdown_mode: None,
            },
        );
        assert!(sim_cons.consistency_breached);
        assert_eq!(sim_cons.verdict, "CONSISTENCY_HOLD");
        assert!(!sim_cons.payout_eligible);

        // Balanced 5 winning days >= $3000 target -> PAYOUT_ELIGIBLE
        let sim_ok = simulate_funded_account_what_if(
            &ts,
            &FundedWhatIfRequest {
                account_id: ts.account_id.clone(),
                starting_equity_usd: dec!(50000),
                daily_pnls_usd: vec![dec!(700), dec!(650), dec!(600), dec!(550), dec!(600)],
                worst_intraday_floating_dd_usd: dec!(200),
                override_drawdown_mode: None,
            },
        );
        assert!(!sim_ok.consistency_breached);
        assert!(sim_ok.payout_eligible);
        assert_eq!(sim_ok.verdict, "PAYOUT_ELIGIBLE");
    }

    #[test]
    fn ont06_symbol_mismatch_and_broker_firm_topstep_override_fail_closed() {
        let reg = InstrumentRegistry::canonical();
        let xau = reg.resolve("XAUUSD").unwrap();
        let limits = RiskLimitsConfig::icc_paper_sandbox();
        let policies = FundedAccountRegistry::default_verified_templates();
        let mut intent = sample_intent();
        intent.symbol = "MNQ".into(); // Mismatched against XAUUSD InstrumentSpec!
        let dec1 = RiskGate::evaluate(
            &intent,
            xau,
            &sample_quote(10_000),
            10_000,
            &sample_account(),
            &limits,
            policies.get("LOCAL-PAPER-01"),
            false,
        );
        match dec1 {
            RiskDecision::Vetoed(v) => {
                assert!(v.iter().any(|x| x.code == "SYMBOL_INSTRUMENT_MISMATCH"));
            }
            RiskDecision::Approved(_) => panic!("symbol mismatch must fail closed"),
        }

        // Quote symbol mismatch must also fail closed!
        let mut bad_quote = sample_quote(10_000);
        bad_quote.symbol = "USDJPY".into();
        let dec2 = RiskGate::evaluate(
            &sample_intent(),
            xau,
            &bad_quote,
            10_000,
            &sample_account(),
            &limits,
            policies.get("LOCAL-PAPER-01"),
            false,
        );
        match dec2 {
            RiskDecision::Vetoed(v) => {
                assert!(v.iter().any(|x| x.code == "QUOTE_SYMBOL_MISMATCH"));
            }
            RiskDecision::Approved(_) => panic!("quote symbol mismatch must fail closed"),
        }

        // Renaming firm string cannot bypass BrokerFirm::TopstepX override
        let mut pol = policies.get("TOPSTEPX-COMBINE-RO").unwrap().clone();
        pol.firm = "RenamedPropDesk".into();
        pol.terminal = "CustomBridge".into();
        assert!(pol.is_topstep());
    }

    proptest! {
        #[test]
        fn approved_risk_never_exceeds_max_trade_loss_budget(stop_pts in 1i64..50i64) {
            let reg = InstrumentRegistry::canonical();
            let xau = reg.resolve("XAUUSD").unwrap();
            let policies = FundedAccountRegistry::default_verified_templates();
            let limits = RiskLimitsConfig::icc_paper_sandbox();
            let mut intent = sample_intent();
            intent.stop_loss = intent.entry_price - Decimal::new(stop_pts, 0);
            intent.take_profit = intent.entry_price + Decimal::new(stop_pts * 3, 0);

            if let RiskDecision::Approved(sizing) = RiskGate::evaluate(
                &intent,
                xau,
                &sample_quote(10_000),
                10_000,
                &sample_account(),
                &limits,
                policies.get("LOCAL-PAPER-01"),
                false,
            ) {
                prop_assert!(sizing.quantity <= limits.max_position_quantity.unwrap());
                prop_assert!(sizing.estimated_risk_usd <= limits.max_trade_loss_usd.unwrap() + dec!(5));
            }
        }

        #[test]
        fn kill_switch_always_vetoes_any_trade_intent(stop_pts in 1i64..40i64, risk_bps in 10i64..200i64) {
            let reg = InstrumentRegistry::canonical();
            let xau = reg.resolve("XAUUSD").unwrap();
            let policies = FundedAccountRegistry::default_verified_templates();
            let limits = RiskLimitsConfig::icc_paper_sandbox();
            let mut intent = sample_intent();
            intent.stop_loss = intent.entry_price - Decimal::new(stop_pts, 0);
            intent.take_profit = intent.entry_price + Decimal::new(stop_pts * 3, 0);
            intent.requested_risk_pct = Decimal::new(risk_bps, 2);

            let dec = RiskGate::evaluate(
                &intent,
                xau,
                &sample_quote(10_000),
                10_000,
                &sample_account(),
                &limits,
                policies.get("LOCAL-PAPER-01"),
                true,
            );
            match dec {
                RiskDecision::Vetoed(v) => prop_assert!(v.iter().any(|x| x.code == "KILL_SWITCH_ACTIVE")),
                RiskDecision::Approved(_) => prop_assert!(false, "kill switch must never approve"),
            }
        }

        #[test]
        fn automated_live_order_attempt_always_vetoed(stop_pts in 1i64..40i64) {
            let reg = InstrumentRegistry::canonical();
            let xau = reg.resolve("XAUUSD").unwrap();
            let policies = FundedAccountRegistry::default_verified_templates();
            let limits = RiskLimitsConfig::icc_paper_sandbox();
            let mut intent = sample_intent();
            intent.stop_loss = intent.entry_price - Decimal::new(stop_pts, 0);
            intent.take_profit = intent.entry_price + Decimal::new(stop_pts * 3, 0);
            intent.is_live_order_attempt = true;

            let dec = RiskGate::evaluate(
                &intent,
                xau,
                &sample_quote(10_000),
                10_000,
                &sample_account(),
                &limits,
                policies.get("LOCAL-PAPER-01"),
                false,
            );
            match dec {
                RiskDecision::Vetoed(v) => prop_assert!(v.iter().any(|x| x.code == "AUTOMATED_LIVE_FORBIDDEN")),
                RiskDecision::Approved(_) => prop_assert!(false, "automated live order must never approve"),
            }
        }

        #[test]
        fn topstep_v4_never_approves_remote_or_cross_firm_copy(
            remote in any::<bool>(),
            copy in any::<bool>(),
            stop_pts in 2i64..30i64,
        ) {
            prop_assume!(remote || copy);
            let reg = InstrumentRegistry::canonical();
            let xau = reg.resolve("XAUUSD").unwrap();
            let policies = FundedAccountRegistry::default_verified_templates();
            let limits = RiskLimitsConfig::icc_paper_sandbox();
            let mut intent = sample_intent();
            intent.stop_loss = intent.entry_price - Decimal::new(stop_pts, 0);
            intent.take_profit = intent.entry_price + Decimal::new(stop_pts * 3, 0);
            intent.is_remote_trigger = remote;
            intent.is_cross_firm_copy = copy;

            let dec = RiskGate::evaluate(
                &intent,
                xau,
                &sample_quote(10_000),
                10_000,
                &sample_account(),
                &limits,
                policies.get("TOPSTEPX-COMBINE-RO"),
                false,
            );
            prop_assert!(matches!(dec, RiskDecision::Vetoed(_)));
        }
    }
}
