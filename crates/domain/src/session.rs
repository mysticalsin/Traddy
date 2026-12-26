use crate::*;

dto_enum! {
    /// `Replay` walks a stored dataset with the future hidden. `Live` follows a file that another program keeps
    /// appending to. Both are paper only and run the same engine.
    #[serde(rename_all = "snake_case")]
    pub enum SessionKind { Replay, Live }

    #[serde(rename_all = "snake_case")]
    pub enum SessionStatus { Active, Finished, Halted }

    #[serde(rename_all = "snake_case")]
    pub enum ProposalStatus { Pending, Approved, Executed, Rejected, Expired, Blocked }

    #[serde(rename_all = "snake_case")]
    pub enum Severity { Info, Good, Warn, Bad }

    /// When replay should pause by itself.
    #[serde(rename_all = "snake_case")]
    pub enum StopOn { Nothing, Proposal, AnyEvent }
}

dto! {
    pub struct SessionConfig {
        pub starting_balance_micros: i64,
        pub broker: BrokerConfig,
        /// Empty uses the built-in wave engine for proposals.
        pub strategy_id: Option<String>,
        /// Approve proposals without asking. Paper only.
        pub auto_paper: bool,
        /// Share of equity risked per proposal, in percent.
        pub risk_pct: f64,
        /// Other datasets shown beside the main one, on the same clock.
        pub companions: Vec<String>,
        /// Funded account whose rules also apply.
        pub account_id: Option<String>,
        /// Hides the instrument, the dates and how much data is left.
        pub blind: bool,
    }

    pub struct SessionCreate {
        pub name: Option<String>,
        pub kind: SessionKind,
        pub dataset_id: String,
        /// Where the clock starts. Defaults to a point with enough history behind it.
        pub start_at: Option<Ms>,
        pub end_at: Option<Ms>,
        pub config: Option<SessionConfig>,
    }

    pub struct SessionMeta {
        pub id: String,
        pub name: String,
        pub kind: SessionKind,
        pub dataset_id: String,
        pub instrument_id: String,
        pub provenance: Provenance,
        pub created_at: Ms,
        /// Everything at or before this instant is known. Nothing after it is.
        pub clock: Ms,
        pub start_at: Ms,
        /// Empty in blind mode.
        pub end_at: Option<Ms>,
        pub bars_done: u32,
        pub bars_total: Option<u32>,
        pub status: SessionStatus,
        pub config: SessionConfig,
        /// Hash of the whole desk state. The same dataset, settings and actions always give the same hash.
        pub state_hash: String,
    }

    pub struct SessionEvent {
        pub seq: u32,
        pub at: Ms,
        /// wave, order, fill, trade, proposal, risk, data, news or system
        pub kind: String,
        pub title: String,
        pub detail: String,
        pub severity: Severity,
        pub ref_id: Option<String>,
    }

    pub struct Proposal {
        pub id: String,
        pub session_id: String,
        pub created_at: Ms,
        pub expires_at: Ms,
        pub direction: Direction,
        pub kind: OrderType,
        pub entry: f64,
        pub stop: f64,
        pub target: f64,
        pub qty: f64,
        pub risk_micros: i64,
        pub reward_r: f64,
        pub est_cost_micros: i64,
        pub status: ProposalStatus,
        pub decided_at: Option<Ms>,
        pub decided_by: Option<String>,
        pub reason: Option<String>,
        pub evidence: EvidenceMatrix,
        pub leg: Option<WaveLeg>,
        pub review: Option<SwarmReview>,
        pub risk: RiskDecision,
        /// Rule cards and versions the proposal relied on, as `id@version`.
        pub rules: Vec<String>,
        pub order_id: Option<String>,
    }

    pub struct SessionView {
        pub meta: SessionMeta,
        pub instrument: Instrument,
        pub account: AccountState,
        pub market: MarketState,
        pub positions: Vec<Position>,
        /// Open orders first, then the 50 most recent.
        pub orders: Vec<Order>,
        pub fills: Vec<Fill>,
        pub trades: Vec<Trade>,
        pub proposals: Vec<Proposal>,
        /// Newest first, at most 200.
        pub events: Vec<SessionEvent>,
        /// At most 500 points.
        pub equity: Vec<EquityPoint>,
        pub reconciliation: Reconciliation,
        pub breaker: CircuitBreaker,
        /// Why a new order would be refused right now. Empty when one could be accepted.
        pub blockers: Vec<String>,
        /// Set when stepping paused early, for example "A proposal needs your decision."
        pub paused_on: Option<String>,
    }

    pub struct SessionStepParams {
        pub id: String,
        /// Base bars to move forward.
        pub bars: u32,
        pub stop_on: Option<StopOn>,
    }

    pub struct SessionSeekParams {
        pub id: String,
        /// Moving back drops orders and trades made after this instant, and says so in the events.
        pub to: Ms,
    }

    pub struct SessionBarsParams {
        pub id: String,
        pub tf: Tf,
        /// A companion dataset. Empty is the main one.
        pub dataset_id: Option<String>,
        /// Only bars opening at or after this, for appending to a chart.
        pub after: Option<Ms>,
        pub before: Option<Ms>,
        pub limit: Option<u32>,
    }

    pub struct SessionOrderParams {
        pub id: String,
        pub order: OrderRequest,
    }

    pub struct OrderOutcome {
        pub accepted: bool,
        pub order: Option<Order>,
        pub risk: RiskDecision,
        /// True when this key had already been used and the first order was returned.
        pub duplicate: bool,
        pub message: String,
    }

    pub struct SessionModifyParams {
        pub id: String,
        /// An open order or an open position.
        pub target_id: String,
        pub price: Option<f64>,
        pub stop_loss: Option<f64>,
        pub take_profit: Option<f64>,
    }

    pub struct SessionTargetParams {
        pub id: String,
        pub target_id: String,
        /// Part of a position to close. Empty closes all of it.
        pub qty: Option<f64>,
    }

    pub struct SessionSizeParams {
        pub id: String,
        pub side: Side,
        pub entry: Option<f64>,
        pub stop_loss: f64,
        pub risk_pct: Option<f64>,
    }

    pub struct SessionCheckParams {
        pub id: String,
        pub order: OrderRequest,
    }

    pub struct ProposalDecisionParams {
        pub id: String,
        pub proposal_id: String,
        pub approve: bool,
        pub reason: Option<String>,
    }

    /// Proof that replaying the recorded actions from the start gives the same desk.
    pub struct ReplayProof {
        pub equal: bool,
        pub live_hash: String,
        pub replayed_hash: String,
        pub bars: u32,
        pub actions: u32,
    }

    pub struct FeedStatusView {
        pub available: bool,
        pub enabled: bool,
        pub path: Option<String>,
        pub instrument_id: Option<String>,
        pub dataset_id: Option<String>,
        pub session_id: Option<String>,
        pub zone: Zone,
        pub last_bar: Option<Ms>,
        pub age_ms: Option<Ms>,
        pub bars_read: u32,
        pub status: FeedStatus,
        pub message: String,
    }

    pub struct FeedConfigureParams {
        pub enabled: bool,
        pub path: String,
        pub instrument_id: String,
        pub zone: Zone,
    }

    /// One TradingView alert as it reached the local paper ledger.
    pub struct ForwardAlert {
        pub id: String,
        pub event_id: String,
        pub strategy_id: String,
        pub strategy_hash: String,
        pub instrument_id: String,
        pub direction: Direction,
        pub bar_time: Ms,
        pub arrived_at: Ms,
        pub latency_ms: i64,
        pub price: f64,
        pub stop: Option<f64>,
        pub target: Option<f64>,
        /// accepted, duplicate, stale, malformed or rejected
        pub status: String,
        pub reason: String,
        pub hypothetical_fill: Option<f64>,
    }

    pub struct ForwardReport {
        /// Path to post alerts to, with its secret. Local server only.
        pub endpoint: Option<String>,
        pub template: String,
        pub alerts: Vec<ForwardAlert>,
        pub accepted: u32,
        pub duplicate: u32,
        pub stale: u32,
        pub malformed: u32,
        pub rejected: u32,
        pub latency_p50_ms: Option<f64>,
        pub latency_p95_ms: Option<f64>,
        pub latency_p99_ms: Option<f64>,
    }
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            starting_balance_micros: 100_000 * 1_000_000,
            broker: BrokerConfig::default(),
            strategy_id: None,
            auto_paper: false,
            risk_pct: 0.5,
            companions: Vec::new(),
            account_id: None,
            blind: false,
        }
    }
}

impl SessionMeta {
    /// Whether the market and the dates are still a secret. Finishing a blind session reveals them.
    pub fn veiled(&self) -> bool {
        self.config.blind && self.status != SessionStatus::Finished
    }
}
