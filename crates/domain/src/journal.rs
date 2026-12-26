use crate::*;

dto_enum! {
    /// `Reported` trades come from a broker statement the trader imported. All others are simulated.
    #[serde(rename_all = "snake_case")]
    pub enum TradeSource { Paper, Replay, Backtest, Reported }

    #[serde(rename_all = "snake_case")]
    pub enum Outcome { Win, Loss, Flat }

    #[serde(rename_all = "snake_case")]
    pub enum DrillAnswer { Long, Short, Wait }
}

dto! {
    pub struct TradePlan {
        pub entry: Option<f64>,
        pub stop: Option<f64>,
        pub target: Option<f64>,
        pub qty: Option<f64>,
        pub reason: String,
    }

    pub struct Trade {
        pub id: String,
        pub source: TradeSource,
        pub provenance: Provenance,
        pub session_id: Option<String>,
        pub account_id: Option<String>,
        pub dataset_id: Option<String>,
        pub instrument_id: String,
        pub direction: Direction,
        pub qty: f64,
        pub entry_at: Ms,
        pub entry_price: f64,
        pub exit_at: Ms,
        pub exit_price: f64,
        pub stop_loss: Option<f64>,
        pub take_profit: Option<f64>,
        pub exit_reason: ExitReason,
        pub gross_micros: i64,
        pub commission_micros: i64,
        pub net_micros: i64,
        /// Planned loss at the original stop. Without it there is no R.
        pub risk_micros: Option<i64>,
        pub r: Option<f64>,
        pub mae_r: Option<f64>,
        pub mfe_r: Option<f64>,
        pub market_session: SessionName,
        pub regime: VolRegime,
        pub setup: Option<String>,
        pub wave_state: Option<WaveState>,
        pub evidence_score: Option<f64>,
        pub news_minutes: Option<i32>,
        pub proposal_id: Option<String>,
        pub plan: Option<TradePlan>,
        pub tags: Vec<String>,
        pub mistakes: Vec<String>,
        pub note: String,
        /// 1 to 5.
        pub rating: Option<u8>,
        pub playbook_id: Option<String>,
        pub screenshots: Vec<Attachment>,
        pub reviewed_at: Option<Ms>,
    }

    pub struct Attachment {
        pub id: String,
        pub name: String,
        pub mime: String,
        pub bytes: u32,
    }

    pub struct AttachmentData {
        pub id: String,
        pub name: String,
        pub mime: String,
        pub base64: String,
    }

    /// Every field narrows the result. Empty means no restriction.
    pub struct TradeFilter {
        pub instruments: Option<Vec<String>>,
        pub sources: Option<Vec<TradeSource>>,
        pub market_sessions: Option<Vec<SessionName>>,
        pub setups: Option<Vec<String>>,
        pub tags: Option<Vec<String>>,
        pub mistakes: Option<Vec<String>>,
        pub account_id: Option<String>,
        pub session_id: Option<String>,
        pub direction: Option<Direction>,
        pub outcome: Option<Outcome>,
        pub from: Option<Ms>,
        pub to: Option<Ms>,
        pub text: Option<String>,
        pub unreviewed: Option<bool>,
        /// Playbook ids. "none" finds trades without one.
        #[serde(default)]
        pub playbooks: Option<Vec<String>>,
    }

    pub struct TradePatch {
        pub tags: Option<Vec<String>>,
        pub mistakes: Option<Vec<String>>,
        pub note: Option<String>,
        pub rating: Option<u8>,
        pub setup: Option<String>,
        pub playbook_id: Option<String>,
        pub account_id: Option<String>,
        pub plan: Option<TradePlan>,
        pub reviewed: Option<bool>,
    }

    pub struct TradeList {
        /// Newest first.
        pub trades: Vec<Trade>,
        pub total: u32,
        pub instruments: Vec<String>,
        pub setups: Vec<String>,
        pub tags: Vec<String>,
        pub mistakes: Vec<String>,
        pub accounts: Vec<String>,
    }

    pub struct DayPnl {
        /// Trading date, YYYY-MM-DD.
        pub date: String,
        pub net_micros: i64,
        pub trades: u32,
        pub r: Option<f64>,
        pub note: Option<String>,
    }

    pub struct ExcursionPoint {
        pub trade_id: String,
        pub mae_r: f64,
        pub mfe_r: f64,
        pub r: f64,
    }

    pub struct JournalReport {
        pub stats: PerfStats,
        pub equity: Vec<EquityPoint>,
        pub daily: Vec<DayPnl>,
        pub by_market_session: Vec<Bucket>,
        pub by_setup: Vec<Bucket>,
        pub by_instrument: Vec<Bucket>,
        pub by_weekday: Vec<Bucket>,
        pub by_hour: Vec<Bucket>,
        pub by_tag: Vec<Bucket>,
        pub by_mistake: Vec<Bucket>,
        pub by_playbook: Vec<Bucket>,
        pub r_histogram: Vec<HistBin>,
        pub excursions: Vec<ExcursionPoint>,
        /// How many trades came from each source, so simulated and reported results are never mixed unseen.
        pub sources: Vec<Bucket>,
        pub warnings: Vec<String>,
    }

    pub struct StatementImportParams {
        pub content: String,
        pub file_name: String,
        pub account_id: Option<String>,
        pub zone: Zone,
        pub offset_min: Option<i32>,
    }

    pub struct Playbook {
        pub id: String,
        pub name: String,
        pub setup: String,
        /// Checklist, one rule per line.
        pub rules: Vec<String>,
        pub notes: String,
        pub updated_at: Ms,
    }

    pub struct DayNote {
        pub date: String,
        pub text: String,
        pub updated_at: Ms,
    }

    pub struct CoachFinding {
        pub id: String,
        /// premature_entry, no_confirmation, oversized, revenge, moved_stop, cut_winner, news_window, off_session,
        /// overtrading, no_stop or unplanned
        pub kind: String,
        pub title: String,
        /// What the records show. Counts and figures only.
        pub observed: String,
        /// What that may mean. Clearly an interpretation.
        pub inference: String,
        pub severity: Severity,
        pub trade_ids: Vec<String>,
        pub affected: u32,
        pub of: u32,
        /// Average R on these trades and on the rest.
        pub r_with: Option<Estimate>,
        pub r_without: Option<Estimate>,
        pub cost_micros: Option<i64>,
        pub drill: Option<String>,
    }

    pub struct CoachReport {
        pub generated_at: Ms,
        pub trades: u32,
        pub findings: Vec<CoachFinding>,
        pub strengths: Vec<String>,
        pub caveats: Vec<String>,
    }

    pub struct DrillStartParams {
        /// A finding's drill id, or `mixed`.
        pub kind: String,
        pub dataset_id: Option<String>,
        pub count: u32,
        pub seed: Option<u64>,
    }

    pub struct DrillReveal {
        pub right_answer: DrillAnswer,
        pub why: String,
        pub wave_state: WaveState,
        /// Price move over the next bars in average true ranges.
        pub outcome_atr: f64,
        pub reached_target: Option<bool>,
        pub instrument_id: String,
        pub at: Ms,
        pub points: f64,
    }

    pub struct DrillItem {
        pub id: String,
        pub index: u32,
        pub answer: Option<DrillAnswer>,
        pub answered_ms: Option<Ms>,
        /// Only present after answering.
        pub reveal: Option<DrillReveal>,
    }

    /// A blind practice set. Instrument, dates and the future stay hidden until each answer.
    pub struct Drill {
        pub id: String,
        pub kind: String,
        pub title: String,
        pub created_at: Ms,
        pub provenance: Provenance,
        pub items: Vec<DrillItem>,
        pub answered: u32,
        pub points: f64,
        pub max_points: f64,
        pub finished_at: Option<Ms>,
    }

    pub struct DrillBars {
        /// Times are shifted so the date gives nothing away.
        pub bars: BarsCol,
        pub overlays: Overlays,
        pub hidden_after: Option<Ms>,
    }

    pub struct DrillScore {
        pub drill_id: String,
        pub kind: String,
        pub at: Ms,
        pub score_pct: f64,
        pub n: u32,
        pub waited_right_pct: Option<f64>,
    }
}
