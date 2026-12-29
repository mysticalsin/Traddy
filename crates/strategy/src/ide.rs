//! Strategy IDE: Composable Typed Rule-Graph AST (`StrategyIr`) -> Pine Script v6 & Rust Compiler,
//! Exact Bar-Timing / Fill / Fee / Break-Even Parity Evaluator, Semantic Diff, & Bar Debugger.
//!
//! Guarantees identical closed-bar signal & TP1-to-Break-Even exit semantics between compiled
//! Pine Script v6, generated Rust research code, and `evaluate_ir_parity_with_trace`
//! (`STRATEGY_IDE.md` & `TRADINGVIEW_VALIDATION.md`).

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use traddy_domain::{Candle, Side, Timeframe};
use traddy_indicators::{CausalSwingDetector, FvgDetector};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RuleNodeKind {
    IndicationBos,
    CorrectionZone,
    ContinuationChoch,
    Invalidation,
    SessionFilter,
    RiskExit,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleNodeParams {
    #[serde(default)]
    pub stop_buffer_ticks: Option<i64>,
    #[serde(default)]
    pub tp1_partial_pct: Option<u8>,
    #[serde(default)]
    pub move_sl_to_be: Option<bool>,
    #[serde(default)]
    pub min_body_ratio_pct: Option<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrategyRuleNode {
    pub node_id: String,
    pub kind: RuleNodeKind,
    pub enabled: bool,
    pub timeframe: Timeframe,
    pub source_rule_id: String,
    pub expression: String,
    pub invalidation_note: String,
    #[serde(default)]
    pub params: RuleNodeParams,
}

pub fn default_icc_rule_nodes() -> Vec<StrategyRuleNode> {
    vec![
        StrategyRuleNode {
            node_id: "N1-INDICATION".into(),
            kind: RuleNodeKind::IndicationBos,
            enabled: true,
            timeframe: Timeframe::M15,
            source_rule_id: "ICC-R03-15M-BODY-BOS".into(),
            expression: "barstate.isconfirmed && close > lastSwingHigh (reject wick-only sweep)".into(),
            invalidation_note: "Wick-only break without closed body beyond Boss is rejected.".into(),
            params: RuleNodeParams {
                min_body_ratio_pct: Some(0),
                ..Default::default()
            },
        },
        StrategyRuleNode {
            node_id: "N2-CORRECTION".into(),
            kind: RuleNodeKind::CorrectionZone,
            enabled: true,
            timeframe: Timeframe::M15,
            source_rule_id: "ICC-R04-FVG-CORRECTION".into(),
            expression: "pullback touches 3-candle FVG (low > high[2]) or BOS discount zone".into(),
            invalidation_note: "Never enter on initial impulse without retracement.".into(),
            params: RuleNodeParams::default(),
        },
        StrategyRuleNode {
            node_id: "N3-INVALIDATION".into(),
            kind: RuleNodeKind::Invalidation,
            enabled: true,
            timeframe: Timeframe::M15,
            source_rule_id: "ICC-R01-HTF-BIAS".into(),
            expression: "close < originalCreator (bull) || close > originalCreator (bear) => reset bias=0".into(),
            invalidation_note: "Body close past Original Creator voids active wave.".into(),
            params: RuleNodeParams::default(),
        },
        StrategyRuleNode {
            node_id: "N4-SESSION".into(),
            kind: RuleNodeKind::SessionFilter,
            enabled: true,
            timeframe: Timeframe::M5,
            source_rule_id: "ICC-R05-5M-CHOCH-SESSION".into(),
            expression: "America/New_York window in [07:30-08:45, 09:00-12:00]".into(),
            invalidation_note: "Off-session thin liquidity abstained.".into(),
            params: RuleNodeParams::default(),
        },
        StrategyRuleNode {
            node_id: "N5-CONTINUATION".into(),
            kind: RuleNodeKind::ContinuationChoch,
            enabled: true,
            timeframe: Timeframe::M5,
            source_rule_id: "ICC-R05-5M-CHOCH-SESSION".into(),
            expression: "closed bullish/bearish reclaim breaking prior bar high/low after correction".into(),
            invalidation_note: "Unclosed intrabar crosses ignored.".into(),
            params: RuleNodeParams::default(),
        },
        StrategyRuleNode {
            node_id: "N6-RISK-EXIT".into(),
            kind: RuleNodeKind::RiskExit,
            enabled: true,
            timeframe: Timeframe::M5,
            source_rule_id: "ICC-R06-RISK-COMMAND".into(),
            expression: "SL behind Local Creator; 60% partial @ TP1 (1.5R) + move SL to Break-Even; 40% runner @ TP2 (3.0R)".into(),
            invalidation_note: "Conservative stop-before-target when both touch in same bar.".into(),
            params: RuleNodeParams {
                stop_buffer_ticks: Some(20),
                tp1_partial_pct: Some(60),
                move_sl_to_be: Some(true),
                min_body_ratio_pct: None,
            },
        },
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyIr {
    pub id: String,
    pub name: String,
    pub version: String,
    pub source_rule_ids: Vec<String>,
    pub indication_tf: Timeframe,
    pub confirmation_tf: Timeframe,
    pub pivot_left: usize,
    pub pivot_right: usize,
    pub require_body_close: bool,
    pub require_fvg_or_discount: bool,
    pub enforce_session_windows: bool,
    pub risk_pct_per_trade: Decimal,
    pub tp1_rr: Decimal,
    pub tp2_rr: Decimal,
    pub commission_bps: Decimal,
    pub slippage_ticks: i64,
    #[serde(default = "default_icc_rule_nodes")]
    pub rule_nodes: Vec<StrategyRuleNode>,
}

impl StrategyIr {
    pub fn icc_canonical_v1() -> Self {
        Self {
            id: "icc-canonical-wave".into(),
            name: "ICC Canonical Wave (15m BOS + FVG + 5m CHoCH)".into(),
            version: "1.0.0".into(),
            source_rule_ids: vec![
                "ICC-R01-HTF-BIAS".into(),
                "ICC-R02-NO-TRADE-ZONE".into(),
                "ICC-R03-15M-BODY-BOS".into(),
                "ICC-R04-FVG-CORRECTION".into(),
                "ICC-R05-5M-CHOCH-SESSION".into(),
                "ICC-R06-RISK-COMMAND".into(),
            ],
            indication_tf: Timeframe::M15,
            confirmation_tf: Timeframe::M5,
            pivot_left: 2,
            pivot_right: 2,
            require_body_close: true,
            require_fvg_or_discount: true,
            enforce_session_windows: true,
            risk_pct_per_trade: dec!(0.5),
            tp1_rr: dec!(1.5),
            tp2_rr: dec!(3.0),
            commission_bps: dec!(1.5),
            slippage_ticks: 2,
            rule_nodes: default_icc_rule_nodes(),
        }
    }

    pub fn ir_hash(&self) -> String {
        let json = serde_json::to_string(self).unwrap_or_default();
        let mut h = Sha256::new();
        h.update(json.as_bytes());
        hex::encode(h.finalize())
    }

    /// Returns whether a typed AST `RuleNodeKind` is enabled in `self.rule_nodes` (defaults true if absent).
    pub fn node_enabled(&self, kind: RuleNodeKind) -> bool {
        self.rule_nodes
            .iter()
            .find(|n| n.kind == kind)
            .map(|n| n.enabled)
            .unwrap_or(true)
    }

    /// Effective FVG/discount pullback requirement combining top-level toggle and `CorrectionZone` AST node.
    pub fn effective_require_correction(&self) -> bool {
        self.require_fvg_or_discount && self.node_enabled(RuleNodeKind::CorrectionZone)
    }

    /// Effective Original Creator invalidation enforcement from `Invalidation` AST node.
    pub fn effective_enforce_invalidation(&self) -> bool {
        self.node_enabled(RuleNodeKind::Invalidation)
    }

    /// Effective session window enforcement combining top-level toggle and `SessionFilter` AST node.
    pub fn effective_enforce_sessions(&self) -> bool {
        self.enforce_session_windows && self.node_enabled(RuleNodeKind::SessionFilter)
    }

    /// Effective stop buffer in ticks behind Local Creator from `RiskExit` AST node (default 20 ticks).
    pub fn effective_stop_buffer_ticks(&self) -> i64 {
        self.rule_nodes
            .iter()
            .find(|n| n.kind == RuleNodeKind::RiskExit)
            .and_then(|n| n.params.stop_buffer_ticks)
            .unwrap_or(20)
            .max(1)
    }

    /// Effective TP1 partial close percentage from `RiskExit` AST node (0 if RiskExit disabled, else default 60%).
    pub fn effective_tp1_partial_pct(&self) -> u8 {
        if !self.node_enabled(RuleNodeKind::RiskExit) {
            return 0;
        }
        self.rule_nodes
            .iter()
            .find(|n| n.kind == RuleNodeKind::RiskExit)
            .and_then(|n| n.params.tp1_partial_pct)
            .unwrap_or(60)
            .min(100)
    }

    /// Whether TP1 automatically shifts runner SL to Break-Even (`RiskExit` AST node).
    pub fn effective_move_sl_to_be(&self) -> bool {
        if !self.node_enabled(RuleNodeKind::RiskExit) {
            return false;
        }
        self.rule_nodes
            .iter()
            .find(|n| n.kind == RuleNodeKind::RiskExit)
            .and_then(|n| n.params.move_sl_to_be)
            .unwrap_or(true)
    }
}

fn pine_timeframe_str(tf: Timeframe) -> &'static str {
    match tf {
        Timeframe::M1 => "1",
        Timeframe::M5 => "5",
        Timeframe::M15 => "15",
        Timeframe::M30 => "30",
        Timeframe::H1 => "60",
        Timeframe::H4 => "240",
        Timeframe::D1 => "D",
    }
}

/// Generates a deterministic, zero-lookahead Pine Script v6 strategy script strictly executing
/// every typed AST node in `ir.rule_nodes`, causal multi-TF `request.security(..., lookahead_off)`,
/// and fill-anchored TP1 partial close + Break-Even runner stop shift!
pub fn compile_to_pine_v6(ir: &StrategyIr) -> String {
    let hash_short = &ir.ir_hash()[..16];
    let rules = ir.source_rule_ids.join(", ");
    let ind_tf = pine_timeframe_str(ir.indication_tf);
    let conf_tf = pine_timeframe_str(ir.confirmation_tf);
    let use_ind = ir.node_enabled(RuleNodeKind::IndicationBos);
    let use_corr = ir.effective_require_correction();
    let use_inv = ir.effective_enforce_invalidation();
    let use_sess = ir.effective_enforce_sessions();
    let use_cont = ir.node_enabled(RuleNodeKind::ContinuationChoch);
    let sl_buf = ir.effective_stop_buffer_ticks();
    let tp1_pct = ir.effective_tp1_partial_pct();
    let move_be = ir.effective_move_sl_to_be();
    let active_nodes_comment = ir
        .rule_nodes
        .iter()
        .map(|n| format!("{}={}", n.node_id, if n.enabled { "ON" } else { "OFF" }))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        r#"//@version=6
// Generated by Neon Swarm V8 Strategy IDE | IR Hash: {hash_short}
// Source Rules: {rules}
// AST Nodes: {active_nodes_comment}
// Timeframes: Indication={ind_tf}m, Confirmation={conf_tf}m (strictly causal barmerge.lookahead_off)
// Safety: Closed-bar confirmation only (barstate.isconfirmed), no lookahead, PAPER_LEDGER_ONLY.
strategy("{name} [v{ver}]", overlay=true, process_orders_on_close=false, calc_on_every_tick=false, commission_type=strategy.commission.percent, commission_value={comm}, slippage={slip}, initial_capital=100000)

// --- Inputs (synchronized with Rust StrategyIr + typed Rule AST) ---
indicationTf   = input.timeframe("{ind_tf}", "Higher-TF Indication Timeframe")
pivotLeft      = input.int({pl}, "Causal Pivot Left Bars", minval=1)
pivotRight     = input.int({pr}, "Causal Pivot Right Bars", minval=1)
useIndication  = input.bool({use_ind}, "AST N1: Enable Indication BOS")
requireBodyBos = input.bool({body}, "Require Body Close BOS (Reject Wick-Only)")
requireFvg     = input.bool({use_corr}, "AST N2: Require 3-Candle FVG / Discount Pullback")
useInvalid     = input.bool({use_inv}, "AST N3: Invalidate on Original Creator Close")
useSessions    = input.bool({use_sess}, "AST N4: Enforce London/NY Volume Windows (EST)")
useContChoch   = input.bool({use_cont}, "AST N5: Require Closed-Bar Reclaim CHoCH")
slBufferTicks  = input.int({sl_buf}, "AST N6: Stop Buffer Behind Local Creator (ticks)", minval=1)
tp1PartialPct  = input.int({tp1_pct}, "AST N6: TP1 Partial Close % (0 disables partial)", minval=0, maxval=100)
moveSlToBe     = input.bool({move_be}, "AST N6: Move Runner Stop to Break-Even at TP1")
tp1RR          = input.float({tp1}, "TP1 Partial Risk:Reward")
tp2RR          = input.float({tp2}, "TP2 Runner Risk:Reward")

// --- Strictly Causal HTF Close Reference (zero lookahead: barmerge.lookahead_off + confirmed prior bar) ---
htfCloseConfirmed = request.security(syminfo.tickerid, indicationTf, close[1], gaps=barmerge.gaps_off, lookahead=barmerge.lookahead_off)

// --- Strictly Causal Pivots (confirmed ONLY after pivotRight closed bars — zero repainting) ---
ph = ta.pivothigh(high, pivotLeft, pivotRight)
pl = ta.pivotlow(low, pivotLeft, pivotRight)
var float lastSwingHigh = na
var float lastSwingLow  = na
if not na(ph)
    lastSwingHigh := ph
if not na(pl)
    lastSwingLow := pl

// --- ICC Section 3.2 Exact 3-Candle Fair Value Gap ---
bullFvg = barstate.isconfirmed and (low > high[2])
bearFvg = barstate.isconfirmed and (high < low[2])
var float activeBullFvgLow  = na
var float activeBullFvgHigh = na
var float activeBearFvgLow  = na
var float activeBearFvgHigh = na
if bullFvg
    activeBullFvgLow  := high[2]
    activeBullFvgHigh := low
if bearFvg
    activeBearFvgLow  := high
    activeBearFvgHigh := low[2]

// --- ICC Section 3.1 Session Windows (America/New_York) ---
inLondonWin = not na(time(timeframe.period, "0730-0845", "America/New_York"))
inNyWin     = not na(time(timeframe.period, "0900-1200", "America/New_York"))
sessionOk   = not useSessions or inLondonWin or inNyWin

// --- Phase 1: Indication BOS (Body Close Only; Wick Sweeps Explicitly Rejected) ---
var float lastBrokenHigh  = na
var float lastBrokenLow   = na
wickSweepHigh = barstate.isconfirmed and not na(lastSwingHigh) and high > lastSwingHigh and close <= lastSwingHigh
wickSweepLow  = barstate.isconfirmed and not na(lastSwingLow)  and low < lastSwingLow  and close >= lastSwingLow
bullBos       = useIndication and barstate.isconfirmed and not na(lastSwingHigh) and (na(lastBrokenHigh) or lastSwingHigh != lastBrokenHigh) and (requireBodyBos ? close > lastSwingHigh : high > lastSwingHigh)
bearBos       = useIndication and barstate.isconfirmed and not na(lastSwingLow)  and (na(lastBrokenLow)  or lastSwingLow  != lastBrokenLow)  and (requireBodyBos ? close < lastSwingLow  : low < lastSwingLow)

// --- State Tracking (Exact parity with crates/strategy/src/ide.rs::evaluate_ir_parity_with_trace) ---
var int   waveBias        = 0      // 1 = bull, -1 = bear, 0 = NO_TRADE_ZONE
var float originalCreator = na
var bool  correctionSeen  = false
var float localCreator    = na

if bullBos
    waveBias        := 1
    lastBrokenHigh  := lastSwingHigh
    originalCreator := lastSwingLow
    correctionSeen  := false
    localCreator    := na
else if bearBos
    waveBias        := -1
    lastBrokenLow   := lastSwingLow
    originalCreator := lastSwingHigh
    correctionSeen  := false
    localCreator    := na

// Phase 1b: Invalidation on Original Creator body close (AST N3)
if useInvalid and waveBias == 1 and barstate.isconfirmed and not na(originalCreator) and close < originalCreator
    waveBias := 0
if useInvalid and waveBias == -1 and barstate.isconfirmed and not na(originalCreator) and close > originalCreator
    waveBias := 0

// Phase 2: Correction into FVG or BOS Retest (AST N2, strictly subsequent to BOS bar)
bullInZone = waveBias == 1 and not bullBos and (not requireFvg or (not na(activeBullFvgHigh) and low <= activeBullFvgHigh) or low <= lastSwingHigh)
bearInZone = waveBias == -1 and not bearBos and (not requireFvg or (not na(activeBearFvgLow) and high >= activeBearFvgLow) or high >= lastSwingLow)
if bullInZone and barstate.isconfirmed
    correctionSeen := true
    localCreator   := na(localCreator) ? low : math.min(localCreator, low)
if bearInZone and barstate.isconfirmed
    correctionSeen := true
    localCreator   := na(localCreator) ? high : math.max(localCreator, high)

// Phase 3: Continuation Confirmation (AST N5 Closed-Bar Reclaim)
longSignal  = useContChoch and barstate.isconfirmed and waveBias == 1  and correctionSeen and sessionOk and close > open and close > high[1]
shortSignal = useContChoch and barstate.isconfirmed and waveBias == -1 and correctionSeen and sessionOk and close < open and close < low[1]

// --- Dynamic Position Management: Fill-Anchored TP1 Partial + Optional Break-Even Shift ---
var float pendingSlPx   = na
var float activeEntryPx = na
var float activeSlPx    = na
var float activeTp1Px   = na
var float activeTp2Px   = na
var bool  targetsLocked = false
var bool  tp1Hit        = false

if strategy.position_size == 0
    tp1Hit        := false
    targetsLocked := false

if longSignal and strategy.position_size == 0 and not na(localCreator)
    pendingSlPx   := localCreator - syminfo.mintick * slBufferTicks
    targetsLocked := false
    tp1Hit        := false
    strategy.entry("ICC_LONG", strategy.long, comment="EVIDENCE:ICC-R05|PAPER_LEDGER_ONLY")
    waveBias := 0

if shortSignal and strategy.position_size == 0 and not na(localCreator)
    pendingSlPx   := localCreator + syminfo.mintick * slBufferTicks
    targetsLocked := false
    tp1Hit        := false
    strategy.entry("ICC_SHORT", strategy.short, comment="EVIDENCE:ICC-R05|PAPER_LEDGER_ONLY")
    waveBias := 0

// Anchor TP1/TP2 strictly off actual filled `strategy.position_avg_price` (matches Rust next-bar open+slippage fill!)
if strategy.position_size > 0
    if not targetsLocked
        activeEntryPx := strategy.position_avg_price
        activeSlPx    := pendingSlPx
        risk           = math.max(activeEntryPx - activeSlPx, syminfo.mintick)
        activeTp1Px   := activeEntryPx + risk * tp1RR
        activeTp2Px   := activeEntryPx + risk * tp2RR
        targetsLocked := true
    if tp1PartialPct > 0 and not tp1Hit and high >= activeTp1Px
        tp1Hit := true
        if moveSlToBe
            activeSlPx := activeEntryPx
    if tp1PartialPct > 0
        strategy.exit("ICC_L_TP1", "ICC_LONG", qty_percent=tp1PartialPct, stop=activeSlPx, limit=activeTp1Px)
    strategy.exit("ICC_L_TP2", "ICC_LONG", qty_percent=100, stop=activeSlPx, limit=activeTp2Px)

if strategy.position_size < 0
    if not targetsLocked
        activeEntryPx := strategy.position_avg_price
        activeSlPx    := pendingSlPx
        risk           = math.max(activeSlPx - activeEntryPx, syminfo.mintick)
        activeTp1Px   := activeEntryPx - risk * tp1RR
        activeTp2Px   := activeEntryPx - risk * tp2RR
        targetsLocked := true
    if tp1PartialPct > 0 and not tp1Hit and low <= activeTp1Px
        tp1Hit := true
        if moveSlToBe
            activeSlPx := activeEntryPx
    if tp1PartialPct > 0
        strategy.exit("ICC_S_TP1", "ICC_SHORT", qty_percent=tp1PartialPct, stop=activeSlPx, limit=activeTp1Px)
    strategy.exit("ICC_S_TP2", "ICC_SHORT", qty_percent=100, stop=activeSlPx, limit=activeTp2Px)

// --- Visual Overlays (Toggleable Layers) ---
plot(lastSwingHigh, "Swing High Boss", color=color.new(#EF5350, 20), style=plot.style_stepline)
plot(lastSwingLow,  "Swing Low Boss",  color=color.new(#4CAF50, 20), style=plot.style_stepline)
plot(htfCloseConfirmed, "HTF Confirmed Close", color=color.new(#9E9E9E, 75), display=display.none)
plotshape(wickSweepHigh, "Wick Sweep Rejected (H)", shape.xcross, location.abovebar, color.orange, size=size.tiny)
plotshape(wickSweepLow,  "Wick Sweep Rejected (L)", shape.xcross, location.belowbar, color.orange, size=size.tiny)
plotshape(longSignal,  "ICC Wave Confirmed Long",  shape.triangleup,   location.belowbar, color.teal, size=size.small)
plotshape(shortSignal, "ICC Wave Confirmed Short", shape.triangledown, location.abovebar, color.red,  size=size.small)
"#,
        hash_short = hash_short,
        rules = rules,
        active_nodes_comment = active_nodes_comment,
        ind_tf = ind_tf,
        conf_tf = conf_tf,
        name = ir.name,
        ver = ir.version,
        comm = ir.commission_bps / dec!(100),
        slip = ir.slippage_ticks,
        pl = ir.pivot_left,
        pr = ir.pivot_right,
        use_ind = use_ind,
        body = ir.require_body_close,
        use_corr = use_corr,
        use_inv = use_inv,
        use_sess = use_sess,
        use_cont = use_cont,
        sl_buf = sl_buf,
        tp1_pct = tp1_pct,
        move_be = move_be,
        tp1 = ir.tp1_rr,
        tp2 = ir.tp2_rr,
    )
}

/// Generates a clean Pine Script v6 **Indicator** script (with `alertcondition(...)` paper webhook payloads,
/// non-repainting closed-bar overlays, and exact AST parity) alongside the Strategy script (`STRATEGY_IDE.md`).
pub fn compile_to_pine_v6_indicator(ir: &StrategyIr) -> String {
    let hash_short = &ir.ir_hash()[..16];
    let rules = ir.source_rule_ids.join(", ");
    let ind_tf = pine_timeframe_str(ir.indication_tf);
    let use_ind = ir.node_enabled(RuleNodeKind::IndicationBos);
    let use_corr = ir.effective_require_correction();
    let use_inv = ir.effective_enforce_invalidation();
    let use_sess = ir.effective_enforce_sessions();
    let use_cont = ir.node_enabled(RuleNodeKind::ContinuationChoch);
    format!(
        r#"//@version=6
// Generated by Neon Swarm V8 Strategy IDE (Indicator Mode) | IR Hash: {hash_short}
// Source Rules: {rules}
// Safety: Closed-bar confirmation only (barstate.isconfirmed), zero lookahead, paper-alert only.
indicator("{name} [Indicator v{ver}]", overlay=true, max_labels_count=200)

indicationTf   = input.timeframe("{ind_tf}", "Higher-TF Indication Timeframe")
pivotLeft      = input.int({pl}, "Causal Pivot Left Bars", minval=1)
pivotRight     = input.int({pr}, "Causal Pivot Right Bars", minval=1)
useIndication  = input.bool({use_ind}, "AST N1: Enable Indication BOS")
requireBodyBos = input.bool({body}, "Require Body Close BOS")
requireFvg     = input.bool({use_corr}, "AST N2: Require 3-Candle FVG / Discount Pullback")
useInvalid     = input.bool({use_inv}, "AST N3: Invalidate on Original Creator Close")
useSessions    = input.bool({use_sess}, "AST N4: Enforce London/NY Volume Windows")
useContChoch   = input.bool({use_cont}, "AST N5: Require Closed-Bar Reclaim CHoCH")

htfCloseConfirmed = request.security(syminfo.tickerid, indicationTf, close[1], gaps=barmerge.gaps_off, lookahead=barmerge.lookahead_off)
ph = ta.pivothigh(high, pivotLeft, pivotRight)
pl = ta.pivotlow(low, pivotLeft, pivotRight)
var float lastSwingHigh = na
var float lastSwingLow  = na
if not na(ph)
    lastSwingHigh := ph
if not na(pl)
    lastSwingLow := pl

bullFvg = barstate.isconfirmed and (low > high[2])
bearFvg = barstate.isconfirmed and (high < low[2])
var float activeBullFvgHigh = na
var float activeBearFvgLow  = na
if bullFvg
    activeBullFvgHigh := low
if bearFvg
    activeBearFvgLow  := high

inLondonWin = not na(time(timeframe.period, "0730-0845", "America/New_York"))
inNyWin     = not na(time(timeframe.period, "0900-1200", "America/New_York"))
sessionOk   = not useSessions or inLondonWin or inNyWin

var float lastBrokenHigh  = na
var float lastBrokenLow   = na
wickSweepHigh = barstate.isconfirmed and not na(lastSwingHigh) and high > lastSwingHigh and close <= lastSwingHigh
wickSweepLow  = barstate.isconfirmed and not na(lastSwingLow)  and low < lastSwingLow  and close >= lastSwingLow
bullBos       = useIndication and barstate.isconfirmed and not na(lastSwingHigh) and (na(lastBrokenHigh) or lastSwingHigh != lastBrokenHigh) and (requireBodyBos ? close > lastSwingHigh : high > lastSwingHigh)
bearBos       = useIndication and barstate.isconfirmed and not na(lastSwingLow)  and (na(lastBrokenLow)  or lastSwingLow  != lastBrokenLow)  and (requireBodyBos ? close < lastSwingLow  : low < lastSwingLow)

var int   waveBias        = 0
var float originalCreator = na
var bool  correctionSeen  = false
var float localCreator    = na

if bullBos
    waveBias        := 1
    lastBrokenHigh  := lastSwingHigh
    originalCreator := lastSwingLow
    correctionSeen  := false
    localCreator    := na
else if bearBos
    waveBias        := -1
    lastBrokenLow   := lastSwingLow
    originalCreator := lastSwingHigh
    correctionSeen  := false
    localCreator    := na

if useInvalid and waveBias == 1 and barstate.isconfirmed and not na(originalCreator) and close < originalCreator
    waveBias := 0
if useInvalid and waveBias == -1 and barstate.isconfirmed and not na(originalCreator) and close > originalCreator
    waveBias := 0

bullInZone = waveBias == 1 and not bullBos and (not requireFvg or (not na(activeBullFvgHigh) and low <= activeBullFvgHigh) or low <= lastSwingHigh)
bearInZone = waveBias == -1 and not bearBos and (not requireFvg or (not na(activeBearFvgLow) and high >= activeBearFvgLow) or high >= lastSwingLow)
if bullInZone and barstate.isconfirmed
    correctionSeen := true
    localCreator   := na(localCreator) ? low : math.min(localCreator, low)
if bearInZone and barstate.isconfirmed
    correctionSeen := true
    localCreator   := na(localCreator) ? high : math.max(localCreator, high)

longSignal  = useContChoch and barstate.isconfirmed and waveBias == 1  and correctionSeen and sessionOk and close > open and close > high[1]
shortSignal = useContChoch and barstate.isconfirmed and waveBias == -1 and correctionSeen and sessionOk and close < open and close < low[1]

plot(lastSwingHigh, "Swing High Boss", color=color.new(#EF5350, 20), style=plot.style_stepline)
plot(lastSwingLow,  "Swing Low Boss",  color=color.new(#4CAF50, 20), style=plot.style_stepline)
plot(htfCloseConfirmed, "HTF Confirmed Close", color=color.new(#9E9E9E, 75), display=display.none)
plotshape(wickSweepHigh, "Wick Sweep Rejected (H)", shape.xcross, location.abovebar, color.orange, size=size.tiny)
plotshape(wickSweepLow,  "Wick Sweep Rejected (L)", shape.xcross, location.belowbar, color.orange, size=size.tiny)
plotshape(longSignal,  "ICC Confirmed Long",  shape.triangleup,   location.belowbar, color.teal, size=size.small)
plotshape(shortSignal, "ICC Confirmed Short", shape.triangledown, location.abovebar, color.red,  size=size.small)

alertcondition(longSignal,  title="ICC Confirmed Long (Paper Only)",  message='{{"strategy_hash":"{hash_short}","side":"BUY","is_closed_bar":true,"evidence_id":"ICC-R05","mode":"PAPER_LEDGER_ONLY"}}')
alertcondition(shortSignal, title="ICC Confirmed Short (Paper Only)", message='{{"strategy_hash":"{hash_short}","side":"SELL","is_closed_bar":true,"evidence_id":"ICC-R05","mode":"PAPER_LEDGER_ONLY"}}')
alertcondition(wickSweepHigh or wickSweepLow, title="ICC Wick Sweep Rejected", message='{{"strategy_hash":"{hash_short}","event":"WICK_SWEEP_REJECTED","is_closed_bar":true}}')
"#,
        hash_short = hash_short,
        rules = rules,
        ind_tf = ind_tf,
        name = ir.name,
        ver = ir.version,
        pl = ir.pivot_left,
        pr = ir.pivot_right,
        use_ind = use_ind,
        body = ir.require_body_close,
        use_corr = use_corr,
        use_inv = use_inv,
        use_sess = use_sess,
        use_cont = use_cont,
    )
}

/// Generates clean, self-contained deterministic Rust research code directly from `StrategyIr` including
/// all typed AST `StrategyRuleNode` flags & parameters (`STRATEGY_IDE.md`).
pub fn compile_to_rust_research(ir: &StrategyIr) -> String {
    let hash_short = &ir.ir_hash()[..16];
    let rules = ir.source_rule_ids.join(", ");
    let nodes_src = ir
        .rule_nodes
        .iter()
        .map(|n| {
            format!(
                "            StrategyRuleNode {{ node_id: {:?}.into(), kind: RuleNodeKind::{:?}, enabled: {}, timeframe: Timeframe::{:?}, source_rule_id: {:?}.into(), expression: {:?}.into(), invalidation_note: {:?}.into(), params: RuleNodeParams {{ stop_buffer_ticks: {:?}, tp1_partial_pct: {:?}, move_sl_to_be: {:?}, min_body_ratio_pct: {:?} }} }}",
                n.node_id,
                n.kind,
                n.enabled,
                n.timeframe,
                n.source_rule_id,
                n.expression,
                n.invalidation_note,
                n.params.stop_buffer_ticks,
                n.params.tp1_partial_pct,
                n.params.move_sl_to_be,
                n.params.min_body_ratio_pct,
            )
        })
        .collect::<Vec<_>>()
        .join(",\n");
    format!(
        r#"// Auto-generated by Neon Swarm V8 Strategy IDE | IR Hash: {hash_short}
// Strategy: {name} v{ver}
// Source Rules: {rules}
// Safety: Closed-bar causal execution only; deterministic paper/research evaluation.

use rust_decimal_macros::dec;
use traddy_domain::{{Candle, Timeframe}};
use traddy_strategy::ide::{{
    evaluate_ir_parity_with_trace, IrParityReport, RuleNodeKind, RuleNodeParams, StrategyIr,
    StrategyRuleNode,
}};

pub fn build_strategy_ir() -> StrategyIr {{
    StrategyIr {{
        id: "{id}".into(),
        name: "{name}".into(),
        version: "{ver}".into(),
        source_rule_ids: vec![{rule_vec}],
        indication_tf: Timeframe::{ind_tf:?},
        confirmation_tf: Timeframe::{conf_tf:?},
        pivot_left: {pl},
        pivot_right: {pr},
        require_body_close: {body},
        require_fvg_or_discount: {fvg},
        enforce_session_windows: {sess},
        risk_pct_per_trade: dec!({risk}),
        tp1_rr: dec!({tp1}),
        tp2_rr: dec!({tp2}),
        commission_bps: dec!({comm}),
        slippage_ticks: {slip},
        rule_nodes: vec![
{nodes_src}
        ],
    }}
}}

pub fn evaluate_research_bars(bars: &[Candle], tick_size_f64: f64) -> IrParityReport {{
    let ir = build_strategy_ir();
    evaluate_ir_parity_with_trace(&ir, bars, tick_size_f64)
}}
"#,
        hash_short = hash_short,
        id = ir.id,
        name = ir.name,
        ver = ir.version,
        rules = rules,
        rule_vec = ir
            .source_rule_ids
            .iter()
            .map(|r| format!("\"{r}\".into()"))
            .collect::<Vec<_>>()
            .join(", "),
        ind_tf = ir.indication_tf,
        conf_tf = ir.confirmation_tf,
        pl = ir.pivot_left,
        pr = ir.pivot_right,
        body = ir.require_body_close,
        fvg = ir.require_fvg_or_discount,
        sess = ir.enforce_session_windows,
        risk = ir.risk_pct_per_trade,
        tp1 = ir.tp1_rr,
        tp2 = ir.tp2_rr,
        comm = ir.commission_bps,
        slip = ir.slippage_ticks,
        nodes_src = nodes_src,
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IrParitySignal {
    pub bar_index: usize,
    pub timestamp_ms: i64,
    pub kind: String, // "BULL_BOS" | "BEAR_BOS" | "WICK_SWEEP_REJECTED" | "LONG_SIGNAL" | "SHORT_SIGNAL"
    pub side: Option<Side>,
    pub close_price: Decimal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParityTradeFill {
    pub entry_bar: usize,
    pub exit_bar: usize,
    pub side: Side,
    pub entry_price: Decimal,
    pub exit_price: Decimal,
    pub tp1_hit: bool,
    pub moved_to_break_even: bool,
    pub gross_r: f64,
    pub net_r_after_costs: f64,
    pub exit_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BarDebugTrace {
    pub bar_index: usize,
    pub timestamp_ms: i64,
    pub close_price: Decimal,
    pub swing_high: Option<Decimal>,
    pub swing_low: Option<Decimal>,
    pub wave_bias: i8,
    pub correction_seen: bool,
    pub session_ok: bool,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IrParityReport {
    pub ir_hash: String,
    pub signals: Vec<IrParitySignal>,
    pub simulated_trades: Vec<ParityTradeFill>,
    pub debug_trace_tail: Vec<BarDebugTrace>,
    pub total_wick_sweeps_rejected: usize,
    pub tp1_be_shifts: usize,
}

/// Exact bar-for-bar Rust evaluator synchronized with `compile_to_pine_v6`:
/// - Executes every typed AST node (`IndicationBos`, `CorrectionZone`, `Invalidation`, `SessionFilter`, `ContinuationChoch`, `RiskExit`)
/// - Updates causal pivots BEFORE BOS evaluation (zero off-by-1 lag vs Pine!)
/// - Anchors TP1/TP2 strictly off next-bar filled price (`process_orders_on_close=false` exact parity!)
/// - Simulates round-trip commission (`commission_bps`), slippage ticks, configurable TP1 partial % + Break-Even shift, and TP2 runner!
pub fn evaluate_ir_parity_with_trace(
    ir: &StrategyIr,
    bars: &[Candle],
    tick_size_f64: f64,
) -> IrParityReport {
    let mut swings = CausalSwingDetector::new(ir.pivot_left, ir.pivot_right);
    let mut fvgs = FvgDetector::default();
    let mut signals = Vec::new();
    let mut trades = Vec::new();
    let mut traces = Vec::with_capacity(bars.len());

    let tick_dec = Decimal::try_from(tick_size_f64.max(0.0001)).unwrap_or(dec!(0.01));
    let slip_px = Decimal::from(ir.slippage_ticks.max(0)) * tick_dec;

    let use_ind = ir.node_enabled(RuleNodeKind::IndicationBos);
    let use_corr = ir.effective_require_correction();
    let use_inv = ir.effective_enforce_invalidation();
    let use_sess = ir.effective_enforce_sessions();
    let use_cont = ir.node_enabled(RuleNodeKind::ContinuationChoch);
    let sl_buf = Decimal::from(ir.effective_stop_buffer_ticks());
    let tp1_pct_u8 = ir.effective_tp1_partial_pct();
    let tp1_frac = (tp1_pct_u8 as f64) / 100.0;
    let move_be = ir.effective_move_sl_to_be();

    let mut wave_bias: i8 = 0;
    let mut last_broken_high: Option<Decimal> = None;
    let mut last_broken_low: Option<Decimal> = None;
    let mut orig_creator: Option<Decimal> = None;
    let mut correction_seen = false;
    let mut local_creator: Option<Decimal> = None;
    let mut active_bull_fvg_high: Option<Decimal> = None;
    let mut active_bear_fvg_low: Option<Decimal> = None;

    struct ActiveSim {
        entry_bar: usize,
        side: Side,
        entry_px: Decimal,
        initial_sl: Decimal,
        current_sl: Decimal,
        tp1_px: Decimal,
        tp2_px: Decimal,
        tp1_hit: bool,
        moved_be: bool,
    }
    struct PendingSim {
        side: Side,
        sl: Decimal,
    }
    let mut pos: Option<ActiveSim> = None;
    let mut pending: Option<PendingSim> = None;
    let mut tp1_be_shifts = 0usize;

    for (idx, bar) in bars.iter().enumerate() {
        if !bar.is_closed {
            continue;
        }
        // Fill any prior-bar closed-bar signal on THIS bar's open + slippage (`process_orders_on_close=false` parity!)
        if pos.is_none() {
            if let Some(pend) = pending.take() {
                let entry_px = match pend.side {
                    Side::Buy => bar.open + slip_px,
                    Side::Sell => bar.open - slip_px,
                };
                let risk = match pend.side {
                    Side::Buy => (entry_px - pend.sl).max(tick_dec),
                    Side::Sell => (pend.sl - entry_px).max(tick_dec),
                };
                let (tp1_px, tp2_px) = match pend.side {
                    Side::Buy => (entry_px + risk * ir.tp1_rr, entry_px + risk * ir.tp2_rr),
                    Side::Sell => (entry_px - risk * ir.tp1_rr, entry_px - risk * ir.tp2_rr),
                };
                pos = Some(ActiveSim {
                    entry_bar: idx,
                    side: pend.side,
                    entry_px,
                    initial_sl: pend.sl,
                    current_sl: pend.sl,
                    tp1_px,
                    tp2_px,
                    tp1_hit: false,
                    moved_be: false,
                });
            }
        }
        // Manage open parity trade (conservative SL-before-TP + symmetric exit slippage + configurable TP1 partial & BE!)
        if let Some(mut active) = pos.take() {
            let risk = (active.entry_px - active.initial_sl).abs().max(tick_dec);
            let sl_hit = match active.side {
                Side::Buy => bar.low <= active.current_sl,
                Side::Sell => bar.high >= active.current_sl,
            };
            let tp1_now = tp1_pct_u8 > 0
                && !active.tp1_hit
                && match active.side {
                    Side::Buy => bar.high >= active.tp1_px,
                    Side::Sell => bar.low <= active.tp1_px,
                };
            let tp2_now = match active.side {
                Side::Buy => bar.high >= active.tp2_px,
                Side::Sell => bar.low <= active.tp2_px,
            };
            let comm_r = ((active.entry_px * ir.commission_bps * dec!(2)) / (dec!(10000) * risk))
                .to_f64()
                .unwrap_or(0.0);

            if sl_hit {
                let exit_px = match active.side {
                    Side::Buy => active.current_sl - slip_px,
                    Side::Sell => active.current_sl + slip_px,
                };
                let rem_r = match active.side {
                    Side::Buy => ((exit_px - active.entry_px) / risk).to_f64().unwrap_or(0.0),
                    Side::Sell => ((active.entry_px - exit_px) / risk).to_f64().unwrap_or(0.0),
                };
                let gross_r = if active.tp1_hit {
                    tp1_frac * ir.tp1_rr.to_f64().unwrap_or(1.5) + (1.0 - tp1_frac) * rem_r
                } else {
                    rem_r
                };
                trades.push(ParityTradeFill {
                    entry_bar: active.entry_bar,
                    exit_bar: idx,
                    side: active.side,
                    entry_price: active.entry_px,
                    exit_price: exit_px,
                    tp1_hit: active.tp1_hit,
                    moved_to_break_even: active.moved_be,
                    gross_r: (gross_r * 100.0).round() / 100.0,
                    net_r_after_costs: ((gross_r - comm_r) * 100.0).round() / 100.0,
                    exit_reason: if active.moved_be {
                        "BE_RUNNER_STOP"
                    } else if active.tp1_hit {
                        "POST_TP1_STOP"
                    } else {
                        "STOP_LOSS"
                    }
                    .into(),
                });
            } else if tp2_now {
                let tp1_f = ir.tp1_rr.to_f64().unwrap_or(1.5);
                let tp2_f = ir.tp2_rr.to_f64().unwrap_or(3.0);
                let gross_r = if tp1_pct_u8 > 0 {
                    tp1_frac * tp1_f + (1.0 - tp1_frac) * tp2_f
                } else {
                    tp2_f
                };
                trades.push(ParityTradeFill {
                    entry_bar: active.entry_bar,
                    exit_bar: idx,
                    side: active.side,
                    entry_price: active.entry_px,
                    exit_price: active.tp2_px,
                    tp1_hit: tp1_pct_u8 > 0,
                    moved_to_break_even: tp1_pct_u8 > 0 && move_be,
                    gross_r: (gross_r * 100.0).round() / 100.0,
                    net_r_after_costs: ((gross_r - comm_r) * 100.0).round() / 100.0,
                    exit_reason: "TP2_RUNNER".into(),
                });
            } else {
                if tp1_now {
                    active.tp1_hit = true;
                    if move_be {
                        active.current_sl = active.entry_px;
                        active.moved_be = true;
                        tp1_be_shifts += 1;
                    }
                }
                pos = Some(active);
            }
        }

        // Exact Pine v6 order: update causal swings & FVGs FIRST, then evaluate BOS
        swings.push_closed(bar);
        let last_sh = swings.latest_high().map(|s| s.price);
        let last_sl = swings.latest_low().map(|s| s.price);
        if let Some(g) = fvgs.push_closed(bar) {
            match g.direction {
                Side::Buy => active_bull_fvg_high = Some(g.zone_high),
                Side::Sell => active_bear_fvg_low = Some(g.zone_low),
            }
        }

        let mut note = String::new();
        let wick_hi = last_sh.is_some_and(|sh| bar.high > sh && bar.close <= sh);
        let wick_lo = last_sl.is_some_and(|sl| bar.low < sl && bar.close >= sl);
        if wick_hi {
            signals.push(IrParitySignal {
                bar_index: idx,
                timestamp_ms: bar.close_time_ms,
                kind: "WICK_SWEEP_REJECTED".into(),
                side: Some(Side::Buy),
                close_price: bar.close,
            });
            note.push_str("WICK_SWEEP_HI_REJECTED; ");
        }
        if wick_lo {
            signals.push(IrParitySignal {
                bar_index: idx,
                timestamp_ms: bar.close_time_ms,
                kind: "WICK_SWEEP_REJECTED".into(),
                side: Some(Side::Sell),
                close_price: bar.close,
            });
            note.push_str("WICK_SWEEP_LO_REJECTED; ");
        }

        let bull_bos = use_ind
            && last_sh.is_some_and(|sh| {
                last_broken_high != Some(sh)
                    && ((ir.require_body_close && bar.close > sh)
                        || (!ir.require_body_close && bar.high > sh))
            });
        let bear_bos = use_ind
            && last_sl.is_some_and(|sl| {
                last_broken_low != Some(sl)
                    && ((ir.require_body_close && bar.close < sl)
                        || (!ir.require_body_close && bar.low < sl))
            });

        // Mutually exclusive `if bullBos ... else if bearBos` matching Pine v6 exactly!
        if bull_bos {
            wave_bias = 1;
            last_broken_high = last_sh;
            orig_creator = last_sl;
            correction_seen = false;
            local_creator = None;
            signals.push(IrParitySignal {
                bar_index: idx,
                timestamp_ms: bar.close_time_ms,
                kind: "BULL_BOS".into(),
                side: Some(Side::Buy),
                close_price: bar.close,
            });
            note.push_str("BULL_BOS; ");
        } else if bear_bos {
            wave_bias = -1;
            last_broken_low = last_sl;
            orig_creator = last_sh;
            correction_seen = false;
            local_creator = None;
            signals.push(IrParitySignal {
                bar_index: idx,
                timestamp_ms: bar.close_time_ms,
                kind: "BEAR_BOS".into(),
                side: Some(Side::Sell),
                close_price: bar.close,
            });
            note.push_str("BEAR_BOS; ");
        }

        if use_inv && wave_bias == 1 && orig_creator.is_some_and(|oc| bar.close < oc) {
            wave_bias = 0;
            note.push_str("INVALIDATED_OC; ");
        }
        if use_inv && wave_bias == -1 && orig_creator.is_some_and(|oc| bar.close > oc) {
            wave_bias = 0;
            note.push_str("INVALIDATED_OC; ");
        }

        if wave_bias == 1
            && !bull_bos
            && (!use_corr
                || active_bull_fvg_high.is_some_and(|h| bar.low <= h)
                || last_sh.is_some_and(|sh| bar.low <= sh))
        {
            correction_seen = true;
            local_creator = Some(local_creator.map_or(bar.low, |lc| lc.min(bar.low)));
        }
        if wave_bias == -1
            && !bear_bos
            && (!use_corr
                || active_bear_fvg_low.is_some_and(|l| bar.high >= l)
                || last_sl.is_some_and(|sl| bar.high >= sl))
        {
            correction_seen = true;
            local_creator = Some(local_creator.map_or(bar.high, |lc| lc.max(bar.high)));
        }

        let sess_ok = !use_sess
            || traddy_domain::is_icc_volume_window(traddy_domain::classify_session(bar.close_time_ms));
        if use_cont && idx > 0 {
            let prev = &bars[idx - 1];
            if wave_bias == 1 && correction_seen && sess_ok && bar.close > bar.open && bar.close > prev.high {
                signals.push(IrParitySignal {
                    bar_index: idx,
                    timestamp_ms: bar.close_time_ms,
                    kind: "LONG_SIGNAL".into(),
                    side: Some(Side::Buy),
                    close_price: bar.close,
                });
                note.push_str("LONG_SIGNAL; ");
                if pos.is_none() && pending.is_none() {
                    if let Some(lc) = local_creator {
                        pending = Some(PendingSim {
                            side: Side::Buy,
                            sl: lc - tick_dec * sl_buf,
                        });
                        wave_bias = 0;
                    }
                }
            } else if wave_bias == -1 && correction_seen && sess_ok && bar.close < bar.open && bar.close < prev.low {
                signals.push(IrParitySignal {
                    bar_index: idx,
                    timestamp_ms: bar.close_time_ms,
                    kind: "SHORT_SIGNAL".into(),
                    side: Some(Side::Sell),
                    close_price: bar.close,
                });
                note.push_str("SHORT_SIGNAL; ");
                if pos.is_none() && pending.is_none() {
                    if let Some(lc) = local_creator {
                        pending = Some(PendingSim {
                            side: Side::Sell,
                            sl: lc + tick_dec * sl_buf,
                        });
                        wave_bias = 0;
                    }
                }
            }
        }

        traces.push(BarDebugTrace {
            bar_index: idx,
            timestamp_ms: bar.close_time_ms,
            close_price: bar.close,
            swing_high: last_sh,
            swing_low: last_sl,
            wave_bias,
            correction_seen,
            session_ok: sess_ok,
            note: if note.is_empty() { "WAIT".into() } else { note.trim().into() },
        });
    }

    let wick_count = signals
        .iter()
        .filter(|s| s.kind == "WICK_SWEEP_REJECTED")
        .count();
    let tail_start = traces.len().saturating_sub(40);
    IrParityReport {
        ir_hash: ir.ir_hash(),
        signals,
        simulated_trades: trades,
        debug_trace_tail: traces[tail_start..].to_vec(),
        total_wick_sweeps_rejected: wick_count,
        tp1_be_shifts,
    }
}

/// Backwards-compatible signal-only parity evaluator delegating to `evaluate_ir_parity_with_trace`.
pub fn evaluate_ir_parity(ir: &StrategyIr, bars: &[Candle]) -> Vec<IrParitySignal> {
    evaluate_ir_parity_with_trace(ir, bars, 0.01).signals
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IrFieldChange {
    pub field: String,
    pub before: String,
    pub after: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrategyIrDiff {
    pub prev_hash: String,
    pub next_hash: String,
    pub field_changes: Vec<IrFieldChange>,
    pub pine_diff_lines: Vec<String>,
}

/// Computes structured parameter & AST-node diffs plus a clean line diff between two `StrategyIr` revisions.
pub fn diff_strategy_ir(prev: &StrategyIr, next: &StrategyIr) -> StrategyIrDiff {
    let mut changes = Vec::new();
    let mut check = |field: &str, a: String, b: String| {
        if a != b {
            changes.push(IrFieldChange {
                field: field.into(),
                before: a,
                after: b,
            });
        }
    };
    check("version", prev.version.clone(), next.version.clone());
    check("indication_tf", format!("{:?}", prev.indication_tf), format!("{:?}", next.indication_tf));
    check("confirmation_tf", format!("{:?}", prev.confirmation_tf), format!("{:?}", next.confirmation_tf));
    check("pivot_left", prev.pivot_left.to_string(), next.pivot_left.to_string());
    check("pivot_right", prev.pivot_right.to_string(), next.pivot_right.to_string());
    check("require_body_close", prev.require_body_close.to_string(), next.require_body_close.to_string());
    check("require_fvg_or_discount", prev.require_fvg_or_discount.to_string(), next.require_fvg_or_discount.to_string());
    check("enforce_session_windows", prev.enforce_session_windows.to_string(), next.enforce_session_windows.to_string());
    check("risk_pct_per_trade", prev.risk_pct_per_trade.to_string(), next.risk_pct_per_trade.to_string());
    check("tp1_rr", prev.tp1_rr.to_string(), next.tp1_rr.to_string());
    check("tp2_rr", prev.tp2_rr.to_string(), next.tp2_rr.to_string());
    check("commission_bps", prev.commission_bps.to_string(), next.commission_bps.to_string());
    check("slippage_ticks", prev.slippage_ticks.to_string(), next.slippage_ticks.to_string());
    check("rule_nodes_count", prev.rule_nodes.len().to_string(), next.rule_nodes.len().to_string());
    for next_n in &next.rule_nodes {
        if let Some(prev_n) = prev.rule_nodes.iter().find(|p| p.node_id == next_n.node_id) {
            if prev_n.enabled != next_n.enabled {
                changes.push(IrFieldChange {
                    field: format!("ast.{}.enabled", next_n.node_id),
                    before: prev_n.enabled.to_string(),
                    after: next_n.enabled.to_string(),
                });
            }
            if prev_n.params != next_n.params {
                changes.push(IrFieldChange {
                    field: format!("ast.{}.params", next_n.node_id),
                    before: serde_json::to_string(&prev_n.params).unwrap_or_default(),
                    after: serde_json::to_string(&next_n.params).unwrap_or_default(),
                });
            }
        }
    }

    let prev_pine = compile_to_pine_v6(prev);
    let next_pine = compile_to_pine_v6(next);
    let mut pine_diff = Vec::new();
    let p_lines: Vec<&str> = prev_pine.lines().collect();
    let n_lines: Vec<&str> = next_pine.lines().collect();
    let max_len = p_lines.len().max(n_lines.len());
    for i in 0..max_len {
        let a = p_lines.get(i).copied();
        let b = n_lines.get(i).copied();
        if a != b {
            if let Some(la) = a {
                pine_diff.push(format!("- L{}: {la}", i + 1));
            }
            if let Some(lb) = b {
                pine_diff.push(format!("+ L{}: {lb}", i + 1));
            }
        }
    }

    StrategyIrDiff {
        prev_hash: prev.ir_hash(),
        next_hash: next.ir_hash(),
        field_changes: changes,
        pine_diff_lines: pine_diff,
    }
}

/// Deterministic Natural-Language -> Strategy IR draft requiring explicit operator review (`STRATEGY_IDE.md`).
/// Never auto-applies to active strategies and explicitly flags unrecovered instructors (SCI / Cue Banks).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NaturalLanguageIrDraft {
    pub prompt: String,
    pub requires_operator_review: bool,
    pub applied_mutations: Vec<String>,
    pub provenance_warnings: Vec<String>,
    pub draft_ir: StrategyIr,
    pub ir_diff: StrategyIrDiff,
    pub pine_v6_preview: String,
    pub pine_v6_indicator_preview: String,
}

fn extract_number_after(text: &str, keywords: &[&str]) -> Option<f64> {
    let lower = text.to_lowercase();
    for kw in keywords {
        if let Some(pos) = lower.find(kw) {
            let tail = &lower[pos + kw.len()..];
            let mut num_buf = String::new();
            let mut started = false;
            for ch in tail.chars().take(24) {
                if ch.is_ascii_digit() || (ch == '.' && started) {
                    started = true;
                    num_buf.push(ch);
                } else if started {
                    break;
                }
            }
            if let Ok(v) = num_buf.parse::<f64>() {
                return Some(v);
            }
        }
    }
    None
}

pub fn draft_ir_from_natural_language(prompt: &str, base: &StrategyIr) -> NaturalLanguageIrDraft {
    let mut draft = base.clone();
    let lower = prompt.to_lowercase();
    let mut applied = Vec::new();
    let mut warnings = Vec::new();

    if lower.contains("sci") || lower.contains("smart capital") || lower.contains("cue banks") || lower.contains("cuebanks") {
        warnings.push(
            "PROVENANCE_BLOCKED: SCI and Cue Banks original course teachings are not yet recovered; refusing to fabricate executable rules for those instructors."
                .into(),
        );
    }
    if lower.contains("live order") || lower.contains("auto trade") || lower.contains("bypass risk") {
        warnings.push(
            "SAFETY_INVARIANT: Automated live execution and RiskGate bypass are permanently disabled; Strategy IR compiles strictly for research/paper evaluation."
                .into(),
        );
    }

    if lower.contains("disable session") || lower.contains("no session") || lower.contains("all sessions") {
        draft.enforce_session_windows = false;
        if let Some(n) = draft.rule_nodes.iter_mut().find(|n| n.kind == RuleNodeKind::SessionFilter) {
            n.enabled = false;
        }
        applied.push("Disabled N4 SessionFilter (London/NY window restriction)".into());
    } else if lower.contains("enable session") || lower.contains("enforce session") || lower.contains("london") || lower.contains("ny window") {
        draft.enforce_session_windows = true;
        if let Some(n) = draft.rule_nodes.iter_mut().find(|n| n.kind == RuleNodeKind::SessionFilter) {
            n.enabled = true;
        }
        applied.push("Enabled N4 SessionFilter (London/NY volume windows)".into());
    }

    if lower.contains("disable fvg") || lower.contains("no fvg") || lower.contains("skip correction") {
        draft.require_fvg_or_discount = false;
        if let Some(n) = draft.rule_nodes.iter_mut().find(|n| n.kind == RuleNodeKind::CorrectionZone) {
            n.enabled = false;
        }
        applied.push("Disabled N2 CorrectionZone FVG/discount gate".into());
    } else if lower.contains("require fvg") || lower.contains("enable fvg") {
        draft.require_fvg_or_discount = true;
        if let Some(n) = draft.rule_nodes.iter_mut().find(|n| n.kind == RuleNodeKind::CorrectionZone) {
            n.enabled = true;
        }
        applied.push("Enabled N2 CorrectionZone FVG/discount gate".into());
    }

    if lower.contains("disable invalidation") || lower.contains("no invalidation") {
        if let Some(n) = draft.rule_nodes.iter_mut().find(|n| n.kind == RuleNodeKind::Invalidation) {
            n.enabled = false;
        }
        applied.push("Disabled N3 Original Creator invalidation reset".into());
    } else if lower.contains("enable invalidation") {
        if let Some(n) = draft.rule_nodes.iter_mut().find(|n| n.kind == RuleNodeKind::Invalidation) {
            n.enabled = true;
        }
        applied.push("Enabled N3 Original Creator invalidation reset".into());
    }

    if lower.contains("allow wick") || lower.contains("wick break") {
        draft.require_body_close = false;
        applied.push("Set require_body_close=false (research ablation only — warns against ICC-R03)".into());
        warnings.push("ICC-R03 deviation: allowing wick-only BOS violates canonical ICC body-close confirmation.".into());
    } else if lower.contains("body close") || lower.contains("reject wick") {
        draft.require_body_close = true;
        applied.push("Enforced require_body_close=true (ICC-R03)".into());
    }

    if let Some(tp1) = extract_number_after(&lower, &["tp1", "partial target", "first target"]) {
        if (0.5..=10.0).contains(&tp1) {
            if let Ok(d) = Decimal::try_from((tp1 * 100.0).round() / 100.0) {
                draft.tp1_rr = d;
                applied.push(format!("Set tp1_rr = {d}R"));
            }
        }
    }
    if let Some(tp2) = extract_number_after(&lower, &["tp2", "runner target", "final target"]) {
        if (1.0..=20.0).contains(&tp2) {
            if let Ok(d) = Decimal::try_from((tp2 * 100.0).round() / 100.0) {
                draft.tp2_rr = d;
                applied.push(format!("Set tp2_rr = {d}R"));
            }
        }
    }
    if let Some(risk) = extract_number_after(&lower, &["risk ", "risk="]) {
        if (0.1..=1.0).contains(&risk) {
            if let Ok(d) = Decimal::try_from((risk * 100.0).round() / 100.0) {
                draft.risk_pct_per_trade = d;
                applied.push(format!("Set risk_pct_per_trade = {d}%"));
            }
        } else if risk > 1.0 {
            warnings.push(format!(
                "Risk {risk}% clamped/ignored: ICC Sec 4.1 limits per-trade risk to <= 1.0%."
            ));
        }
    }
    if let Some(buf) = extract_number_after(&lower, &["stop buffer", "sl buffer", "buffer "]) {
        let ticks = (buf.round() as i64).clamp(1, 200);
        if let Some(n) = draft.rule_nodes.iter_mut().find(|n| n.kind == RuleNodeKind::RiskExit) {
            n.params.stop_buffer_ticks = Some(ticks);
        }
        applied.push(format!("Set N6 stop_buffer_ticks = {ticks}"));
    }
    if let Some(pct) = extract_number_after(&lower, &["partial ", "scale out "]) {
        let p = (pct.round() as u8).min(100);
        if let Some(n) = draft.rule_nodes.iter_mut().find(|n| n.kind == RuleNodeKind::RiskExit) {
            n.params.tp1_partial_pct = Some(p);
        }
        applied.push(format!("Set N6 tp1_partial_pct = {p}%"));
    }
    if lower.contains("no break-even") || lower.contains("no breakeven") || lower.contains("disable break-even") {
        if let Some(n) = draft.rule_nodes.iter_mut().find(|n| n.kind == RuleNodeKind::RiskExit) {
            n.params.move_sl_to_be = Some(false);
        }
        applied.push("Disabled N6 move_sl_to_be at TP1".into());
    }
    if lower.contains("30m indication") || lower.contains("m30 indication") {
        draft.indication_tf = Timeframe::M30;
        applied.push("Set indication_tf = M30".into());
    } else if lower.contains("1h indication") || lower.contains("h1 indication") {
        draft.indication_tf = Timeframe::H1;
        applied.push("Set indication_tf = H1".into());
    }
    if !applied.is_empty() {
        draft.version = format!("{}-draft", base.version.trim_end_matches("-draft"));
    } else if warnings.is_empty() {
        warnings.push(
            "No supported structured clauses matched (supported: tp1/tp2 R, risk %, stop buffer ticks, partial %, enable/disable session/fvg/invalidation/break-even, 30m/1h indication)."
                .into(),
        );
    }

    let ir_diff = diff_strategy_ir(base, &draft);
    let pine_v6_preview = compile_to_pine_v6(&draft);
    let pine_v6_indicator_preview = compile_to_pine_v6_indicator(&draft);

    NaturalLanguageIrDraft {
        prompt: prompt.to_string(),
        requires_operator_review: true,
        applied_mutations: applied,
        provenance_warnings: warnings,
        draft_ir: draft,
        ir_diff,
        pine_v6_preview,
        pine_v6_indicator_preview,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PineScriptPreset {
    pub id: String,
    pub title: String,
    pub short_title: String,
    pub filename: String,
    pub sha256: String,
    pub provenance: String,
    pub pine_version: u8,
    pub overlay: bool,
    pub source_code: String,
}

/// Loads all 7 checked-in Tony/Sin/`twalteur` TradingView Pine scripts from `strategies/pine/tony_suite/`
/// (falling back seamlessly to compile-time embedded sources when running inside a standalone `.dmg` bundle)
/// and computes each script's cryptographic SHA-256 digest.
pub fn load_tony_suite_presets(workspace_root: &std::path::Path) -> Vec<PineScriptPreset> {
    struct PresetDef {
        id: &'static str,
        title: &'static str,
        short_title: &'static str,
        filename: &'static str,
        provenance: &'static str,
        pine_version: u8,
        overlay: bool,
        embedded: &'static str,
    }

    const DEFINITIONS: &[PresetDef] = &[
        PresetDef {
            id: "TONY-S01-APEX-VFI",
            title: "Tony VFI [Apex Predator 3%]",
            short_title: "TONY APEX",
            filename: "tony_vfi_apex_predator.pine",
            provenance: "USER_VERBATIM_PINE",
            pine_version: 6,
            overlay: false,
            embedded: include_str!("../../../strategies/pine/tony_suite/tony_vfi_apex_predator.pine"),
        },
        PresetDef {
            id: "TONY-S02-MS-FIB-TOOLKIT",
            title: "Tony - Market Structure & Fibonacci Toolkit",
            short_title: "TONY MS FIB",
            filename: "tony_ms_fibonacci_toolkit.pine",
            provenance: "VESPER_CANONICAL_PINE_FROM_USER_SPEC",
            pine_version: 6,
            overlay: true,
            embedded: include_str!("../../../strategies/pine/tony_suite/tony_ms_fibonacci_toolkit.pine"),
        },
        PresetDef {
            id: "TONY-S03-SIN-NY-PLAN-GOLD",
            title: "Sin NY Trading Plan [Gold Standard]",
            short_title: "SIN PLAN GOLD",
            filename: "sin_ny_trading_plan_gold.pine",
            provenance: "VESPER_CANONICAL_PINE_FROM_USER_SPEC",
            pine_version: 5,
            overlay: true,
            embedded: include_str!("../../../strategies/pine/tony_suite/sin_ny_trading_plan_gold.pine"),
        },
        PresetDef {
            id: "TONY-S04-SIN-ICC-SNIPER",
            title: "Sin ICC Sniper Concepts",
            short_title: "SIN ICC SNIPER",
            filename: "sin_icc_sniper_concepts.pine",
            provenance: "VESPER_CANONICAL_PINE_FROM_USER_SPEC",
            pine_version: 6,
            overlay: true,
            embedded: include_str!("../../../strategies/pine/tony_suite/sin_icc_sniper_concepts.pine"),
        },
        PresetDef {
            id: "TONY-S05-SIN-CRYSTAL-BALL",
            title: "Sin - Market Structure Crystal Ball [V2.0 DYNAMIC]",
            short_title: "SIN CRYSTAL BALL",
            filename: "sin_ms_crystal_ball.pine",
            provenance: "VESPER_CANONICAL_PINE_FROM_USER_SPEC",
            pine_version: 6,
            overlay: true,
            embedded: include_str!("../../../strategies/pine/tony_suite/sin_ms_crystal_ball.pine"),
        },
        PresetDef {
            id: "TONY-S06-TURK-IMBALANCE",
            title: "Order Flow Imbalance Finder By Turk",
            short_title: "TURK OFI",
            filename: "turk_orderflow_imbalance.pine",
            provenance: "VESPER_CANONICAL_PINE_FROM_USER_SPEC",
            pine_version: 5,
            overlay: true,
            embedded: include_str!("../../../strategies/pine/tony_suite/turk_orderflow_imbalance.pine"),
        },
        PresetDef {
            id: "TONY-S07-SR-PRO-V6",
            title: "Support/Resistance Pro - Ultimate MTF V6 Sleek",
            short_title: "SR PRO V6",
            filename: "sr_pro_mtf_v6_sleek.pine",
            provenance: "VESPER_CANONICAL_PINE_FROM_USER_SPEC",
            pine_version: 6,
            overlay: true,
            embedded: include_str!("../../../strategies/pine/tony_suite/sr_pro_mtf_v6_sleek.pine"),
        },
    ];

    let suite_dir = workspace_root.join("strategies").join("pine").join("tony_suite");
    DEFINITIONS
        .iter()
        .map(|def| {
            let path = suite_dir.join(def.filename);
            let source_code = std::fs::read_to_string(&path)
                .ok()
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| def.embedded.to_string());
            let mut hasher = Sha256::new();
            hasher.update(source_code.as_bytes());
            let sha256 = hex::encode(hasher.finalize());
            PineScriptPreset {
                id: def.id.to_string(),
                title: def.title.to_string(),
                short_title: def.short_title.to_string(),
                filename: def.filename.to_string(),
                sha256,
                provenance: def.provenance.to_string(),
                pine_version: def.pine_version,
                overlay: def.overlay,
                source_code,
            }
        })
        .collect()
}

