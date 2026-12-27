//! Multi-Agent Institutional Desk Presets, Deterministic Zero-Cost Committee Runner,
//! Scheduled Research Briefs, Alert Rules Outbox, and Secret-Safe Redaction.
//!
//! Adapted from concepts in `HKUDS/Vibe-Trading` (MIT License — see `THIRD_PARTY_NOTICES.md`),
//! re-engineered in pure Rust for Traddy's fail-closed, tenant-isolated, zero-hallucination
//! paper-research supervisor architecture.
//!
//! Safety invariants:
//! - Strictly `$0.00` deterministic local reasoning grounded exclusively in live `DeskRunContext`
//!   metrics from Traddy's engines (zero fabricated prices, bars, or market claims).
//! - Per-step attempt & budget cap enforcement + tamper-evident SHA-256 checkpoint digests.
//! - All scheduled briefs and alert rules default to local-first `DRY_RUN_OUTBOX` (zero
//!   unsolicited external webhook, Telegram, or SMTP sends).
//! - Strict secret masking (`Bearer ...`, `sk-...`, `ghp_...`, Slack/Discord webhooks,
//!   Telegram `bot<id>:<token>`, and credential key/value pairs) before persisting any prompt,
//!   outbox payload, or delivery failure.
//! - Zero cross-tenant leakage in `DeskAndScheduleStore`.

use chrono::Utc;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use uuid::Uuid;

/// Maximum attempts allowed per specialist seat during a single deterministic desk run.
pub const MAX_ATTEMPTS_PER_STEP: u32 = 2;

/// Maximum historical runs retained per tenant in `DeskAndScheduleStore`.
pub const MAX_RUNS_PER_TENANT: usize = 500;

/// Maximum outbox deliveries retained per tenant in `DeskAndScheduleStore`.
pub const MAX_OUTBOX_PER_TENANT: usize = 500;

/// Replacement sentinel emitted by [`mask_sensitive_text`].
pub const REDACTED_SENTINEL: &str = "[REDACTED]";

/// Specification of a single specialist seat inside a multi-agent desk preset.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeskSeatSpec {
    pub seat_id: String,
    pub role_title: String,
    pub stage: String,
    pub mandate: String,
}

/// Institutional multi-agent desk preset definition.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeskPreset {
    pub id: String,
    pub title: String,
    pub description: String,
    pub workflow_pattern: String,
    pub max_step_attempts: u32,
    pub seats: Vec<DeskSeatSpec>,
}

/// Final committee verdict produced by [`execute_desk_run`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeskDecision {
    ProceedPaperResearch,
    HoldWait,
    VetoRiskLimit,
}

impl DeskDecision {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProceedPaperResearch => "PROCEED_PAPER_RESEARCH",
            Self::HoldWait => "HOLD_WAIT",
            Self::VetoRiskLimit => "VETO_RISK_LIMIT",
        }
    }
}

impl fmt::Display for DeskDecision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Live deterministic metrics passed from Traddy's engines into a desk run or playbook.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DeskRunContext {
    pub symbol: String,
    pub bias: String,
    pub score: f64,
    pub verdict: String,
    pub dsr: f64,
    pub pbo: f64,
    pub var_status: String,
    pub correlation_stress: f64,
    pub behavioral_alpha_usd: f64,
    pub funded_dd_headroom_pct: f64,
    pub macro_regime: String,
}

impl Default for DeskRunContext {
    fn default() -> Self {
        Self {
            symbol: "EURUSD".to_string(),
            bias: "NEUTRAL".to_string(),
            score: 0.0,
            verdict: "ABSTAIN".to_string(),
            dsr: 0.0,
            pbo: 1.0,
            var_status: "YELLOW".to_string(),
            correlation_stress: 0.5,
            behavioral_alpha_usd: 0.0,
            funded_dd_headroom_pct: 50.0,
            macro_regime: "CALM".to_string(),
        }
    }
}

/// Individual specialist seat output recorded in a [`DeskRunRecord`].
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeskSeatFinding {
    pub seat_id: String,
    pub role_title: String,
    pub stage: String,
    pub stance: String,
    pub attempt: u32,
    pub max_attempts: u32,
    pub finding: String,
    pub evidence_metrics: Vec<String>,
}

/// Complete, checkpointed, tamper-evident record of a multi-agent desk run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeskRunRecord {
    pub id: String,
    pub tenant_id: String,
    pub preset_id: String,
    pub preset_title: String,
    pub symbol: String,
    pub prompt: String,
    pub context: DeskRunContext,
    pub decision: DeskDecision,
    pub confidence: f64,
    pub executive_summary: String,
    pub seat_findings: Vec<DeskSeatFinding>,
    pub bull_points: Vec<String>,
    pub bear_objections: Vec<String>,
    pub step_budget_cap: u32,
    pub attempts_used: u32,
    pub estimated_cost_usd: f64,
    pub checkpoint_digest: String,
    pub resumable: bool,
    pub created_at: String,
}

/// Notification / outbox delivery channel. Defaults strictly to local-first `DRY_RUN_OUTBOX`.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DeliveryChannel {
    #[default]
    DryRunOutbox,
    SlackWebhook,
    DiscordWebhook,
    TelegramBot,
    EmailSmtp,
}

impl DeliveryChannel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::DryRunOutbox => "DRY_RUN_OUTBOX",
            Self::SlackWebhook => "SLACK_WEBHOOK",
            Self::DiscordWebhook => "DISCORD_WEBHOOK",
            Self::TelegramBot => "TELEGRAM_BOT",
            Self::EmailSmtp => "EMAIL_SMTP",
        }
    }
}

impl fmt::Display for DeliveryChannel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DeliveryChannel {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_uppercase().as_str() {
            "DRY_RUN_OUTBOX" => Ok(Self::DryRunOutbox),
            "SLACK_WEBHOOK" => Ok(Self::SlackWebhook),
            "DISCORD_WEBHOOK" => Ok(Self::DiscordWebhook),
            "TELEGRAM_BOT" => Ok(Self::TelegramBot),
            "EMAIL_SMTP" => Ok(Self::EmailSmtp),
            other => Err(format!("unsupported delivery channel: {other}")),
        }
    }
}

/// Scheduled research playbook template.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ResearchPlaybook {
    pub id: String,
    pub title: String,
    pub description: String,
    pub suggested_cron: String,
    pub default_channel: DeliveryChannel,
    pub recommended_desk_preset: String,
    pub required_sections: Vec<String>,
    pub boundaries: Vec<String>,
}

/// Deterministic alert trigger condition evaluated against [`DeskRunContext`].
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AlertTriggerKind {
    ScoreAbove,
    FundedDdHeadroomBelow,
    CorrelationStressAbove,
    PboOverfitAbove,
    DsrBelow,
    BehavioralAlphaBelow,
    VarStatusBreach,
    MacroRegimeAlert,
}

impl AlertTriggerKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ScoreAbove => "SCORE_ABOVE",
            Self::FundedDdHeadroomBelow => "FUNDED_DD_HEADROOM_BELOW",
            Self::CorrelationStressAbove => "CORRELATION_STRESS_ABOVE",
            Self::PboOverfitAbove => "PBO_OVERFIT_ABOVE",
            Self::DsrBelow => "DSR_BELOW",
            Self::BehavioralAlphaBelow => "BEHAVIORAL_ALPHA_BELOW",
            Self::VarStatusBreach => "VAR_STATUS_BREACH",
            Self::MacroRegimeAlert => "MACRO_REGIME_ALERT",
        }
    }
}

impl fmt::Display for AlertTriggerKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for AlertTriggerKind {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_uppercase().as_str() {
            "SCORE_ABOVE" => Ok(Self::ScoreAbove),
            "FUNDED_DD_HEADROOM_BELOW" => Ok(Self::FundedDdHeadroomBelow),
            "CORRELATION_STRESS_ABOVE" => Ok(Self::CorrelationStressAbove),
            "PBO_OVERFIT_ABOVE" => Ok(Self::PboOverfitAbove),
            "DSR_BELOW" => Ok(Self::DsrBelow),
            "BEHAVIORAL_ALPHA_BELOW" => Ok(Self::BehavioralAlphaBelow),
            "VAR_STATUS_BREACH" => Ok(Self::VarStatusBreach),
            "MACRO_REGIME_ALERT" => Ok(Self::MacroRegimeAlert),
            other => Err(format!("unsupported alert trigger kind: {other}")),
        }
    }
}

/// Tenant-scoped alert rule evaluated against live supervisor metrics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AlertRule {
    pub id: String,
    pub tenant_id: String,
    pub name: String,
    pub trigger_kind: AlertTriggerKind,
    pub threshold: f64,
    #[serde(default)]
    pub channel: DeliveryChannel,
    pub enabled: bool,
    pub last_triggered_at: Option<String>,
}

/// Immutable, secret-masked delivery envelope stored in the local outbox.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboxDelivery {
    pub id: String,
    pub tenant_id: String,
    pub rule_or_playbook_id: String,
    pub title: String,
    pub channel: DeliveryChannel,
    pub status: String,
    pub payload_preview: String,
    pub masked_error: Option<String>,
    pub created_at: String,
    pub sha256_digest: String,
}

/// Validates a preset or playbook identifier, rejecting empty strings, dot segments,
/// null bytes, and path separators (matching Vibe-Trading's `_validate_preset_name`).
pub fn validate_preset_name(name: &str) -> Result<String, String> {
    let cleaned = name.trim();
    if cleaned.is_empty()
        || cleaned == "."
        || cleaned == ".."
        || cleaned.contains('/')
        || cleaned.contains('\\')
        || cleaned.contains('\0')
    {
        return Err(format!("invalid preset name: {name:?}"));
    }
    Ok(cleaned.to_string())
}

