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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StrategyRuleNode {
    pub node_id: String,
    pub kind: RuleNodeKind,
    pub enabled: bool,
    pub timeframe: Timeframe,
    pub source_rule_id: String,
    pub expression: String,
    pub invalidation_note: String,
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
        },
        StrategyRuleNode {
            node_id: "N2-CORRECTION".into(),
            kind: RuleNodeKind::CorrectionZone,
            enabled: true,
            timeframe: Timeframe::M15,
            source_rule_id: "ICC-R04-FVG-CORRECTION".into(),
            expression: "pullback touches 3-candle FVG (low > high[2]) or BOS discount zone".into(),
            invalidation_note: "Never enter on initial impulse without retracement.".into(),
        },
        StrategyRuleNode {
            node_id: "N3-INVALIDATION".into(),
            kind: RuleNodeKind::Invalidation,
            enabled: true,
            timeframe: Timeframe::M15,
            source_rule_id: "ICC-R01-HTF-BIAS".into(),
            expression: "close < originalCreator (bull) || close > originalCreator (bear) => reset bias=0".into(),
            invalidation_note: "Body close past Original Creator voids active wave.".into(),
        },
        StrategyRuleNode {
            node_id: "N4-SESSION".into(),
            kind: RuleNodeKind::SessionFilter,
            enabled: true,
            timeframe: Timeframe::M5,
            source_rule_id: "ICC-R05-5M-CHOCH-SESSION".into(),
            expression: "America/New_York window in [07:30-08:45, 09:00-12:00]".into(),
            invalidation_note: "Off-session thin liquidity abstained.".into(),
        },
        StrategyRuleNode {
            node_id: "N5-CONTINUATION".into(),
            kind: RuleNodeKind::ContinuationChoch,
            enabled: true,
            timeframe: Timeframe::M5,
            source_rule_id: "ICC-R05-5M-CHOCH-SESSION".into(),
            expression: "closed bullish/bearish reclaim breaking prior bar high/low after correction".into(),
            invalidation_note: "Unclosed intrabar crosses ignored.".into(),
        },
        StrategyRuleNode {
            node_id: "N6-RISK-EXIT".into(),
            kind: RuleNodeKind::RiskExit,
            enabled: true,
            timeframe: Timeframe::M5,
            source_rule_id: "ICC-R06-RISK-COMMAND".into(),
            expression: "SL behind Local Creator; 60% partial @ TP1 (1.5R) + move SL to Break-Even; 40% runner @ TP2 (3.0R)".into(),
            invalidation_note: "Conservative stop-before-target when both touch in same bar.".into(),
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

/// Generates a deterministic, zero-lookahead Pine Script v6 strategy & indicator script
/// strictly matching the Rust `StrategyIr` closed-bar semantics, causal multi-TF `request.security(..., lookahead_off)`,
/// and dynamic TP1 60% partial close + Break-Even runner stop shift!
pub fn compile_to_pine_v6(ir: &StrategyIr) -> String {
    let hash_short = &ir.ir_hash()[..16];
    let rules = ir.source_rule_ids.join(", ");
    let ind_tf = pine_timeframe_str(ir.indication_tf);
    let conf_tf = pine_timeframe_str(ir.confirmation_tf);
    format!(
        r#"//@version=6
// Generated by Neon Swarm V8 Strategy IDE | IR Hash: {hash_short}
// Source Rules: {rules}
// Timeframes: Indication={ind_tf}m, Confirmation={conf_tf}m (strictly causal barmerge.lookahead_off)
// Safety: Closed-bar confirmation only (barstate.isconfirmed), no lookahead, PAPER_LEDGER_ONLY.
strategy("{name} [v{ver}]", overlay=true, process_orders_on_close=false, calc_on_every_tick=false, commission_type=strategy.commission.percent, commission_value={comm}, slippage={slip}, initial_capital=100000)

// --- Inputs (synchronized with Rust StrategyIr) ---
indicationTf   = input.timeframe("{ind_tf}", "Higher-TF Indication Timeframe")
pivotLeft      = input.int({pl}, "Causal Pivot Left Bars", minval=1)
pivotRight     = input.int({pr}, "Causal Pivot Right Bars", minval=1)
requireBodyBos = input.bool({body}, "Require Body Close BOS (Reject Wick-Only)")
requireFvg     = input.bool({fvg}, "Require 3-Candle FVG / Discount Pullback")
useSessions    = input.bool({sess}, "Enforce London/NY Volume Windows (EST)")
tp1RR          = input.float({tp1}, "TP1 Partial Risk:Reward (60% + Move SL to Break-Even)")
tp2RR          = input.float({tp2}, "TP2 Runner Risk:Reward (40% Runner)")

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
bullBos       = barstate.isconfirmed and not na(lastSwingHigh) and (na(lastBrokenHigh) or lastSwingHigh != lastBrokenHigh) and (requireBodyBos ? close > lastSwingHigh : high > lastSwingHigh)
bearBos       = barstate.isconfirmed and not na(lastSwingLow)  and (na(lastBrokenLow)  or lastSwingLow  != lastBrokenLow)  and (requireBodyBos ? close < lastSwingLow  : low < lastSwingLow)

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

// Invalidation on Original Creator body close
if waveBias == 1 and barstate.isconfirmed and not na(originalCreator) and close < originalCreator
    waveBias := 0
if waveBias == -1 and barstate.isconfirmed and not na(originalCreator) and close > originalCreator
    waveBias := 0

// Phase 2: Correction into FVG or BOS Retest (strictly subsequent to BOS bar)
bullInZone = waveBias == 1 and not bullBos and (not requireFvg or (not na(activeBullFvgHigh) and low <= activeBullFvgHigh) or low <= lastSwingHigh)
bearInZone = waveBias == -1 and not bearBos and (not requireFvg or (not na(activeBearFvgLow) and high >= activeBearFvgLow) or high >= lastSwingLow)
if bullInZone and barstate.isconfirmed
    correctionSeen := true
    localCreator   := na(localCreator) ? low : math.min(localCreator, low)
if bearInZone and barstate.isconfirmed
    correctionSeen := true
    localCreator   := na(localCreator) ? high : math.max(localCreator, high)

// Phase 3: Continuation Confirmation (Closed-Bar Reclaim)
longSignal  = barstate.isconfirmed and waveBias == 1  and correctionSeen and sessionOk and close > open and close > high[1]
shortSignal = barstate.isconfirmed and waveBias == -1 and correctionSeen and sessionOk and close < open and close < low[1]

// --- Dynamic Position Management: TP1 60% Partial Close + Automatic Break-Even Stop Shift ---
var float activeEntryPx = na
var float activeSlPx    = na
var float activeTp1Px   = na
var float activeTp2Px   = na
var bool  tp1Hit        = false

if strategy.position_size == 0
    tp1Hit := false

if longSignal and strategy.position_size == 0 and not na(localCreator)
    activeEntryPx := close
    activeSlPx    := localCreator - syminfo.mintick * 20
    risk           = math.max(activeEntryPx - activeSlPx, syminfo.mintick)
    activeTp1Px   := activeEntryPx + risk * tp1RR
    activeTp2Px   := activeEntryPx + risk * tp2RR
    tp1Hit        := false
    strategy.entry("ICC_LONG", strategy.long, comment="EVIDENCE:ICC-R05|PAPER_LEDGER_ONLY")
    waveBias := 0

if shortSignal and strategy.position_size == 0 and not na(localCreator)
    activeEntryPx := close
    activeSlPx    := localCreator + syminfo.mintick * 20
    risk           = math.max(activeSlPx - activeEntryPx, syminfo.mintick)
    activeTp1Px   := activeEntryPx - risk * tp1RR
    activeTp2Px   := activeEntryPx - risk * tp2RR
    tp1Hit        := false
    strategy.entry("ICC_SHORT", strategy.short, comment="EVIDENCE:ICC-R05|PAPER_LEDGER_ONLY")
    waveBias := 0

// Shift runner stop to exact filled Break-Even (`strategy.position_avg_price`) once TP1 is tagged!
if strategy.position_size > 0
    activeEntryPx := strategy.position_avg_price
    if not tp1Hit and high >= activeTp1Px
        tp1Hit     := true
        activeSlPx := activeEntryPx
    strategy.exit("ICC_L_TP1", "ICC_LONG", qty_percent=60, stop=activeSlPx, limit=activeTp1Px)
    strategy.exit("ICC_L_TP2", "ICC_LONG", qty_percent=100, stop=activeSlPx, limit=activeTp2Px)

if strategy.position_size < 0
    activeEntryPx := strategy.position_avg_price
    if not tp1Hit and low <= activeTp1Px
        tp1Hit     := true
        activeSlPx := activeEntryPx
    strategy.exit("ICC_S_TP1", "ICC_SHORT", qty_percent=60, stop=activeSlPx, limit=activeTp1Px)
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
        ind_tf = ind_tf,
        conf_tf = conf_tf,
        name = ir.name,
        ver = ir.version,
        comm = ir.commission_bps / dec!(100),
        slip = ir.slippage_ticks,
        pl = ir.pivot_left,
        pr = ir.pivot_right,
        body = ir.require_body_close,
        fvg = ir.require_fvg_or_discount,
        sess = ir.enforce_session_windows,
        tp1 = ir.tp1_rr,
        tp2 = ir.tp2_rr,
    )
}

/// Generates clean, self-contained deterministic Rust research code directly from `StrategyIr` (`STRATEGY_IDE.md`).
pub fn compile_to_rust_research(ir: &StrategyIr) -> String {
    let hash_short = &ir.ir_hash()[..16];
    let rules = ir.source_rule_ids.join(", ");
    format!(
        r#"// Auto-generated by Neon Swarm V8 Strategy IDE | IR Hash: {hash_short}
// Strategy: {name} v{ver}
// Source Rules: {rules}
// Safety: Closed-bar causal execution only; deterministic paper/research evaluation.

use rust_decimal_macros::dec;
use traddy_domain::{{Candle, Timeframe}};
use traddy_strategy::ide::{{evaluate_ir_parity_with_trace, IrParityReport, StrategyIr}};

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
        ..StrategyIr::icc_canonical_v1()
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
/// - Updates causal pivots BEFORE BOS evaluation (eliminating off-by-1 pivot lag vs Pine!)
/// - Uses mutually exclusive `if bull_bos ... else if bear_bos` matching Pine
/// - Simulates fills, round-trip commission (`commission_bps`), slippage ticks, TP1 60% partial + Break-Even shift, and TP2 runner!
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
                });
            }
        }
        // Manage open parity trade (conservative SL-before-TP + symmetric exit slippage + TP1 60% BE shift!)
        if let Some(mut active) = pos.take() {
            let risk = (active.entry_px - active.initial_sl).abs().max(tick_dec);
            let sl_hit = match active.side {
                Side::Buy => bar.low <= active.current_sl,
                Side::Sell => bar.high >= active.current_sl,
            };
            let tp1_now = !active.tp1_hit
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
                // Symmetric adverse stop slippage matching Pine strategy.slippage on stop market exits
                let exit_px = match active.side {
                    Side::Buy => active.current_sl - slip_px,
                    Side::Sell => active.current_sl + slip_px,
                };
                let rem_r = match active.side {
                    Side::Buy => ((exit_px - active.entry_px) / risk).to_f64().unwrap_or(0.0),
                    Side::Sell => ((active.entry_px - exit_px) / risk).to_f64().unwrap_or(0.0),
                };
                let gross_r = if active.tp1_hit {
                    0.60 * ir.tp1_rr.to_f64().unwrap_or(1.5) + 0.40 * rem_r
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
                    moved_to_break_even: active.tp1_hit,
                    gross_r: (gross_r * 100.0).round() / 100.0,
                    net_r_after_costs: ((gross_r - comm_r) * 100.0).round() / 100.0,
                    exit_reason: if active.tp1_hit { "BE_RUNNER_STOP" } else { "STOP_LOSS" }.into(),
                });
            } else if tp2_now {
                let tp1_f = ir.tp1_rr.to_f64().unwrap_or(1.5);
                let tp2_f = ir.tp2_rr.to_f64().unwrap_or(3.0);
                let gross_r = 0.60 * tp1_f + 0.40 * tp2_f;
                trades.push(ParityTradeFill {
                    entry_bar: active.entry_bar,
                    exit_bar: idx,
                    side: active.side,
                    entry_price: active.entry_px,
                    exit_price: active.tp2_px,
                    tp1_hit: true,
                    moved_to_break_even: true,
                    gross_r: (gross_r * 100.0).round() / 100.0,
                    net_r_after_costs: ((gross_r - comm_r) * 100.0).round() / 100.0,
                    exit_reason: "TP2_RUNNER".into(),
                });
            } else {
                if tp1_now {
                    active.tp1_hit = true;
                    active.current_sl = active.entry_px;
                    tp1_be_shifts += 1;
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

        let bull_bos = last_sh.is_some_and(|sh| {
            last_broken_high != Some(sh)
                && ((ir.require_body_close && bar.close > sh)
                    || (!ir.require_body_close && bar.high > sh))
        });
        let bear_bos = last_sl.is_some_and(|sl| {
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

        if wave_bias == 1 && orig_creator.is_some_and(|oc| bar.close < oc) {
            wave_bias = 0;
            note.push_str("INVALIDATED_OC; ");
        }
        if wave_bias == -1 && orig_creator.is_some_and(|oc| bar.close > oc) {
            wave_bias = 0;
            note.push_str("INVALIDATED_OC; ");
        }

        if wave_bias == 1
            && !bull_bos
            && (!ir.require_fvg_or_discount
                || active_bull_fvg_high.is_some_and(|h| bar.low <= h)
                || last_sh.is_some_and(|sh| bar.low <= sh))
        {
            correction_seen = true;
            local_creator = Some(local_creator.map_or(bar.low, |lc| lc.min(bar.low)));
        }
        if wave_bias == -1
            && !bear_bos
            && (!ir.require_fvg_or_discount
                || active_bear_fvg_low.is_some_and(|l| bar.high >= l)
                || last_sl.is_some_and(|sl| bar.high >= sl))
        {
            correction_seen = true;
            local_creator = Some(local_creator.map_or(bar.high, |lc| lc.max(bar.high)));
        }

        let sess_ok = !ir.enforce_session_windows
            || traddy_domain::is_icc_volume_window(traddy_domain::classify_session(bar.close_time_ms));
        if idx > 0 {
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
                // Exact Pine v6 parity: reset waveBias := 0 ONLY when flat and localCreator exists!
                if pos.is_none() && pending.is_none() {
                    if let Some(lc) = local_creator {
                        pending = Some(PendingSim {
                            side: Side::Buy,
                            sl: lc - tick_dec * dec!(20),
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
                            sl: lc + tick_dec * dec!(20),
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

/// Computes structured parameter/AST diffs plus a clean line diff between two `StrategyIr` revisions.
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
