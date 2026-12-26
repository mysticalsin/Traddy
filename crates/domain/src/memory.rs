use crate::*;

dto_enum! {
    /// Separate banks, so an idea can never pass itself off as a rule.
    #[serde(rename_all = "snake_case")]
    pub enum Bank { CourseEvidence, ApprovedRules, WaveExamples, Counterexamples, PaperTrades, RejectedSetups, ModelErrors, Hypotheses }

    #[serde(rename_all = "snake_case")]
    pub enum NodeKind { Instructor, Source, Document, Rule, Strategy, Experiment, Instrument, Event, Memory, Trade, Hypothesis }
}

dto! {
    pub struct MemoryItem {
        pub id: String,
        pub bank: Bank,
        pub text: String,
        /// The instant this became knowable. Recall as of an earlier instant never returns it.
        pub known_at: Ms,
        pub created_at: Ms,
        pub instrument_id: Option<String>,
        pub tf: Option<Tf>,
        pub market_session: Option<SessionName>,
        pub regime: Option<VolRegime>,
        pub direction: Option<Direction>,
        /// `id@version` of the rule in force.
        pub rule: Option<String>,
        /// Where it came from: a trade, proposal, document or experiment id.
        pub source_ref: Option<String>,
        pub confidence: f64,
        /// Result in R, with the instant it became known.
        pub outcome_r: Option<f64>,
        pub outcome_known_at: Option<Ms>,
        pub tags: Vec<String>,
        /// Hypotheses only: open, supported, refuted, approved or rejected.
        pub status: Option<String>,
    }

    pub struct RetainParams {
        pub bank: Bank,
        pub text: String,
        pub known_at: Option<Ms>,
        pub instrument_id: Option<String>,
        pub tags: Option<Vec<String>>,
        pub source_ref: Option<String>,
    }

    pub struct RecallParams {
        pub query: String,
        pub banks: Option<Vec<Bank>>,
        pub as_of: Option<Ms>,
        pub instrument_id: Option<String>,
        pub market_session: Option<SessionName>,
        pub regime: Option<VolRegime>,
        pub direction: Option<Direction>,
        pub limit: Option<u32>,
    }

    pub struct RecallHit {
        pub item: MemoryItem,
        pub score: f64,
        pub lexical: f64,
        pub vector: f64,
        pub freshness: f64,
        /// Why this one came back.
        pub why: String,
        /// Set when the item's outcome was not yet known at `as_of` and has been removed.
        pub outcome_hidden: bool,
    }

    pub struct RecallResult {
        pub retrieval_id: String,
        pub as_of: Ms,
        pub hits: Vec<RecallHit>,
        /// Items that matched but were not yet knowable.
        pub withheld_future: u32,
        pub searched: u32,
    }

    pub struct BankStats {
        pub bank: Bank,
        pub items: u32,
        pub oldest: Option<Ms>,
        pub newest: Option<Ms>,
    }

    pub struct MemoryStats {
        pub banks: Vec<BankStats>,
        pub total: u32,
        pub index_dimensions: u32,
        pub index_version: String,
        pub open_hypotheses: u32,
    }

    pub struct GraphNode {
        pub id: String,
        pub kind: NodeKind,
        pub label: String,
        pub detail: String,
        /// Known gaps are drawn, not hidden.
        pub missing: bool,
    }

    pub struct GraphLink {
        pub from: String,
        pub to: String,
        pub label: String,
    }

    pub struct Graph {
        pub nodes: Vec<GraphNode>,
        pub links: Vec<GraphLink>,
        pub truncated: bool,
    }
}