/// Returns the 6 institutional multi-agent desk presets bundled with Traddy.
pub fn list_desk_presets() -> Vec<DeskPreset> {
    vec![
        DeskPreset {
            id: "investment_committee".to_string(),
            title: "Investment Committee".to_string(),
            description: "Bull/Bear Debate -> Risk Manager -> Portfolio Manager Final Call"
                .to_string(),
            workflow_pattern: "bull_bear_debate_then_risk_then_pm".to_string(),
            max_step_attempts: MAX_ATTEMPTS_PER_STEP,
            seats: vec![
                DeskSeatSpec {
                    seat_id: "bull_analyst".to_string(),
                    role_title: "Bull Case Analyst".to_string(),
                    stage: "DEBATE".to_string(),
                    mandate: "Argue the constructive thesis using observed confluence score, bias, and DSR."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "bear_analyst".to_string(),
                    role_title: "Bear Case Analyst".to_string(),
                    stage: "DEBATE".to_string(),
                    mandate: "Challenge the thesis using PBO overfit risk, correlation stress, and behavioral drag."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "risk_manager".to_string(),
                    role_title: "Risk Manager".to_string(),
                    stage: "RISK_GATE".to_string(),
                    mandate: "Enforce Basel VaR traffic-light limits and Topstep V4 drawdown headroom."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "portfolio_manager".to_string(),
                    role_title: "Portfolio Manager Final Call".to_string(),
                    stage: "FINAL_CALL".to_string(),
                    mandate: "Synthesize debate and risk gate into a binding paper-research decision."
                        .to_string(),
                },
            ],
        },
        DeskPreset {
            id: "icc_technical_panel".to_string(),
            title: "ICC Technical Panel".to_string(),
            description: "HTF Bias Analyst + 15m Body BOS Auditor + FVG Correction Specialist + 5m CHoCH Trigger + Wick-Trap Challenger -> Independent Judge"
                .to_string(),
            workflow_pattern: "parallel_icc_specialists_then_judge".to_string(),
            max_step_attempts: MAX_ATTEMPTS_PER_STEP,
            seats: vec![
                DeskSeatSpec {
                    seat_id: "htf_bias_analyst".to_string(),
                    role_title: "HTF Bias Analyst".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Verify D/4H/1H directional bias and macro-regime alignment."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "m15_bos_auditor".to_string(),
                    role_title: "15m Body BOS Auditor".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Audit 15m body-close Indication BOS strength from confluence score and verdict."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "fvg_correction_specialist".to_string(),
                    role_title: "FVG Correction Specialist".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Assess Correction phase quality, discount/premium discipline, and behavioral drag."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "m5_choch_trigger".to_string(),
                    role_title: "5m CHoCH Trigger".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Check 5m Continuation CHoCH readiness against drawdown headroom."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "wick_trap_challenger".to_string(),
                    role_title: "Wick-Trap Challenger".to_string(),
                    stage: "CHALLENGE".to_string(),
                    mandate: "Flag stop-hunt / wick-trap hazards under correlation stress or elevated VaR."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "independent_judge".to_string(),
                    role_title: "Independent Judge".to_string(),
                    stage: "FINAL_CALL".to_string(),
                    mandate: "Weigh ICC phase integrity against Wick-Trap objections and issue final call."
                        .to_string(),
                },
            ],
        },
        DeskPreset {
            id: "macro_rates_fx_desk".to_string(),
            title: "Macro / Rates / FX Desk".to_string(),
            description: "Macro Surprise Analyst + Rates/Yields Strategist + Gold/FX Intermarket + Control Event-Study Auditor -> Macro PM"
                .to_string(),
            workflow_pattern: "cross_asset_macro_then_pm".to_string(),
            max_step_attempts: MAX_ATTEMPTS_PER_STEP,
            seats: vec![
                DeskSeatSpec {
                    seat_id: "macro_surprise_analyst".to_string(),
                    role_title: "Macro Surprise Analyst".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Evaluate macro regime state (La Tempete vs Le Calme) and directional bias."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "rates_yields_strategist".to_string(),
                    role_title: "Rates/Yields Strategist".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Check macro regime transmission into VaR status and signal conviction."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "gold_fx_intermarket".to_string(),
                    role_title: "Gold/FX Intermarket".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Audit cross-asset correlation stress across USD, Gold, and FX pairs."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "event_study_auditor".to_string(),
                    role_title: "Control Event-Study Auditor".to_string(),
                    stage: "CHALLENGE".to_string(),
                    mandate: "Verify statistical significance (DSR/PBO) before attributing macro edge."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "macro_pm".to_string(),
                    role_title: "Macro PM".to_string(),
                    stage: "FINAL_CALL".to_string(),
                    mandate: "Deliver integrated cross-asset paper-research decision under risk limits."
                        .to_string(),
                },
            ],
        },
        DeskPreset {
            id: "quant_strategy_desk".to_string(),
            title: "Quant Strategy Desk".to_string(),
            description: "Alpha Zoo Screener + Cost Decay Analyst + DSR/PBO Overfit Challenger + Walk-Forward Validator -> Quant Lead"
                .to_string(),
            workflow_pattern: "alpha_screen_overfit_challenge_then_lead".to_string(),
            max_step_attempts: MAX_ATTEMPTS_PER_STEP,
            seats: vec![
                DeskSeatSpec {
                    seat_id: "alpha_zoo_screener".to_string(),
                    role_title: "Alpha Zoo Screener".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Evaluate lookahead-banned signal score and directional alignment."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "cost_decay_analyst".to_string(),
                    role_title: "Cost Decay Analyst".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Assess transaction-cost/behavioral drag and drawdown resilience."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "dsr_pbo_challenger".to_string(),
                    role_title: "DSR/PBO Overfit Challenger".to_string(),
                    stage: "CHALLENGE".to_string(),
                    mandate: "Enforce Bailey/Lopez de Prado DSR and PBO overfit thresholds."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "walk_forward_validator".to_string(),
                    role_title: "Walk-Forward Validator".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Audit out-of-sample stability under current correlation and VaR regime."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "quant_lead".to_string(),
                    role_title: "Quant Lead".to_string(),
                    stage: "FINAL_CALL".to_string(),
                    mandate: "Promote only statistically validated strategies into paper research."
                        .to_string(),
                },
            ],
        },
        DeskPreset {
            id: "risk_committee".to_string(),
            title: "Risk Committee".to_string(),
            description: "Portfolio Risk X-Ray + Basel VaR Traffic-Light Auditor + Correlation Stress Monitor + Topstep V4 Drawdown Guard -> CRO Sign-Off"
                .to_string(),
            workflow_pattern: "parallel_risk_gates_then_cro".to_string(),
            max_step_attempts: MAX_ATTEMPTS_PER_STEP,
            seats: vec![
                DeskSeatSpec {
                    seat_id: "portfolio_risk_xray".to_string(),
                    role_title: "Portfolio Risk X-Ray".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Inspect portfolio exposure quality against current score, DSR, and macro regime."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "basel_var_auditor".to_string(),
                    role_title: "Basel VaR Traffic-Light Auditor".to_string(),
                    stage: "RISK_GATE".to_string(),
                    mandate: "Enforce Basel traffic-light zones (GREEN pass, YELLOW caution, RED hard veto)."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "correlation_stress_monitor".to_string(),
                    role_title: "Correlation Stress Monitor".to_string(),
                    stage: "RISK_GATE".to_string(),
                    mandate: "Detect cross-asset correlation spikes that collapse diversification."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "topstep_v4_dd_guard".to_string(),
                    role_title: "Topstep V4 Drawdown Guard".to_string(),
                    stage: "RISK_GATE".to_string(),
                    mandate: "Protect funded-account trailing/daily drawdown headroom with fail-closed stops."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "cro_signoff".to_string(),
                    role_title: "CRO Sign-Off".to_string(),
                    stage: "FINAL_CALL".to_string(),
                    mandate: "Issue authoritative risk committee sign-off or fail-closed risk veto."
                        .to_string(),
                },
            ],
        },
        DeskPreset {
            id: "shadow_behavior_desk".to_string(),
            title: "Shadow Behavior Desk".to_string(),
            description: "Journal Mistake Profiler + Shadow ICC Replayer + Fee Drag Auditor -> AI Trading Coach"
                .to_string(),
            workflow_pattern: "shadow_replay_behavior_audit_then_coach".to_string(),
            max_step_attempts: MAX_ATTEMPTS_PER_STEP,
            seats: vec![
                DeskSeatSpec {
                    seat_id: "journal_mistake_profiler".to_string(),
                    role_title: "Journal Mistake Profiler".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Measure rule-adherence drift from behavioral alpha USD and supervisor verdict."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "shadow_icc_replayer".to_string(),
                    role_title: "Shadow ICC Replayer".to_string(),
                    stage: "ANALYSIS".to_string(),
                    mandate: "Compare shadow ICC baseline quality against current score, bias, and DSR."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "fee_drag_auditor".to_string(),
                    role_title: "Fee Drag Auditor".to_string(),
                    stage: "CHALLENGE".to_string(),
                    mandate: "Check whether negative behavioral alpha and drawdown pressure erode edge."
                        .to_string(),
                },
                DeskSeatSpec {
                    seat_id: "ai_trading_coach".to_string(),
                    role_title: "AI Trading Coach".to_string(),
                    stage: "FINAL_CALL".to_string(),
                    mandate: "Deliver objective coaching guidance without overriding hard risk limits."
                        .to_string(),
                },
            ],
        },
    ]
}

/// Returns the 5 scheduled research playbooks bundled with Traddy (all default to `DRY_RUN_OUTBOX`).
pub fn list_research_playbooks() -> Vec<ResearchPlaybook> {
    let common_boundaries = vec![
        "Factual paper-research briefing grounded strictly in supplied engine metrics."
            .to_string(),
        "No unsolicited external order execution or live broker mutation.".to_string(),
        "Default delivery channel is local-first DRY_RUN_OUTBOX.".to_string(),
    ];

    vec![
        ResearchPlaybook {
            id: "premarket_brief".to_string(),
            title: "Pre-Market Brief".to_string(),
            description: "Pre-session alignment brief combining HTF bias, macro regime, confluence score, and risk headroom before London/NY open."
                .to_string(),
            suggested_cron: "30 7 * * 1-5".to_string(),
            default_channel: DeliveryChannel::DryRunOutbox,
            recommended_desk_preset: "icc_technical_panel".to_string(),
            required_sections: vec![
                "Session Context".to_string(),
                "Signal & Structure Metrics".to_string(),
                "Risk & Headroom Gates".to_string(),
                "Verdict".to_string(),
            ],
            boundaries: common_boundaries.clone(),
        },
        ResearchPlaybook {
            id: "daily_paper_settlement".to_string(),
            title: "Daily Paper Settlement".to_string(),
            description: "End-of-session paper ledger & shadow behavioral alpha reconciliation with Topstep V4 drawdown headroom check."
                .to_string(),
            suggested_cron: "15 17 * * 1-5".to_string(),
            default_channel: DeliveryChannel::DryRunOutbox,
            recommended_desk_preset: "shadow_behavior_desk".to_string(),
            required_sections: vec![
                "Paper Session Summary".to_string(),
                "Behavioral Alpha & Shadow Replay".to_string(),
                "Funded Drawdown Headroom".to_string(),
                "Verdict".to_string(),
            ],
            boundaries: common_boundaries.clone(),
        },
        ResearchPlaybook {
            id: "portfolio_risk_checkup".to_string(),
            title: "Portfolio Risk Checkup".to_string(),
            description: "Periodic risk x-ray auditing Basel VaR traffic-light status, cross-asset correlation stress, and funded drawdown buffer."
                .to_string(),
            suggested_cron: "0 9 * * 6".to_string(),
            default_channel: DeliveryChannel::DryRunOutbox,
            recommended_desk_preset: "risk_committee".to_string(),
            required_sections: vec![
                "Basel VaR Traffic Light".to_string(),
                "Correlation Stress".to_string(),
                "Topstep V4 Headroom".to_string(),
                "Verdict".to_string(),
            ],
            boundaries: common_boundaries.clone(),
        },
        ResearchPlaybook {
            id: "strategy_decay_audit".to_string(),
            title: "Strategy Decay Audit".to_string(),
            description: "Quantitative health audit checking Deflated Sharpe Ratio (DSR), PBO overfitting probability, and behavioral fee drag."
                .to_string(),
            suggested_cron: "0 18 * * 5".to_string(),
            default_channel: DeliveryChannel::DryRunOutbox,
            recommended_desk_preset: "quant_strategy_desk".to_string(),
            required_sections: vec![
                "Statistical Robustness (DSR / PBO)".to_string(),
                "Confluence & Behavioral Drag".to_string(),
                "Regime Sensitivity".to_string(),
                "Verdict".to_string(),
            ],
            boundaries: common_boundaries.clone(),
        },
        ResearchPlaybook {
            id: "macro_event_watch".to_string(),
            title: "Macro Event Watch".to_string(),
            description: "Macro volatility and cross-asset regime surveillance flagging event shocks, correlation spikes, and VaR escalations."
                .to_string(),
            suggested_cron: "0 8,13 * * 1-5".to_string(),
            default_channel: DeliveryChannel::DryRunOutbox,
            recommended_desk_preset: "macro_rates_fx_desk".to_string(),
            required_sections: vec![
                "Macro Regime State".to_string(),
                "Intermarket Correlation Stress".to_string(),
                "VaR & Abstention Gates".to_string(),
                "Verdict".to_string(),
            ],
            boundaries: common_boundaries,
        },
    ]
}

fn sanitize_f64(v: f64, fallback: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        fallback
    }
}

