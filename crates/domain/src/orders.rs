use crate::{Direction, Ms};

dto_enum! {
    #[serde(rename_all = "snake_case")]
    pub enum Side { Buy, Sell }

    #[serde(rename_all = "snake_case")]
    pub enum OrderType { Market, Limit, Stop }

    /// Paper order states. `Unknown` means the ledger and the position disagree; it blocks new orders until
    /// reconciled.
    #[serde(rename_all = "snake_case")]
    pub enum OrderState { Proposed, Validated, Accepted, Partial, Filled, Canceled, Expired, Rejected, Unknown }

    #[serde(rename_all = "snake_case")]
    pub enum OrderRole { Entry, StopLoss, TakeProfit, Close }

    #[serde(rename_all = "snake_case")]
    pub enum ExitReason { Stop, Target, Manual, TimeStop, Trail, KillSwitch, SessionEnd, Reported }

    #[serde(rename_all = "snake_case")]
    pub enum CheckStatus { Pass, Fail, Missing }

    /// What to assume when one bar touches both the stop and the target.
    #[serde(rename_all = "snake_case")]
    pub enum AmbiguousBar { StopFirst, TargetFirst }
}

impl Side {
    pub const fn direction(self) -> Direction {
        match self {
            Side::Buy => Direction::Long,
            Side::Sell => Direction::Short,
        }
    }
    pub const fn of(direction: Direction) -> Side {
        match direction {
            Direction::Long => Side::Buy,
            Direction::Short => Side::Sell,
        }
    }
    pub const fn flip(self) -> Side {
        match self {
            Side::Buy => Side::Sell,
            Side::Sell => Side::Buy,
        }
    }
}

impl OrderState {
    pub const fn is_open(self) -> bool {
        matches!(self, OrderState::Proposed | OrderState::Validated | OrderState::Accepted | OrderState::Partial)
    }
}

