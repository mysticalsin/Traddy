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
    TonySin,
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
    #[serde(default)]
    pub preconditions: Vec<String>,
    #[serde(default)]
    pub entry_criteria: Vec<String>,
    #[serde(default)]
    pub exit_criteria: Vec<String>,
    #[serde(default)]
    pub timeframe_scope: Vec<String>,
    #[serde(default)]
    pub instrument_scope: Vec<String>,
}

impl RuleCard {
    /// Derived single source of truth for rule executability:
    /// requires explicit `ApprovedVerified` status, non-empty SHA-256 provenance, AND `executable == true`.
    pub fn is_executable(&self) -> bool {
        self.status == RuleApprovalStatus::ApprovedVerified
            && self.executable
            && self
                .source_sha256
                .as_deref()
                .is_some_and(|sha| !sha.trim().is_empty())
    }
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
                    preconditions: vec!["Closed Daily/H4/H1 bars with monotonic timestamps".into()],
                    entry_criteria: vec!["Confirmed HH/HL or LL/LH directional sequence".into()],
                    exit_criteria: vec!["Macro bias invalidated on body close beyond Original Creator".into()],
                    timeframe_scope: vec!["D1".into(), "H4".into(), "H1".into()],
                    instrument_scope: vec!["XAUUSD".into(), "XAGUSD".into(), "MNQ".into(), "US30".into(), "USDJPY".into()],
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
                    preconditions: vec!["Active structural range defined by prior swing high and swing low".into()],
                    entry_criteria: vec!["None — strict WAIT posture while inside range".into()],
                    exit_criteria: vec!["Abstention lifts only after closed 15M body-close BOS".into()],
                    timeframe_scope: vec!["M15".into(), "M5".into()],
                    instrument_scope: vec!["ALL".into()],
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
                    preconditions: vec!["Closed M15 candle".into(), "Confirmed causal swing high/low pivot".into()],
                    entry_criteria: vec!["M15 candle body closes strictly beyond swing level (not wick-only)".into()],
                    exit_criteria: vec!["Transitions wave FSM to BosWaitPullback".into()],
                    timeframe_scope: vec!["M15".into()],
                    instrument_scope: vec!["ALL".into()],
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
                    preconditions: vec!["Active Phase 1 Indication (ICC-R03)".into(), "Unmitigated 3-candle FVG or Discount/Premium zone".into()],
                    entry_criteria: vec!["Price retraces into FVG / discount-premium zone without violating Original Creator".into()],
                    exit_criteria: vec!["Transitions wave FSM to PullbackWaitChoch".into()],
                    timeframe_scope: vec!["M15".into(), "M5".into()],
                    instrument_scope: vec!["ALL".into()],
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
                    preconditions: vec!["Active Phase 2 Correction (ICC-R04)".into(), "DST-aware London or NY volume window".into()],
                    entry_criteria: vec!["Closed M5 body CHoCH in direction of Indication".into()],
                    exit_criteria: vec!["Structural SL beyond Local Creator; TP1 partial + BE; TP2 runner".into()],
                    timeframe_scope: vec!["M5".into()],
                    instrument_scope: vec!["ALL".into()],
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
                    preconditions: vec!["Authoritative RiskGate limits loaded and non-zero".into()],
                    entry_criteria: vec!["Exact risk-unit sizing capped at 0.5%-1.0% equity".into()],
                    exit_criteria: vec!["Partial 50%-70% at TP1, SL moved to BE, never widen SL".into()],
                    timeframe_scope: vec!["ALL".into()],
                    instrument_scope: vec!["ALL".into()],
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
                    preconditions: vec!["Point-in-time economic release vintage (no future leakage)".into()],
                    entry_criteria: vec!["Context-only modifier; NEVER standalone entry trigger".into()],
                    exit_criteria: vec!["Volatility blackout warning around high-impact releases".into()],
                    timeframe_scope: vec!["M5".into(), "M15".into(), "H1".into()],
                    instrument_scope: vec!["XAUUSD".into(), "MNQ".into(), "US30".into(), "USDJPY".into()],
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
                    preconditions: vec!["BLOCKED — Original WSA lessons unrecovered".into()],
                    entry_criteria: vec![],
                    exit_criteria: vec![],
                    timeframe_scope: vec![],
                    instrument_scope: vec![],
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
                    preconditions: vec!["BLOCKED — Original SCI course not located".into()],
                    entry_criteria: vec![],
                    exit_criteria: vec![],
                    timeframe_scope: vec![],
                    instrument_scope: vec![],
                },
                RuleCard {
                    id: "TONY-S01-APEX-VFI".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::TonySin,
                    title: "Tony VFI [Apex Predator 3%] — Waterfall + 3pt Surgical Sync + Adaptive Diamonds".into(),
                    source_id: "strategies/pine/tony_suite/tony_vfi_apex_predator.pine".into(),
                    source_sha256: Some("0453282b9404e043f646811e25e3291aa5feec9fda9e114935f930c79aad4937".into()),
                    locator: "tony_vfi_apex_predator.pine (USER_VERBATIM_PINE)".into(),
                    summary: "Centered Stoch RSI (-50..+50) synced within 3 points of centered Williams %R(14), gated by 4H/1H Waterfall, EMA(200), ADX(14)>20, and 1.5x StDev Adaptive Momentum Diamonds.".into(),
                    invalidation: "Signal voided when Stoch/Will%R sync diverges > 3 pts or 4H/1H Waterfall opposes direction.".into(),
                    contradictions: vec![],
                    reviewers: vec!["tony-walteur-author".into(), "vesper-causal-verifier".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                    preconditions: vec!["Closed execution, 1H, and 4H candles".into()],
                    entry_criteria: vec!["K/D cross in <-20 / >+20 zone with Waterfall + Surgical Sync (+ recent Diamond for buys)".into()],
                    exit_criteria: vec!["Opposing VFI cross or structural target".into()],
                    timeframe_scope: vec!["M5".into(), "M15".into(), "H1".into(), "H4".into()],
                    instrument_scope: vec!["ALL".into()],
                },
                RuleCard {
                    id: "TONY-S02-MS-FIB-TOOLKIT".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::TonySin,
                    title: "Tony Market Structure & Fibonacci Toolkit — Golden Zone [61.8%-70.5%] + FVG Confluence".into(),
                    source_id: "strategies/pine/tony_suite/tony_ms_fibonacci_toolkit.pine".into(),
                    source_sha256: Some("7d6b71b1b25e7a318d0447011d1b532ba48291536175b106e3bb369af1ca87de".into()),
                    locator: "tony_ms_fibonacci_toolkit.pine (VESPER_CANONICAL_PINE_FROM_USER_SPEC)".into(),
                    summary: "Confirmed 5/5 pivots (>=30 pips) auto-anchoring Fibonacci retracements with 61.8%-70.5% Golden Zone, FVG+GZ overlap detection, 5-TF Trend Conviction Score, and NY/LDN/ASIA session rails.".into(),
                    invalidation: "Closed candle body breaking beyond 100% Fib anchor invalidates active Fib grid.".into(),
                    contradictions: vec![],
                    reviewers: vec!["tony-walteur-author".into(), "vesper-causal-verifier".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                    preconditions: vec!["Swing range >= 30 pips on closed bars".into()],
                    entry_criteria: vec!["Pullback into 61.8%-70.5% Golden Zone overlapping unmitigated FVG with Trend Score >= 75%".into()],
                    exit_criteria: vec!["Close beyond 100% Fib anchor".into()],
                    timeframe_scope: vec!["M5".into(), "M15".into(), "H1".into(), "H4".into()],
                    instrument_scope: vec!["ALL".into()],
                },
                RuleCard {
                    id: "TONY-S03-SIN-NY-PLAN-GOLD".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::TonySin,
                    title: "Sin NY Trading Plan [Gold Standard] — 08:00-08:15 ET Open Box & Asia/London Ghost Liquidity".into(),
                    source_id: "strategies/pine/tony_suite/sin_ny_trading_plan_gold.pine".into(),
                    source_sha256: Some("c26c20f13da1c95bd279673c6a3ffc7e043268facca75acfbcc9d668090800f7".into()),
                    locator: "sin_ny_trading_plan_gold.pine (VESPER_CANONICAL_PINE_FROM_USER_SPEC)".into(),
                    summary: "Tracks Asia (18:00-02:00 ET) & London (03:00-08:00 ET) Ghost Liquidity lines cut on sweep, builds 08:00-08:15 ET NY Open Box, gates body-close breakouts by 1H EMA(50) + Daily VWAP, enforces 1-trade/session chop lock, and targets 1:3.0 R:R.".into(),
                    invalidation: "Opposite NY box boundary SL or 17:00 ET session close.".into(),
                    contradictions: vec![],
                    reviewers: vec!["tony-walteur-author".into(), "vesper-causal-verifier".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                    preconditions: vec!["Completed 08:00-08:15 ET NY Open Box and closed 1H EMA(50) + Daily VWAP".into()],
                    entry_criteria: vec!["First closed body breakout beyond NY box aligned with 1H EMA(50) and Daily VWAP".into()],
                    exit_criteria: vec!["SL at opposite box edge; TP at 3.0R".into()],
                    timeframe_scope: vec!["M5".into(), "M15".into()],
                    instrument_scope: vec!["XAUUSD".into(), "GC".into(), "NQ".into(), "NAS100".into(), "US30".into(), "YM".into(), "EURUSD".into(), "GBPUSD".into()],
                },
                RuleCard {
                    id: "TONY-S04-SIN-ICC-SNIPER".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::TonySin,
                    title: "Sin ICC Sniper Concepts — Kill Zones, ZLMA(15), Auto-OTE [62%-79%] & Causal MTF EMA200".into(),
                    source_id: "strategies/pine/tony_suite/sin_icc_sniper_concepts.pine".into(),
                    source_sha256: Some("c3e538a94215f1c386bd3fdf439e373a739edd652cf1134809c438283704b30d".into()),
                    locator: "sin_icc_sniper_concepts.pine (VESPER_CANONICAL_PINE_FROM_USER_SPEC)".into(),
                    summary: "America/New_York Kill Zones (19:00-00:00, 02:00-05:00, 07:00-10:00 ET) combining sweep/wick-rejection triggers with EMA 50/100/200, ZLMA(15), StochRSI, Will%R, PPO(60,130), RVOL(20)>0.8, ADX(14)>15, Auto-OTE [62%-79%], and 1:2.0 R:R.".into(),
                    invalidation: "Stop loss beyond sweep/rejection wick extreme +/- 0.15 ATR(14).".into(),
                    contradictions: vec![],
                    reviewers: vec!["tony-walteur-author".into(), "vesper-causal-verifier".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                    preconditions: vec!["Causal closed-bar MTF alignment (zero lookahead_on)".into()],
                    entry_criteria: vec!["Sniper/Balanced/Aggressive Kill-Zone sweep or 2x-wick rejection aligned with EMA(200)".into()],
                    exit_criteria: vec!["1:2.0 R:R target or structural invalidation".into()],
                    timeframe_scope: vec!["M5".into(), "M15".into(), "H1".into(), "H4".into()],
                    instrument_scope: vec!["ALL".into()],
                },
                RuleCard {
                    id: "TONY-S05-SIN-CRYSTAL-BALL".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::TonySin,
                    title: "Sin Market Structure Crystal Ball [V2.0 DYNAMIC] — 5-Swing Similarity & FVG Fill-% Engine".into(),
                    source_id: "strategies/pine/tony_suite/sin_ms_crystal_ball.pine".into(),
                    source_sha256: Some("97dfeb853fcdede1af55f3902abc1e5eb23febad51e0d24e5c14665ae45a248d".into()),
                    locator: "sin_ms_crystal_ball.pine (VESPER_CANONICAL_PINE_FROM_USER_SPEC)".into(),
                    summary: "Alternating 5/5 ZigZag (500-bar lookback) matching 5-swing sequences by 40% pattern + 25% velocity + 20% size + 15% BOS, adjusted by FVG Fill-% quality and causal Heikin-Ashi streak to forecast HL%/HH%/LL%/LH% and Target Zone.".into(),
                    invalidation: "Live structural break updates active swing state causally.".into(),
                    contradictions: vec![],
                    reviewers: vec!["tony-walteur-author".into(), "vesper-causal-verifier".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                    preconditions: vec![">= 5 confirmed alternating ZigZag swings".into()],
                    entry_criteria: vec!["Directional continuation/reversal probability confluence >= 60%".into()],
                    exit_criteria: vec!["Projected p25..p75 Target Zone reached".into()],
                    timeframe_scope: vec!["M5".into(), "M15".into(), "H1".into(), "H4".into()],
                    instrument_scope: vec!["ALL".into()],
                },
                RuleCard {
                    id: "TONY-S06-TURK-IMBALANCE".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::TonySin,
                    title: "Order Flow Imbalance Finder By Turk (MPL-2.0 © twalteur)".into(),
                    source_id: "strategies/pine/tony_suite/turk_orderflow_imbalance.pine".into(),
                    source_sha256: Some("c13150a24a163b5b850eace24f4405abec95d366be9996451789446f0fe2af15".into()),
                    locator: "turk_orderflow_imbalance.pine (MPL-2.0 © twalteur)".into(),
                    summary: "Detects 3-candle body/wick top & bottom order-flow imbalances (low[2]<=open[1] && high>=close[1] or high[2]>=open[1] && low<=close[1]) and extends active zones (max 50) until pierced.".into(),
                    invalidation: "Subsequent closed bar piercing across imbalance boundary mitigates zone.".into(),
                    contradictions: vec![],
                    reviewers: vec!["tony-walteur-author".into(), "vesper-causal-verifier".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                    preconditions: vec![">= 3 closed bars".into()],
                    entry_criteria: vec!["Unpierced order-flow imbalance overlapping structural pullback zone".into()],
                    exit_criteria: vec!["Zone pierced by subsequent bar".into()],
                    timeframe_scope: vec!["M5".into(), "M15".into(), "H1".into()],
                    instrument_scope: vec!["ALL".into()],
                },
                RuleCard {
                    id: "TONY-S07-SR-PRO-V6".into(),
                    version: "1.0.0".into(),
                    namespace: InstructorNamespace::TonySin,
                    title: "Support/Resistance Pro — Ultimate MTF V6 Sleek (284-Bar Clustered Pivots)".into(),
                    source_id: "strategies/pine/tony_suite/sr_pro_mtf_v6_sleek.pine".into(),
                    source_sha256: Some("8e43546f5f2ca785212c480bc587d1e31717df9c5caf87f260d63bdf5be16d43".into()),
                    locator: "sr_pro_mtf_v6_sleek.pine (VESPER_CANONICAL_PINE_FROM_USER_SPEC)".into(),
                    summary: "Clusters confirmed 10/10 pivot highs/lows (rolling 100) within 10% of 284-bar range (strength >= 2, 2% of 300-bar zone width, top 20 zones) with causal 5m/15m/1H/4H EMA(20/50) matrix.".into(),
                    invalidation: "Decisive body close beyond clustered S/R band flips support/resistance polarity.".into(),
                    contradictions: vec![],
                    reviewers: vec!["tony-walteur-author".into(), "vesper-causal-verifier".into()],
                    status: RuleApprovalStatus::ApprovedVerified,
                    executable: true,
                    preconditions: vec!["Confirmed 10/10 pivots on closed bars".into()],
                    entry_criteria: vec!["Multi-touch S/R cluster (strength >= 2) aligned with MTF EMA(20/50) stack".into()],
                    exit_criteria: vec!["Opposing clustered S/R rail".into()],
                    timeframe_scope: vec!["M5".into(), "M15".into(), "H1".into(), "H4".into()],
                    instrument_scope: vec!["ALL".into()],
                },
            ],
        }
    }

    pub fn has_approved_wave_rules(&self) -> bool {
        ["ICC-R03-15M-BODY-BOS", "ICC-R04-FVG-CORRECTION", "ICC-R05-5M-CHOCH-SESSION"]
            .iter()
            .all(|req| self.rules.iter().any(|r| r.id == *req && r.is_executable()))
    }

    pub fn approved_for(&self, ns: InstructorNamespace) -> Vec<&RuleCard> {
        self.rules
            .iter()
            .filter(|r| r.namespace == ns && r.is_executable())
            .collect()
    }

    /// Ingests an authorized local user-supplied Markdown/text note into strictly non-executable
    /// `PendingHumanReview` draft `RuleCard`s with cryptographic SHA-256 provenance and exact line locators.
    /// NEVER fabricates rules or auto-activates execution without dual human review.
    pub fn ingest_local_document(
        &mut self,
        namespace: InstructorNamespace,
        source_id: &str,
        document_title: &str,
        raw_text: &str,
    ) -> Result<Vec<RuleCard>, String> {
        use sha2::{Digest, Sha256};

        let trimmed = raw_text.trim();
        if trimmed.len() < 12 {
            return Err("Document content too short; provide authorized notes/transcripts (>=12 chars).".into());
        }
        let mut hasher = Sha256::new();
        hasher.update(trimmed.as_bytes());
        let sha_hex = hex::encode(hasher.finalize());
        let short_sha = &sha_hex[..10];

        let mut sections: Vec<(usize, usize, String, String)> = Vec::new();
        let mut cur_heading = document_title.trim().to_string();
        if cur_heading.is_empty() {
            cur_heading = source_id.to_string();
        }
        let mut cur_start = 1usize;
        let mut cur_lines: Vec<String> = Vec::new();

        for (idx, line) in trimmed.lines().enumerate() {
            let line_no = idx + 1;
            let l = line.trim();
            if l.starts_with('#') {
                if !cur_lines.is_empty() {
                    sections.push((cur_start, line_no.saturating_sub(1), cur_heading.clone(), cur_lines.join(" ")));
                    cur_lines.clear();
                }
                cur_heading = l.trim_start_matches('#').trim().to_string();
                cur_start = line_no;
            } else if !l.is_empty() {
                cur_lines.push(l.to_string());
            }
        }
        if !cur_lines.is_empty() {
            sections.push((cur_start, trimmed.lines().count(), cur_heading, cur_lines.join(" ")));
        }
        if sections.is_empty() {
            return Err("No extractable non-empty text sections found in document.".into());
        }

        let ns_prefix = match namespace {
            InstructorNamespace::Icc => "ICC",
            InstructorNamespace::Sami => "SAMI",
            InstructorNamespace::Sci => "SCI",
            InstructorNamespace::CueBanks => "CUE",
            InstructorNamespace::TonySin => "TONY",
            InstructorNamespace::ResearchHypothesis => "HYP",
        };
        let mut added = Vec::new();
        for (i, (start_ln, end_ln, heading, body)) in sections.into_iter().take(12).enumerate() {
            let id = format!("{ns_prefix}-DRAFT-{short_sha}-{}", i + 1);
            let excerpt: String = body.chars().take(360).collect();
            let card = RuleCard {
                id: id.clone(),
                version: "0.1.0-draft".into(),
                namespace,
                title: format!("[DRAFT_PENDING_REVIEW] {heading}"),
                source_id: source_id.trim().to_string(),
                source_sha256: Some(sha_hex.clone()),
                locator: format!("{source_id} lines {start_ln}-{end_ln}"),
                summary: excerpt.clone(),
                invalidation: "Draft pending dual-reviewer human verification before any rule execution.".into(),
                contradictions: vec![],
                reviewers: vec![],
                status: RuleApprovalStatus::PendingHumanReview,
                executable: false,
                preconditions: vec!["Requires dual distinct reviewer approval before execution".into()],
                entry_criteria: vec![format!("Documented section '{heading}': {excerpt}")],
                exit_criteria: vec!["Structural stop/invalidation verified by dual reviewers prior to activation".into()],
                timeframe_scope: vec![],
                instrument_scope: vec![],
            };
            if let Some(slot) = self.rules.iter_mut().find(|r| r.id == id) {
                *slot = card.clone();
            } else {
                self.rules.push(card.clone());
            }
            added.push(card);
        }
        Ok(added)
    }

    /// Dual-reviewer approval gate: transitions a `PendingHumanReview` / `HypothesisUserSupplied`
    /// card to `ApprovedVerified` ONLY when `source_sha256` is present, status is NOT
    /// `UnverifiedMissingSource`, entry/exit criteria are non-empty, AND >= 2 distinct reviewers sign off.
    pub fn review_rule_card(
        &mut self,
        rule_id: &str,
        reviewer_id: &str,
        approve: bool,
        note: Option<&str>,
    ) -> Result<RuleCard, String> {
        let reviewer = reviewer_id.trim();
        if reviewer.is_empty() {
            return Err("reviewer_id cannot be empty".into());
        }
        let card = self
            .rules
            .iter_mut()
            .find(|r| r.id == rule_id)
            .ok_or_else(|| format!("unknown rule_id '{rule_id}'"))?;

        if !approve {
            card.status = RuleApprovalStatus::Deprecated;
            card.executable = false;
            if let Some(n) = note.filter(|s| !s.trim().is_empty()) {
                card.contradictions.push(format!("Rejected by {reviewer}: {}", n.trim()));
            }
            return Ok(card.clone());
        }

        if card.status == RuleApprovalStatus::UnverifiedMissingSource {
            return Err(format!(
                "Cannot approve rule '{}': status is UNVERIFIED_MISSING_SOURCE (missing original course lessons)",
                card.id
            ));
        }
        if card.source_sha256.is_none() {
            return Err(format!(
                "Cannot approve rule '{}' without verified source_sha256 provenance",
                card.id
            ));
        }
        if card.entry_criteria.is_empty() || card.exit_criteria.is_empty() {
            return Err(format!(
                "Cannot approve rule '{}': entry_criteria and exit_criteria must both be non-empty",
                card.id
            ));
        }
        if !card.reviewers.iter().any(|r| r.eq_ignore_ascii_case(reviewer)) {
            card.reviewers.push(reviewer.to_string());
        }
        if card.reviewers.len() >= 2 {
            card.status = RuleApprovalStatus::ApprovedVerified;
            card.executable = true;
            if card.title.starts_with("[DRAFT_PENDING_REVIEW] ") {
                card.title = card.title.trim_start_matches("[DRAFT_PENDING_REVIEW] ").to_string();
            }
        } else {
            card.status = RuleApprovalStatus::PendingHumanReview;
            card.executable = false;
        }
        Ok(card.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wave16_local_doc_ingest_requires_dual_review_and_never_fabricates() {
        let mut reg = RuleRegistry::seeded_from_verified_manifest();
        let drafts = reg
            .ingest_local_document(
                InstructorNamespace::ResearchHypothesis,
                "USER_NOTES_2026.md",
                "London Liquidity Notes",
                "# London Sweep\nWait for closed M15 body beyond London high before considering pullback.\n# Session Cut\nNever chase mid-range entries outside volume window.",
            )
            .unwrap();
        assert_eq!(drafts.len(), 2);
        assert!(drafts.iter().all(|d| !d.executable && d.status == RuleApprovalStatus::PendingHumanReview));
        assert!(drafts[0].source_sha256.is_some());
        assert!(drafts[0].locator.contains("lines "));

        // First reviewer sign-off keeps card non-executable until second independent reviewer signs off
        let r1 = reg.review_rule_card(&drafts[0].id, "reviewer-alpha", true, None).unwrap();
        assert!(!r1.executable);
        assert_eq!(r1.status, RuleApprovalStatus::PendingHumanReview);

        // Duplicate same reviewer MUST NOT satisfy dual-review gate!
        let r1_dup = reg.review_rule_card(&drafts[0].id, "reviewer-alpha", true, None).unwrap();
        assert!(!r1_dup.executable);

        // Second distinct reviewer promotes to ApprovedVerified
        let r2 = reg.review_rule_card(&drafts[0].id, "reviewer-beta", true, None).unwrap();
        assert!(r2.executable);
        assert_eq!(r2.status, RuleApprovalStatus::ApprovedVerified);

        // Missing-source SCI and Cue Banks unverified cards can NEVER be approved even with distinct reviewers!
        assert!(reg.review_rule_card("SCI-U01-MISSING", "reviewer-alpha", true, None).is_err());
        assert!(reg.review_rule_card("CUE-U01-LEVEL-REACTION", "reviewer-alpha", true, None).is_err());
        assert!(reg.review_rule_card("CUE-U01-LEVEL-REACTION", "reviewer-beta", true, None).is_err());
        let cue = reg.rules.iter().find(|r| r.id == "CUE-U01-LEVEL-REACTION").unwrap();
        assert!(!cue.executable);
        assert_eq!(cue.status, RuleApprovalStatus::UnverifiedMissingSource);
    }
}