fn sanitize_context(symbol: &str, ctx: &DeskRunContext) -> DeskRunContext {
    let cleaned_symbol = if symbol.trim().is_empty() {
        ctx.symbol.trim().to_ascii_uppercase()
    } else {
        symbol.trim().to_ascii_uppercase()
    };
    DeskRunContext {
        symbol: cleaned_symbol,
        bias: ctx.bias.trim().to_ascii_uppercase(),
        score: sanitize_f64(ctx.score, 0.0).clamp(0.0, 100.0),
        verdict: ctx.verdict.trim().to_ascii_uppercase(),
        dsr: sanitize_f64(ctx.dsr, 0.0).clamp(-5.0, 5.0),
        pbo: sanitize_f64(ctx.pbo, 1.0).clamp(0.0, 1.0),
        var_status: ctx.var_status.trim().to_ascii_uppercase(),
        correlation_stress: sanitize_f64(ctx.correlation_stress, 0.5).clamp(0.0, 1.0),
        behavioral_alpha_usd: sanitize_f64(ctx.behavioral_alpha_usd, 0.0),
        funded_dd_headroom_pct: sanitize_f64(ctx.funded_dd_headroom_pct, 0.0).clamp(0.0, 100.0),
        macro_regime: ctx.macro_regime.trim().to_ascii_uppercase(),
    }
}

fn is_directional_bias(bias: &str) -> bool {
    matches!(bias, "BULLISH" | "BEARISH" | "LONG" | "SHORT")
}

fn is_stressed_macro_regime(macro_regime: &str) -> bool {
    macro_regime.contains("EVENT")
        || macro_regime.contains("SHOCK")
        || macro_regime.contains("RISK_OFF")
        || macro_regime.contains("HIGH_VOL")
        || macro_regime.contains("STRESS")
        || macro_regime.contains("CRISIS")
        || macro_regime.contains("TEMPETE")
}

fn var_status_severity(var_status: &str) -> u8 {
    match var_status {
        "GREEN" => 0,
        "YELLOW" | "AMBER" => 1,
        "RED" => 2,
        _ => 1,
    }
}

fn is_verdict_veto(verdict: &str) -> bool {
    verdict.contains("VETO") || verdict.contains("REJECT") || verdict.contains("BLOCK")
}

fn is_verdict_hold(verdict: &str) -> bool {
    verdict.is_empty()
        || verdict.contains("ABSTAIN")
        || verdict.contains("HOLD")
        || verdict.contains("WAIT")
        || verdict.contains("NO_TRADE")
}

fn evaluate_seat(
    preset_id: &str,
    seat: &DeskSeatSpec,
    ctx: &DeskRunContext,
    prior_vetoes: usize,
    prior_objections: usize,
) -> (String, String, Vec<String>) {
    let var_sev = var_status_severity(&ctx.var_status);
    let macro_stressed = is_stressed_macro_regime(&ctx.macro_regime);
    let directional = is_directional_bias(&ctx.bias);

    match seat.seat_id.as_str() {
        "bull_analyst" => {
            let stance = if ctx.score >= 65.0 && directional && ctx.dsr >= 0.50 {
                "SUPPORT"
            } else if ctx.score >= 50.0 {
                "CAUTION"
            } else {
                "OBJECTION"
            };
            let finding = format!(
                "{} shows bias={} with confluence score={:.1}/100, verdict={}, and DSR={:.2}.",
                ctx.symbol, ctx.bias, ctx.score, ctx.verdict, ctx.dsr
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("bias={}", ctx.bias),
                    format!("score={:.1}", ctx.score),
                    format!("dsr={:.2}", ctx.dsr),
                ],
            )
        }
        "bear_analyst" => {
            let stance = if ctx.pbo >= 0.65 || ctx.correlation_stress >= 0.85 {
                "OBJECTION"
            } else if ctx.pbo >= 0.45
                || ctx.correlation_stress >= 0.65
                || ctx.behavioral_alpha_usd < -200.0
                || macro_stressed
            {
                "CAUTION"
            } else {
                "SUPPORT"
            };
            let finding = format!(
                "Counter-thesis audit on {}: PBO={:.2}, correlation_stress={:.2}, behavioral_alpha_usd={:.2}, macro_regime={}.",
                ctx.symbol,
                ctx.pbo,
                ctx.correlation_stress,
                ctx.behavioral_alpha_usd,
                ctx.macro_regime
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("pbo={:.2}", ctx.pbo),
                    format!("correlation_stress={:.2}", ctx.correlation_stress),
                    format!("behavioral_alpha_usd={:.2}", ctx.behavioral_alpha_usd),
                ],
            )
        }
        "risk_manager" | "basel_var_auditor" => {
            let stance = if var_sev >= 2
                || ctx.funded_dd_headroom_pct <= 15.0
                || is_verdict_veto(&ctx.verdict)
            {
                "VETO"
            } else if var_sev == 1 || ctx.funded_dd_headroom_pct <= 35.0 {
                "CAUTION"
            } else {
                "SUPPORT"
            };
            let finding = format!(
                "Basel VaR traffic-light is {} with funded drawdown headroom={:.1}% and upstream verdict={}.",
                ctx.var_status, ctx.funded_dd_headroom_pct, ctx.verdict
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("var_status={}", ctx.var_status),
                    format!("funded_dd_headroom_pct={:.1}", ctx.funded_dd_headroom_pct),
                    format!("verdict={}", ctx.verdict),
                ],
            )
        }
        "htf_bias_analyst" => {
            let stance = if directional && !macro_stressed {
                "SUPPORT"
            } else if directional {
                "CAUTION"
            } else {
                "OBJECTION"
            };
            let finding = format!(
                "HTF directional bias for {} is {} under macro_regime={}.",
                ctx.symbol, ctx.bias, ctx.macro_regime
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("bias={}", ctx.bias),
                    format!("macro_regime={}", ctx.macro_regime),
                ],
            )
        }
        "m15_bos_auditor" => {
            let stance = if is_verdict_veto(&ctx.verdict) {
                "VETO"
            } else if ctx.score >= 65.0 && directional && !is_verdict_hold(&ctx.verdict) {
                "SUPPORT"
            } else if ctx.score >= 50.0 {
                "CAUTION"
            } else {
                "OBJECTION"
            };
            let finding = format!(
                "15m body-BOS confluence score={:.1}/100 with supervisor verdict={} and bias={}.",
                ctx.score, ctx.verdict, ctx.bias
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("score={:.1}", ctx.score),
                    format!("verdict={}", ctx.verdict),
                ],
            )
        }
        "fvg_correction_specialist" => {
            let stance = if ctx.score >= 60.0 && ctx.behavioral_alpha_usd >= -150.0 {
                "SUPPORT"
            } else if ctx.behavioral_alpha_usd < -300.0 {
                "OBJECTION"
            } else {
                "CAUTION"
            };
            let finding = format!(
                "Correction discipline audit for {}: score={:.1}/100, shadow behavioral_alpha_usd={:.2}.",
                ctx.symbol, ctx.score, ctx.behavioral_alpha_usd
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("score={:.1}", ctx.score),
                    format!("behavioral_alpha_usd={:.2}", ctx.behavioral_alpha_usd),
                ],
            )
        }
        "m5_choch_trigger" => {
            let stance = if ctx.funded_dd_headroom_pct <= 15.0 {
                "VETO"
            } else if ctx.score >= 65.0 && directional && ctx.funded_dd_headroom_pct > 30.0 {
                "SUPPORT"
            } else {
                "CAUTION"
            };
            let finding = format!(
                "5m CHoCH trigger readiness on {}: score={:.1}/100, funded_dd_headroom_pct={:.1}%.",
                ctx.symbol, ctx.score, ctx.funded_dd_headroom_pct
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("score={:.1}", ctx.score),
                    format!("funded_dd_headroom_pct={:.1}", ctx.funded_dd_headroom_pct),
                ],
            )
        }
        "wick_trap_challenger" => {
            let stance = if var_sev >= 2 || ctx.correlation_stress >= 0.85 {
                "VETO"
            } else if ctx.correlation_stress >= 0.65 || macro_stressed || var_sev == 1 {
                "OBJECTION"
            } else {
                "SUPPORT"
            };
            let finding = format!(
                "Wick-trap & sweep risk check on {}: correlation_stress={:.2}, var_status={}, macro_regime={}.",
                ctx.symbol, ctx.correlation_stress, ctx.var_status, ctx.macro_regime
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("correlation_stress={:.2}", ctx.correlation_stress),
                    format!("var_status={}", ctx.var_status),
                    format!("macro_regime={}", ctx.macro_regime),
                ],
            )
        }
        "macro_surprise_analyst" => {
            let stance = if macro_stressed {
                "OBJECTION"
            } else if directional {
                "SUPPORT"
            } else {
                "CAUTION"
            };
            let finding = format!(
                "Macro regime is {} with directional bias={} on {}.",
                ctx.macro_regime, ctx.bias, ctx.symbol
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("macro_regime={}", ctx.macro_regime),
                    format!("bias={}", ctx.bias),
                ],
            )
        }
        "rates_yields_strategist" => {
            let stance = if var_sev >= 2 {
                "VETO"
            } else if var_sev == 1 || macro_stressed {
                "CAUTION"
            } else {
                "SUPPORT"
            };
            let finding = format!(
                "Rates/volatility transmission check: var_status={}, macro_regime={}, score={:.1}/100.",
                ctx.var_status, ctx.macro_regime, ctx.score
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("var_status={}", ctx.var_status),
                    format!("macro_regime={}", ctx.macro_regime),
                    format!("score={:.1}", ctx.score),
                ],
            )
        }
        "gold_fx_intermarket" | "correlation_stress_monitor" => {
            let stance = if ctx.correlation_stress >= 0.85 {
                "VETO"
            } else if ctx.correlation_stress >= 0.65 {
                "OBJECTION"
            } else if ctx.correlation_stress >= 0.50 {
                "CAUTION"
            } else {
                "SUPPORT"
            };
            let finding = format!(
                "Cross-asset correlation stress measured at {:.2} for {} under macro_regime={}.",
                ctx.correlation_stress, ctx.symbol, ctx.macro_regime
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("correlation_stress={:.2}", ctx.correlation_stress),
                    format!("macro_regime={}", ctx.macro_regime),
                ],
            )
        }
        "event_study_auditor" | "dsr_pbo_challenger" => {
            let hard_overfit_veto = preset_id == "quant_strategy_desk" && ctx.pbo >= 0.65;
            let stance = if hard_overfit_veto {
                "VETO"
            } else if ctx.pbo >= 0.50 || ctx.dsr < 0.35 {
                "OBJECTION"
            } else if ctx.pbo >= 0.35 || ctx.dsr < 0.50 {
                "CAUTION"
            } else {
                "SUPPORT"
            };
            let finding = format!(
                "Overfit & statistical significance audit: DSR={:.2}, PBO={:.2}.",
                ctx.dsr, ctx.pbo
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("dsr={:.2}", ctx.dsr),
                    format!("pbo={:.2}", ctx.pbo),
                ],
            )
        }
        "alpha_zoo_screener" => {
            let stance = if ctx.score >= 65.0 && directional {
                "SUPPORT"
            } else if ctx.score >= 50.0 {
                "CAUTION"
            } else {
                "OBJECTION"
            };
            let finding = format!(
                "Alpha zoo screen for {}: confluence score={:.1}/100, bias={}, verdict={}.",
                ctx.symbol, ctx.score, ctx.bias, ctx.verdict
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("score={:.1}", ctx.score),
                    format!("bias={}", ctx.bias),
                    format!("verdict={}", ctx.verdict),
                ],
            )
        }
        "cost_decay_analyst" | "fee_drag_auditor" => {
            let stance = if ctx.funded_dd_headroom_pct <= 15.0 {
                "VETO"
            } else if ctx.behavioral_alpha_usd < -300.0 {
                "OBJECTION"
            } else if ctx.behavioral_alpha_usd < 0.0 || ctx.funded_dd_headroom_pct <= 35.0 {
                "CAUTION"
            } else {
                "SUPPORT"
            };
            let finding = format!(
                "Cost & behavioral drag audit: behavioral_alpha_usd={:.2}, funded_dd_headroom_pct={:.1}%.",
                ctx.behavioral_alpha_usd, ctx.funded_dd_headroom_pct
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("behavioral_alpha_usd={:.2}", ctx.behavioral_alpha_usd),
                    format!("funded_dd_headroom_pct={:.1}", ctx.funded_dd_headroom_pct),
                ],
            )
        }
        "walk_forward_validator" => {
            let stance = if var_sev >= 2 || ctx.correlation_stress >= 0.85 {
                "VETO"
            } else if ctx.dsr >= 0.50 && ctx.pbo < 0.45 && var_sev == 0 {
                "SUPPORT"
            } else {
                "CAUTION"
            };
            let finding = format!(
                "Walk-forward stability check: DSR={:.2}, PBO={:.2}, var_status={}, correlation_stress={:.2}.",
                ctx.dsr, ctx.pbo, ctx.var_status, ctx.correlation_stress
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("dsr={:.2}", ctx.dsr),
                    format!("pbo={:.2}", ctx.pbo),
                    format!("var_status={}", ctx.var_status),
                ],
            )
        }
        "portfolio_risk_xray" => {
            let stance = if var_sev >= 2 || ctx.funded_dd_headroom_pct <= 15.0 {
                "VETO"
            } else if var_sev == 1 || ctx.correlation_stress >= 0.65 || ctx.pbo >= 0.50 {
                "CAUTION"
            } else {
                "SUPPORT"
            };
            let finding = format!(
                "Portfolio Risk X-Ray for {}: var_status={}, correlation_stress={:.2}, headroom={:.1}%, score={:.1}/100.",
                ctx.symbol, ctx.var_status, ctx.correlation_stress, ctx.funded_dd_headroom_pct, ctx.score
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("var_status={}", ctx.var_status),
                    format!("correlation_stress={:.2}", ctx.correlation_stress),
                    format!("funded_dd_headroom_pct={:.1}", ctx.funded_dd_headroom_pct),
                ],
            )
        }
        "topstep_v4_dd_guard" => {
            let stance = if ctx.funded_dd_headroom_pct <= 15.0 {
                "VETO"
            } else if ctx.funded_dd_headroom_pct <= 35.0 {
                "CAUTION"
            } else {
                "SUPPORT"
            };
            let finding = format!(
                "Topstep V4 drawdown guard reports {:.1}% remaining headroom (fail-closed veto <= 15.0%).",
                ctx.funded_dd_headroom_pct
            );
            (
                stance.to_string(),
                finding,
                vec![format!(
                    "funded_dd_headroom_pct={:.1}",
                    ctx.funded_dd_headroom_pct
                )],
            )
        }
        "journal_mistake_profiler" => {
            let stance = if ctx.behavioral_alpha_usd < -300.0 || is_verdict_veto(&ctx.verdict) {
                "OBJECTION"
            } else if ctx.behavioral_alpha_usd < 0.0 || is_verdict_hold(&ctx.verdict) {
                "CAUTION"
            } else {
                "SUPPORT"
            };
            let finding = format!(
                "Journal adherence profile for {}: behavioral_alpha_usd={:.2}, supervisor verdict={}.",
                ctx.symbol, ctx.behavioral_alpha_usd, ctx.verdict
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("behavioral_alpha_usd={:.2}", ctx.behavioral_alpha_usd),
                    format!("verdict={}", ctx.verdict),
                ],
            )
        }
        "shadow_icc_replayer" => {
            let stance = if ctx.score >= 65.0 && directional && ctx.dsr >= 0.50 {
                "SUPPORT"
            } else if ctx.score >= 50.0 {
                "CAUTION"
            } else {
                "OBJECTION"
            };
            let finding = format!(
                "Shadow ICC baseline replay on {}: score={:.1}/100, bias={}, DSR={:.2}, behavioral_alpha_usd={:.2}.",
                ctx.symbol, ctx.score, ctx.bias, ctx.dsr, ctx.behavioral_alpha_usd
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("score={:.1}", ctx.score),
                    format!("bias={}", ctx.bias),
                    format!("dsr={:.2}", ctx.dsr),
                ],
            )
        }
        // Final call chairs: portfolio_manager, independent_judge, macro_pm, quant_lead, cro_signoff, ai_trading_coach
        _ => {
            let hard_risk_veto = prior_vetoes > 0
                || var_sev >= 2
                || ctx.funded_dd_headroom_pct <= 15.0
                || ctx.correlation_stress >= 0.85
                || is_verdict_veto(&ctx.verdict);
            let proceed_ready = !hard_risk_veto
                && prior_objections == 0
                && ctx.score >= 65.0
                && directional
                && !is_verdict_hold(&ctx.verdict)
                && ctx.dsr >= 0.50
                && ctx.pbo < 0.45
                && var_sev == 0
                && ctx.correlation_stress < 0.65
                && ctx.funded_dd_headroom_pct > 30.0
                && !macro_stressed;

            let stance = if hard_risk_veto {
                "VETO"
            } else if proceed_ready {
                "SUPPORT"
            } else {
                "CAUTION"
            };
            let finding = format!(
                "{} synthesis for {}: prior_vetoes={}, prior_objections={}, score={:.1}/100, var={}, headroom={:.1}%, DSR={:.2}, PBO={:.2}.",
                seat.role_title,
                ctx.symbol,
                prior_vetoes,
                prior_objections,
                ctx.score,
                ctx.var_status,
                ctx.funded_dd_headroom_pct,
                ctx.dsr,
                ctx.pbo
            );
            (
                stance.to_string(),
                finding,
                vec![
                    format!("prior_vetoes={prior_vetoes}"),
                    format!("prior_objections={prior_objections}"),
                    format!("score={:.1}", ctx.score),
                    format!("var_status={}", ctx.var_status),
                ],
            )
        }
    }
}

