use crate::*;

dto_enum! {
    /// Where the engine runs. In the browser there are no files, no command-line models and no agent tools.
    #[serde(rename_all = "snake_case")]
    pub enum Host { Server, Browser }

    /// Who is asking. Tools can observe and suggest; only a person can approve, change limits or release the
    /// kill switch.
    #[serde(rename_all = "snake_case")]
    pub enum Actor { Person, Tool }

    #[serde(rename_all = "snake_case")]
    pub enum Theme { Dark, Light, System }
}

dto! {
    pub struct ReadinessItem {
        /// data, limits, rules, instrument, calendar or session
        pub id: String,
        pub label: String,
        pub done: bool,
        /// False for things that help but do not block.
        pub required: bool,
        pub detail: String,
        /// Workspace that fixes it.
        pub route: String,
        pub action: String,
    }

    pub struct StageLatency {
        /// features, wave, evidence, review, risk, execution, storage or total
        pub stage: String,
        pub p50_us: f64,
        pub p95_us: f64,
        pub p99_us: f64,
        pub samples: u32,
    }

    pub struct SystemStatus {
        pub version: String,
        pub host: Host,
        /// Always "paper".
        pub mode: String,
        pub now: Ms,
        pub kill: KillSwitch,
        pub readiness: Vec<ReadinessItem>,
        pub ready: bool,
        pub active_session: Option<SessionMeta>,
        pub datasets: u32,
        pub trades: u32,
        pub pending_proposals: u32,
        pub audit_events: u32,
        pub audit_ok: bool,
        /// False when changes cannot be saved, for example in a private browser window.
        pub storage_ok: bool,
        pub storage_note: String,
        pub warnings: Vec<String>,
    }

    /// What the command center shows for each market.
    pub struct WatchRow {
        pub dataset_id: String,
        pub instrument_id: String,
        pub name: String,
        pub provenance: Provenance,
        pub at: Ms,
        pub price: Option<f64>,
        pub price_decimals: u8,
        pub change_day_pct: Option<f64>,
        pub state: WaveState,
        pub direction: Option<Direction>,
        pub decision: Decision,
        pub score: f64,
        pub session: SessionName,
        pub regime: VolRegime,
        /// The last 48 closes, for a small line.
        pub spark: Vec<f64>,
    }

    pub struct AuditEvent {
        pub seq: u32,
        pub at: Ms,
        pub actor: Actor,
        /// order, proposal, risk, kill, rule, strategy, experiment, data, policy, model, memory or system
        pub kind: String,
        pub subject: String,
        pub summary: String,
        pub data: Option<String>,
        pub prev_hash: String,
        pub hash: String,
    }

    pub struct AuditPage {
        /// Newest first.
        pub events: Vec<AuditEvent>,
        pub total: u32,
        pub kinds: Vec<String>,
    }

    pub struct AuditCheck {
        pub ok: bool,
        pub checked: u32,
        pub broken_at: Option<u32>,
        pub message: String,
    }

    pub struct Settings {
        pub theme: Theme,
        /// IANA zone for display, for example Europe/Paris. Empty follows the computer.
        pub display_zone: String,
        pub limits: RiskLimits,
        pub default_config: SessionConfig,
        /// The trader's own chart colours as JSON, once imported.
        pub chart_profile: Option<String>,
        /// The trader's name for the review log. Stays on this machine.
        pub reviewer_name: String,
        pub tour_done: bool,
    }

    pub struct SettingsPatch {
        pub theme: Option<Theme>,
        pub display_zone: Option<String>,
        pub limits: Option<RiskLimits>,
        pub default_config: Option<SessionConfig>,
        pub chart_profile: Option<String>,
        pub reviewer_name: Option<String>,
        pub tour_done: Option<bool>,
    }

    pub struct SampleLoaded {
        pub datasets: Vec<DatasetMeta>,
        pub events: u32,
        pub notes: Vec<String>,
    }

    pub struct Backup {
        pub format: u32,
        pub created_at: Ms,
        pub json: String,
        pub items: u32,
        pub sha256: String,
    }

    pub struct RestoreResult {
        pub items: u32,
        pub notes: Vec<String>,
    }

    /// Engine speed on this machine, measured now.
    pub struct BenchResult {
        pub label: String,
        pub bars: u32,
        pub units: u32,
        pub note: String,
        /// Filled in by the host, which has a clock.
        pub elapsed_ms: Option<f64>,
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::Dark,
            display_zone: String::new(),
            limits: RiskLimits::default(),
            default_config: SessionConfig::default(),
            chart_profile: None,
            reviewer_name: String::new(),
            tour_done: false,
        }
    }
}
