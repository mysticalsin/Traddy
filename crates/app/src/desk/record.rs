//! What is stored about a session: how it was set up, what it was told and what was done, in order. Everything
//! else is worked out from this and the bars.
use serde::{Deserialize, Serialize};
use traddy_domain::*;
use traddy_signals::SignalConfig;

/// A rule card as it stood when the session last looked.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct CardRef {
    pub id: String,
    pub version: u32,
    pub approved: bool,
}

/// Everything from outside the session that its decisions depend on. Long texts are kept once in the collection
/// `session_facts` under their own hash.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Facts {
    pub limits: RiskLimits,
    pub kill: KillSwitch,
    pub rules: Rules,
    pub instrument: Instrument,
    /// Hash of the release schedule.
    pub news: String,
    /// Hash of the funded account, its rules and its other trades.
    pub account: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Rules {
    pub config: SignalConfig,
    pub cards: Vec<CardRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct AccountFacts {
    pub account: FundedAccount,
    pub policy: FirmPolicy,
    /// Judged against the real calendar when it was looked at, because replayed time says nothing about it.
    pub status: PolicyStatus,
    /// Trades of this account made anywhere else.
    pub trades: Vec<Trade>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub(crate) enum Action {
    // What the session was told.
    Limits { limits: RiskLimits },
    Kill { kill: KillSwitch },
    Rules { rules: Rules },
    Instrument { instrument: Box<Instrument> },
    News { hash: String },
    Account { hash: Option<String> },
    /// New live bars were about to be read. Their age counts from the entry's time.
    Arrived,
    // What the trader did.
    Order { order: OrderRequest },
    Cancel { target: String },
    Modify { target: String, price: Option<f64>, stop: Option<f64>, take: Option<f64> },
    Close { target: String, qty: Option<f64> },
    Flatten,
    Decide { proposal: String, approve: bool, reason: Option<String>, by: String },
    /// A note about moving back, so that it survives a restart.
    Note { title: String, detail: String },
    Finish,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Entry {
    /// Position in the dataset: the action came after this many bars.
    pub bar: usize,
    /// Real time.
    pub at: Ms,
    pub action: Action,
}

/// One document per session in the collection `session_logs`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Record {
    /// Bars before `first` are not used, bars before `start` only warm up the engine.
    pub first: usize,
    pub start: usize,
    /// Where a replay ends. Empty for live sessions.
    pub end: Option<usize>,
    /// Open times of the first bar, to notice when the data is no longer the same.
    pub first_t: Ms,
    /// The strategy as it was when the session began, so that later edits change nothing.
    pub spec: Option<StrategySpec>,
    pub strategy_name: Option<String>,
    /// Blind sessions show every time this much later.
    pub shift: Ms,
    pub facts: Facts,
    pub entries: Vec<Entry>,
}

/// Facts a review was built from. They come from memory, which keeps changing, so they are kept per proposal in
/// the collection `session_inputs`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Inputs {
    pub precedents: Vec<RecallHit>,
    pub beliefs: Vec<NewsHypothesis>,
}