fn compute_desk_checkpoint_digest(
    tenant_id: &str,
    preset_id: &str,
    symbol: &str,
    decision: DeskDecision,
    confidence: f64,
    seat_findings: &[DeskSeatFinding],
    context: &DeskRunContext,
) -> String {
    let confidence_bps = (confidence * 10_000.0).round() as i64;
    let payload = serde_json::json!({
        "version": 1,
        "tenant_id": tenant_id,
        "preset_id": preset_id,
        "symbol": symbol,
        "decision": decision.as_str(),
        "confidence_bps": confidence_bps,
        "seat_findings": seat_findings,
        "context": context,
    });
    let serialized = payload.to_string();
    let mut hasher = Sha256::new();
    hasher.update(serialized.as_bytes());
    hex::encode(hasher.finalize())
}

/// Verifies that a [`DeskRunRecord`]'s SHA-256 checkpoint digest still matches its contents.
pub fn verify_desk_checkpoint(record: &DeskRunRecord) -> bool {
    let expected = compute_desk_checkpoint_digest(
        &record.tenant_id,
        &record.preset_id,
        &record.symbol,
        record.decision,
        record.confidence,
        &record.seat_findings,
        &record.context,
    );
    expected == record.checkpoint_digest
}

/// Executes a deterministic `$0.00` institutional multi-agent desk run strictly grounded in
/// `DeskRunContext` metrics, enforcing preset validation, per-step attempt caps, secret masking,
/// and SHA-256 checkpoint integrity.
pub fn execute_desk_run(
    tenant_id: &str,
    preset_id: &str,
    symbol: &str,
    prompt: &str,
    ctx: &DeskRunContext,
) -> Result<DeskRunRecord, String> {
    let cleaned_tenant = tenant_id.trim();
    if cleaned_tenant.is_empty() {
        return Err("tenant_id must not be empty".to_string());
    }
    let cleaned_preset = validate_preset_name(preset_id)?;
    let preset = list_desk_presets()
        .into_iter()
        .find(|p| p.id == cleaned_preset)
        .ok_or_else(|| format!("unknown desk preset: {cleaned_preset}"))?;

    let safe_ctx = sanitize_context(symbol, ctx);
    if safe_ctx.symbol.is_empty() {
        return Err("symbol must not be empty".to_string());
    }

    let step_budget_cap = (preset.seats.len() as u32).saturating_mul(preset.max_step_attempts);
    let mut attempts_used: u32 = 0;
    let mut seat_findings = Vec::with_capacity(preset.seats.len());
    let mut prior_vetoes: usize = 0;
    let mut prior_objections: usize = 0;

    for seat in &preset.seats {
        if attempts_used >= step_budget_cap {
            return Err(format!(
                "desk step budget cap ({step_budget_cap}) exhausted before seat {}",
                seat.seat_id
            ));
        }
        attempts_used = attempts_used.saturating_add(1);
        let (stance, finding, evidence_metrics) =
            evaluate_seat(&preset.id, seat, &safe_ctx, prior_vetoes, prior_objections);

        if seat.stage != "FINAL_CALL" {
            if stance == "VETO" {
                prior_vetoes = prior_vetoes.saturating_add(1);
            } else if stance == "OBJECTION" {
                prior_objections = prior_objections.saturating_add(1);
            }
        }

        seat_findings.push(DeskSeatFinding {
            seat_id: seat.seat_id.clone(),
            role_title: seat.role_title.clone(),
            stage: seat.stage.clone(),
            stance,
            attempt: 1,
            max_attempts: preset.max_step_attempts,
            finding,
            evidence_metrics,
        });
    }

    let mut bull_points = Vec::new();
    let mut bear_objections = Vec::new();

    if safe_ctx.score >= 65.0 {
        bull_points.push(format!(
            "Confluence score {:.1}/100 meets paper-research conviction threshold (>= 65.0).",
            safe_ctx.score
        ));
    } else {
        bear_objections.push(format!(
            "Confluence score {:.1}/100 is below 65.0 conviction threshold.",
            safe_ctx.score
        ));
    }

    if is_directional_bias(&safe_ctx.bias) {
        bull_points.push(format!("Directional HTF bias confirmed: {}.", safe_ctx.bias));
    } else {
        bear_objections.push(format!(
            "Non-directional or unconfirmed bias: {}.",
            if safe_ctx.bias.is_empty() {
                "UNSPECIFIED"
            } else {
                &safe_ctx.bias
            }
        ));
    }

    if safe_ctx.dsr >= 0.50 {
        bull_points.push(format!(
            "Deflated Sharpe Ratio DSR={:.2} supports statistical edge (>= 0.50).",
            safe_ctx.dsr
        ));
    } else {
        bear_objections.push(format!(
            "Deflated Sharpe Ratio DSR={:.2} is below 0.50 robustness floor.",
            safe_ctx.dsr
        ));
    }

    if safe_ctx.pbo < 0.45 {
        bull_points.push(format!(
            "Overfitting probability PBO={:.2} stays within acceptable research bound (< 0.45).",
            safe_ctx.pbo
        ));
    } else {
        bear_objections.push(format!(
            "Elevated overfitting probability PBO={:.2} (>= 0.45).",
            safe_ctx.pbo
        ));
    }

    let var_sev = var_status_severity(&safe_ctx.var_status);
    if var_sev == 0 {
        bull_points.push("Basel VaR traffic light is GREEN.".to_string());
    } else {
        bear_objections.push(format!(
            "Basel VaR traffic light is {} (non-GREEN risk state).",
            safe_ctx.var_status
        ));
    }

    if safe_ctx.correlation_stress < 0.65 {
        bull_points.push(format!(
            "Cross-asset correlation stress {:.2} remains contained (< 0.65).",
            safe_ctx.correlation_stress
        ));
    } else {
        bear_objections.push(format!(
            "Cross-asset correlation stress elevated at {:.2} (>= 0.65).",
            safe_ctx.correlation_stress
        ));
    }

    if safe_ctx.funded_dd_headroom_pct > 30.0 {
        bull_points.push(format!(
            "Funded drawdown headroom {:.1}% provides adequate Topstep V4 buffer.",
            safe_ctx.funded_dd_headroom_pct
        ));
    } else {
        bear_objections.push(format!(
            "Funded drawdown headroom compressed at {:.1}% (<= 30.0%).",
            safe_ctx.funded_dd_headroom_pct
        ));
    }

    if safe_ctx.behavioral_alpha_usd >= 0.0 {
        bull_points.push(format!(
            "Shadow behavioral alpha is non-negative (${:.2}).",
            safe_ctx.behavioral_alpha_usd
        ));
    } else {
        bear_objections.push(format!(
            "Negative shadow behavioral alpha drag (${:.2}).",
            safe_ctx.behavioral_alpha_usd
        ));
    }

    if is_stressed_macro_regime(&safe_ctx.macro_regime) {
        bear_objections.push(format!(
            "Macro regime {} indicates elevated event/volatility risk.",
            safe_ctx.macro_regime
        ));
    }

    let any_veto = seat_findings.iter().any(|f| f.stance == "VETO");
    let any_objection = seat_findings.iter().any(|f| f.stance == "OBJECTION");
    let decision = if any_veto
        || var_sev >= 2
        || safe_ctx.funded_dd_headroom_pct <= 15.0
        || safe_ctx.correlation_stress >= 0.85
        || is_verdict_veto(&safe_ctx.verdict)
    {
        DeskDecision::VetoRiskLimit
    } else if !any_objection
        && safe_ctx.score >= 65.0
        && is_directional_bias(&safe_ctx.bias)
        && !is_verdict_hold(&safe_ctx.verdict)
        && safe_ctx.dsr >= 0.50
        && safe_ctx.pbo < 0.45
        && var_sev == 0
        && safe_ctx.correlation_stress < 0.65
        && safe_ctx.funded_dd_headroom_pct > 30.0
        && !is_stressed_macro_regime(&safe_ctx.macro_regime)
    {
        DeskDecision::ProceedPaperResearch
    } else {
        DeskDecision::HoldWait
    };

    let total_seats = seat_findings.len().max(1) as f64;
    let aligned_seats = seat_findings
        .iter()
        .filter(|f| match decision {
            DeskDecision::ProceedPaperResearch => f.stance == "SUPPORT",
            DeskDecision::VetoRiskLimit => f.stance == "VETO" || f.stance == "OBJECTION",
            DeskDecision::HoldWait => f.stance == "CAUTION" || f.stance == "OBJECTION",
        })
        .count() as f64;

    let seat_agreement = aligned_seats / total_seats;
    let raw_confidence = match decision {
        DeskDecision::ProceedPaperResearch => {
            0.45 + 0.30 * seat_agreement
                + 0.15 * (safe_ctx.score / 100.0)
                + 0.10 * (1.0 - safe_ctx.pbo)
        }
        DeskDecision::VetoRiskLimit => 0.70 + 0.25 * seat_agreement,
        DeskDecision::HoldWait => 0.40 + 0.35 * seat_agreement + 0.10 * (1.0 - safe_ctx.pbo),
    };
    let confidence = ((raw_confidence.clamp(0.0, 1.0)) * 10_000.0).round() / 10_000.0;

    let executive_summary = format!(
        "[{}] {} on {} -> {} (confidence {:.0}%): score={:.1}/100, bias={}, verdict={}, DSR={:.2}, PBO={:.2}, VaR={}, corr_stress={:.2}, headroom={:.1}%, behavioral_alpha=${:.2}, macro={}.",
        preset.title,
        preset.id,
        safe_ctx.symbol,
        decision.as_str(),
        confidence * 100.0,
        safe_ctx.score,
        safe_ctx.bias,
        safe_ctx.verdict,
        safe_ctx.dsr,
        safe_ctx.pbo,
        safe_ctx.var_status,
        safe_ctx.correlation_stress,
        safe_ctx.funded_dd_headroom_pct,
        safe_ctx.behavioral_alpha_usd,
        safe_ctx.macro_regime
    );

    let checkpoint_digest = compute_desk_checkpoint_digest(
        cleaned_tenant,
        &preset.id,
        &safe_ctx.symbol,
        decision,
        confidence,
        &seat_findings,
        &safe_ctx,
    );

    Ok(DeskRunRecord {
        id: format!("desk-{}", Uuid::new_v4()),
        tenant_id: cleaned_tenant.to_string(),
        preset_id: preset.id,
        preset_title: preset.title,
        symbol: safe_ctx.symbol.clone(),
        prompt: mask_sensitive_text(prompt.trim()),
        context: safe_ctx,
        decision,
        confidence,
        executive_summary,
        seat_findings,
        bull_points,
        bear_objections,
        step_budget_cap,
        attempts_used,
        estimated_cost_usd: 0.0,
        checkpoint_digest,
        resumable: true,
        created_at: Utc::now().to_rfc3339(),
    })
}

