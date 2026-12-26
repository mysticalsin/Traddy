use crate::{Ms, Provenance, SessionName, Tf};

dto_enum! {
    #[serde(rename_all = "snake_case")]
    pub enum Direction { Long, Short }

    /// The wave state machine. No genuine wave means Wait.
    #[serde(rename_all = "SCREAMING_SNAKE_CASE")]
    pub enum WaveState {
        Unknown,
        RangeOrNoise,
        IndicationCandidate,
        IndicationConfirmed,
        CorrectionPending,
        CorrectionObserved,
        ContinuationPending,
        WaveConfirmed,
        PaperProposal,
        Abstain,
    }

    #[serde(rename_all = "snake_case")]
    pub enum RejectKind { WickOnlyBreak, IncompleteCorrection, DeepCorrection, Expired, Opposed, StaleData, FailedConfirmation, RuleNotApproved }

    #[serde(rename_all = "snake_case")]
    pub enum SwingKind { High, Low }

    #[serde(rename_all = "snake_case")]
    pub enum Trend { Up, Down, Range, Unknown }

    #[serde(rename_all = "snake_case")]
    pub enum LevelKind { PriorDayHigh, PriorDayLow, PriorWeekHigh, PriorWeekLow, SessionHigh, SessionLow, SwingHigh, SwingLow, DayOpen, RoundNumber, Manual }

    #[serde(rename_all = "snake_case")]
    pub enum LevelStatus { Fresh, Tested, Broken, Flipped }

    #[serde(rename_all = "snake_case")]
    pub enum TouchKind { Approach, Rejection, Acceptance, Break, Retest, WickOnly }

    #[serde(rename_all = "snake_case")]
    pub enum FeedStatus { Fresh, Stale, Gap, Unknown }

    #[serde(rename_all = "snake_case")]
    pub enum VolRegime { Quiet, Normal, Elevated, Extreme, Unknown }

    /// The one word the desk shows.
    #[serde(rename_all = "snake_case")]
    pub enum DecisionWord { Wait, Watch, Candidate, Blocked }

    #[serde(rename_all = "snake_case")]
    pub enum EvidenceGroup { Structure, LevelReaction, Wave, SessionLiquidity, NewsRegime, DataQuality }

    #[serde(rename_all = "snake_case")]
    pub enum EvidenceVerdict { Supports, Opposes, Neutral, Missing }
}

impl Direction {
    pub const fn sign(self) -> i64 {
        match self {
            Direction::Long => 1,
            Direction::Short => -1,
        }
    }
    pub const fn flip(self) -> Direction {
        match self {
            Direction::Long => Direction::Short,
            Direction::Short => Direction::Long,
        }
    }
}