dto! {
    /// Simulated execution settings. Everything here makes results worse, never better, than the raw bars.
    pub struct BrokerConfig {
        /// Fixed spread in ticks. Empty uses the bar's own spread, then the instrument's typical spread.
        pub spread_ticks: Option<i64>,
        /// Extra ticks paid on market and stop fills.
        pub slippage_ticks: i64,
        /// Bars between submitting and the earliest possible fill.
        pub latency_bars: u32,
        /// Largest share of a bar's volume one order may take, 0 to 1. Empty means no partial fills.
        pub volume_share: Option<f64>,
        /// Multiplies the instrument's commission. 1.0 is as quoted.
        pub commission_factor: f64,
        pub ambiguous_bar: AmbiguousBar,
        pub seed: u64,
    }

    pub struct OrderRequest {
        /// Chosen by the caller. Sending the same key twice returns the first order and never fills twice.
        pub client_key: String,
        pub side: Side,
        pub kind: OrderType,
        pub qty: f64,
        /// Limit or stop price. Ignored for market orders.
        pub price: Option<f64>,
        pub stop_loss: Option<f64>,
        pub take_profit: Option<f64>,
        /// Cancels the unfilled remainder after this many bars.
        pub expires_bars: Option<u32>,
        pub setup: Option<String>,
        pub note: Option<String>,
        pub proposal_id: Option<String>,
    }

    pub struct OrderEvent {
        pub at: Ms,
        pub state: OrderState,
        pub note: String,
    }

    pub struct Order {
        pub id: String,
        pub client_key: String,
        pub side: Side,
        pub kind: OrderType,
        pub role: OrderRole,
        pub qty: f64,
        pub filled_qty: f64,
        pub price: Option<f64>,
        pub stop_loss: Option<f64>,
        pub take_profit: Option<f64>,
        pub avg_fill_price: Option<f64>,
        pub state: OrderState,
        pub created_at: Ms,
        pub updated_at: Ms,
        pub expires_bars: Option<u32>,
        pub position_id: Option<String>,
        pub proposal_id: Option<String>,
        pub setup: Option<String>,
        pub note: Option<String>,
        pub reject_reason: Option<String>,
        pub history: Vec<OrderEvent>,
    }

    /// Every fill in Traddy is simulated.
    pub struct Fill {
        pub id: String,
        pub order_id: String,
        pub position_id: String,
        pub at: Ms,
        pub side: Side,
        pub role: OrderRole,
        pub qty: f64,
        pub price: f64,
        pub slippage_ticks: i64,
        pub spread_ticks: i64,
        pub commission_micros: i64,
        pub reason: String,
    }

    pub struct Position {
        pub id: String,
        pub direction: Direction,
        pub qty: f64,
        pub avg_price: f64,
        pub opened_at: Ms,
        pub stop_loss: Option<f64>,
        pub take_profit: Option<f64>,
        pub mark_price: f64,
        pub unrealized_micros: i64,
        pub realized_micros: i64,
        /// Loss if the original stop had been hit at its price, costs included.
        pub risk_micros: Option<i64>,
        pub open_r: Option<f64>,
        pub mae_micros: i64,
        pub mfe_micros: i64,
        pub setup: Option<String>,
        pub proposal_id: Option<String>,
    }

    pub struct AccountState {
        pub currency: String,
        pub starting_balance_micros: i64,
        pub balance_micros: i64,
        pub equity_micros: i64,
        pub unrealized_micros: i64,
        pub day_start_equity_micros: i64,
        pub day_pnl_micros: i64,
        pub peak_equity_micros: i64,
        pub drawdown_micros: i64,
        pub drawdown_pct: f64,
        pub notional_micros: i64,
        /// Loss if every open stop were hit now.
        pub open_risk_micros: i64,
        pub trades_today: u32,
        pub commissions_micros: i64,
    }

    pub struct Reconciliation {
        pub ok: bool,
        pub checked_at: Ms,
        pub ledger_qty: f64,
        pub position_qty: f64,
        pub ledger_cash_micros: i64,
        pub account_cash_micros: i64,
        pub issues: Vec<String>,
    }

    pub struct EquityPoint {
        pub t: Ms,
        pub equity_micros: i64,
        pub drawdown_micros: i64,
    }

    /// Hard limits. An empty limit is a missing limit, and a missing limit rejects every order.
    pub struct RiskLimits {
        pub max_position_qty: Option<f64>,
        pub max_trade_loss_micros: Option<i64>,
        pub max_daily_loss_micros: Option<i64>,
        pub max_drawdown_micros: Option<i64>,
        pub max_leverage: Option<f64>,
        pub max_open_positions: Option<u32>,
        pub max_trades_per_day: Option<u32>,
        pub max_spread_ticks: Option<i64>,
        pub max_slippage_ticks: Option<i64>,
        pub max_quote_age_ms: Option<i64>,
        /// Minutes before and after high-impact news with no new entries. 0 turns the check off on purpose.
        pub news_blackout_min: Option<u32>,
        pub allowed_instruments: Vec<String>,
        pub updated_at: Option<Ms>,
    }

    pub struct RiskCheck {
        pub id: String,
        pub label: String,
        pub status: CheckStatus,
        pub value: Option<f64>,
        pub limit: Option<f64>,
        /// micros, qty, ticks, ms, count, ratio or empty
        pub unit: String,
        pub message: String,
    }

    pub struct RiskDecision {
        pub allowed: bool,
        pub at: Ms,
        pub checks: Vec<RiskCheck>,
        /// Failures and missing limits, as sentences.
        pub reasons: Vec<String>,
        pub risk_micros: Option<i64>,
        pub est_cost_micros: Option<i64>,
        pub limits_hash: String,
    }

    pub struct SizeSuggestion {
        pub qty: f64,
        pub risk_micros: i64,
        pub stop_ticks: i64,
        /// The limit that decided the size.
        pub limited_by: String,
        pub note: String,
    }

    pub struct KillSwitch {
        pub engaged: bool,
        pub since: Option<Ms>,
        pub reason: Option<String>,
        pub by: Option<String>,
    }

    /// Stops new entries by itself after repeated losses or faults.
    pub struct CircuitBreaker {
        pub tripped: bool,
        pub reason: Option<String>,
        pub until: Option<Ms>,
    }
}

impl Default for BrokerConfig {
    fn default() -> Self {
        Self {
            spread_ticks: None,
            slippage_ticks: 1,
            latency_bars: 1,
            volume_share: None,
            commission_factor: 1.0,
            ambiguous_bar: AmbiguousBar::StopFirst,
            seed: 1,
        }
    }
}

impl Default for RiskLimits {
    /// Everything missing, so everything is rejected until the trader decides.
    fn default() -> Self {
        Self {
            max_position_qty: None,
            max_trade_loss_micros: None,
            max_daily_loss_micros: None,
            max_drawdown_micros: None,
            max_leverage: None,
            max_open_positions: None,
            max_trades_per_day: None,
            max_spread_ticks: None,
            max_slippage_ticks: None,
            max_quote_age_ms: None,
            news_blackout_min: None,
            allowed_instruments: Vec::new(),
            updated_at: None,
        }
    }
}