fn compute_delivery_digest(
    tenant_id: &str,
    rule_or_playbook_id: &str,
    title: &str,
    channel: DeliveryChannel,
    status: &str,
    payload_preview: &str,
    masked_error: Option<&str>,
) -> String {
    let canonical = serde_json::json!({
        "tenant_id": tenant_id,
        "rule_or_playbook_id": rule_or_playbook_id,
        "title": title,
        "channel": channel.as_str(),
        "status": status,
        "payload_preview": payload_preview,
        "masked_error": masked_error,
    })
    .to_string();
    let mut hasher = Sha256::new();
    hasher.update(canonical.as_bytes());
    hex::encode(hasher.finalize())
}

/// Runs one of the 5 scheduled research playbooks deterministically using live `DeskRunContext`
/// metrics and emits a secret-masked, local-first [`OutboxDelivery`] (`DRY_RUN_OUTBOX`).
pub fn run_scheduled_playbook(
    tenant_id: &str,
    playbook_id: &str,
    symbol: &str,
    ctx: &DeskRunContext,
) -> Result<OutboxDelivery, String> {
    let cleaned_tenant = tenant_id.trim();
    if cleaned_tenant.is_empty() {
        return Err("tenant_id must not be empty".to_string());
    }
    let cleaned_playbook = validate_preset_name(playbook_id)?;
    let playbook = list_research_playbooks()
        .into_iter()
        .find(|p| p.id == cleaned_playbook)
        .ok_or_else(|| format!("unknown research playbook: {cleaned_playbook}"))?;

    let safe_ctx = sanitize_context(symbol, ctx);
    if safe_ctx.symbol.is_empty() {
        return Err("symbol must not be empty".to_string());
    }

    let state_label = if var_status_severity(&safe_ctx.var_status) >= 2
        || safe_ctx.funded_dd_headroom_pct <= 15.0
        || safe_ctx.correlation_stress >= 0.85
    {
        "HOT_RISK_LIMIT"
    } else if safe_ctx.score >= 65.0
        && is_directional_bias(&safe_ctx.bias)
        && safe_ctx.dsr >= 0.50
        && safe_ctx.pbo < 0.45
    {
        "ACTIVE_PAPER_RESEARCH"
    } else {
        "QUIET_HOLD"
    };

    let raw_preview = format!(
        "# {title} — {sym}\n\
         - Bias: {bias} | Confluence Score: {score:.1}/100 | Verdict: {verdict}\n\
         - Quant Health: DSR={dsr:.2} | PBO={pbo:.2}\n\
         - Risk Gates: Basel VaR={var} | Corr Stress={corr:.2} | Topstep V4 Headroom={dd:.1}%\n\
         - Behavior & Macro: Shadow Alpha=${alpha:.2} | Macro Regime={macro_reg}\n\
         - Recommended Desk: {desk}\n\
         ## Verdict\n\
         - {sym}: {state} - Factual local brief (zero unsolicited orders or external dispatch).",
        title = playbook.title,
        sym = safe_ctx.symbol,
        bias = safe_ctx.bias,
        score = safe_ctx.score,
        verdict = safe_ctx.verdict,
        dsr = safe_ctx.dsr,
        pbo = safe_ctx.pbo,
        var = safe_ctx.var_status,
        corr = safe_ctx.correlation_stress,
        dd = safe_ctx.funded_dd_headroom_pct,
        alpha = safe_ctx.behavioral_alpha_usd,
        macro_reg = safe_ctx.macro_regime,
        desk = playbook.recommended_desk_preset,
        state = state_label,
    );

    let title = mask_sensitive_text(&format!("{} ({})", playbook.title, safe_ctx.symbol));
    let payload_preview = mask_sensitive_text(&raw_preview);
    let channel = playbook.default_channel;
    let status = "DRY_RUN_RECORDED".to_string();
    let sha256_digest = compute_delivery_digest(
        cleaned_tenant,
        &playbook.id,
        &title,
        channel,
        &status,
        &payload_preview,
        None,
    );

    Ok(OutboxDelivery {
        id: format!("outbox-{}", Uuid::new_v4()),
        tenant_id: cleaned_tenant.to_string(),
        rule_or_playbook_id: playbook.id,
        title,
        channel,
        status,
        payload_preview,
        masked_error: None,
        created_at: Utc::now().to_rfc3339(),
        sha256_digest,
    })
}

fn evaluate_single_rule(rule: &AlertRule, ctx: &DeskRunContext) -> Option<String> {
    if !rule.enabled || !rule.threshold.is_finite() {
        return None;
    }
    match rule.trigger_kind {
        AlertTriggerKind::ScoreAbove => {
            if ctx.score >= rule.threshold {
                Some(format!(
                    "{} confluence score {:.1} >= threshold {:.1} (bias={}, verdict={}).",
                    ctx.symbol, ctx.score, rule.threshold, ctx.bias, ctx.verdict
                ))
            } else {
                None
            }
        }
        AlertTriggerKind::FundedDdHeadroomBelow => {
            if ctx.funded_dd_headroom_pct <= rule.threshold {
                Some(format!(
                    "{} Topstep V4 drawdown headroom {:.1}% <= threshold {:.1}%.",
                    ctx.symbol, ctx.funded_dd_headroom_pct, rule.threshold
                ))
            } else {
                None
            }
        }
        AlertTriggerKind::CorrelationStressAbove => {
            if ctx.correlation_stress >= rule.threshold {
                Some(format!(
                    "{} correlation stress {:.2} >= threshold {:.2}.",
                    ctx.symbol, ctx.correlation_stress, rule.threshold
                ))
            } else {
                None
            }
        }
        AlertTriggerKind::PboOverfitAbove => {
            if ctx.pbo >= rule.threshold {
                Some(format!(
                    "{} overfitting probability PBO {:.2} >= threshold {:.2} (DSR={:.2}).",
                    ctx.symbol, ctx.pbo, rule.threshold, ctx.dsr
                ))
            } else {
                None
            }
        }
        AlertTriggerKind::DsrBelow => {
            if ctx.dsr <= rule.threshold {
                Some(format!(
                    "{} Deflated Sharpe Ratio DSR {:.2} <= threshold {:.2}.",
                    ctx.symbol, ctx.dsr, rule.threshold
                ))
            } else {
                None
            }
        }
        AlertTriggerKind::BehavioralAlphaBelow => {
            if ctx.behavioral_alpha_usd <= rule.threshold {
                Some(format!(
                    "{} shadow behavioral alpha ${:.2} <= threshold ${:.2}.",
                    ctx.symbol, ctx.behavioral_alpha_usd, rule.threshold
                ))
            } else {
                None
            }
        }
        AlertTriggerKind::VarStatusBreach => {
            let sev = f64::from(var_status_severity(&ctx.var_status));
            if sev >= rule.threshold {
                Some(format!(
                    "{} Basel VaR traffic-light status {} (severity {:.0} >= threshold {:.0}).",
                    ctx.symbol, ctx.var_status, sev, rule.threshold
                ))
            } else {
                None
            }
        }
        AlertTriggerKind::MacroRegimeAlert => {
            if is_stressed_macro_regime(&ctx.macro_regime) && rule.threshold <= 1.0 {
                Some(format!(
                    "{} macro regime escalated to {} (corr_stress={:.2}).",
                    ctx.symbol, ctx.macro_regime, ctx.correlation_stress
                ))
            } else {
                None
            }
        }
    }
}

