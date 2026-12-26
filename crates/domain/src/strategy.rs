use crate::*;

dto_enum! {
    #[serde(rename_all = "snake_case")]
    pub enum StrategyStatus { Draft, Frozen, Champion, Challenger, Retired }

    #[serde(rename_all = "snake_case")]
    pub enum SideFilter { Long, Short, Both }

    #[serde(rename_all = "snake_case")]
    pub enum MaKind { Ema, Sma }

    #[serde(rename_all = "snake_case")]
    pub enum Cmp { Above, Below }

    #[serde(rename_all = "snake_case")]
    pub enum CandlePattern { StrongBody, Engulfing, RejectionWick, InsideBar }

    #[serde(rename_all = "snake_case")]
    pub enum IssueLevel { Error, Warning, Note }
}

dto! {
    /// One condition in a strategy. Conditions are written for the long side; the short side is the mirror
    /// image and only trades when `StrategySpec::side` allows it.
    pub struct Rule {
        /// Unique within the strategy.
        pub id: String,
        pub when: Condition,
        /// Rule card id, or empty for an engineering hypothesis.
        pub cite: Option<String>,
        pub note: Option<String>,
    }

    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum Condition {
        All { rules: Vec<Rule> },
        Any { rules: Vec<Rule> },
        Not { rule: Box<Rule> },
        /// The wave engine has reached at least this state in the trade direction.
        Wave { state: WaveState },
        /// A bar body closed beyond the last confirmed swing within the last `within_bars` bars.
        BreakOfStructure { tf: Tf, within_bars: u32 },
        /// Price has given back between `min_frac` and `max_frac` of the last leg.
        Retrace { tf: Tf, min_frac: f64, max_frac: f64 },
        /// One of these reactions happened at one of these levels recently.
        LevelReaction { kinds: Vec<LevelKind>, reactions: Vec<TouchKind>, within_bars: u32 },
        /// Close is above (long) or below (short) the average.
        MaSide { tf: Tf, kind: MaKind, length: u32 },
        MaCross { tf: Tf, kind: MaKind, fast: u32, slow: u32 },
        Rsi { tf: Tf, length: u32, is: Cmp, value: f64 },
        /// Close beyond the highest high (long) or lowest low (short) of the last `length` bars.
        Channel { tf: Tf, length: u32 },
        VwapSide {},
        /// Volatility rank between two percentiles.
        AtrRank { tf: Tf, min_pct: f64, max_pct: f64 },
        Efficiency { tf: Tf, length: u32, min: f64 },
        SessionIn { sessions: Vec<SessionName> },
        NewsClear { minutes_before: u32, minutes_after: u32, min_impact: Impact },
        Candle { tf: Tf, pattern: CandlePattern },
    }

    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum EntryRule {
        /// Next bar's open.
        Market {},
        /// Limit order `offset_atr` average true ranges better than the close.
        Limit { offset_atr: f64, expires_bars: u32 },
        /// Stop order `offset_atr` average true ranges beyond the close.
        Stop { offset_atr: f64, expires_bars: u32 },
    }

    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum StopRule {
        Atr { tf: Tf, multiple: f64 },
        /// Beyond the last confirmed swing, plus a buffer in average true ranges.
        Swing { tf: Tf, buffer_atr: f64 },
        /// Beyond the wave's correction extreme, plus a buffer.
        WaveCorrection { buffer_atr: f64 },
    }

    #[serde(tag = "type", rename_all = "snake_case")]
    pub enum TargetRule {
        RMultiple { r: f64 },
        /// The nearest opposing level at least `min_r` away, else `min_r`.
        NextLevel { min_r: f64 },
    }

    pub struct Management {
        pub breakeven_at_r: Option<f64>,
        pub trail_atr: Option<f64>,
        pub time_stop_bars: Option<u32>,
        pub max_trades_per_day: Option<u32>,
    }

    pub struct StrategySpec {
        pub id: String,
        pub name: String,
        pub version: u32,
        pub status: StrategyStatus,
        pub description: String,
        pub side: SideFilter,
        /// Conditions are checked at the close of each bar of this length.
        pub base_tf: Tf,
        pub entry_when: Rule,
        pub entry: EntryRule,
        pub stop: StopRule,
        pub target: TargetRule,
        pub management: Management,
        /// Share of equity risked per trade, in percent.
        pub risk_pct: f64,
        pub notes: String,
        pub parent: Option<String>,
        pub created_at: Ms,
        pub updated_at: Ms,
        /// Hash of everything that changes behaviour. Names and notes do not count.
        pub hash: String,
    }

    pub struct SpecIssue {
        pub level: IssueLevel,
        /// Rule id, or the part of the strategy concerned.
        pub at: String,
        pub message: String,
    }

    pub struct SavedStrategy {
        pub spec: StrategySpec,
        pub issues: Vec<SpecIssue>,
    }

    pub struct SpecChange {
        pub path: String,
        pub before: Option<String>,
        pub after: Option<String>,
    }

    pub struct PineExport {
        pub indicator: String,
        pub strategy: String,
        /// Conditions Pine cannot express faithfully. When any exist the scripts leave them out and say so.
        pub unsupported: Vec<String>,
        pub notes: Vec<String>,
        /// JSON message template that Traddy's alert endpoint accepts.
        pub alert_template: String,
    }

    pub struct RuleTrace {
        pub rule_id: String,
        pub label: String,
        pub depth: u32,
        pub pass: bool,
        /// The numbers behind the answer.
        pub observed: String,
    }

    pub struct StrategySignal {
        /// Close time of the bar that fired. Known only from then on.
        pub at: Ms,
        pub direction: Direction,
        pub entry: f64,
        pub stop: f64,
        pub target: f64,
        pub rule_ids: Vec<String>,
    }

    pub struct TraceReport {
        pub at: Ms,
        pub direction: Direction,
        pub fired: bool,
        pub rules: Vec<RuleTrace>,
        pub signal: Option<StrategySignal>,
    }

    pub struct TextStrategy {
        pub spec: StrategySpec,
        /// Phrase and what it became.
        pub understood: Vec<String>,
        /// Phrases that were not turned into rules. The trader must handle these.
        pub not_understood: Vec<String>,
        pub issues: Vec<SpecIssue>,
    }
}
