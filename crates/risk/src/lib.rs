//! Hard limits, position sizing, the circuit breaker and funded-account rules. Nothing can override a refusal.
use traddy_domain::*;

mod breaker;
mod exposure;
mod gate;
pub mod policy;
mod size;

pub use breaker::Breaker;
pub use exposure::{account_with_pending, day_loss, drawdown, loss_at_stop};
pub use gate::evaluate;
pub use size::suggest_size;

/// Everything the gate looks at. It has no other source of information.
#[derive(Debug, Clone)]
pub struct RiskInput<'a> {
    pub now: Ms,
    pub limits: &'a RiskLimits,
    pub kill: &'a KillSwitch,
    pub breaker: &'a CircuitBreaker,
    pub instrument: &'a Instrument,
    pub account: &'a AccountState,
    pub positions: &'a [Position],
    pub open_entry_orders: &'a [Order],
    pub order: &'a OrderRequest,
    /// The last price, where market orders are expected to enter: this one and those that wait. An order with a
    /// price of its own is judged at that price.
    pub ref_price: Option<f64>,
    pub spread_ticks: Option<i64>,
    pub slippage_ticks: i64,
    pub quote_age_ms: Option<i64>,
    pub feed: FeedStatus,
    /// Minutes to (positive) or since (negative) the nearest high-impact event.
    pub minutes_to_news: Option<i32>,
    pub reconciliation_ok: bool,
    /// Status of the funded account in use, when there is one.
    pub policy: Option<&'a AccountStatus>,
    pub est_cost_micros: i64,
}

/// Whether an order of this kind may go out without asking the gate. Everything that closes or reduces a position
/// may, always: the kill switch, a tripped breaker, a stale feed or a used-up daily loss are reasons to get out,
/// never reasons to stay in. Only entries go through [`evaluate`].
pub const fn closing_allowed(role: OrderRole) -> bool {
    !matches!(role, OrderRole::Entry)
}