/// Evaluates alert rules against live [`DeskRunContext`] metrics without making any unsolicited
/// external network calls. External channels are recorded locally as `DEFERRED_LOCAL_OUTBOX`
/// while `DRY_RUN_OUTBOX` rules are recorded as `DRY_RUN_RECORDED`.
pub fn evaluate_alert_rules(rules: &[AlertRule], ctx: &DeskRunContext) -> Vec<OutboxDelivery> {
    let safe_ctx = sanitize_context(&ctx.symbol, ctx);
    let mut deliveries = Vec::new();

    for rule in rules {
        if let Some(reason) = evaluate_single_rule(rule, &safe_ctx) {
            let title = mask_sensitive_text(&format!("[ALERT] {} ({})", rule.name, safe_ctx.symbol));
            let payload_preview = mask_sensitive_text(&format!(
                "rule_id={} trigger={} threshold={:.2} channel={} | {}",
                rule.id,
                rule.trigger_kind.as_str(),
                rule.threshold,
                rule.channel.as_str(),
                reason
            ));
            let (status, masked_error) = match rule.channel {
                DeliveryChannel::DryRunOutbox => ("DRY_RUN_RECORDED".to_string(), None),
                external => (
                    "DEFERRED_LOCAL_OUTBOX".to_string(),
                    Some(mask_sensitive_text(&format!(
                        "External transport {} disabled in local-first safe mode; captured in outbox only.",
                        external.as_str()
                    ))),
                ),
            };
            let sha256_digest = compute_delivery_digest(
                &rule.tenant_id,
                &rule.id,
                &title,
                rule.channel,
                &status,
                &payload_preview,
                masked_error.as_deref(),
            );
            deliveries.push(OutboxDelivery {
                id: format!("outbox-{}", Uuid::new_v4()),
                tenant_id: rule.tenant_id.clone(),
                rule_or_playbook_id: rule.id.clone(),
                title,
                channel: rule.channel,
                status,
                payload_preview,
                masked_error,
                created_at: Utc::now().to_rfc3339(),
                sha256_digest,
            });
        }
    }

    deliveries
}

fn is_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'~' | b'+' | b'/' | b'=')
}

fn is_url_delim(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(
            b,
            b'"' | b'\'' | b',' | b';' | b')' | b']' | b'}' | b'>' | b'<'
        )
}

fn is_ident_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn starts_with_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    haystack
        .get(..needle.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(needle))
}

fn match_webhook_prefix(slice: &str) -> Option<usize> {
    let prefixes = [
        "https://hooks.slack.com/",
        "https://hooks.slack-gov.com/",
        "https://discord.com/api/webhooks/",
        "https://discordapp.com/api/webhooks/",
        "https://ptb.discord.com/api/webhooks/",
        "https://canary.discord.com/api/webhooks/",
    ];
    for prefix in prefixes {
        if starts_with_ignore_ascii_case(slice, prefix) {
            return Some(prefix.len());
        }
    }
    // Also match versioned Discord webhook URLs such as https://discord.com/api/v10/webhooks/...
    for host in [
        "https://discord.com/api/v",
        "https://discordapp.com/api/v",
        "https://ptb.discord.com/api/v",
        "https://canary.discord.com/api/v",
    ] {
        if starts_with_ignore_ascii_case(slice, host) {
            let rest = &slice[host.len()..];
            let digit_len = rest
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            if digit_len > 0 {
                let after_ver = &rest[digit_len..];
                if starts_with_ignore_ascii_case(after_ver, "/webhooks/") {
                    return Some(host.len() + digit_len + "/webhooks/".len());
                }
            }
        }
    }
    None
}

fn match_telegram_bot_token(slice: &str) -> Option<usize> {
    if !starts_with_ignore_ascii_case(slice, "bot") {
        return None;
    }
    let after_bot = &slice[3..];
    let digits = after_bot.bytes().take_while(u8::is_ascii_digit).count();
    if digits < 4 {
        return None;
    }
    let after_digits = after_bot.get(digits..)?;
    if !after_digits.starts_with(':') {
        return None;
    }
    let after_colon = &after_digits[1..];
    let token_len = after_colon
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-')
        .count();
    if token_len < 8 {
        return None;
    }
    Some(3 + digits + 1 + token_len)
}

fn match_prefixed_secret_token(slice: &str) -> Option<usize> {
    let specs: &[(&str, usize, bool)] = &[
        ("github_pat_", 8, true),
        ("sk-", 8, false),
        ("ghp_", 8, true),
        ("gho_", 8, true),
        ("ghu_", 8, true),
        ("ghs_", 8, true),
        ("ghr_", 8, true),
        ("xoxb-", 8, false),
        ("xoxp-", 8, false),
        ("xoxa-", 8, false),
        ("xoxr-", 8, false),
        ("xoxs-", 8, false),
        ("glpat-", 8, false),
        ("nvapi-", 8, false),
        ("gsk_", 8, false),
        ("hf_", 8, true),
        ("AIza", 16, false),
    ];
    for &(prefix, min_tail, alnum_underscore_only) in specs {
        if let Some(rest) = slice.strip_prefix(prefix) {
            let tail_len = rest
                .bytes()
                .take_while(|b| {
                    if alnum_underscore_only {
                        b.is_ascii_alphanumeric() || *b == b'_'
                    } else {
                        b.is_ascii_alphanumeric() || *b == b'_' || *b == b'-'
                    }
                })
                .count();
            if tail_len >= min_tail {
                return Some(prefix.len() + tail_len);
            }
        }
    }
    None
}

fn match_kv_secret_span(slice: &str) -> Option<(usize, usize)> {
    // Ordered longest-first so compound keys win before shorter suffixes.
    const KEYS: &[&str] = &[
        "webhook_secret",
        "webhook_token",
        "webhook_url",
        "webhook",
        "client_secret",
        "access_token",
        "refresh_token",
        "auth_token",
        "bot_token",
        "secret_key",
        "api_secret",
        "api_key",
        "apikey",
        "password",
        "passwd",
        "secret",
        "token",
    ];
    for &key in KEYS {
        if starts_with_ignore_ascii_case(slice, key) {
            let mut cursor = key.len();
            let bytes = slice.as_bytes();
            // Optional closing quote on JSON key
            if matches!(bytes.get(cursor), Some(b'"' | b'\'')) {
                cursor += 1;
            }
            while matches!(bytes.get(cursor), Some(b' ' | b'\t')) {
                cursor += 1;
            }
            if !matches!(bytes.get(cursor), Some(b'=' | b':')) {
                continue;
            }
            cursor += 1;
            while matches!(bytes.get(cursor), Some(b' ' | b'\t')) {
                cursor += 1;
            }
            let quote = match bytes.get(cursor) {
                Some(&q @ (b'"' | b'\'')) => {
                    cursor += 1;
                    Some(q)
                }
                _ => None,
            };
            let value_start = cursor;
            if slice[value_start..].starts_with(REDACTED_SENTINEL) {
                return None;
            }
            // Defer `Authorization: Bearer ...` / `token: Bearer ...` to bearer handling
            if starts_with_ignore_ascii_case(&slice[value_start..], "bearer ") {
                return None;
            }
            let value_end = if let Some(q) = quote {
                let mut end = value_start;
                while let Some(&b) = bytes.get(end) {
                    if b == q || b == b'\n' || b == b'\r' {
                        break;
                    }
                    end += 1;
                }
                end
            } else {
                let mut end = value_start;
                while let Some(&b) = bytes.get(end) {
                    if is_url_delim(b) || b == b'&' {
                        break;
                    }
                    end += 1;
                }
                end
            };
            if value_end > value_start {
                return Some((value_start, value_end));
            }
        }
    }
    None
}

/// Masks sensitive credentials and webhook tokens in linear time (zero regex / zero ReDoS surface)
/// before any prompt, outbox preview, or error reason is persisted.
///
/// Redacts:
/// - `Bearer <token>` (case-insensitive)
/// - `sk-...`, `ghp_...`, `gho_...`, `ghu_...`, `ghs_...`, `ghr_...`, `github_pat_...`,
///   `xox[bpars]-...`, `glpat-...`, `nvapi-...`, `gsk_...`, `hf_...`, `AIza...`
/// - Slack incoming webhooks (`https://hooks.slack.com/...`)
/// - Discord webhooks (`https://discord.com/api/webhooks/...` and `discordapp.com`)
/// - Telegram bot tokens (`bot<id>:<token>`)
/// - Credential / webhook `key=value` and `key: value` pairs (`webhook_token`, `webhook`,
///   `api_key`, `access_token`, `secret`, `password`, etc.)
pub fn mask_sensitive_text(input: &str) -> String {
    if input.is_empty() {
        return String::new();
    }

    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;

    while i < len {
        let slice = &input[i..];

        // 1. Slack / Discord webhook URLs
        if let Some(prefix_len) = match_webhook_prefix(slice) {
            let tail_start = i + prefix_len;
            if input[tail_start..].starts_with(REDACTED_SENTINEL) {
                let end = tail_start + REDACTED_SENTINEL.len();
                out.push_str(&input[i..end]);
                i = end;
                continue;
            }
            let mut end = tail_start;
            while end < len && !is_url_delim(bytes[end]) {
                end += 1;
            }
            out.push_str(&input[i..tail_start]);
            out.push_str(REDACTED_SENTINEL);
            i = end;
            continue;
        }

        // 2. Bearer <token> (case-insensitive, word boundary before "bearer")
        let boundary_before = i == 0 || !is_ident_char(bytes[i - 1]);
        if boundary_before && starts_with_ignore_ascii_case(slice, "bearer") {
            let after_word = i + 6;
            if after_word < len && matches!(bytes[after_word], b' ' | b'\t') {
                let mut tok_start = after_word;
                while tok_start < len && matches!(bytes[tok_start], b' ' | b'\t') {
                    tok_start += 1;
                }
                if input[tok_start..].starts_with(REDACTED_SENTINEL) {
                    let end = tok_start + REDACTED_SENTINEL.len();
                    out.push_str(&input[i..end]);
                    i = end;
                    continue;
                }
                let mut tok_end = tok_start;
                while tok_end < len && is_token_char(bytes[tok_end]) {
                    tok_end += 1;
                }
                if tok_end > tok_start {
                    out.push_str(&input[i..tok_start]);
                    out.push_str(REDACTED_SENTINEL);
                    i = tok_end;
                    continue;
                }
            }
        }

        // 3. Telegram bot<id>:<token> (standalone or inside URL path /bot<id>:<token>/...)
        let tg_boundary = i == 0 || !bytes[i - 1].is_ascii_alphanumeric();
        if tg_boundary {
            if let Some(span_len) = match_telegram_bot_token(slice) {
                out.push_str("bot");
                out.push_str(REDACTED_SENTINEL);
                i += span_len;
                continue;
            }
        }

        // 4. Known issuer-prefixed tokens (sk-..., ghp_..., github_pat_..., xoxb-..., etc.)
        if boundary_before {
            if let Some(span_len) = match_prefixed_secret_token(slice) {
                out.push_str(REDACTED_SENTINEL);
                i += span_len;
                continue;
            }
        }

        // 5. Credential / webhook key=value or key: value pairs
        if boundary_before {
            if let Some((val_start, val_end)) = match_kv_secret_span(slice) {
                out.push_str(&slice[..val_start]);
                out.push_str(REDACTED_SENTINEL);
                i += val_end;
                continue;
            }
        }

        // Copy next UTF-8 char safely
        if let Some(ch) = slice.chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }

    out
}

/// Strictly isolated per-tenant state holding desk runs, alert rules, and local outbox deliveries.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TenantDeskState {
    pub runs: Vec<DeskRunRecord>,
    pub alert_rules: Vec<AlertRule>,
    pub outbox: Vec<OutboxDelivery>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedDeskStore {
    version: u32,
    tenants: BTreeMap<String, TenantDeskState>,
}

/// Tenant-scoped in-memory + optional JSON-persisted store for desk runs, alert rules, and outbox.
///
/// Guarantees:
/// - Pre-seeds sensible local-first `DRY_RUN_OUTBOX` default alert rules per tenant on first read.
/// - Zero cross-tenant leakage (every query is strictly keyed by `tenant_id`).
/// - Atomic JSON persistence (temp file + rename) when configured with a `persist_path`.
#[derive(Debug, Clone, Default)]
pub struct DeskAndScheduleStore {
    tenants: BTreeMap<String, TenantDeskState>,
    persist_path: Option<PathBuf>,
}