dto! {
    pub struct WaveTransition {
        pub seq: u32,
        /// When it became known: the close of the bar that caused it.
        pub at: Ms,
        pub from: WaveState,
        pub to: WaveState,
        pub direction: Option<Direction>,
        /// Id of the rule card that defines this transition, for example `icc.indication`.
        pub rule_id: String,
        pub reason: String,
        pub price: Option<f64>,
    }

    /// The geometry of the wave being tracked.
    pub struct WaveLeg {
        pub direction: Direction,
        /// The swing the move started from. A body close beyond it invalidates the wave.
        pub origin_t: Ms,
        pub origin_price: f64,
        /// The structural swing whose break was the indication.
        pub broken_swing_t: Ms,
        pub broken_swing_price: f64,
        /// Close time and close of the bar that broke it.
        pub indication_at: Ms,
        pub indication_close: f64,
        pub extreme_t: Ms,
        pub extreme_price: f64,
        pub correction_t: Option<Ms>,
        pub correction_price: Option<f64>,
        /// How much of the leg the correction gave back, 0 to 1.
        pub retrace_frac: Option<f64>,
        /// A 5-minute body close beyond this confirms the continuation.
        pub trigger_price: Option<f64>,
        pub confirmed_at: Option<Ms>,
        pub confirmed_close: Option<f64>,
        pub invalidation_price: f64,
        pub expires_at: Option<Ms>,
    }

    pub struct RejectedSetup {
        pub at: Ms,
        pub kind: RejectKind,
        pub direction: Option<Direction>,
        pub price: f64,
        pub reason: String,
    }

    pub struct WaveSnapshot {
        pub state: WaveState,
        pub direction: Option<Direction>,
        pub since: Ms,
        pub leg: Option<WaveLeg>,
        /// The current cycle, oldest first.
        pub transitions: Vec<WaveTransition>,
        pub abstain_reasons: Vec<String>,
        /// Most recent first, at most 50.
        pub rejected: Vec<RejectedSetup>,
        /// What has to happen next, in one sentence.
        pub next: String,
        /// Rule cards that still need approval before a paper proposal is allowed.
        pub unapproved_rules: Vec<String>,
    }

    pub struct Swing {
        pub tf: Tf,
        pub t: Ms,
        pub price: f64,
        pub kind: SwingKind,
        /// The swing did not exist for any decision before this instant.
        pub confirmed_at: Ms,
        /// HH, HL, LH, LL, or EQ against the previous swing of the same kind.
        pub label: String,
    }

    pub struct LevelTouch {
        pub at: Ms,
        pub kind: TouchKind,
        pub price: f64,
    }

    pub struct Level {
        pub id: String,
        pub kind: LevelKind,
        pub price: f64,
        pub tf: Option<Tf>,
        pub created_at: Ms,
        /// Most recent 12.
        pub touches: Vec<LevelTouch>,
        pub status: LevelStatus,
        pub invalidated_at: Option<Ms>,
        /// 0 to 1, from age, reactions and timeframe. A sorting aid, not a probability.
        pub strength: f64,
        pub label: String,
    }

    pub struct TfStructure {
        pub tf: Tf,
        pub trend: Trend,
        pub last_high: Option<f64>,
        pub last_low: Option<f64>,
        /// Net movement divided by total movement over the last 20 bars, 0 to 1.
        pub efficiency: Option<f64>,
        pub ema_fast: Option<f64>,
        pub ema_slow: Option<f64>,
        /// Average true range over 14 bars, in price.
        pub atr: Option<f64>,
    }

    pub struct FeedQuality {
        pub status: FeedStatus,
        pub age_ms: Option<Ms>,
        pub note: String,
    }

    pub struct Liquidity {
        pub spread: Option<f64>,
        pub spread_ticks: Option<i64>,
        /// Current spread divided by the instrument's typical spread.
        pub spread_ratio: Option<f64>,
        /// Volume divided by the average for this time of day.
        pub volume_ratio: Option<f64>,
        pub label: String,
    }

    pub struct Volatility {
        pub atr: Option<f64>,
        /// Where today's volatility sits among the last 20 days, 0 to 100.
        pub rank_pct: Option<f64>,
        pub regime: VolRegime,
    }

    pub struct SessionInfo {
        pub name: SessionName,
        pub started_at: Option<Ms>,
        pub ends_at: Option<Ms>,
    }

    pub struct NewsRef {
        pub event_id: String,
        pub at: Ms,
        pub title: String,
        pub impact: crate::Impact,
        pub currency: String,
    }

    pub struct NewsContext {
        pub next: Option<NewsRef>,
        pub last: Option<NewsRef>,
        /// True inside the configured window around a high-impact event.
        pub blackout: bool,
        pub note: String,
        /// False when no calendar covers this date, which is itself a reason to be careful.
        pub calendar_covers: bool,
    }

    pub struct Correlation {
        pub instrument_id: String,
        pub value: f64,
        pub samples: u32,
        pub window: String,
    }

    pub struct Decision {
        pub word: DecisionWord,
        pub headline: String,
        pub reasons: Vec<String>,
    }

    /// A versioned picture of one market at one instant. Built only from what was known at `event_time`.
    pub struct MarketState {
        pub schema: u32,
        pub dataset_id: String,
        pub instrument_id: String,
        pub provenance: Provenance,
        pub event_time: Ms,
        pub ingested_at: Ms,
        pub price: Option<f64>,
        pub change_day_pct: Option<f64>,
        pub quality: FeedQuality,
        pub structure: Vec<TfStructure>,
        /// Sorted by distance from price, nearest first, at most 24.
        pub levels: Vec<Level>,
        pub wave: WaveSnapshot,
        pub evidence: EvidenceMatrix,
        pub liquidity: Liquidity,
        pub volatility: Volatility,
        pub session: SessionInfo,
        pub news: NewsContext,
        pub correlations: Vec<Correlation>,
        /// Everything this picture is unsure about, in words.
        pub uncertainty: Vec<String>,
        pub decision: Decision,
    }

    pub struct EvidenceItem {
        pub group: EvidenceGroup,
        pub verdict: EvidenceVerdict,
        /// 0 to 1 within the group.
        pub strength: f64,
        pub summary: String,
        pub details: Vec<String>,
        pub rule_ids: Vec<String>,
        pub observed_at: Ms,
        pub mandatory: bool,
        /// Signals inside the group that say the same thing are counted once; this names what was merged.
        pub merged: Vec<String>,
    }

    pub struct EvidenceMatrix {
        pub at: Ms,
        pub direction: Option<Direction>,
        /// One row per independent group, always all six.
        pub items: Vec<EvidenceItem>,
        /// Diagnostic sum, -6 to 6. Not a probability.
        pub score: f64,
        pub supports: u32,
        pub opposes: u32,
        pub missing: u32,
        pub vetoes: Vec<String>,
        pub contrary: Vec<String>,
        pub outcome: DecisionWord,
    }

    /// Everything a chart draws over the bars, limited to what was known at `as_of`.
    pub struct Overlays {
        pub as_of: Ms,
        pub levels: Vec<Level>,
        pub swings: Vec<Swing>,
        pub waves: Vec<WaveLeg>,
        pub sessions: Vec<SessionSpan>,
        pub news: Vec<NewsRef>,
    }

    pub struct SessionSpan {
        pub name: SessionName,
        pub from: Ms,
        pub to: Ms,
    }
}
