//! Course-grounded versioned Rule Registry.
//!
//! Strictly separates instructor namespaces (`Sami`, `Sci`, `Icc`, `CueBanks`, `ResearchHypothesis`).
//! Unverified or missing-source rules CANNOT execute (`RuleApprovalStatus::ApprovedVerified` required).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InstructorNamespace {
    Icc,
    Sami,
    Sci,
    CueBanks,
    ResearchHypothesis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RuleApprovalStatus {
    ApprovedVerified,
    HypothesisUserSupplied,
    PendingHumanReview,
    UnverifiedMissingSource,
    Deprecated,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleCard {
    pub id: String,
    pub version: String,
    pub namespace: InstructorNamespace,
    pub title: String,
    pub source_id: String,
    pub source_sha256: Option<String>,
    pub locator: String,
    pub summary: String,
    pub invalidation: String,
    pub contradictions: Vec<String>,
    pub reviewers: Vec<String>,
    pub status: RuleApprovalStatus,
    pub executable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleRegistry {
    pub rules: Vec<RuleCard>,
}

impl RuleRegistry {
    /// Seeds ONLY verified source-linked ICC rules (from `ICC_MANUAL_FR` SHA-256 `a8d40400dc901bfc`)
    /// and explicitly flags Sami workbooks as `HypothesisUserSupplied`, CueBanks WSA lessons as
    /// `UnverifiedMissingSource`, and SCI as completely unrecovered (0 executable rules).
    pub fn seeded_from_verified_manifest() -> Self {
        let icc_sha = Some("a8d40400dc901bfccd60f3a402b513a9ecf3c316e70a7d076ca54a4615a36fc5".into());
        let sami_cal_sha = Some("92f33230337781eba1d4c618459c6692ada5ca5490a46cf9251d67bffab923a3".into());
        let cue_tpl_sha = Some("5a58502555db4393193703ccb737e076353b94cf78f56e95c4cfa0e02e87e91f".into());

        Self {
            rules: vec![
                RuleCard {
                    id: "ICC-R01-HTF-BIAS".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::Icc,
                    title: "Higher Timeframe More Respect & Original Creator Bias".into(),
                    source_id: "ICC_MANUAL_FR".into(),
                    source_sha256: icc_sha.clone(),
                    locator: "Sections 1.1 & 2.1 (Daily/4H Combo + Créateur Originel)".into(),
                    summary: "Macro bias requires HH/HL (uptrend) or LL/LH (downtrend) on Daily/4H/1H; trend stays valid until a candle body closes beyond the Original Creator pivot.".into(),
                    invalidation: "Body close beyond Original Creator swing pivot flips macro bias.".into(),
                    contradictions: vec!["CueFX Markups.png uses MA(18)/EMA(8) while ICC Sec 1.1 rejects lagging indicators; kept strictly separated.".into()],
                    reviewers: vec!["team-b-icc-extractor".into(), "team-l-qa-auditor".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                },
                RuleCard {
                    id: "ICC-R02-NO-TRADE-ZONE".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::Icc,
                    title: "No-Trade Zone Strict Abstention".into(),
                    source_id: "ICC_MANUAL_FR".into(),
                    source_sha256: icc_sha.clone(),
                    locator: "Section 2.3 (Définition Opérationnelle de la No-Trade Zone)".into(),
                    summary: "While price remains inside the active Swing High / Swing Low range with no confirmed Indication BOS, strictly abstain (WAIT).".into(),
                    invalidation: "Exited only upon confirmed body-close BOS beyond range boundary.".into(),
                    contradictions: vec![],
                    reviewers: vec!["team-b-icc-extractor".into(), "team-l-qa-auditor".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                },
                RuleCard {
                    id: "ICC-R03-15M-BODY-BOS".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::Icc,
                    title: "Phase 1 Indication: 15M Body Close Break of Structure".into(),
                    source_id: "ICC_MANUAL_FR".into(),
                    source_sha256: icc_sha.clone(),
                    locator: "Sections 1.2, 2.2 & 3.2 (Body Closes vs Wicks; BOS 15M)".into(),
                    summary: "Indication requires a closed 15-minute candle BODY beyond the active structural swing level ('Boss'). Wick-only sweeps are liquidity traps and MUST be rejected.".into(),
                    invalidation: "Wick-only break without body close or unclosed candle.".into(),
                    contradictions: vec![],
                    reviewers: vec!["team-b-icc-extractor".into(), "team-l-qa-auditor".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                },
                RuleCard {
                    id: "ICC-R04-FVG-CORRECTION".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::Icc,
                    title: "Phase 2 Correction: Retracement into 3-Candle FVG / Discount-Premium".into(),
                    source_id: "ICC_MANUAL_FR".into(),
                    source_sha256: icc_sha.clone(),
                    locator: "Sections 1.2 & 3.2 (Fair Value Gap 3-candle imbalance)".into(),
                    summary: "Wait for pullback after Indication into an unmitigated 3-candle FVG (non-overlapping wick 1 to wick 3 gap) or discount/premium liquidity zone; never chase initial impulse.".into(),
                    invalidation: "Impulse closes beyond Original Creator before retracing or expires.".into(),
                    contradictions: vec![],
                    reviewers: vec!["team-b-icc-extractor".into(), "team-l-qa-auditor".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                },
                RuleCard {
                    id: "ICC-R05-5M-CHOCH-SESSION".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::Icc,
                    title: "Phase 3 Continuation: 5M CHoCH Inside London/NY Volume Windows".into(),
                    source_id: "ICC_MANUAL_FR".into(),
                    source_sha256: icc_sha.clone(),
                    locator: "Sections 3.1, 3.2 & 3.3 (London ~08:00 EST, NY ~09:30 EST; ICC inside ICC)".into(),
                    summary: "After Correction tests FVG/zone, require a closed 5M Change of Character (CHoCH) inside London or New York Open volume windows. Structural SL sits behind Local Creator.".into(),
                    invalidation: "Signal outside liquidity window, unclosed 5M bar, or Local Creator broken.".into(),
                    contradictions: vec![],
                    reviewers: vec!["team-b-icc-extractor".into(), "team-l-qa-auditor".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                },
                RuleCard {
                    id: "ICC-R06-RISK-COMMAND".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::Icc,
                    title: "Risk First Command Center & Partial TP1 / BE Management".into(),
                    source_id: "ICC_MANUAL_FR".into(),
                    source_sha256: icc_sha,
                    locator: "Sections 4.1 & 4.2 (0.5%-1.0% risk, 3% daily, 8% total DD, 1:3-1:4 R:R)".into(),
                    summary: "Position sizing strictly S = (Equity * Risk%) / |Entry - StructuralSL|; risk 0.5%-1.0%; 3% daily loss lock; 8% total DD; close 50%-70% at TP1 opposing liquidity and move SL to BE.".into(),
                    invalidation: "Missing limit or stop widening prohibited.".into(),
                    contradictions: vec![],
                    reviewers: vec!["team-b-icc-extractor".into(), "team-l-qa-auditor".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                },
                RuleCard {
                    id: "SAMI-H01-TEMPETE-CALME".into(),
                    version: "0.9.0-hypothesis".into(),
                    namespace: InstructorNamespace::Sami,
                    title: "Sami Fundamental Two-Phase Surprise Framework (La Tempête vs Le Calme)".into(),
                    source_id: "SAMI_CALENDAR_WB".into(),
                    source_sha256: sami_cal_sha,
                    locator: "Tony's Cheat Sheet - Analyse Calendrier.xlsx (Part 1 A-C vs Part 2 A-P, Intensity 1-3)".into(),
                    summary: "Context-only macro surprise scoring comparing Actual-Consensus (La Tempête) and Actual-Previous (Le Calme) normalized against historical Moyenne A-C. Never a standalone entry trigger.".into(),
                    invalidation: "Original Sami video lectures remain unrecovered; treated as empirical hypothesis.".into(),
                    contradictions: vec![],
                    reviewers: vec!["team-d-news".into()],
                    status: RuleApprovalStatus::HypothesisUserSupplied,
                    executable: false,
                },
                RuleCard {
                    id: "CUE-U01-LEVEL-REACTION".into(),
                    version: "0.1.0-unverified".into(),
                    namespace: InstructorNamespace::CueBanks,
                    title: "Cue Banks Level Reaction & Confluence (UNVERIFIED — WSA Portal Not Accessed)".into(),
                    source_id: "MT4_CUEFX_TEMPLATES".into(),
                    source_sha256: cue_tpl_sha,
                    locator: "CueFX5.tpl & Notes/Markups.png (WSA portal lessons UNRECOVERED)".into(),
                    summary: "User-reported principle that market reacts to key levels with confluence. Original Wall Street Academy course lessons are NOT recovered; blocked from autonomous rule execution.".into(),
                    invalidation: "Blocked until user supplies authorized WSA lesson exports and dual-reviewer sign-off.".into(),
                    contradictions: vec!["Uses MA(18)/EMA(8) & Auto S/R indicator unlike ICC Pure Price Action.".into()],
                    reviewers: vec![],
                    status: RuleApprovalStatus::UnverifiedMissingSource,
                    executable: false,
                },
                RuleCard {
                    id: "SCI-U01-MISSING".into(),
                    version: "0.0.0-missing".into(),
                    namespace: InstructorNamespace::Sci,
                    title: "SCI Original Course Not Located (ZERO Fabricated Rules)".into(),
                    source_id: "MISSING_IN_DRIVE".into(),
                    source_sha256: None,
                    locator: "Not located in authorized Drive corpus".into(),
                    summary: "Original SCI course was not found. Acronym is NOT guessed and zero SCI rules are fabricated or conflated with ICC.".into(),
                    invalidation: "Remains blocked until authorized original SCI materials are supplied.".into(),
                    contradictions: vec![],
                    reviewers: vec![],
                    status: RuleApprovalStatus::UnverifiedMissingSource,
                    executable: false,
                },
            ],
        }
    }

    pub fn has_approved_wave_rules(&self) -> bool {
        ["ICC-R03-15M-BODY-BOS", "ICC-R04-FVG-CORRECTION", "ICC-R05-5M-CHOCH-SESSION"]
            .iter()
            .all(|req| {
                self.rules.iter().any(|r| {
                    r.id == *req
                        && r.status == RuleApprovalStatus::ApprovedVerified
                        && r.executable
                        && r.source_sha256.is_some()
                })
            })
    }

    pub fn approved_for(&self, ns: InstructorNamespace) -> Vec<&RuleCard> {
        self.rules
            .iter()
            .filter(|r| r.namespace == ns && r.status == RuleApprovalStatus::ApprovedVerified && r.executable)
            .collect()
    }
}