impl DeskAndScheduleStore {
    /// Creates an in-memory store with no disk persistence.
    pub fn new_in_memory() -> Self {
        Self {
            tenants: BTreeMap::new(),
            persist_path: None,
        }
    }

    /// Opens an existing JSON-persisted store or initializes a new one bound to `path`.
    pub fn open_or_create(path: impl Into<PathBuf>) -> Result<Self, String> {
        let persist_path = path.into();
        if persist_path.exists() {
            let raw = std::fs::read_to_string(&persist_path)
                .map_err(|e| format!("failed to read desk store: {e}"))?;
            let parsed: PersistedDeskStore = serde_json::from_str(&raw)
                .map_err(|e| format!("failed to parse desk store JSON: {e}"))?;
            Ok(Self {
                tenants: parsed.tenants,
                persist_path: Some(persist_path),
            })
        } else {
            Ok(Self {
                tenants: BTreeMap::new(),
                persist_path: Some(persist_path),
            })
        }
    }

    /// Returns the persistence file path, if configured.
    pub fn persist_path(&self) -> Option<&Path> {
        self.persist_path.as_deref()
    }

    /// Builds sensible local-first default alert rules for a newly seen tenant.
    pub fn default_alert_rules_for_tenant(tenant_id: &str) -> Vec<AlertRule> {
        let tid = tenant_id.trim().to_string();
        vec![
            AlertRule {
                id: "rule-topstep-dd-guard".to_string(),
                tenant_id: tid.clone(),
                name: "Topstep V4 Drawdown Headroom Low".to_string(),
                trigger_kind: AlertTriggerKind::FundedDdHeadroomBelow,
                threshold: 25.0,
                channel: DeliveryChannel::DryRunOutbox,
                enabled: true,
                last_triggered_at: None,
            },
            AlertRule {
                id: "rule-basel-var-breach".to_string(),
                tenant_id: tid.clone(),
                name: "Basel VaR Traffic-Light Escalation".to_string(),
                trigger_kind: AlertTriggerKind::VarStatusBreach,
                threshold: 1.0,
                channel: DeliveryChannel::DryRunOutbox,
                enabled: true,
                last_triggered_at: None,
            },
            AlertRule {
                id: "rule-corr-stress-spike".to_string(),
                tenant_id: tid.clone(),
                name: "Cross-Asset Correlation Stress Spike".to_string(),
                trigger_kind: AlertTriggerKind::CorrelationStressAbove,
                threshold: 0.75,
                channel: DeliveryChannel::DryRunOutbox,
                enabled: true,
                last_triggered_at: None,
            },
            AlertRule {
                id: "rule-pbo-overfit-guard".to_string(),
                tenant_id: tid.clone(),
                name: "Quant PBO Overfitting Warning".to_string(),
                trigger_kind: AlertTriggerKind::PboOverfitAbove,
                threshold: 0.50,
                channel: DeliveryChannel::DryRunOutbox,
                enabled: true,
                last_triggered_at: None,
            },
            AlertRule {
                id: "rule-shadow-behavior-drag".to_string(),
                tenant_id: tid,
                name: "Shadow Behavioral Alpha Drag".to_string(),
                trigger_kind: AlertTriggerKind::BehavioralAlphaBelow,
                threshold: -200.0,
                channel: DeliveryChannel::DryRunOutbox,
                enabled: true,
                last_triggered_at: None,
            },
        ]
    }

    fn ensure_tenant_seeded(&mut self, tenant_id: &str) -> Result<&mut TenantDeskState, String> {
        let cleaned = tenant_id.trim();
        if cleaned.is_empty() {
            return Err("tenant_id must not be empty".to_string());
        }
        let entry = self
            .tenants
            .entry(cleaned.to_string())
            .or_insert_with(|| TenantDeskState {
                runs: Vec::new(),
                alert_rules: Self::default_alert_rules_for_tenant(cleaned),
                outbox: Vec::new(),
            });
        Ok(entry)
    }

    /// Lists all desk runs strictly belonging to `tenant_id`.
    pub fn list_runs(&mut self, tenant_id: &str) -> Result<Vec<DeskRunRecord>, String> {
        let state = self.ensure_tenant_seeded(tenant_id)?;
        Ok(state.runs.clone())
    }

    /// Retrieves a specific desk run by ID strictly scoped to `tenant_id`.
    pub fn get_run(&mut self, tenant_id: &str, run_id: &str) -> Result<Option<DeskRunRecord>, String> {
        let state = self.ensure_tenant_seeded(tenant_id)?;
        Ok(state.runs.iter().find(|r| r.id == run_id).cloned())
    }

    /// Executes a desk run, stores it under `tenant_id`, and persists if configured.
    pub fn run_desk(
        &mut self,
        tenant_id: &str,
        preset_id: &str,
        symbol: &str,
        prompt: &str,
        ctx: &DeskRunContext,
    ) -> Result<DeskRunRecord, String> {
        let record = execute_desk_run(tenant_id, preset_id, symbol, prompt, ctx)?;
        {
            let state = self.ensure_tenant_seeded(tenant_id)?;
            state.runs.push(record.clone());
            if state.runs.len() > MAX_RUNS_PER_TENANT {
                let overflow = state.runs.len() - MAX_RUNS_PER_TENANT;
                state.runs.drain(..overflow);
            }
        }
        self.persist()?;
        Ok(record)
    }

    /// Lists all alert rules strictly belonging to `tenant_id` (pre-seeding defaults on first read).
    pub fn list_alert_rules(&mut self, tenant_id: &str) -> Result<Vec<AlertRule>, String> {
        let state = self.ensure_tenant_seeded(tenant_id)?;
        Ok(state.alert_rules.clone())
    }

    /// Creates or updates an alert rule strictly scoped to `tenant_id`.
    pub fn upsert_alert_rule(
        &mut self,
        tenant_id: &str,
        mut rule: AlertRule,
    ) -> Result<AlertRule, String> {
        let cleaned = tenant_id.trim();
        if cleaned.is_empty() {
            return Err("tenant_id must not be empty".to_string());
        }
        if rule.id.trim().is_empty() {
            rule.id = format!("rule-{}", Uuid::new_v4());
        }
        if !rule.threshold.is_finite() {
            return Err("alert rule threshold must be finite".to_string());
        }
        rule.tenant_id = cleaned.to_string();
        rule.name = mask_sensitive_text(rule.name.trim());
        if rule.name.is_empty() {
            return Err("alert rule name must not be empty".to_string());
        }

        {
            let state = self.ensure_tenant_seeded(cleaned)?;
            if let Some(existing) = state.alert_rules.iter_mut().find(|r| r.id == rule.id) {
                *existing = rule.clone();
            } else {
                state.alert_rules.push(rule.clone());
            }
        }
        self.persist()?;
        Ok(rule)
    }

    /// Deletes an alert rule strictly scoped to `tenant_id`.
    pub fn delete_alert_rule(&mut self, tenant_id: &str, rule_id: &str) -> Result<bool, String> {
        let removed = {
            let state = self.ensure_tenant_seeded(tenant_id)?;
            let before = state.alert_rules.len();
            state.alert_rules.retain(|r| r.id != rule_id);
            state.alert_rules.len() < before
        };
        if removed {
            self.persist()?;
        }
        Ok(removed)
    }

    /// Lists all outbox deliveries strictly belonging to `tenant_id`.
    pub fn list_outbox(&mut self, tenant_id: &str) -> Result<Vec<OutboxDelivery>, String> {
        let state = self.ensure_tenant_seeded(tenant_id)?;
        Ok(state.outbox.clone())
    }

    /// Executes a scheduled research playbook, records its delivery in `tenant_id`'s outbox, and persists.
    pub fn run_playbook(
        &mut self,
        tenant_id: &str,
        playbook_id: &str,
        symbol: &str,
        ctx: &DeskRunContext,
    ) -> Result<OutboxDelivery, String> {
        let delivery = run_scheduled_playbook(tenant_id, playbook_id, symbol, ctx)?;
        {
            let state = self.ensure_tenant_seeded(tenant_id)?;
            state.outbox.push(delivery.clone());
            if state.outbox.len() > MAX_OUTBOX_PER_TENANT {
                let overflow = state.outbox.len() - MAX_OUTBOX_PER_TENANT;
                state.outbox.drain(..overflow);
            }
        }
        self.persist()?;
        Ok(delivery)
    }

    /// Evaluates `tenant_id`'s alert rules against `ctx`, updates `last_triggered_at` on fired rules,
    /// records resulting deliveries into the tenant's outbox, and persists.
    pub fn evaluate_and_record_alerts(
        &mut self,
        tenant_id: &str,
        ctx: &DeskRunContext,
    ) -> Result<Vec<OutboxDelivery>, String> {
        let deliveries = {
            let state = self.ensure_tenant_seeded(tenant_id)?;
            let fired = evaluate_alert_rules(&state.alert_rules, ctx);
            for delivery in &fired {
                if let Some(rule) = state
                    .alert_rules
                    .iter_mut()
                    .find(|r| r.id == delivery.rule_or_playbook_id)
                {
                    rule.last_triggered_at = Some(delivery.created_at.clone());
                }
            }
            state.outbox.extend(fired.clone());
            if state.outbox.len() > MAX_OUTBOX_PER_TENANT {
                let overflow = state.outbox.len() - MAX_OUTBOX_PER_TENANT;
                state.outbox.drain(..overflow);
            }
            fired
        };
        if !deliveries.is_empty() {
            self.persist()?;
        }
        Ok(deliveries)
    }

    /// Records a secret-masked delivery error on an existing outbox entry strictly scoped to `tenant_id`.
    pub fn record_delivery_failure(
        &mut self,
        tenant_id: &str,
        delivery_id: &str,
        raw_error: &str,
    ) -> Result<bool, String> {
        let updated = {
            let state = self.ensure_tenant_seeded(tenant_id)?;
            if let Some(item) = state.outbox.iter_mut().find(|d| d.id == delivery_id) {
                let masked = mask_sensitive_text(raw_error);
                item.status = "FAILED_MASKED".to_string();
                item.masked_error = Some(masked.clone());
                item.sha256_digest = compute_delivery_digest(
                    &item.tenant_id,
                    &item.rule_or_playbook_id,
                    &item.title,
                    item.channel,
                    &item.status,
                    &item.payload_preview,
                    Some(&masked),
                );
                true
            } else {
                false
            }
        };
        if updated {
            self.persist()?;
        }
        Ok(updated)
    }

