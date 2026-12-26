use crate::*;

dto_enum! {
    #[serde(rename_all = "snake_case")]
    pub enum ReviewerRole { Bull, Bear, Wave, Fundamental, Confluence, Statistician, Skeptic, Risk }

    #[serde(rename_all = "snake_case")]
    pub enum Vote { Support, Oppose, Abstain, Veto }

    #[serde(rename_all = "snake_case")]
    pub enum JudgeOutcome { Proceed, Wait, Reject }

    #[serde(rename_all = "snake_case")]
    pub enum ProviderStatus { Ready, NotFound, Disabled, Broken, Unavailable }
}

dto! {
    pub struct Opinion {
        pub role: ReviewerRole,
        pub vote: Vote,
        /// 0 to 1.
        pub confidence: f64,
        pub headline: String,
        pub evidence: Vec<String>,
        pub counterexamples: Vec<String>,
        /// Hash of the vote, fixed before any other vote was shown.
        pub commitment: String,
        /// `rules` for the built-in reviewers, otherwise the model provider's id.
        pub provider: String,
        /// Advice from a language model never changes the outcome.
        pub advisory: bool,
    }

    pub struct JudgeVerdict {
        pub outcome: JudgeOutcome,
        pub reasons: Vec<String>,
        pub supporting: u32,
        pub opposing: u32,
        pub abstaining: u32,
        pub vetoes: u32,
        /// The strongest case against, kept even when the outcome is to proceed.
        pub dissent: Option<String>,
    }

    pub struct SwarmReview {
        pub id: String,
        pub at: Ms,
        pub created_at: Ms,
        pub session_id: Option<String>,
        pub proposal_id: Option<String>,
        pub instrument_id: String,
        pub direction: Option<Direction>,
        pub opinions: Vec<Opinion>,
        pub verdict: JudgeVerdict,
        /// True when every commitment matches its revealed vote.
        pub commitments_ok: bool,
    }

    pub struct CalibrationBin {
        pub from: f64,
        pub to: f64,
        pub n: u32,
        pub predicted: f64,
        pub observed: f64,
    }

    pub struct RoleScore {
        pub role: ReviewerRole,
        pub votes: u32,
        pub abstained: u32,
        pub right_pct: Option<Estimate>,
    }

    /// How the reviewers did on data they had not seen.
    pub struct SwarmEvaluation {
        pub id: String,
        pub dataset_id: String,
        pub provenance: Provenance,
        pub at: Ms,
        pub from: Ms,
        pub to: Ms,
        pub cases: u32,
        pub proceeded: u32,
        pub waited: u32,
        pub rejected: u32,
        /// Of the waves that failed, how many the swarm turned down.
        pub false_waves_rejected: Option<Estimate>,
        /// Of the waves that worked, how many it let through.
        pub true_waves_kept: Option<Estimate>,
        pub win_rate_all: Option<Estimate>,
        pub win_rate_proceeded: Option<Estimate>,
        pub brier: Option<f64>,
        pub calibration: Vec<CalibrationBin>,
        pub roles: Vec<RoleScore>,
        pub notes: Vec<String>,
    }

    /// A command-line model on this computer. Off until the trader switches it on.
    pub struct Provider {
        pub id: String,
        pub name: String,
        pub status: ProviderStatus,
        pub path: Option<String>,
        pub version: Option<String>,
        /// True when nothing leaves the computer.
        pub local: bool,
        pub enabled: bool,
        pub calls: u32,
        pub failures: u32,
        pub p50_ms: Option<f64>,
        pub p95_ms: Option<f64>,
        pub note: String,
    }
}
