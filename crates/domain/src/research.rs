use crate::*;

dto_enum! {
    #[serde(rename_all = "snake_case")]
    pub enum JobStatus { Queued, Running, Done, Canceled, Failed }

    #[serde(rename_all = "snake_case")]
    pub enum GateStatus { NotEligible, Eligible, Promoted }
}

dto! {
    /// A number with its uncertainty and the sample behind it.
    pub struct Estimate {
        pub value: f64,
        /// 95 percent interval.
        pub low: f64,
        pub high: f64,
        pub n: u32,
        pub method: String,
    }

    pub struct PerfStats {
        pub n: u32,
        pub wins: u32,
        pub losses: u32,
        pub win_rate_pct: Option<f64>,
        pub net_micros: i64,
        pub gross_micros: i64,
        pub costs_micros: i64,
        pub avg_win_micros: Option<i64>,
        pub avg_loss_micros: Option<i64>,
        /// Empty when there are no losses to divide by.
        pub profit_factor: Option<f64>,
        pub expectancy_micros: Option<i64>,
        pub expectancy_r: Option<Estimate>,
        pub max_drawdown_micros: i64,
        pub max_drawdown_pct: f64,
        /// Share of time below the previous equity peak.
        pub underwater_pct: Option<f64>,
        /// From daily returns, annualised by the square root of 252, zero risk-free rate.
        pub sharpe: Option<f64>,
        pub sortino: Option<f64>,
        /// Average of the worst 5 percent of trades.
        pub tail_loss_micros: Option<i64>,
        pub max_consecutive_losses: u32,
        pub max_consecutive_wins: u32,
        pub avg_hold_ms: Option<Ms>,
        /// Share of bars with a position open.
        pub exposure_pct: Option<f64>,
        /// Filled entries divided by entry orders.
        pub fill_rate_pct: Option<f64>,
        pub assumptions: Vec<String>,
    }

    pub struct SplitConfig {
        /// Shares of the date range, in order. They add up to 100.
        pub train_pct: f64,
        pub validation_pct: f64,
        pub holdout_pct: f64,
        /// Bars dropped at each boundary so no trade spans two parts.
        pub embargo_bars: u32,
    }

    pub struct WalkForwardConfig {
        pub folds: u32,
        /// Bars in each training window divided by bars in each test window.
        pub train_ratio: f64,
        pub anchored: bool,
    }

    pub struct SweepAxis {
        /// Path of a number inside the strategy, for example `target.r` or `entry_when.rules[1].when.length`.
        pub path: String,
        pub label: String,
        pub values: Vec<f64>,
    }

    pub struct MonteCarloConfig {
        pub runs: u32,
        /// Trades drawn together, so streaks survive the shuffle.
        pub block: u32,
    }

    pub struct ExperimentConfig {
        pub name: String,
        /// Written down before running. Cannot be edited afterwards.
        pub hypothesis: String,
        pub strategy: StrategySpec,
        pub dataset_id: String,
        pub starting_balance_micros: i64,
        pub costs: BrokerConfig,
        pub split: SplitConfig,
        pub walk_forward: Option<WalkForwardConfig>,
        /// At most three axes and 400 combinations.
        pub sweep: Vec<SweepAxis>,
        pub ablation: bool,
        pub cost_stress: bool,
        pub baselines: bool,
        pub monte_carlo: Option<MonteCarloConfig>,
        pub seed: u64,
    }

    pub struct Progress {
        pub done: u32,
        pub total: u32,
        pub label: String,
    }

    pub struct SegmentResult {
        /// train, validation, holdout, fold 1 train, fold 1 test, ...
        pub name: String,
        pub from: Ms,
        pub to: Ms,
        pub stats: PerfStats,
    }

    pub struct VariantResult {
        pub name: String,
        pub detail: String,
        pub stats: PerfStats,
        /// Difference in expectancy from the full strategy, in R.
        pub delta_r: Option<Estimate>,
    }

    pub struct SweepCell {
        pub values: Vec<f64>,
        pub n: u32,
        pub net_micros: i64,
        pub expectancy_r: Option<f64>,
        pub profit_factor: Option<f64>,
        pub max_drawdown_pct: f64,
        pub validation_r: Option<f64>,
        /// Trades behind `validation_r`.
        #[serde(default)]
        pub validation_n: Option<u32>,
    }

    pub struct SweepResult {
        pub axes: Vec<SweepAxis>,
        pub cells: Vec<SweepCell>,
        /// Index into `cells`, chosen on training data only.
        pub best: Option<u32>,
        /// Combinations tried here plus every earlier trial of the same strategy on the same data.
        pub trials: u32,
        /// Chance of a result this good from luck alone after that many tries.
        pub adjusted_p: Option<f64>,
        /// Sharpe ratio that remains after discounting for the number of tries.
        pub deflated_sharpe: Option<f64>,
        /// Share of neighbouring cells that also make money.
        pub neighbour_support_pct: Option<f64>,
        pub note: String,
    }

    pub struct MonteCarloResult {
        pub runs: u32,
        pub block: u32,
        /// Equity at each trade number for the 5th, 50th and 95th percentile run.
        pub p5: Vec<i64>,
        pub p50: Vec<i64>,
        pub p95: Vec<i64>,
        pub loss_probability_pct: f64,
        pub drawdown_p50_pct: f64,
        pub drawdown_p95_pct: f64,
    }

    pub struct Bucket {
        pub key: String,
        pub label: String,
        pub n: u32,
        pub net_micros: i64,
        pub win_rate_pct: Option<f64>,
        pub expectancy_r: Option<Estimate>,
    }

    pub struct HistBin {
        pub from: f64,
        pub to: f64,
        pub n: u32,
    }

    pub struct ExperimentReport {
        pub segments: Vec<SegmentResult>,
        pub walk_forward: Vec<SegmentResult>,
        /// All out-of-sample folds joined.
        pub walk_forward_total: Option<PerfStats>,
        pub equity: Vec<EquityPoint>,
        /// Trades from training and validation only, until the holdout is opened. At most 5,000.
        pub trades: Vec<Trade>,
        pub baselines: Vec<VariantResult>,
        pub ablation: Vec<VariantResult>,
        pub cost_stress: Vec<VariantResult>,
        pub sweep: Option<SweepResult>,
        pub monte_carlo: Option<MonteCarloResult>,
        pub by_session: Vec<Bucket>,
        pub by_regime: Vec<Bucket>,
        pub by_month: Vec<Bucket>,
        pub r_histogram: Vec<HistBin>,
        /// Share of confirmed waves that went to the stop before one R.
        pub false_wave_rate: Option<Estimate>,
        pub rejected_setups: u32,
        /// Setups the engine turned down that would have reached one R first.
        pub rejected_that_would_have_won: Option<Estimate>,
        pub warnings: Vec<String>,
    }

    pub struct Holdout {
        pub sealed: bool,
        pub opened_at: Option<Ms>,
        /// Times any experiment has looked at this holdout. More than one means it is no longer clean.
        pub times_opened: u32,
        pub from: Ms,
        pub to: Ms,
        pub result: Option<PerfStats>,
    }

    pub struct GateCheck {
        pub id: String,
        pub label: String,
        /// Empty when not measured. Not measured counts as not passed.
        pub pass: Option<bool>,
        pub detail: String,
    }

    pub struct PromotionGate {
        pub status: GateStatus,
        pub checks: Vec<GateCheck>,
        pub approved_by: Option<String>,
        pub approved_at: Option<Ms>,
        pub note: Option<String>,
    }

    pub struct Reproduction {
        pub at: Ms,
        pub equal: bool,
        pub first_hash: String,
        pub second_hash: String,
    }

    pub struct Experiment {
        pub id: String,
        pub config: ExperimentConfig,
        pub config_hash: String,
        pub strategy_hash: String,
        pub dataset_hash: String,
        pub provenance: Provenance,
        pub code_version: String,
        pub created_at: Ms,
        pub finished_at: Option<Ms>,
        pub status: JobStatus,
        pub progress: Progress,
        pub holdout: Holdout,
        pub report: Option<ExperimentReport>,
        pub result_hash: Option<String>,
        pub gate: PromotionGate,
        pub reproduction: Option<Reproduction>,
        pub error: Option<String>,
        pub bars_processed: u32,
        /// Trials of this strategy family on this data before this experiment. They count against its results.
        #[serde(default)]
        pub prior_trials: Option<u32>,
        /// Quality verdict of the data when the experiment was planned. The promotion gate needs it.
        #[serde(default)]
        pub data_verdict: Option<QualityVerdict>,
        /// Hash of the instrument's specification, the rule cards' numbers and approvals, and the news calendar.
        /// They shape results but live outside the configuration.
        #[serde(default)]
        pub setup_hash: Option<String>,
    }

    /// Row in the experiment registry. Failed and abandoned trials stay listed.
    pub struct ExperimentSummary {
        pub id: String,
        pub name: String,
        pub strategy_name: String,
        pub strategy_hash: String,
        pub dataset_id: String,
        pub instrument_id: String,
        pub provenance: Provenance,
        pub created_at: Ms,
        pub status: JobStatus,
        pub n: u32,
        pub expectancy_r: Option<Estimate>,
        pub net_micros: i64,
        pub holdout_sealed: bool,
        pub gate: GateStatus,
        /// Combinations tried in this run and earlier ones on the same data. More tries make a lucky result likelier.
        #[serde(default)]
        pub trials: Option<u32>,
    }

    /// A fast single run for the strategy editor. Never counts as evidence.
    pub struct QuickResult {
        pub stats: PerfStats,
        pub trades: Vec<Trade>,
        pub equity: Vec<EquityPoint>,
        pub signals: u32,
        pub bars: u32,
        pub warnings: Vec<String>,
    }
}

impl Default for SplitConfig {
    fn default() -> Self {
        Self { train_pct: 60.0, validation_pct: 20.0, holdout_pct: 20.0, embargo_bars: 60 }
    }
}