    /// Atomically persists the store to JSON when `persist_path` is configured.
    pub fn persist(&self) -> Result<(), String> {
        let Some(path) = &self.persist_path else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("failed to create desk store parent dir: {e}"))?;
            }
        }
        let snapshot = PersistedDeskStore {
            version: 1,
            tenants: self.tenants.clone(),
        };
        let encoded = serde_json::to_string_pretty(&snapshot)
            .map_err(|e| format!("failed to serialize desk store: {e}"))?;
        let tmp_path = path.with_extension(format!("json.tmp.{}", Uuid::new_v4()));
        std::fs::write(&tmp_path, encoded)
            .map_err(|e| format!("failed to write temp desk store: {e}"))?;
        std::fs::rename(&tmp_path, path)
            .map_err(|e| format!("failed to commit desk store rename: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn healthy_ctx() -> DeskRunContext {
        DeskRunContext {
            symbol: "XAUUSD".to_string(),
            bias: "BULLISH".to_string(),
            score: 82.5,
            verdict: "APPROVE".to_string(),
            dsr: 0.84,
            pbo: 0.14,
            var_status: "GREEN".to_string(),
            correlation_stress: 0.28,
            behavioral_alpha_usd: 420.0,
            funded_dd_headroom_pct: 74.0,
            macro_regime: "CALM".to_string(),
        }
    }

    fn stressed_risk_ctx() -> DeskRunContext {
        DeskRunContext {
            symbol: "NAS100".to_string(),
            bias: "BULLISH".to_string(),
            score: 79.0,
            verdict: "APPROVE".to_string(),
            dsr: 0.72,
            pbo: 0.22,
            var_status: "RED".to_string(),
            correlation_stress: 0.91,
            behavioral_alpha_usd: -480.0,
            funded_dd_headroom_pct: 11.0,
            macro_regime: "HIGH_VOL_EVENT".to_string(),
        }
    }

    #[test]
    fn lists_all_six_institutional_desk_presets() {
        let presets = list_desk_presets();
        assert_eq!(presets.len(), 6);
        let ids: Vec<&str> = presets.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "investment_committee",
                "icc_technical_panel",
                "macro_rates_fx_desk",
                "quant_strategy_desk",
                "risk_committee",
                "shadow_behavior_desk",
            ]
        );
        for preset in &presets {
            assert!(preset.seats.len() >= 4);
            assert_eq!(preset.max_step_attempts, MAX_ATTEMPTS_PER_STEP);
            assert!(preset.seats.iter().any(|s| s.stage == "FINAL_CALL"));
        }
    }

    #[test]
    fn validates_preset_names_like_vibe_trading() {
        assert!(validate_preset_name("investment_committee").is_ok());
        assert!(validate_preset_name("  risk_committee  ").is_ok());
        for bad in ["", "   ", ".", "..", "../secret", "a/b", "a\\b", "bad\0name"] {
            assert!(
                validate_preset_name(bad).is_err(),
                "expected invalid preset name to fail: {bad:?}"
            );
        }
    }

    #[test]
    fn executes_all_six_presets_deterministically_with_zero_cost_and_valid_checkpoints() {
        let ctx = healthy_ctx();
        for preset in list_desk_presets() {
            let run = match execute_desk_run(
                "tenant-alpha",
                &preset.id,
                "XAUUSD",
                "Evaluate paper setup with Bearer supersecrettoken123",
                &ctx,
            ) {
                Ok(r) => r,
                Err(e) => panic!("desk run failed for {}: {e}", preset.id),
            };
            assert_eq!(run.decision, DeskDecision::ProceedPaperResearch);
            assert!((0.0..=1.0).contains(&run.confidence));
            assert_eq!(run.estimated_cost_usd, 0.0);
            assert!(run.resumable);
            assert_eq!(run.checkpoint_digest.len(), 64);
            assert!(verify_desk_checkpoint(&run));
            assert_eq!(run.attempts_used, preset.seats.len() as u32);
            assert!(run.attempts_used <= run.step_budget_cap);
            assert!(!run.prompt.contains("supersecrettoken123"));
            assert!(run.prompt.contains(REDACTED_SENTINEL));
        }
    }

    #[test]
    fn enforces_fail_closed_risk_veto_and_hold_states() {
        let veto_run = match execute_desk_run(
            "tenant-alpha",
            "risk_committee",
            "NAS100",
            "Risk review",
            &stressed_risk_ctx(),
        ) {
            Ok(r) => r,
            Err(e) => panic!("unexpected error: {e}"),
        };
        assert_eq!(veto_run.decision, DeskDecision::VetoRiskLimit);
        assert!(veto_run.seat_findings.iter().any(|f| f.stance == "VETO"));
        assert!(verify_desk_checkpoint(&veto_run));

        let mut hold_ctx = healthy_ctx();
        hold_ctx.score = 52.0;
        hold_ctx.pbo = 0.52;
        let hold_run = match execute_desk_run(
            "tenant-alpha",
            "investment_committee",
            "EURUSD",
            "Check setup",
            &hold_ctx,
        ) {
            Ok(r) => r,
            Err(e) => panic!("unexpected error: {e}"),
        };
        assert_eq!(hold_run.decision, DeskDecision::HoldWait);
        assert!(verify_desk_checkpoint(&hold_run));
    }

    #[test]
    fn lists_and_runs_all_five_research_playbooks_in_dry_run_outbox() {
        let playbooks = list_research_playbooks();
        assert_eq!(playbooks.len(), 5);
        let ids: Vec<&str> = playbooks.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            vec![
                "premarket_brief",
                "daily_paper_settlement",
                "portfolio_risk_checkup",
                "strategy_decay_audit",
                "macro_event_watch",
            ]
        );
        let ctx = healthy_ctx();
        for pb in &playbooks {
            assert_eq!(pb.default_channel, DeliveryChannel::DryRunOutbox);
            let delivery = match run_scheduled_playbook("tenant-alpha", &pb.id, "XAUUSD", &ctx) {
                Ok(d) => d,
                Err(e) => panic!("playbook {} failed: {e}", pb.id),
            };
            assert_eq!(delivery.channel, DeliveryChannel::DryRunOutbox);
            assert_eq!(delivery.status, "DRY_RUN_RECORDED");
            assert!(delivery.masked_error.is_none());
            assert_eq!(delivery.sha256_digest.len(), 64);
            assert!(delivery.payload_preview.contains("XAUUSD"));
        }
    }

    #[test]
    fn masks_all_sensitive_secret_patterns_idempotently() {
        let bearer_tok = format!("{}.payload.sig", "eyJhbGciOiJIUzI1NiJ9");
        let openai_tok = format!("{}-{}-{}", "sk", "proj", "1234567890abcdefghijklmnop");
        let gh_tok = format!("{}_{}", "ghp", "1234567890abcdefghijklmnopqrstuvwxyz");
        let slack_path = format!("{}/{}/{}", "T00000000", "B00000000", "XXXXXXXXXXXXXXXXXXXXXXXX");
        let slack_url = format!("https://hooks.slack.com/{}/{}", "services", slack_path);
        let discord_path = format!("{}/{}", "123456789012345678", "abcdefghijklmnopqrstuvwxyz012345");
        let discord_url = format!("https://discord.com/api/{}/{}", "webhooks", discord_path);
        let tg_secret = format!("{}:{}", "123456789", "AAHdqTcvCH1vGWJxfSeofSAs0K5PALDsaw");
        let tg_url = format!("https://api.telegram.org/{}{}/sendMessage", "bot", tg_secret);
        let raw = format!(
            "Authorization: Bearer {bearer_tok} openai={openai_tok} gh={gh_tok} slack={slack_url} discord={discord_url} tg={tg_url} webhook_token=mySuperSecretWebhook999"
        );

        let masked = mask_sensitive_text(&raw);
        for leaked in [
            "eyJhbGciOiJIUzI1NiJ9",
            openai_tok.as_str(),
            gh_tok.as_str(),
            slack_path.as_str(),
            discord_path.as_str(),
            tg_secret.as_str(),
            "mySuperSecretWebhook999",
        ] {
            assert!(
                !masked.contains(leaked),
                "secret leaked in masked output: {leaked} -> {masked}"
            );
        }
        assert!(masked.contains("Bearer [REDACTED]"));
        assert!(masked.contains("https://hooks.slack.com/[REDACTED]"));
        assert!(masked.contains("https://discord.com/api/webhooks/[REDACTED]"));
        assert!(masked.contains("bot[REDACTED]/sendMessage"));
        assert!(masked.contains("webhook_token=[REDACTED]"));

        // Idempotent second pass
        assert_eq!(mask_sensitive_text(&masked), masked);

        // Benign trading telemetry stays intact
        let benign = "EURUSD score=82.5 DSR=0.84 PBO=0.14 VaR=GREEN headroom=74.0%";
        assert_eq!(mask_sensitive_text(benign), benign);
    }

    #[test]
    fn enforces_tenant_isolation_seeding_persistence_and_masked_failures() {
        let tmp_file = std::env::temp_dir().join(format!(
            "traddy_vibe_desk_test_{}.json",
            Uuid::new_v4()
        ));

        let mut store = match DeskAndScheduleStore::open_or_create(&tmp_file) {
            Ok(s) => s,
            Err(e) => panic!("failed to create store: {e}"),
        };

        // Pre-seeded defaults per tenant on first read
        let rules_a = match store.list_alert_rules("tenant-a") {
            Ok(r) => r,
            Err(e) => panic!("list_alert_rules failed: {e}"),
        };
        assert_eq!(rules_a.len(), 5);
        assert!(rules_a
            .iter()
            .all(|r| r.tenant_id == "tenant-a" && r.channel == DeliveryChannel::DryRunOutbox));

        // Execute run + evaluate alerts + record masked failure on tenant-a
        let run_a = match store.run_desk(
            "tenant-a",
            "icc_technical_panel",
            "XAUUSD",
            "Audit ICC setup",
            &healthy_ctx(),
        ) {
            Ok(r) => r,
            Err(e) => panic!("run_desk failed: {e}"),
        };
        let fired_a = match store.evaluate_and_record_alerts("tenant-a", &stressed_risk_ctx()) {
            Ok(f) => f,
            Err(e) => panic!("evaluate_and_record_alerts failed: {e}"),
        };
        assert!(!fired_a.is_empty());

        let first_delivery_id = fired_a[0].id.clone();
        let synthetic_err = format!(
            "POST https://hooks.slack.com/{}/{}/{}/{} failed with Bearer tok_live_abc123",
            "services", "T11", "B22", "SECRETTOKEN999"
        );
        let failed_recorded = match store.record_delivery_failure(
            "tenant-a",
            &first_delivery_id,
            &synthetic_err,
        ) {
            Ok(v) => v,
            Err(e) => panic!("record_delivery_failure failed: {e}"),
        };
        assert!(failed_recorded);

        // Tenant B must see zero runs and zero outbox entries from Tenant A
        let runs_b = match store.list_runs("tenant-b") {
            Ok(r) => r,
            Err(e) => panic!("list_runs b failed: {e}"),
        };
        assert!(runs_b.is_empty());
        let cross_lookup = match store.get_run("tenant-b", &run_a.id) {
            Ok(r) => r,
            Err(e) => panic!("get_run b failed: {e}"),
        };
        assert!(cross_lookup.is_none());
        let outbox_b = match store.list_outbox("tenant-b") {
            Ok(o) => o,
            Err(e) => panic!("list_outbox b failed: {e}"),
        };
        assert!(outbox_b.is_empty());

        // Reload from JSON persistence and verify masked failure & tenant isolation survive reload
        let mut reloaded = match DeskAndScheduleStore::open_or_create(&tmp_file) {
            Ok(s) => s,
            Err(e) => panic!("reload failed: {e}"),
        };
        let reloaded_runs_a = match reloaded.list_runs("tenant-a") {
            Ok(r) => r,
            Err(e) => panic!("reloaded list_runs failed: {e}"),
        };
        assert_eq!(reloaded_runs_a.len(), 1);
        assert_eq!(reloaded_runs_a[0].id, run_a.id);

        let reloaded_outbox_a = match reloaded.list_outbox("tenant-a") {
            Ok(o) => o,
            Err(e) => panic!("reloaded list_outbox failed: {e}"),
        };
        let err_text = reloaded_outbox_a
            .iter()
            .find(|d| d.id == first_delivery_id)
            .and_then(|d| d.masked_error.as_deref())
            .unwrap_or("");
        assert!(err_text.contains("https://hooks.slack.com/[REDACTED]"));
        assert!(err_text.contains("Bearer [REDACTED]"));
        assert!(!err_text.contains("SECRETTOKEN999"));
        assert!(!err_text.contains("tok_live_abc123"));

        let _ = std::fs::remove_file(&tmp_file);
    }

    #[test]
    fn external_channel_rule_never_sends_and_defers_safely_to_outbox() {
        let rule = AlertRule {
            id: "rule-ext-slack".to_string(),
            tenant_id: "tenant-x".to_string(),
            name: "Slack Risk Escalation".to_string(),
            trigger_kind: AlertTriggerKind::VarStatusBreach,
            threshold: 2.0,
            channel: DeliveryChannel::SlackWebhook,
            enabled: true,
            last_triggered_at: None,
        };
        let fired = evaluate_alert_rules(&[rule], &stressed_risk_ctx());
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].channel, DeliveryChannel::SlackWebhook);
        assert_eq!(fired[0].status, "DEFERRED_LOCAL_OUTBOX");
        assert!(fired[0].masked_error.is_some());
    }
}
