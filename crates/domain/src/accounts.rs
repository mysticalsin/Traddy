use crate::*;

dto_enum! {
    #[serde(rename_all = "snake_case")]
    pub enum DrawdownKind { Static, TrailingEndOfDay, TrailingIntraday }

    #[serde(rename_all = "snake_case")]
    pub enum Permission { Allowed, LocalOnly, Forbidden, Unknown }

    #[serde(rename_all = "snake_case")]
    pub enum PolicyStatus { Verified, Unverified, Stale }

    #[serde(rename_all = "snake_case")]
    pub enum AdapterStatus { Working, NotBuilt, Prohibited }
}

dto! {
    /// Rules of one programme at one firm, as typed in by the trader from the firm's own page. Traddy never
    /// guesses a limit: an empty one shows as unknown and blocks what depends on it.
    pub struct FirmPolicy {
        pub id: String,
        pub firm: String,
        pub program: String,
        pub stage: String,
        pub terminal: String,
        pub policy_url: String,
        pub verified_at: Option<Ms>,
        pub verified_by: Option<String>,
        /// Days until the check counts as out of date.
        pub stale_after_days: u32,
        pub account_size_micros: Option<i64>,
        pub daily_loss_micros: Option<i64>,
        pub max_loss_micros: Option<i64>,
        pub drawdown_kind: Option<DrawdownKind>,
        /// The trailing floor stops rising at the starting balance.
        pub trail_stops_at_start: Option<bool>,
        pub profit_target_micros: Option<i64>,
        pub min_days: Option<u32>,
        /// Largest share of total profit one day may have, in percent.
        pub consistency_pct: Option<f64>,
        pub max_qty: Option<f64>,
        /// Minutes around high-impact news without trading. 0 means the firm has no such rule.
        pub news_window_min: Option<u32>,
        pub overnight: Permission,
        pub weekend: Permission,
        pub automation: Permission,
        pub remote_orders: Permission,
        pub copy_trading: Permission,
        pub reset_zone: Zone,
        /// Minutes after midnight on that clock when the trading day resets.
        pub reset_min: u32,
        pub restrictions: Vec<String>,
        pub notes: String,
        pub updated_at: Ms,
        /// Goes up by one on every change. Set by the core.
        #[serde(default)]
        pub version: Option<u32>,
    }

    pub struct FundedAccount {
        pub id: String,
        /// A nickname. Never an account number.
        pub alias: String,
        pub policy_id: String,
        pub started_at: Ms,
        pub starting_balance_micros: i64,
        pub note: String,
    }

    pub struct Headroom {
        pub used_micros: i64,
        pub limit_micros: Option<i64>,
        pub left_micros: Option<i64>,
        pub used_pct: Option<f64>,
    }

    pub struct Breach {
        pub at: Ms,
        /// daily_loss, max_loss, consistency, max_qty, news, overnight or weekend
        pub rule: String,
        pub detail: String,
    }

    pub struct Capability {
        pub name: String,
        pub allowed: bool,
        pub reason: String,
    }

    pub struct FloorPoint {
        pub t: Ms,
        pub equity_micros: i64,
        pub floor_micros: Option<i64>,
    }

    pub struct AccountStatus {
        pub account: FundedAccount,
        pub policy: FirmPolicy,
        pub policy_status: PolicyStatus,
        pub policy_note: String,
        pub balance_micros: i64,
        pub daily: Headroom,
        pub total: Headroom,
        pub floor_micros: Option<i64>,
        pub target: Headroom,
        pub days_traded: u32,
        pub best_day_share_pct: Option<f64>,
        pub consistency_ok: Option<bool>,
        pub breaches: Vec<Breach>,
        pub warnings: Vec<String>,
        pub capabilities: Vec<Capability>,
        pub series: Vec<FloorPoint>,
        pub trades: u32,
    }

    pub struct AccountSimParams {
        pub policy_id: String,
        /// An experiment, or empty to use the journal.
        pub experiment_id: Option<String>,
        pub runs: u32,
        pub trades_per_day: Option<f64>,
        pub max_days: u32,
        pub seed: u64,
    }

    pub struct AccountSimResult {
        pub runs: u32,
        pub source_trades: u32,
        pub pass_pct: Estimate,
        pub fail_daily_pct: f64,
        pub fail_total_pct: f64,
        pub unfinished_pct: f64,
        pub median_days_to_pass: Option<f64>,
        pub notes: Vec<String>,
    }

    /// What connects to what, and whether that has been seen working.
    pub struct AdapterInfo {
        pub id: String,
        pub name: String,
        /// data, execution, statement or alerts
        pub kind: String,
        pub status: AdapterStatus,
        pub capabilities: Vec<String>,
        pub evidence: String,
        pub note: String,
    }
}
