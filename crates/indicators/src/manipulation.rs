//! Native strictly-causal Rust Manipulation, Clean-Room Dual-Tier SMC, Ghost Liquidity,
//! Tony Market Structure & Fibonacci Toolkit, FVG Fill-% Quality, Turk Order-Flow Imbalance,
//! and Support/Resistance Pro V6 Engines.
//!
//! License hygiene: clean-room MIT-licensed algorithms only (zero restricted non-commercial code);
//! `TurkImbalanceBox` implements Tony Walteur (`© twalteur`, MPL-2.0) body/wick imbalance math.

use crate::{
    candle_ohlcv, filter_causal_closed, sanitize_f64, CausalSwingDetector, IncrementalAtr,
    IncrementalEma, IncrementalSma, IncrementalVwap, IncrementalWilderRsi, SwingKind,
};
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use traddy_domain::{
    classify_sin_sessions_et, instrument_pip_size, Candle, GhostSessionKind, Side, SniperKillZone,
    Timeframe,
};

const MAX_ACTIVE_ORDER_BLOCKS: usize = 12;
const MAX_ACTIVE_BREAKER_BLOCKS: usize = 12;
const MAX_ACTIVE_MANIPULATION_ZONES: usize = 12;
const MAX_RETAINED_POOLS: usize = 24;
const MAX_RETAINED_GHOST_LINES: usize = 24;
const MAX_RETAINED_FVGS: usize = 24;
const MAX_TURK_IMBALANCES: usize = 50;
const MAX_SR_PIVOTS: usize = 100;
const MAX_SR_ZONES: usize = 20;
const MAX_STRUCTURE_BREAKS: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StructureTier {
    Internal,
    Swing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StructureBreakKind {
    Bos,
    Choch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StructureBreakEvent {
    pub tier: StructureTier,
    pub kind: StructureBreakKind,
    pub direction: Side,
    pub level_price: f64,
    pub pivot_bar_idx: usize,
    pub pivot_time_ms: i64,
    pub broken_bar_idx: usize,
    pub broken_at_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StrongWeakKind {
    StrongHigh,
    WeakHigh,
    StrongLow,
    WeakLow,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrongWeakLevel {
    pub kind: StrongWeakKind,
    pub price: f64,
    pub bar_idx: usize,
    pub time_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PriceZoneClassification {
    Premium,
    Equilibrium,
    Discount,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PremiumDiscountZones {
    pub range_low: f64,
    pub range_high: f64,
    pub premium_zone: (f64, f64),
    pub equilibrium_zone: (f64, f64),
    pub discount_zone: (f64, f64),
    pub current_pct: f64,
    pub classification: PriceZoneClassification,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ZoneStatus {
    Active,
    Mitigated,
    Invalidated,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmcOrderBlock {
    pub id: String,
    pub tier: StructureTier,
    pub direction: Side,
    pub formed_bar_idx: usize,
    pub formed_at_ms: i64,
    pub confirmed_at_ms: i64,
    pub zone_low: f64,
    pub zone_high: f64,
    pub status: ZoneStatus,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BreakerBlock {
    pub id: String,
    pub direction: Side,
    pub formed_bar_idx: usize,
    pub formed_at_ms: i64,
    pub flipped_bar_idx: usize,
    pub flipped_at_ms: i64,
    pub zone_low: f64,
    pub zone_high: f64,
    pub status: ZoneStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LiquidityPoolKind {
    Eqh,
    Eql,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LiquidityPoolStatus {
    Unswept,
    Swept,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiquidityPool {
    pub id: String,
    pub kind: LiquidityPoolKind,
    pub price: f64,
    pub tolerance: f64,
    pub formed_bar_idx: usize,
    pub formed_at_ms: i64,
    pub confirmed_at_ms: i64,
    pub touch_count: u32,
    pub status: LiquidityPoolStatus,
    pub swept_bar_idx: Option<usize>,
    pub swept_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GhostLineSide {
    High,
    Low,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GhostLiquidityLine {
    pub id: String,
    pub session: GhostSessionKind,
    pub side: GhostLineSide,
    pub trading_day_key: i32,
    pub price: f64,
    pub start_bar_idx: usize,
    pub start_time_ms: i64,
    pub emitted_at_ms: i64,
    pub end_bar_idx: usize,
    pub end_time_ms: i64,
    pub swept: bool,
    pub swept_bar_idx: Option<usize>,
    pub swept_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ManipulationZoneKind {
    BullishJudasSweep,
    BearishJudasSweep,
    StopHuntReversal,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManipulationZone {
    pub id: String,
    pub kind: ManipulationZoneKind,
    pub direction: Side,
    pub formed_bar_idx: usize,
    pub formed_at_ms: i64,
    pub confirmed_at_ms: i64,
    pub zone_low: f64,
    pub zone_high: f64,
    pub swept_pool_price: f64,
    pub initial_score: u8,
    pub has_displacement_fvg: bool,
    pub has_choch_reclaim: bool,
    pub in_killzone: bool,
    pub status: ZoneStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InducementWarningKind {
    MidRangeNoTradeZone,
    UnconfirmedWickTrap,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InducementWarning {
    pub kind: InducementWarningKind,
    pub code: String,
    pub bar_idx: usize,
    pub observed_at_ms: i64,
    pub price: f64,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FibGridLevel {
    pub ratio_pct: f64,
    pub price: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FvgGoldenZoneOverlap {
    pub fvg_id: String,
    pub direction: Side,
    pub overlap_low: f64,
    pub overlap_high: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoldenFibSnapshot {
    pub valid: bool,
    pub direction: Side,
    pub anchor_low: f64,
    pub anchor_high: f64,
    pub range_pips: f64,
    pub fib_levels: Vec<FibGridLevel>,
    pub golden_zone: (f64, f64),
    pub auto_ote: (f64, f64),
    pub fvg_gz_overlaps: Vec<FvgGoldenZoneOverlap>,
    pub golden_zone_touched: bool,
    pub trend_score_pct: u8,
}

impl Default for GoldenFibSnapshot {
    fn default() -> Self {
        Self {
            valid: false,
            direction: Side::Buy,
            anchor_low: 0.0,
            anchor_high: 0.0,
            range_pips: 0.0,
            fib_levels: Vec::new(),
            golden_zone: (0.0, 0.0),
            auto_ote: (0.0, 0.0),
            fvg_gz_overlaps: Vec::new(),
            golden_zone_touched: false,
            trend_score_pct: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FvgFillState {
    Fresh,
    Partial,
    EffectivelyFilled,
    Filled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FvgQualityBox {
    pub id: String,
    pub direction: Side,
    pub formed_bar_idx: usize,
    pub formed_at_ms: i64,
    pub zone_low: f64,
    pub zone_high: f64,
    pub fill_pct: f64,
    pub touch_count: u32,
    pub quality_score: u8,
    pub state: FvgFillState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TurkImbalanceBox {
    pub id: String,
    pub direction: Side,
    pub formed_bar_idx: usize,
    pub formed_at_ms: i64,
    pub zone_low: f64,
    pub zone_high: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SrProClusterZone {
    pub center_price: f64,
    pub zone_low: f64,
    pub zone_high: f64,
    pub strength: u32,
    pub oldest_bar_idx: usize,
    pub is_support: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SessionLevelsSnapshot {
    pub pdh: Option<f64>,
    pub pdl: Option<f64>,
    pub pwh: Option<f64>,
    pub pwl: Option<f64>,
    pub asia_high: Option<f64>,
    pub asia_low: Option<f64>,
    pub asia_mid: Option<f64>,
    pub london_high: Option<f64>,
    pub london_low: Option<f64>,
    pub london_mid: Option<f64>,
    pub ny_high: Option<f64>,
    pub ny_low: Option<f64>,
    pub ny_mid: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct OverlayLineSeries {
    pub ema50: Vec<Option<f64>>,
    pub ema100: Vec<Option<f64>>,
    pub ema200: Vec<Option<f64>>,
    pub zlma15: Vec<Option<f64>>,
    pub daily_vwap: Vec<Option<f64>>,
    pub session_levels: SessionLevelsSnapshot,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManipulationToolkitReport {
    pub symbol: String,
    pub timeframe: Timeframe,
    pub latest_close_time_ms: Option<i64>,
    pub internal_trend: Option<Side>,
    pub swing_trend: Option<Side>,
    pub structure_breaks: Vec<StructureBreakEvent>,
    pub strong_weak_levels: Vec<StrongWeakLevel>,
    pub premium_discount: Option<PremiumDiscountZones>,
    pub order_blocks: Vec<SmcOrderBlock>,
    pub breaker_blocks: Vec<BreakerBlock>,
    pub liquidity_pools: Vec<LiquidityPool>,
    pub ghost_liquidity_lines: Vec<GhostLiquidityLine>,
    pub manipulation_zones: Vec<ManipulationZone>,
    pub inducement_warnings: Vec<InducementWarning>,
    pub golden_fib: GoldenFibSnapshot,
    pub fvg_boxes: Vec<FvgQualityBox>,
    pub turk_imbalances: Vec<TurkImbalanceBox>,
    pub sr_pro_zones: Vec<SrProClusterZone>,
    pub range_284_high: Option<f64>,
    pub range_284_low: Option<f64>,
    pub mtf_ema_20_50_bull: [Option<bool>; 4],
    pub overlays: OverlayLineSeries,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ManipulationAndStructureEngine;

impl ManipulationAndStructureEngine {
    pub fn evaluate(
        ltf_bars: &[Candle],
        h1_bars: &[Candle],
        h4_bars: &[Candle],
        d1_bars: &[Candle],
    ) -> ManipulationToolkitReport {
        evaluate_manipulation_and_toolkit(ltf_bars, h1_bars, h4_bars, d1_bars)
    }

    pub fn evaluate_as_of(
        ltf_bars: &[Candle],
        h1_bars: &[Candle],
        h4_bars: &[Candle],
        d1_bars: &[Candle],
        as_of_ms: i64,
    ) -> ManipulationToolkitReport {
        evaluate_manipulation_and_toolkit_as_of(ltf_bars, h1_bars, h4_bars, d1_bars, as_of_ms)
    }
}

#[derive(Debug, Clone, Copy)]
struct PivotAnchor {
    price: f64,
    bar_idx: usize,
    time_ms: i64,
    broken: bool,
    swept: bool,
}

#[derive(Debug, Clone, Default)]
struct TierStructureTracker {
    last_high: Option<PivotAnchor>,
    prev_high: Option<PivotAnchor>,
    last_low: Option<PivotAnchor>,
    prev_low: Option<PivotAnchor>,
    trend: Option<Side>,
}

impl TierStructureTracker {
    fn on_pivot_high(&mut self, price: f64, bar_idx: usize, time_ms: i64) {
        self.prev_high = self.last_high;
        self.last_high = Some(PivotAnchor {
            price,
            bar_idx,
            time_ms,
            broken: false,
            swept: false,
        });
    }

    fn on_pivot_low(&mut self, price: f64, bar_idx: usize, time_ms: i64) {
        self.prev_low = self.last_low;
        self.last_low = Some(PivotAnchor {
            price,
            bar_idx,
            time_ms,
            broken: false,
            swept: false,
        });
    }

    fn check_breaks(
        &mut self,
        tier: StructureTier,
        close: f64,
        bar_idx: usize,
        close_time_ms: i64,
    ) -> Option<StructureBreakEvent> {
        if let Some(mut hi) = self.last_high {
            if !hi.broken && close > hi.price {
                hi.broken = true;
                self.last_high = Some(hi);
                let kind = match self.trend {
                    Some(Side::Sell) => StructureBreakKind::Choch,
                    _ => StructureBreakKind::Bos,
                };
                self.trend = Some(Side::Buy);
                return Some(StructureBreakEvent {
                    tier,
                    kind,
                    direction: Side::Buy,
                    level_price: hi.price,
                    pivot_bar_idx: hi.bar_idx,
                    pivot_time_ms: hi.time_ms,
                    broken_bar_idx: bar_idx,
                    broken_at_ms: close_time_ms,
                });
            }
        }
        if let Some(mut lo) = self.last_low {
            if !lo.broken && close < lo.price {
                lo.broken = true;
                self.last_low = Some(lo);
                let kind = match self.trend {
                    Some(Side::Buy) => StructureBreakKind::Choch,
                    _ => StructureBreakKind::Bos,
                };
                self.trend = Some(Side::Sell);
                return Some(StructureBreakEvent {
                    tier,
                    kind,
                    direction: Side::Sell,
                    level_price: lo.price,
                    pivot_bar_idx: lo.bar_idx,
                    pivot_time_ms: lo.time_ms,
                    broken_bar_idx: bar_idx,
                    broken_at_ms: close_time_ms,
                });
            }
        }
        None
    }
}

#[derive(Debug, Clone)]
struct DevelopingGhostSession {
    session: GhostSessionKind,
    trading_day_key: i32,
    high: f64,
    low: f64,
    start_bar_idx: usize,
    start_time_ms: i64,
    last_close_ms: i64,
}

#[derive(Debug, Clone)]
struct InternalFvgRecord {
    id: String,
    direction: Side,
    formed_bar_idx: usize,
    formed_at_ms: i64,
    zone_low: f64,
    zone_high: f64,
    fill_pct: f64,
    touch_count: u32,
    close_invalidated: bool,
}

fn compute_fvg_state(fill_pct: f64) -> FvgFillState {
    if fill_pct <= 0.0 {
        FvgFillState::Fresh
    } else if fill_pct < 90.0 {
        FvgFillState::Partial
    } else if fill_pct < 100.0 {
        FvgFillState::EffectivelyFilled
    } else {
        FvgFillState::Filled
    }
}

fn compute_fvg_quality_score(
    rec: &InternalFvgRecord,
    current_bar_idx: usize,
    atr14: f64,
    pip_size: f64,
) -> u8 {
    if rec.zone_high <= rec.zone_low || rec.fill_pct >= 100.0 {
        return 0;
    }
    let denom = atr14.max(pip_size).max(1e-9);
    let size_score = (((rec.zone_high - rec.zone_low) / denom) * 20.0).min(30.0);
    let fresh_score = 30.0 * (1.0 - (rec.fill_pct / 100.0).clamp(0.0, 1.0));
    let touch_score = match rec.touch_count {
        0 => 20.0,
        1 => 14.0,
        2 => 8.0,
        _ => 3.0,
    };
    let age_bars = current_bar_idx.saturating_sub(rec.formed_bar_idx);
    let age_score = (20.0 * (1.0 - (age_bars as f64) / 120.0)).max(0.0);
    sanitize_f64(size_score + fresh_score + touch_score + age_score)
        .round()
        .clamp(0.0, 100.0) as u8
}

/// Evaluates causal `EMA(20) > EMA(50)` stack state on a closed HTF slice (`None` if empty or equal).
fn eval_ema_20_50_bull(bars: &[&Candle]) -> Option<bool> {
    if bars.is_empty() {
        return None;
    }
    let mut e20 = IncrementalEma::new(20);
    let mut e50 = IncrementalEma::new(50);
    for b in bars {
        let (_, _, _, c, _) = candle_ohlcv(b);
        let _ = e20.update(c);
        let _ = e50.update(c);
    }
    match (e20.latest_any_warmup(), e50.latest_any_warmup()) {
        (Some(a), Some(b)) if (a - b).abs() > 1e-12 => Some(a > b),
        _ => None,
    }
}

/// Evaluates causal `close > EMA(50)` direction (`1.0`, `-1.0`, or `0.0`) on a closed HTF slice.
fn eval_htf_close_vs_ema50(bars: &[&Candle]) -> f64 {
    let Some(last) = bars.last() else {
        return 0.0;
    };
    let mut e50 = IncrementalEma::new(50);
    for b in bars {
        let (_, _, _, c, _) = candle_ohlcv(b);
        let _ = e50.update(c);
    }
    let (_, _, _, last_c, _) = candle_ohlcv(last);
    match e50.latest_any_warmup() {
        Some(e) if last_c > e + 1e-12 => 1.0,
        Some(e) if last_c < e - 1e-12 => -1.0,
        _ => 0.0,
    }
}

fn bound_active_zones<T, F>(items: &mut Vec<T>, max_active: usize, mut is_active: F)
where
    F: FnMut(&T) -> bool,
{
    let mut active_indices: Vec<usize> = items
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| if is_active(item) { Some(idx) } else { None })
        .collect();
    while active_indices.len() > max_active {
        let drop_idx = active_indices.remove(0);
        items.remove(drop_idx);
        for idx in &mut active_indices {
            if *idx > drop_idx {
                *idx -= 1;
            }
        }
    }
    let hard_cap = max_active.saturating_mul(2).max(16);
    if items.len() > hard_cap {
        let excess = items.len() - hard_cap;
        items.drain(0..excess);
    }
}

pub fn evaluate_manipulation_and_toolkit(
    ltf_bars: &[Candle],
    h1_bars: &[Candle],
    h4_bars: &[Candle],
    d1_bars: &[Candle],
) -> ManipulationToolkitReport {
    evaluate_manipulation_and_toolkit_as_of(ltf_bars, h1_bars, h4_bars, d1_bars, i64::MAX)
}

pub fn evaluate_manipulation_and_toolkit_as_of(
    ltf_bars: &[Candle],
    h1_bars: &[Candle],
    h4_bars: &[Candle],
    d1_bars: &[Candle],
    as_of_ms: i64,
) -> ManipulationToolkitReport {
    let causal_ltf = filter_causal_closed(ltf_bars, as_of_ms);
    let symbol = causal_ltf
        .first()
        .map(|b| b.symbol.clone())
        .or_else(|| ltf_bars.first().map(|b| b.symbol.clone()))
        .unwrap_or_default();
    let timeframe = causal_ltf
        .first()
        .map(|b| b.timeframe)
        .or_else(|| ltf_bars.first().map(|b| b.timeframe))
        .unwrap_or(Timeframe::M5);

    if causal_ltf.is_empty() {
        return ManipulationToolkitReport {
            symbol,
            timeframe,
            latest_close_time_ms: None,
            internal_trend: None,
            swing_trend: None,
            structure_breaks: Vec::new(),
            strong_weak_levels: Vec::new(),
            premium_discount: None,
            order_blocks: Vec::new(),
            breaker_blocks: Vec::new(),
            liquidity_pools: Vec::new(),
            ghost_liquidity_lines: Vec::new(),
            manipulation_zones: Vec::new(),
            inducement_warnings: Vec::new(),
            golden_fib: GoldenFibSnapshot::default(),
            fvg_boxes: Vec::new(),
            turk_imbalances: Vec::new(),
            sr_pro_zones: Vec::new(),
            range_284_high: None,
            range_284_low: None,
            mtf_ema_20_50_bull: [None, None, None, None],
            overlays: OverlayLineSeries::default(),
        };
    }

    let latest_close_ms = causal_ltf
        .last()
        .map_or(as_of_ms, |b| b.close_time_ms.min(as_of_ms));
    let causal_h1 = filter_causal_closed(h1_bars, latest_close_ms);
    let causal_h4 = filter_causal_closed(h4_bars, latest_close_ms);
    let causal_d1 = filter_causal_closed(d1_bars, latest_close_ms);

    let pip_size = instrument_pip_size(&symbol)
        .to_f64()
        .unwrap_or(0.01)
        .max(1e-6);

    let n = causal_ltf.len();
    let mut ohlcv_vec: Vec<(f64, f64, f64, f64, f64)> = Vec::with_capacity(n);
    for b in &causal_ltf {
        ohlcv_vec.push(candle_ohlcv(b));
    }

    // Incremental indicator primitives reused from crates/indicators/src/lib.rs
    let mut ema20_calc = IncrementalEma::new(20);
    let mut ema50_calc = IncrementalEma::new(50);
    let mut ema100_calc = IncrementalEma::new(100);
    let mut ema200_calc = IncrementalEma::new(200);
    let mut zlma_inner = IncrementalEma::new(15);
    let mut zlma_outer = IncrementalEma::new(15);
    let mut daily_vwap_calc = IncrementalVwap::default();
    let mut atr14_calc = IncrementalAtr::new(14);
    let mut atr200_calc = IncrementalAtr::new(200);
    let mut vol_sma20_calc = IncrementalSma::new(20);
    let mut rsi14_calc = IncrementalWilderRsi::new(14);

    let mut swing3_det = CausalSwingDetector::new(3, 3);
    let mut swing5_det = CausalSwingDetector::new(5, 5);
    let mut swing10_det = CausalSwingDetector::new(10, 10);
    let mut swing50_det = CausalSwingDetector::new(50, 50);

    let mut internal_ms = TierStructureTracker::default();
    let mut swing_ms = TierStructureTracker::default();
    let mut structure_breaks: Vec<StructureBreakEvent> = Vec::new();

    let mut order_blocks: Vec<SmcOrderBlock> = Vec::new();
    let mut breaker_blocks: Vec<BreakerBlock> = Vec::new();
    let mut ob_seq: u64 = 0;
    let mut brk_seq: u64 = 0;

    // 3/3 Pivot memory & EQH/EQL Liquidity Pools
    let mut prior_3_highs: Vec<(usize, i64, f64)> = Vec::new();
    let mut prior_3_lows: Vec<(usize, i64, f64)> = Vec::new();
    let mut liquidity_pools: Vec<LiquidityPool> = Vec::new();
    let mut pool_seq: u64 = 0;

    // Asia & London Ghost Liquidity Lines
    let mut dev_ghost: Option<DevelopingGhostSession> = None;
    let mut ghost_lines: Vec<GhostLiquidityLine> = Vec::new();
    let mut ghost_seq: u64 = 0;

    // Manipulation Zones
    let mut manipulation_zones: Vec<ManipulationZone> = Vec::new();
    let mut manip_seq: u64 = 0;

    // FVG Fill-% Quality & Golden Zone Fibonacci state
    let mut fvg_records: Vec<InternalFvgRecord> = Vec::new();
    let mut fvg_seq: u64 = 0;

    let mut fib_trend: Side = Side::Buy;
    let mut fib_anchor_low: Option<(usize, f64)> = None;
    let mut fib_anchor_high: Option<(usize, f64)> = None;
    let mut fib_dev_high: Option<f64> = None;
    let mut fib_dev_low: Option<f64> = None;
    let mut fib_invalid = false;
    let mut fib_gz_touched = false;

    // Turk Order-Flow Imbalances (max 50 active unpierced)
    let mut turk_imbalances: Vec<TurkImbalanceBox> = Vec::new();
    let mut turk_seq: u64 = 0;

    // S/R Pro 10/10 pivots (max 100 newest first)
    let mut sr_pivots: VecDeque<(f64, usize)> = VecDeque::with_capacity(MAX_SR_PIVOTS + 2);

    // Causal 17:00 ET PDH/PDL, PWH/PWL & Toolkit Session H/L/Mid
    let first_open_snap = classify_sin_sessions_et(causal_ltf[0].open_time_ms);
    let mut cur_day_key = first_open_snap.ny_trading_day_key;
    let mut cur_week_key = (cur_day_key + 3).div_euclid(7);
    let mut cur_day_high: Option<f64> = None;
    let mut cur_day_low: Option<f64> = None;
    let mut cur_week_high: Option<f64> = None;
    let mut cur_week_low: Option<f64> = None;
    let mut pdh: Option<f64> = None;
    let mut pdl: Option<f64> = None;
    let mut pwh: Option<f64> = None;
    let mut pwl: Option<f64> = None;

    // Seed PDH/PDL from closed D1 bars strictly preceding the first LTF trading day if available
    for d_bar in &causal_d1 {
        let d_snap = classify_sin_sessions_et(d_bar.open_time_ms);
        if d_snap.ny_trading_day_key < cur_day_key {
            let (_, dh, dl, _, _) = candle_ohlcv(d_bar);
            pdh = Some(dh);
            pdl = Some(dl);
        }
    }

    let mut prev_in_asia = false;
    let mut prev_in_ldn = false;
    let mut prev_in_ny = false;
    let mut asia_hl: Option<(f64, f64)> = None;
    let mut ldn_hl: Option<(f64, f64)> = None;
    let mut ny_hl: Option<(f64, f64)> = None;

    let mut ema50_series = Vec::with_capacity(n);
    let mut ema100_series = Vec::with_capacity(n);
    let mut ema200_series = Vec::with_capacity(n);
    let mut zlma15_series = Vec::with_capacity(n);
    let mut daily_vwap_series = Vec::with_capacity(n);

    let mut latest_rsi14 = 50.0;
    let mut latest_ema20 = None;
    let mut latest_ema50_any = None;

    for i in 0..n {
        let bar = causal_ltf[i];
        let (open, high, low, close, vol) = ohlcv_vec[i];
        let snap = classify_sin_sessions_et(bar.open_time_ms);

        // 1. Trading-day (17:00 ET) & weekly rollover for PDH/PDL, PWH/PWL, and Daily VWAP
        if snap.ny_trading_day_key != cur_day_key {
            if let (Some(dh), Some(dl)) = (cur_day_high, cur_day_low) {
                pdh = Some(dh);
                pdl = Some(dl);
            }
            cur_day_key = snap.ny_trading_day_key;
            cur_day_high = None;
            cur_day_low = None;
            daily_vwap_calc.reset();

            let next_week_key = (cur_day_key + 3).div_euclid(7);
            if next_week_key != cur_week_key {
                if let (Some(wh), Some(wl)) = (cur_week_high, cur_week_low) {
                    pwh = Some(wh);
                    pwl = Some(wl);
                }
                cur_week_key = next_week_key;
                cur_week_high = None;
                cur_week_low = None;
            }
        }
        cur_day_high = Some(cur_day_high.map_or(high, |h| h.max(high)));
        cur_day_low = Some(cur_day_low.map_or(low, |l| l.min(low)));
        cur_week_high = Some(cur_week_high.map_or(high, |h| h.max(high)));
        cur_week_low = Some(cur_week_low.map_or(low, |l| l.min(low)));

        // Toolkit full session H/L/Mid (Asia 18:00-03:00, London 03:00-12:00, NY 08:00-17:00 ET)
        let in_asia = snap.is_in_toolkit_asia();
        if in_asia {
            asia_hl = Some(match (prev_in_asia, asia_hl) {
                (true, Some((ah, al))) => (ah.max(high), al.min(low)),
                _ => (high, low),
            });
        }
        prev_in_asia = in_asia;

        let in_ldn = snap.is_in_toolkit_london();
        if in_ldn {
            ldn_hl = Some(match (prev_in_ldn, ldn_hl) {
                (true, Some((lh, ll))) => (lh.max(high), ll.min(low)),
                _ => (high, low),
            });
        }
        prev_in_ldn = in_ldn;

        let in_ny = snap.is_in_toolkit_new_york();
        if in_ny {
            ny_hl = Some(match (prev_in_ny, ny_hl) {
                (true, Some((nh, nl))) => (nh.max(high), nl.min(low)),
                _ => (high, low),
            });
        }
        prev_in_ny = in_ny;

        // 2. Overlays & incremental volatility/momentum updates
        let _ = ema20_calc.update(close);
        latest_ema20 = ema20_calc.latest_any_warmup();
        ema50_series.push(ema50_calc.update(close).map(sanitize_f64));
        latest_ema50_any = ema50_calc.latest_any_warmup();
        ema100_series.push(ema100_calc.update(close).map(sanitize_f64));
        ema200_series.push(ema200_calc.update(close).map(sanitize_f64));

        let _ = zlma_inner.update(close);
        let inner15 = zlma_inner.latest_any_warmup().unwrap_or(close);
        let de_lagged = sanitize_f64(2.0 * close - inner15);
        zlma15_series.push(zlma_outer.update(de_lagged).map(sanitize_f64));

        daily_vwap_series.push(daily_vwap_calc.update(bar).map(sanitize_f64));

        let _ = atr14_calc.update(bar);
        let _ = atr200_calc.update(bar);
        let atr14 = atr14_calc.latest_or_warmup().unwrap_or(0.0);
        let atr200 = atr200_calc.latest_or_warmup().unwrap_or(atr14);

        let _ = vol_sma20_calc.update(vol);
        let vol_mean20 = vol_sma20_calc.latest_any_warmup().unwrap_or(vol);
        if let Some(r) = rsi14_calc.update(close) {
            latest_rsi14 = r;
        }

        // 3. Ghost Liquidity Sessions (Asia 18:00-02:00 ET & London 03:00-08:00 ET)
        // Emit completed ghost session lines before checking current bar sweeps!
        let emit_completed_ghost = match (&dev_ghost, snap.ghost_session) {
            (Some(active), Some(cur_s)) => {
                active.session != cur_s || active.trading_day_key != snap.ny_trading_day_key
            }
            (Some(_), None) => true,
            (None, _) => false,
        };
        if emit_completed_ghost {
            if let Some(done) = dev_ghost.take() {
                ghost_seq += 1;
                ghost_lines.push(GhostLiquidityLine {
                    id: format!("GHOST-{:?}-H-{}", done.session, ghost_seq),
                    session: done.session,
                    side: GhostLineSide::High,
                    trading_day_key: done.trading_day_key,
                    price: done.high,
                    start_bar_idx: done.start_bar_idx,
                    start_time_ms: done.start_time_ms,
                    emitted_at_ms: done.last_close_ms,
                    end_bar_idx: i,
                    end_time_ms: bar.close_time_ms,
                    swept: false,
                    swept_bar_idx: None,
                    swept_at_ms: None,
                });
                ghost_lines.push(GhostLiquidityLine {
                    id: format!("GHOST-{:?}-L-{}", done.session, ghost_seq),
                    session: done.session,
                    side: GhostLineSide::Low,
                    trading_day_key: done.trading_day_key,
                    price: done.low,
                    start_bar_idx: done.start_bar_idx,
                    start_time_ms: done.start_time_ms,
                    emitted_at_ms: done.last_close_ms,
                    end_bar_idx: i,
                    end_time_ms: bar.close_time_ms,
                    swept: false,
                    swept_bar_idx: None,
                    swept_at_ms: None,
                });
                if ghost_lines.len() > MAX_RETAINED_GHOST_LINES {
                    let excess = ghost_lines.len() - MAX_RETAINED_GHOST_LINES;
                    ghost_lines.drain(0..excess);
                }
            }
        }
        if let Some(cur_s) = snap.ghost_session {
            match &mut dev_ghost {
                Some(active) => {
                    active.high = active.high.max(high);
                    active.low = active.low.min(low);
                    active.last_close_ms = bar.close_time_ms;
                }
                None => {
                    dev_ghost = Some(DevelopingGhostSession {
                        session: cur_s,
                        trading_day_key: snap.ny_trading_day_key,
                        high,
                        low,
                        start_bar_idx: i,
                        start_time_ms: bar.open_time_ms,
                        last_close_ms: bar.close_time_ms,
                    });
                }
            }
        }

        // 4. Detect Liquidity Sweeps across Unswept EQH/EQL Pools, Unswept Ghost Lines, PDH/PDL, and Unbroken 5/5 Pivots
        let mut bear_sweep_target: Option<(f64, bool)> = None; // (pool_price, is_major_pool)
        let mut bull_sweep_target: Option<(f64, bool)> = None;

        for pool in &mut liquidity_pools {
            if pool.status == LiquidityPoolStatus::Unswept {
                match pool.kind {
                    LiquidityPoolKind::Eqh if high > pool.price => {
                        pool.status = LiquidityPoolStatus::Swept;
                        pool.swept_bar_idx = Some(i);
                        pool.swept_at_ms = Some(bar.close_time_ms);
                        if close <= pool.price {
                            bear_sweep_target = Some((pool.price, true));
                        }
                    }
                    LiquidityPoolKind::Eql if low < pool.price => {
                        pool.status = LiquidityPoolStatus::Swept;
                        pool.swept_bar_idx = Some(i);
                        pool.swept_at_ms = Some(bar.close_time_ms);
                        if close >= pool.price {
                            bull_sweep_target = Some((pool.price, true));
                        }
                    }
                    _ => {}
                }
            }
        }

        for gline in &mut ghost_lines {
            if !gline.swept && snap.ghost_session != Some(gline.session) {
                gline.end_bar_idx = i;
                gline.end_time_ms = bar.close_time_ms;
                match gline.side {
                    GhostLineSide::High if high > gline.price => {
                        gline.swept = true;
                        gline.swept_bar_idx = Some(i);
                        gline.swept_at_ms = Some(bar.close_time_ms);
                        if close <= gline.price && bear_sweep_target.is_none() {
                            bear_sweep_target = Some((gline.price, true));
                        }
                    }
                    GhostLineSide::Low if low < gline.price => {
                        gline.swept = true;
                        gline.swept_bar_idx = Some(i);
                        gline.swept_at_ms = Some(bar.close_time_ms);
                        if close >= gline.price && bull_sweep_target.is_none() {
                            bull_sweep_target = Some((gline.price, true));
                        }
                    }
                    _ => {}
                }
            }
        }

        if bear_sweep_target.is_none() {
            if let Some(p_dh) = pdh {
                if high > p_dh && close <= p_dh && (i == 0 || ohlcv_vec[i - 1].1 <= p_dh) {
                    bear_sweep_target = Some((p_dh, true));
                }
            }
        }
        if bull_sweep_target.is_none() {
            if let Some(p_dl) = pdl {
                if low < p_dl && close >= p_dl && (i == 0 || ohlcv_vec[i - 1].2 >= p_dl) {
                    bull_sweep_target = Some((p_dl, true));
                }
            }
        }
        if bear_sweep_target.is_none() {
            if let Some(mut hi5) = internal_ms.last_high {
                if !hi5.broken && !hi5.swept && high > hi5.price && close <= hi5.price {
                    hi5.swept = true;
                    internal_ms.last_high = Some(hi5);
                    bear_sweep_target = Some((hi5.price, false));
                }
            }
        }
        if bull_sweep_target.is_none() {
            if let Some(mut lo5) = internal_ms.last_low {
                if !lo5.broken && !lo5.swept && low < lo5.price && close >= lo5.price {
                    lo5.swept = true;
                    internal_ms.last_low = Some(lo5);
                    bull_sweep_target = Some((lo5.price, false));
                }
            }
        }

        // Update existing Manipulation Zones lifecycle BEFORE spawning new zones on bar i
        for mz in &mut manipulation_zones {
            if mz.status == ZoneStatus::Invalidated || mz.formed_bar_idx == i {
                continue;
            }
            match mz.direction {
                Side::Buy => {
                    if close < mz.zone_low {
                        mz.status = ZoneStatus::Invalidated;
                    } else if i > mz.formed_bar_idx + 1
                        && mz.status == ZoneStatus::Active
                        && low <= mz.zone_high
                        && close >= mz.zone_low
                    {
                        mz.status = ZoneStatus::Mitigated;
                    }
                }
                Side::Sell => {
                    if close > mz.zone_high {
                        mz.status = ZoneStatus::Invalidated;
                    } else if i > mz.formed_bar_idx + 1
                        && mz.status == ZoneStatus::Active
                        && high >= mz.zone_low
                        && close <= mz.zone_high
                    {
                        mz.status = ZoneStatus::Mitigated;
                    }
                }
            }
        }

        // Spawn ManipulationZone on confirmed wick-sweep + body close inside (`0..=90` pure-OHLCV base score)
        let in_killzone = snap.sniper_killzone.is_some();
        let kz_pts: u8 = match snap.sniper_killzone {
            Some(SniperKillZone::London | SniperKillZone::NewYork) => 20,
            Some(SniperKillZone::Asia) => 12,
            None => 0,
        };
        let bar_range = (high - low).max(1e-9);
        let rel_vol = if vol_mean20 > 1e-12 {
            vol / vol_mean20
        } else {
            0.0
        };
        let vol_pts: u8 = if rel_vol >= 1.25 {
            15
        } else if rel_vol >= 0.90 {
            8
        } else {
            0
        };

        if let Some((swept_px, is_major)) = bear_sweep_target {
            let upper_wick = (high - open.max(close)).max(0.0);
            let wick_ratio = upper_wick / bar_range;
            let wick_pts: u8 = if wick_ratio >= 0.40 {
                15
            } else if wick_ratio >= 0.22 {
                8
            } else {
                3
            };
            let close_pts: u8 = if close < open || (swept_px - close) >= 0.12 * atr14.max(pip_size)
            {
                10
            } else {
                4
            };
            let base_pts: u8 = if is_major { 30 } else { 20 };
            let initial_score = (base_pts + kz_pts + wick_pts + vol_pts + close_pts).min(90);
            let kind = if in_killzone || is_major {
                ManipulationZoneKind::BearishJudasSweep
            } else {
                ManipulationZoneKind::StopHuntReversal
            };
            manip_seq += 1;
            manipulation_zones.push(ManipulationZone {
                id: format!("MANIP-S-{manip_seq}"),
                kind,
                direction: Side::Sell,
                formed_bar_idx: i,
                formed_at_ms: bar.close_time_ms,
                confirmed_at_ms: bar.close_time_ms,
                zone_low: open.min(close).min(swept_px),
                zone_high: high,
                swept_pool_price: swept_px,
                initial_score,
                has_displacement_fvg: false,
                has_choch_reclaim: false,
                in_killzone,
                status: ZoneStatus::Active,
            });
        }

        if let Some((swept_px, is_major)) = bull_sweep_target {
            let lower_wick = (open.min(close) - low).max(0.0);
            let wick_ratio = lower_wick / bar_range;
            let wick_pts: u8 = if wick_ratio >= 0.40 {
                15
            } else if wick_ratio >= 0.22 {
                8
            } else {
                3
            };
            let close_pts: u8 = if close > open || (close - swept_px) >= 0.12 * atr14.max(pip_size)
            {
                10
            } else {
                4
            };
            let base_pts: u8 = if is_major { 30 } else { 20 };
            let initial_score = (base_pts + kz_pts + wick_pts + vol_pts + close_pts).min(90);
            let kind = if in_killzone || is_major {
                ManipulationZoneKind::BullishJudasSweep
            } else {
                ManipulationZoneKind::StopHuntReversal
            };
            manip_seq += 1;
            manipulation_zones.push(ManipulationZone {
                id: format!("MANIP-B-{manip_seq}"),
                kind,
                direction: Side::Buy,
                formed_bar_idx: i,
                formed_at_ms: bar.close_time_ms,
                confirmed_at_ms: bar.close_time_ms,
                zone_low: low,
                zone_high: open.max(close).max(swept_px),
                swept_pool_price: swept_px,
                initial_score,
                has_displacement_fvg: false,
                has_choch_reclaim: false,
                in_killzone,
                status: ZoneStatus::Active,
            });
        }

        bound_active_zones(
            &mut manipulation_zones,
            MAX_ACTIVE_MANIPULATION_ZONES,
            |z| z.status == ZoneStatus::Active,
        );

        // 5. Update Order Blocks & Breaker Blocks lifecycle on bar i
        for brk in &mut breaker_blocks {
            if brk.status == ZoneStatus::Invalidated {
                continue;
            }
            match brk.direction {
                Side::Buy => {
                    if close < brk.zone_low {
                        brk.status = ZoneStatus::Invalidated;
                    } else if brk.status == ZoneStatus::Active
                        && low <= brk.zone_high
                        && close >= brk.zone_low
                    {
                        brk.status = ZoneStatus::Mitigated;
                    }
                }
                Side::Sell => {
                    if close > brk.zone_high {
                        brk.status = ZoneStatus::Invalidated;
                    } else if brk.status == ZoneStatus::Active
                        && high >= brk.zone_low
                        && close <= brk.zone_high
                    {
                        brk.status = ZoneStatus::Mitigated;
                    }
                }
            }
        }

        for ob in &mut order_blocks {
            if ob.status == ZoneStatus::Invalidated {
                continue;
            }
            match ob.direction {
                Side::Buy => {
                    if close < ob.zone_low {
                        ob.status = ZoneStatus::Invalidated;
                        brk_seq += 1;
                        breaker_blocks.push(BreakerBlock {
                            id: format!("BRK-S-{brk_seq}"),
                            direction: Side::Sell,
                            formed_bar_idx: ob.formed_bar_idx,
                            formed_at_ms: ob.formed_at_ms,
                            flipped_bar_idx: i,
                            flipped_at_ms: bar.close_time_ms,
                            zone_low: ob.zone_low,
                            zone_high: ob.zone_high,
                            status: ZoneStatus::Active,
                        });
                    } else if ob.status == ZoneStatus::Active
                        && low <= ob.zone_high
                        && close >= ob.zone_low
                    {
                        ob.status = ZoneStatus::Mitigated;
                    }
                }
                Side::Sell => {
                    if close > ob.zone_high {
                        ob.status = ZoneStatus::Invalidated;
                        brk_seq += 1;
                        breaker_blocks.push(BreakerBlock {
                            id: format!("BRK-B-{brk_seq}"),
                            direction: Side::Buy,
                            formed_bar_idx: ob.formed_bar_idx,
                            formed_at_ms: ob.formed_at_ms,
                            flipped_bar_idx: i,
                            flipped_at_ms: bar.close_time_ms,
                            zone_low: ob.zone_low,
                            zone_high: ob.zone_high,
                            status: ZoneStatus::Active,
                        });
                    } else if ob.status == ZoneStatus::Active
                        && high >= ob.zone_low
                        && close <= ob.zone_high
                    {
                        ob.status = ZoneStatus::Mitigated;
                    }
                }
            }
        }

        // 6. Dual-tier BOS/CHoCH checks + ATR(200) Order Block extraction
        let mut new_breaks = Vec::new();
        if let Some(ev) = internal_ms.check_breaks(StructureTier::Internal, close, i, bar.close_time_ms)
        {
            new_breaks.push(ev);
        }
        if let Some(ev) = swing_ms.check_breaks(StructureTier::Swing, close, i, bar.close_time_ms) {
            new_breaks.push(ev);
        }

        for ev in new_breaks {
            // Mark CHoCH/BOS reclaim on recent aligned ManipulationZones
            for mz in &mut manipulation_zones {
                if mz.status != ZoneStatus::Invalidated
                    && mz.direction == ev.direction
                    && mz.formed_bar_idx < i
                    && i <= mz.formed_bar_idx + 12
                    && !mz.has_choch_reclaim
                {
                    mz.has_choch_reclaim = true;
                    mz.confirmed_at_ms = bar.close_time_ms;
                }
            }

            // Tony Fibonacci Toolkit trend flip handling (Internal 5/5 tier)
            if ev.tier == StructureTier::Internal && fib_trend != ev.direction {
                fib_trend = ev.direction;
                fib_invalid = false;
                fib_gz_touched = false;
                match fib_trend {
                    Side::Buy => {
                        if let Some((p_lo, _)) = fib_anchor_low {
                            let max_h = ohlcv_vec[p_lo..=i]
                                .iter()
                                .map(|x| x.1)
                                .fold(high, f64::max);
                            fib_dev_high = Some(max_h);
                        } else {
                            fib_dev_high = Some(high);
                        }
                    }
                    Side::Sell => {
                        if let Some((p_hi, _)) = fib_anchor_high {
                            let min_l = ohlcv_vec[p_hi..=i]
                                .iter()
                                .map(|x| x.2)
                                .fold(low, f64::min);
                            fib_dev_low = Some(min_l);
                        } else {
                            fib_dev_low = Some(low);
                        }
                    }
                }
            }

            // Clean-room SMC Order Block: scan pivot_bar_idx..i for extreme candle with (high - low) < 2.0 * ATR(200)
            let max_ob_span = (2.0 * atr200).max(2.0 * pip_size);
            let start_scan = ev.pivot_bar_idx.min(i);
            let mut chosen_idx: Option<usize> = None;
            let mut extreme_val = match ev.direction {
                Side::Buy => f64::INFINITY,
                Side::Sell => f64::NEG_INFINITY,
            };
            for (cand_idx, &(_, ch, cl, _, _)) in
                ohlcv_vec.iter().enumerate().take(i).skip(start_scan)
            {
                if (ch - cl) < max_ob_span {
                    match ev.direction {
                        Side::Buy if cl < extreme_val => {
                            extreme_val = cl;
                            chosen_idx = Some(cand_idx);
                        }
                        Side::Sell if ch > extreme_val => {
                            extreme_val = ch;
                            chosen_idx = Some(cand_idx);
                        }
                        _ => {}
                    }
                }
            }
            if let Some(ob_idx) = chosen_idx {
                let (_, ob_h, ob_l, _, _) = ohlcv_vec[ob_idx];
                if ob_h > ob_l {
                    ob_seq += 1;
                    order_blocks.push(SmcOrderBlock {
                        id: format!("OB-{:?}-{ob_seq}", ev.tier),
                        tier: ev.tier,
                        direction: ev.direction,
                        formed_bar_idx: ob_idx,
                        formed_at_ms: causal_ltf[ob_idx].close_time_ms,
                        confirmed_at_ms: bar.close_time_ms,
                        zone_low: ob_l,
                        zone_high: ob_h,
                        status: ZoneStatus::Active,
                    });
                }
            }

            structure_breaks.push(ev);
            if structure_breaks.len() > MAX_STRUCTURE_BREAKS {
                let excess = structure_breaks.len() - MAX_STRUCTURE_BREAKS;
                structure_breaks.drain(0..excess);
            }
        }

        bound_active_zones(&mut order_blocks, MAX_ACTIVE_ORDER_BLOCKS, |o| {
            o.status == ZoneStatus::Active
        });
        bound_active_zones(&mut breaker_blocks, MAX_ACTIVE_BREAKER_BLOCKS, |b| {
            b.status == ZoneStatus::Active
        });

        // 7. Causal Swing Confirmations (3/3 EQH/EQL, 5/5 Internal + Golden Fib, 10/10 S/R Pro, 50/50 Swing)
        let eq_tol = (0.10 * atr14).max(pip_size);
        for sw3 in swing3_det.push_closed(bar) {
            let p_idx = sw3.pivot_index;
            let p_px = sanitize_f64(sw3.price.to_f64().unwrap_or(0.0));
            match sw3.kind {
                SwingKind::High => {
                    let mut matched_pool = false;
                    for pool in &mut liquidity_pools {
                        if pool.kind == LiquidityPoolKind::Eqh
                            && pool.status == LiquidityPoolStatus::Unswept
                            && (p_px - pool.price).abs() <= eq_tol
                        {
                            pool.touch_count += 1;
                            pool.tolerance = eq_tol;
                            matched_pool = true;
                            break;
                        }
                    }
                    if !matched_pool {
                        if let Some(&(prev_idx, _, prev_px)) =
                            prior_3_highs.iter().rev().find(|&&(old_idx, _, old_px)| {
                                (p_px - old_px).abs() <= eq_tol
                                    && ohlcv_vec[(old_idx + 1)..p_idx]
                                        .iter()
                                        .all(|x| x.1 <= old_px.max(p_px))
                            })
                        {
                            let pool_px = prev_px.max(p_px);
                            let already_swept =
                                ohlcv_vec[(prev_idx + 1)..=i].iter().any(|x| x.1 > pool_px);
                            if !already_swept {
                                pool_seq += 1;
                                liquidity_pools.push(LiquidityPool {
                                    id: format!("EQH-{pool_seq}"),
                                    kind: LiquidityPoolKind::Eqh,
                                    price: pool_px,
                                    tolerance: eq_tol,
                                    formed_bar_idx: p_idx,
                                    formed_at_ms: sw3.pivot_time_ms,
                                    confirmed_at_ms: bar.close_time_ms,
                                    touch_count: 2,
                                    status: LiquidityPoolStatus::Unswept,
                                    swept_bar_idx: None,
                                    swept_at_ms: None,
                                });
                            }
                        }
                    }
                    prior_3_highs.push((p_idx, sw3.pivot_time_ms, p_px));
                    if prior_3_highs.len() > 32 {
                        prior_3_highs.remove(0);
                    }
                }
                SwingKind::Low => {
                    let mut matched_pool = false;
                    for pool in &mut liquidity_pools {
                        if pool.kind == LiquidityPoolKind::Eql
                            && pool.status == LiquidityPoolStatus::Unswept
                            && (p_px - pool.price).abs() <= eq_tol
                        {
                            pool.touch_count += 1;
                            pool.tolerance = eq_tol;
                            matched_pool = true;
                            break;
                        }
                    }
                    if !matched_pool {
                        if let Some(&(prev_idx, _, prev_px)) =
                            prior_3_lows.iter().rev().find(|&&(old_idx, _, old_px)| {
                                (p_px - old_px).abs() <= eq_tol
                                    && ohlcv_vec[(old_idx + 1)..p_idx]
                                        .iter()
                                        .all(|x| x.2 >= old_px.min(p_px))
                            })
                        {
                            let pool_px = prev_px.min(p_px);
                            let already_swept =
                                ohlcv_vec[(prev_idx + 1)..=i].iter().any(|x| x.2 < pool_px);
                            if !already_swept {
                                pool_seq += 1;
                                liquidity_pools.push(LiquidityPool {
                                    id: format!("EQL-{pool_seq}"),
                                    kind: LiquidityPoolKind::Eql,
                                    price: pool_px,
                                    tolerance: eq_tol,
                                    formed_bar_idx: p_idx,
                                    formed_at_ms: sw3.pivot_time_ms,
                                    confirmed_at_ms: bar.close_time_ms,
                                    touch_count: 2,
                                    status: LiquidityPoolStatus::Unswept,
                                    swept_bar_idx: None,
                                    swept_at_ms: None,
                                });
                            }
                        }
                    }
                    prior_3_lows.push((p_idx, sw3.pivot_time_ms, p_px));
                    if prior_3_lows.len() > 32 {
                        prior_3_lows.remove(0);
                    }
                }
            }
            if liquidity_pools.len() > MAX_RETAINED_POOLS {
                let excess = liquidity_pools.len() - MAX_RETAINED_POOLS;
                liquidity_pools.drain(0..excess);
            }
        }

        // Update developing counter-extreme on bar i before checking new 5/5 confirmations
        match fib_trend {
            Side::Buy => {
                fib_dev_high = Some(fib_dev_high.map_or(high, |dh| dh.max(high)));
            }
            Side::Sell => {
                fib_dev_low = Some(fib_dev_low.map_or(low, |dl| dl.min(low)));
            }
        }

        for sw5 in swing5_det.push_closed(bar) {
            let p_idx = sw5.pivot_index;
            let p_px = sanitize_f64(sw5.price.to_f64().unwrap_or(0.0));
            match sw5.kind {
                SwingKind::High => {
                    internal_ms.on_pivot_high(p_px, p_idx, sw5.pivot_time_ms);
                    fib_anchor_high = Some((p_idx, p_px));
                    if fib_trend == Side::Sell {
                        // Carry-forward fix: scan p_idx..=i so counter-extreme lows formed during the 5 confirmation bars are never missed!
                        let min_l = ohlcv_vec[p_idx..=i]
                            .iter()
                            .map(|x| x.2)
                            .fold(low, f64::min);
                        fib_dev_low = Some(min_l);
                        fib_invalid = false;
                        fib_gz_touched = false;
                    }
                }
                SwingKind::Low => {
                    internal_ms.on_pivot_low(p_px, p_idx, sw5.pivot_time_ms);
                    fib_anchor_low = Some((p_idx, p_px));
                    if fib_trend == Side::Buy {
                        // Carry-forward fix: scan p_idx..=i so counter-extreme highs formed during the 5 confirmation bars are never missed!
                        let max_h = ohlcv_vec[p_idx..=i]
                            .iter()
                            .map(|x| x.1)
                            .fold(high, f64::max);
                        fib_dev_high = Some(max_h);
                        fib_invalid = false;
                        fib_gz_touched = false;
                    }
                }
            }
        }

        // Check Fib invalidation & Golden Zone [61.8%..70.5%] touch across confirmation window
        let cur_fib_bounds = match fib_trend {
            Side::Buy => match (fib_anchor_low, fib_dev_high.or(fib_anchor_high.map(|x| x.1))) {
                (Some((p_lo, fl)), Some(fh)) => Some((p_lo, fl, fh)),
                _ => None,
            },
            Side::Sell => match (fib_dev_low.or(fib_anchor_low.map(|x| x.1)), fib_anchor_high) {
                (Some(fl), Some((p_hi, fh))) => Some((p_hi, fl, fh)),
                _ => None,
            },
        };
        if let Some((anchor_idx, fl, fh)) = cur_fib_bounds {
            if (fib_trend == Side::Buy && close < fl) || (fib_trend == Side::Sell && close > fh) {
                fib_invalid = true;
            }
            let f_span = fh - fl;
            if !fib_invalid && f_span >= 30.0 * pip_size {
                let (l618, l705) = match fib_trend {
                    Side::Buy => (fh - f_span * 0.618, fh - f_span * 0.705),
                    Side::Sell => (fl + f_span * 0.618, fl + f_span * 0.705),
                };
                let gz_lo = l618.min(l705);
                let gz_hi = l618.max(l705);
                if i > anchor_idx && low <= gz_hi && high >= gz_lo {
                    fib_gz_touched = true;
                }
            }
        }

        for sw10 in swing10_det.push_closed(bar) {
            let p_px = sanitize_f64(sw10.price.to_f64().unwrap_or(0.0));
            sr_pivots.push_front((p_px, sw10.pivot_index));
            while sr_pivots.len() > MAX_SR_PIVOTS {
                sr_pivots.pop_back();
            }
        }

        for sw50 in swing50_det.push_closed(bar) {
            let p_px = sanitize_f64(sw50.price.to_f64().unwrap_or(0.0));
            match sw50.kind {
                SwingKind::High => swing_ms.on_pivot_high(p_px, sw50.pivot_index, sw50.pivot_time_ms),
                SwingKind::Low => swing_ms.on_pivot_low(p_px, sw50.pivot_index, sw50.pivot_time_ms),
            }
        }

        // 8. FVG Fill-% Quality Tracker + 1..=3 Bar Manipulation Displacement FVG Confirmation
        for rec in &mut fvg_records {
            let width = rec.zone_high - rec.zone_low;
            if width <= 1e-12 {
                continue;
            }
            match rec.direction {
                Side::Buy => {
                    if low <= rec.zone_high {
                        rec.touch_count += 1;
                        let depth = (((rec.zone_high - low) / width) * 100.0).clamp(0.0, 100.0);
                        rec.fill_pct = rec.fill_pct.max(sanitize_f64(depth));
                    }
                    if close < rec.zone_low {
                        rec.close_invalidated = true;
                        rec.fill_pct = 100.0;
                    }
                }
                Side::Sell => {
                    if high >= rec.zone_low {
                        rec.touch_count += 1;
                        let depth = (((high - rec.zone_low) / width) * 100.0).clamp(0.0, 100.0);
                        rec.fill_pct = rec.fill_pct.max(sanitize_f64(depth));
                    }
                    if close > rec.zone_high {
                        rec.close_invalidated = true;
                        rec.fill_pct = 100.0;
                    }
                }
            }
        }

        if i >= 2 {
            let (_, h2, l2, _, _) = ohlcv_vec[i - 2];
            let (o1, _, _, c1, _) = ohlcv_vec[i - 1];

            // 3-Candle FVG creation
            let mut spawned_fvg_dir: Option<Side> = None;
            if low > h2 {
                fvg_seq += 1;
                fvg_records.push(InternalFvgRecord {
                    id: format!("FVG-B-{fvg_seq}"),
                    direction: Side::Buy,
                    formed_bar_idx: i,
                    formed_at_ms: bar.close_time_ms,
                    zone_low: h2,
                    zone_high: low,
                    fill_pct: 0.0,
                    touch_count: 0,
                    close_invalidated: false,
                });
                spawned_fvg_dir = Some(Side::Buy);
            } else if high < l2 {
                fvg_seq += 1;
                fvg_records.push(InternalFvgRecord {
                    id: format!("FVG-S-{fvg_seq}"),
                    direction: Side::Sell,
                    formed_bar_idx: i,
                    formed_at_ms: bar.close_time_ms,
                    zone_low: high,
                    zone_high: l2,
                    fill_pct: 0.0,
                    touch_count: 0,
                    close_invalidated: false,
                });
                spawned_fvg_dir = Some(Side::Sell);
            }

            if let Some(fdir) = spawned_fvg_dir {
                for mz in &mut manipulation_zones {
                    if mz.status != ZoneStatus::Invalidated
                        && mz.direction == fdir
                        && i > mz.formed_bar_idx
                        && i <= mz.formed_bar_idx + 3
                        && !mz.has_displacement_fvg
                    {
                        mz.has_displacement_fvg = true;
                        mz.confirmed_at_ms = bar.close_time_ms;
                    }
                }
            }

            if fvg_records.len() > MAX_RETAINED_FVGS {
                if let Some(drop_pos) = fvg_records.iter().position(|r| r.fill_pct >= 100.0) {
                    fvg_records.remove(drop_pos);
                } else {
                    fvg_records.remove(0);
                }
            }

            // 9. Turk Order-Flow Imbalance (extend & remove pierced boxes before spawning bar i's box)
            turk_imbalances.retain(|tb| match tb.direction {
                Side::Sell => high <= tb.zone_low,
                Side::Buy => low >= tb.zone_high,
            });

            // Top (Bearish) Imbalance: low[2] <= open[1] && high >= close[1] && low[2] > high -> [high, low[2]]
            if l2 <= o1 && high >= c1 && l2 > high {
                turk_seq += 1;
                turk_imbalances.push(TurkImbalanceBox {
                    id: format!("TURK-S-{turk_seq}"),
                    direction: Side::Sell,
                    formed_bar_idx: i,
                    formed_at_ms: bar.close_time_ms,
                    zone_low: high,
                    zone_high: l2,
                });
            }
            // Bottom (Bullish) Imbalance: high[2] >= open[1] && low <= close[1] && low > high[2] -> [high[2], low]
            if h2 >= o1 && low <= c1 && low > h2 {
                turk_seq += 1;
                turk_imbalances.push(TurkImbalanceBox {
                    id: format!("TURK-B-{turk_seq}"),
                    direction: Side::Buy,
                    formed_bar_idx: i,
                    formed_at_ms: bar.close_time_ms,
                    zone_low: h2,
                    zone_high: low,
                });
            }
            while turk_imbalances.len() > MAX_TURK_IMBALANCES {
                turk_imbalances.remove(0);
            }
        } else {
            turk_imbalances.retain(|tb| match tb.direction {
                Side::Sell => high <= tb.zone_low,
                Side::Buy => low >= tb.zone_high,
            });
        }
    }

    let last_idx = n - 1;
    let (_, _, _, latest_close, _) = ohlcv_vec[last_idx];
    let latest_atr14 = atr14_calc.latest_or_warmup().unwrap_or(0.0);

    // Build FvgQualityBox list at point-in-time `last_idx`
    let fvg_boxes: Vec<FvgQualityBox> = fvg_records
        .iter()
        .map(|rec| FvgQualityBox {
            id: rec.id.clone(),
            direction: rec.direction,
            formed_bar_idx: rec.formed_bar_idx,
            formed_at_ms: rec.formed_at_ms,
            zone_low: rec.zone_low,
            zone_high: rec.zone_high,
            fill_pct: rec.fill_pct,
            touch_count: rec.touch_count,
            quality_score: compute_fvg_quality_score(rec, last_idx, latest_atr14, pip_size),
            state: compute_fvg_state(rec.fill_pct),
        })
        .collect();

    // Build GoldenFibSnapshot + 5-TF Trend Conviction Score (0..=100%)
    let h1_dir = eval_htf_close_vs_ema50(&causal_h1);
    let h4_dir = eval_htf_close_vs_ema50(&causal_h4);
    let d1_dir = eval_htf_close_vs_ema50(&causal_d1);
    let ltf_dir = match latest_ema50_any {
        Some(e50) if latest_close > e50 + 1e-12 => 1.0,
        Some(e50) if latest_close < e50 - 1e-12 => -1.0,
        _ => 0.0,
    };

    let golden_fib = {
        let fib_pair = match fib_trend {
            Side::Buy => fib_anchor_low
                .map(|x| x.1)
                .zip(fib_dev_high.or(fib_anchor_high.map(|x| x.1))),
            Side::Sell => fib_dev_low
                .or(fib_anchor_low.map(|x| x.1))
                .zip(fib_anchor_high.map(|x| x.1)),
        };
        let (anchor_low, anchor_high) = fib_pair.unwrap_or((0.0, 0.0));
        let span = (anchor_high - anchor_low).max(0.0);
        let range_pips = sanitize_f64(span / pip_size);
        let valid = !fib_invalid && span >= 30.0 * pip_size;

        let lvl = |r: f64| -> f64 {
            sanitize_f64(match fib_trend {
                Side::Buy => anchor_high - span * r,
                Side::Sell => anchor_low + span * r,
            })
        };

        let (fib_levels, golden_zone, auto_ote, overlaps) = if valid {
            let ratios = [0.0, 0.236, 0.382, 0.500, 0.618, 0.705, 0.786, 1.000];
            let grid: Vec<FibGridLevel> = ratios
                .iter()
                .map(|&r| FibGridLevel {
                    ratio_pct: sanitize_f64(r * 100.0),
                    price: lvl(r),
                })
                .collect();
            let g1 = lvl(0.618);
            let g2 = lvl(0.705);
            let gz = (g1.min(g2), g1.max(g2));

            let o1 = lvl(0.620);
            let o2 = lvl(0.790);
            let ote = (o1.min(o2), o1.max(o2));

            let mut ovs = Vec::new();
            for rec in &fvg_records {
                if !rec.close_invalidated && rec.direction == fib_trend {
                    let ov_lo = rec.zone_low.max(gz.0);
                    let ov_hi = rec.zone_high.min(gz.1);
                    if ov_lo <= ov_hi {
                        ovs.push(FvgGoldenZoneOverlap {
                            fvg_id: rec.id.clone(),
                            direction: rec.direction,
                            overlap_low: ov_lo,
                            overlap_high: ov_hi,
                        });
                    }
                }
            }
            (grid, gz, ote, ovs)
        } else {
            (Vec::new(), (0.0, 0.0), (0.0, 0.0), Vec::new())
        };

        let dir_sign = if fib_trend == Side::Buy { 1.0 } else { -1.0 };
        let htf_pts = [ltf_dir, h1_dir, h4_dir, d1_dir]
            .iter()
            .map(|&d| if (d - dir_sign).abs() < 1e-9 { 10.0 } else { 0.0 })
            .sum::<f64>();
        let struct_pts = match fib_trend {
            Side::Buy => match (internal_ms.last_low, internal_ms.prev_low) {
                (Some(cur), Some(prev)) if cur.price > prev.price => 30.0,
                (Some(_), _) => 18.0,
                _ => 0.0,
            },
            Side::Sell => match (internal_ms.last_high, internal_ms.prev_high) {
                (Some(cur), Some(prev)) if cur.price < prev.price => 30.0,
                (Some(_), _) => 18.0,
                _ => 0.0,
            },
        };
        let mom_pts = match (latest_ema20, latest_ema50_any) {
            (Some(e20), Some(e50))
                if (fib_trend == Side::Buy && e20 > e50 && latest_rsi14 >= 50.0)
                    || (fib_trend == Side::Sell && e20 < e50 && latest_rsi14 <= 50.0) =>
            {
                20.0
            }
            (_, Some(e50))
                if (fib_trend == Side::Buy && latest_close > e50)
                    || (fib_trend == Side::Sell && latest_close < e50) =>
            {
                10.0
            }
            _ => 0.0,
        };
        let conf_pts = if !overlaps.is_empty() {
            10.0
        } else if valid && fib_gz_touched {
            8.0
        } else if valid {
            5.0
        } else {
            0.0
        };
        let trend_score_pct = sanitize_f64(htf_pts + struct_pts + mom_pts + conf_pts)
            .round()
            .clamp(0.0, 100.0) as u8;

        GoldenFibSnapshot {
            valid,
            direction: fib_trend,
            anchor_low: if valid { anchor_low } else { 0.0 },
            anchor_high: if valid { anchor_high } else { 0.0 },
            range_pips: if valid { range_pips } else { 0.0 },
            fib_levels,
            golden_zone,
            auto_ote,
            fvg_gz_overlaps: overlaps,
            golden_zone_touched: valid && fib_gz_touched,
            trend_score_pct,
        }
    };

    // Clean-room SMC Strong/Weak High & Low + Premium [95..100%] / Equilibrium [47.5..52.5%] / Discount [0..5%]
    let active_trend = swing_ms.trend.or(internal_ms.trend);
    let swing_hi_anchor = swing_ms.last_high.or(internal_ms.last_high);
    let swing_lo_anchor = swing_ms.last_low.or(internal_ms.last_low);

    let mut strong_weak_levels = Vec::new();
    if let (Some(hi_a), Some(lo_a)) = (swing_hi_anchor, swing_lo_anchor) {
        if hi_a.price > lo_a.price {
            let (hi_kind, lo_kind) = match active_trend.unwrap_or(Side::Buy) {
                Side::Buy => (StrongWeakKind::WeakHigh, StrongWeakKind::StrongLow),
                Side::Sell => (StrongWeakKind::StrongHigh, StrongWeakKind::WeakLow),
            };
            strong_weak_levels.push(StrongWeakLevel {
                kind: hi_kind,
                price: hi_a.price,
                bar_idx: hi_a.bar_idx,
                time_ms: hi_a.time_ms,
            });
            strong_weak_levels.push(StrongWeakLevel {
                kind: lo_kind,
                price: lo_a.price,
                bar_idx: lo_a.bar_idx,
                time_ms: lo_a.time_ms,
            });
        }
    }

    let premium_discount = match (swing_lo_anchor, swing_hi_anchor) {
        (Some(lo_a), Some(hi_a)) if hi_a.price - lo_a.price > 1e-12 => {
            let r_lo = lo_a.price;
            let r_hi = hi_a.price;
            let span = r_hi - r_lo;
            let pct = sanitize_f64(((latest_close - r_lo) / span * 100.0).clamp(0.0, 100.0));
            let classification = if pct < 47.5 {
                PriceZoneClassification::Discount
            } else if pct <= 52.5 {
                PriceZoneClassification::Equilibrium
            } else {
                PriceZoneClassification::Premium
            };
            Some(PremiumDiscountZones {
                range_low: r_lo,
                range_high: r_hi,
                premium_zone: (sanitize_f64(r_lo + 0.95 * span), r_hi),
                equilibrium_zone: (
                    sanitize_f64(r_lo + 0.475 * span),
                    sanitize_f64(r_lo + 0.525 * span),
                ),
                discount_zone: (r_lo, sanitize_f64(r_lo + 0.05 * span)),
                current_pct: pct,
                classification,
            })
        }
        _ => None,
    };

    // Inducement / Trap Warnings (`MID_RANGE_NO_TRADE_ZONE`, `UNCONFIRMED_WICK_TRAP`)
    let mut inducement_warnings = Vec::new();
    if let Some(ref pd) = premium_discount {
        if (45.0..=55.0).contains(&pd.current_pct) && !golden_fib.golden_zone_touched {
            inducement_warnings.push(InducementWarning {
                kind: InducementWarningKind::MidRangeNoTradeZone,
                code: "MID_RANGE_NO_TRADE_ZONE".to_string(),
                bar_idx: last_idx,
                observed_at_ms: causal_ltf[last_idx].close_time_ms,
                price: latest_close,
                detail: format!(
                    "Price at {:.1}% equilibrium mid-range without Golden Zone confluence",
                    pd.current_pct
                ),
            });
        }
    }
    if let Some(unconf) = manipulation_zones.iter().rev().find(|mz| {
        mz.status == ZoneStatus::Active
            && last_idx <= mz.formed_bar_idx + 3
            && !mz.has_displacement_fvg
            && !mz.has_choch_reclaim
    }) {
        inducement_warnings.push(InducementWarning {
            kind: InducementWarningKind::UnconfirmedWickTrap,
            code: "UNCONFIRMED_WICK_TRAP".to_string(),
            bar_idx: unconf.formed_bar_idx,
            observed_at_ms: causal_ltf[last_idx].close_time_ms,
            price: unconf.swept_pool_price,
            detail: "Recent liquidity wick sweep lacks confirming displacement FVG or CHoCH reclaim"
                .to_string(),
        });
    }

    // S/R Pro V6 Sleek: 284-bar & 300-bar ranges, 10% cluster tolerance, strength >= 2, top 20 zones
    let win284 = &ohlcv_vec[n.saturating_sub(284)..];
    let hi284 = win284
        .iter()
        .map(|x| x.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let lo284 = win284.iter().map(|x| x.2).fold(f64::INFINITY, f64::min);
    let range_284_high = if hi284.is_finite() { Some(hi284) } else { None };
    let range_284_low = if lo284.is_finite() { Some(lo284) } else { None };

    let win300 = &ohlcv_vec[n.saturating_sub(300)..];
    let hi300 = win300
        .iter()
        .map(|x| x.1)
        .fold(f64::NEG_INFINITY, f64::max);
    let lo300 = win300.iter().map(|x| x.2).fold(f64::INFINITY, f64::min);

    let mut sr_pro_zones = Vec::new();
    if !sr_pivots.is_empty() && hi284.is_finite() && lo284.is_finite() {
        let range284 = (hi284 - lo284).max(pip_size);
        let cluster_tol = range284 * 0.10;
        let range300 = (hi300 - lo300).max(pip_size);
        let half_width = range300 * 0.02 * 0.5;

        let p_cnt = sr_pivots.len();
        let mut used = vec![false; p_cnt];
        let mut raw_clusters: Vec<(f64, u32, usize)> = Vec::new();

        for idx_a in 0..p_cnt {
            if used[idx_a] {
                continue;
            }
            used[idx_a] = true;
            let (seed_px, seed_bar) = sr_pivots[idx_a];
            let mut sum_p = seed_px;
            let mut hits = 1u32;
            let mut oldest_bar = seed_bar;
            for idx_b in (idx_a + 1)..p_cnt {
                if !used[idx_b] {
                    let (cand_px, cand_bar) = sr_pivots[idx_b];
                    let cur_mean = sum_p / (hits as f64);
                    if (cand_px - cur_mean).abs() <= cluster_tol {
                        sum_p += cand_px;
                        hits += 1;
                        oldest_bar = oldest_bar.min(cand_bar);
                        used[idx_b] = true;
                    }
                }
            }
            if hits >= 2 {
                raw_clusters.push((sanitize_f64(sum_p / (hits as f64)), hits, oldest_bar));
            }
        }

        raw_clusters.sort_by_key(|a| std::cmp::Reverse(a.1));
        for (ctr, strength, oldest_bar_idx) in raw_clusters.into_iter().take(MAX_SR_ZONES) {
            sr_pro_zones.push(SrProClusterZone {
                center_price: ctr,
                zone_low: sanitize_f64(ctr - half_width),
                zone_high: sanitize_f64(ctr + half_width),
                strength,
                oldest_bar_idx,
                is_support: latest_close >= ctr,
            });
        }
    }

    let ltf_ema_20_50 = match (latest_ema20, latest_ema50_any) {
        (Some(a), Some(b)) if (a - b).abs() > 1e-12 => Some(a > b),
        _ => None,
    };
    let mtf_ema_20_50_bull = [
        ltf_ema_20_50,
        eval_ema_20_50_bull(&causal_h1),
        eval_ema_20_50_bull(&causal_h4),
        eval_ema_20_50_bull(&causal_d1),
    ];

    let session_levels = SessionLevelsSnapshot {
        pdh,
        pdl,
        pwh,
        pwl,
        asia_high: asia_hl.map(|x| x.0),
        asia_low: asia_hl.map(|x| x.1),
        asia_mid: asia_hl.map(|(h, l)| sanitize_f64(0.5 * (h + l))),
        london_high: ldn_hl.map(|x| x.0),
        london_low: ldn_hl.map(|x| x.1),
        london_mid: ldn_hl.map(|(h, l)| sanitize_f64(0.5 * (h + l))),
        ny_high: ny_hl.map(|x| x.0),
        ny_low: ny_hl.map(|x| x.1),
        ny_mid: ny_hl.map(|(h, l)| sanitize_f64(0.5 * (h + l))),
    };

    ManipulationToolkitReport {
        symbol,
        timeframe,
        latest_close_time_ms: Some(latest_close_ms),
        internal_trend: internal_ms.trend,
        swing_trend: swing_ms.trend,
        structure_breaks,
        strong_weak_levels,
        premium_discount,
        order_blocks,
        breaker_blocks,
        liquidity_pools,
        ghost_liquidity_lines: ghost_lines,
        manipulation_zones,
        inducement_warnings,
        golden_fib,
        fvg_boxes,
        turk_imbalances,
        sr_pro_zones,
        range_284_high,
        range_284_low,
        mtf_ema_20_50_bull,
        overlays: OverlayLineSeries {
            ema50: ema50_series,
            ema100: ema100_series,
            ema200: ema200_series,
            zlma15: zlma15_series,
            daily_vwap: daily_vwap_series,
            session_levels,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;

    fn mk_m15(idx: usize, start_ms: i64, o: f64, h: f64, l: f64, c: f64, vol: i64) -> Candle {
        let open_time_ms = start_ms + (idx as i64) * 900_000;
        let d = |v: f64| Decimal::from_f64_retain((v * 100.0).round() / 100.0).unwrap();
        Candle {
            symbol: "XAUUSD".to_string(),
            timeframe: Timeframe::M15,
            open_time_ms,
            close_time_ms: open_time_ms + 900_000,
            open: d(o),
            high: d(h),
            low: d(l),
            close: d(c),
            volume: Decimal::from(vol),
            spread_ticks: 8,
            is_closed: true,
            source: "TEST".to_string(),
            is_synthetic: true,
        }
    }

    #[test]
    fn manipulation_detects_eqh_sweep_judas_zone_ghost_line_cut_fvg_gz_and_turk_imbalance() {
        // 2026-01-14T23:00:00Z == 18:00 EST (1_768_431_600_000 ms)
        let start_ms = 1_768_431_600_000i64;
        assert_eq!(
            traddy_domain::classify_sin_sessions_et(start_ms).ny_minutes_from_midnight,
            1080
        );

        let mut bars = Vec::with_capacity(64);
        for i in 0..64 {
            let (o, h, l, c, vol) = match i {
                // Asia session 0..32: oscillate 2643..2652, dip to 2640.00 at bar 10, peak 2655.00 at bar 20
                10 => (2643.0, 2643.5, 2640.0, 2642.5, 300),
                20 => (2651.0, 2655.0, 2650.5, 2652.0, 350),
                0..=31 => {
                    let mid = 2646.5 + ((i % 4) as f64) * 0.6;
                    (mid - 0.4, mid + 1.2, mid - 1.2, mid + 0.3, 300)
                }
                // 02:00..03:30 EST (bars 32..38): drift down toward Asia Low 2640.00 without sweeping yet
                32..=37 => {
                    let mid = 2645.0 - ((i - 32) as f64) * 0.6;
                    (mid + 0.3, mid + 1.0, mid - 0.8, mid - 0.3, 320)
                }
                // Bar 38 (03:30 EST): 5/5 & 3/3 pivot low at 2637.00, sweeping Asia Ghost Low (2640.00)!
                38 => (2641.0, 2641.8, 2637.0, 2640.8, 800),
                // Bar 39: strong base candle (high = 2642.50) -> c1 of Turk Bottom Imbalance
                39 => (2640.8, 2642.5, 2639.5, 2642.2, 600),
                // Bar 40: open = 2642.20 (<= high[39] = 2642.50), closes at 2644.60, high = 2644.70 -> c1 of Golden-Zone Bullish FVG!
                40 => (2642.2, 2644.7, 2642.0, 2644.6, 750),
                // Bar 41: open = 2644.60, low = 2644.20 (> high[39] = 2642.50 AND <= close[40] = 2644.60 -> Turk Bottom Imbalance [2642.50, 2644.20]!),
                //         explodes to close = 2651.50, high = 2652.00
                41 => (2644.6, 2652.0, 2644.2, 2651.5, 950),
                // Bar 42: low = 2646.40 (> high[40] = 2644.70 -> Bullish FVG [2644.70, 2646.40] squarely inside Golden Zone [2644.38, 2646.55]!), close = 2655.0
                42 => (2651.5, 2655.8, 2646.4, 2655.0, 850),
                43 => (2655.0, 2658.0, 2653.5, 2657.2, 500),
                44 => (2657.2, 2659.5, 2656.0, 2658.8, 500),
                45 => (2658.8, 2660.5, 2657.8, 2660.0, 500),
                // Bar 46: 1st 3/3 (and 5/5) pivot high at 2662.00! (Breaks Asia High 2655.00 -> Bullish BOS/CHoCH!)
                46 => (2660.0, 2662.0, 2659.0, 2660.8, 600),
                47 => (2660.8, 2661.0, 2655.0, 2655.5, 420),
                48 => (2655.5, 2656.0, 2650.0, 2650.5, 420),
                // Bar 49: dips into Golden Zone [2644.38..2646.55] & FVG [2644.70..2646.40] at low = 2645.40 (stays > Turk top 2644.20 so Turk stays unpierced!)
                49 => (2650.5, 2651.0, 2645.4, 2649.5, 650),
                50 => (2649.5, 2654.5, 2649.0, 2654.0, 500),
                51 => (2654.0, 2658.5, 2653.5, 2658.0, 500),
                52 => (2658.0, 2660.8, 2657.2, 2660.2, 500),
                // Bar 53 (07:15 EST): 2nd 3/3 pivot high at 2662.05 (within 0.05 of 2662.00 <= 0.10*ATR -> EQH pool!)
                53 => (2660.2, 2662.05, 2659.2, 2660.0, 520),
                54 => (2660.0, 2660.5, 2657.5, 2658.0, 400),
                55 => (2658.0, 2659.2, 2656.8, 2658.5, 400),
                // Bar 56 (08:00 EST): 3rd right-confirmation bar for bar 53's 3/3 EQH pivot high! (high = 2660.2 < 2662.05)
                56 => (2658.5, 2660.2, 2657.5, 2659.8, 450),
                57 => (2659.8, 2661.4, 2659.0, 2661.0, 480),
                // Bar 58 (08:30 EST, NY Kill Zone!): Sweeps EQH 2662.05 up to 2665.50, closes back below at 2660.40 on heavy volume! (low = 2660.00)
                58 => (2661.0, 2665.5, 2660.0, 2660.4, 1400),
                // Bar 59: heavy bearish displacement candle
                59 => (2660.4, 2660.6, 2653.5, 2654.0, 1200),
                // Bar 60: high = 2658.20 (< low[58] = 2660.00 -> Bearish Displacement FVG confirming the Judas ManipulationZone!)
                60 => (2654.0, 2658.2, 2651.2, 2652.0, 900),
                _ => (2652.0, 2653.5, 2651.4, 2652.2, 450),
            };
            bars.push(mk_m15(i, start_ms, o, h, l, c, vol));
        }

        let rep = evaluate_manipulation_and_toolkit(&bars, &[], &[], &[]);

        // 1. Asia Ghost Low line emitted and cut at exact sweep bar 38!
        let asia_low_ghost = rep
            .ghost_liquidity_lines
            .iter()
            .find(|g| g.session == GhostSessionKind::Asia && g.side == GhostLineSide::Low)
            .expect("Asia Ghost Low line must be emitted after 02:00 EST");
        assert!(asia_low_ghost.swept, "Asia Ghost Low must be marked swept");
        assert_eq!(
            asia_low_ghost.swept_at_ms,
            Some(bars[38].close_time_ms),
            "Asia Ghost Low line must cut at exact sweep bar 38"
        );
        assert_eq!(asia_low_ghost.end_time_ms, bars[38].close_time_ms);

        // 2. EQH LiquidityPool around 2662.05 detected and swept at bar 58!
        let eqh = rep
            .liquidity_pools
            .iter()
            .find(|p| p.kind == LiquidityPoolKind::Eqh && (p.price - 2662.05).abs() < 0.20)
            .expect("EQH 3/3 liquidity pool around 2662.05 must be detected");
        assert!(eqh.touch_count >= 2);
        assert_eq!(eqh.status, LiquidityPoolStatus::Swept);
        assert_eq!(eqh.swept_at_ms, Some(bars[58].close_time_ms));

        // 3. Bearish Judas ManipulationZone formed at bar 58 in NY Kill Zone with Displacement FVG & score in 1..=90!
        let judas = rep
            .manipulation_zones
            .iter()
            .find(|z| z.formed_bar_idx == 58)
            .expect("Bearish Judas manipulation zone must form on bar 58 EQH sweep");
        assert_eq!(judas.kind, ManipulationZoneKind::BearishJudasSweep);
        assert!(judas.in_killzone);
        assert!(judas.has_displacement_fvg);
        assert!((1..=90).contains(&judas.initial_score));

        // 4. Tony Golden Zone [61.8%..70.5%] + FVG high-confluence overlap & Golden Zone touch!
        assert!(rep.golden_fib.valid, "Golden Fib (>= 30 pips) must be valid");
        assert!(
            rep.golden_fib.golden_zone_touched,
            "Golden Zone must register touch"
        );
        assert!(
            !rep.golden_fib.fvg_gz_overlaps.is_empty(),
            "Bullish FVG must overlap Golden Zone [61.8%..70.5%]"
        );

        // 5. Turk Order-Flow Imbalance [2642.50, 2644.20] active & unpierced!
        let turk = rep
            .turk_imbalances
            .iter()
            .find(|t| t.direction == Side::Buy && (t.zone_low - 2642.5).abs() < 0.05)
            .expect("Turk Bottom (Bullish) Order-Flow Imbalance must be active");
        assert!((turk.zone_high - 2644.2).abs() < 0.05);
    }

    #[test]
    fn golden_fib_confirmation_window_peak_breaker_block_and_sr_pro_clusters_work() {
        let start_ms = 1_768_431_600_000i64;
        let mut bars = Vec::with_capacity(95);
        for i in 0..95 {
            // Two repeated 10/10 peaks near 2670.00 (bars 12 & 40) -> S/R Pro resistance cluster (strength >= 2)
            // Pivot low at bar 60 (2635.00), peak at bar 62 = 2668.00 (DURING 5 right-confirmation bars 61..=65!),
            // then bars 63..=65 pull back to 2652.00 (> 2635.00) confirming bar 60 at bar 65!
            // Then bar 72 breaks below prior bullish OB -> spawns Bearish BreakerBlock!
            let (o, h, l, c) = match i {
                12 => (2668.0, 2670.0, 2667.0, 2668.5),
                26 => (2648.0, 2649.0, 2645.0, 2647.5),
                40 => (2668.5, 2670.2, 2667.5, 2669.0), // Breaks 2670.0 on bar 41 -> Bullish BOS + Bullish OB!
                41 => (2669.0, 2672.0, 2668.5, 2671.2),
                60 => (2640.0, 2641.0, 2635.0, 2639.0), // 5/5 pivot low p = 60
                61 => (2639.0, 2655.0, 2638.5, 2654.0),
                62 => (2654.0, 2668.0, 2653.0, 2666.0), // Peak at p + 2 = 2668.00 during confirmation window!
                63 => (2666.0, 2666.2, 2658.0, 2659.0),
                64 => (2659.0, 2659.5, 2653.0, 2654.0),
                65 => (2654.0, 2655.0, 2650.0, 2652.0), // Confirms bar 60 at i = 65 while high[65] = 2655 < 2668!
                80..=94 => {
                    let drop = 2642.0 - ((i - 80) as f64) * 1.5;
                    (drop + 1.0, drop + 1.4, drop - 0.8, drop)
                }
                _ => {
                    let wave = 2656.0 + (((i % 7) as f64) - 3.0) * 1.1;
                    (wave - 0.4, wave + 1.0, wave - 1.0, wave + 0.4)
                }
            };
            bars.push(mk_m15(i, start_ms, o, h, l, c, 500));
        }

        // Verify at bar 65 (exact confirmation bar of pivot low p = 60) that anchor_high captured bar 62's 2668.00 peak!
        let rep_at_65 =
            evaluate_manipulation_and_toolkit_as_of(&bars, &[], &[], &[], bars[65].close_time_ms);
        assert!(rep_at_65.golden_fib.valid);
        assert!((rep_at_65.golden_fib.anchor_low - 2635.0).abs() < 1e-6);
        assert!(
            (rep_at_65.golden_fib.anchor_high - 2668.0).abs() < 1e-6,
            "GoldenFib must scan p..=i so peak 2668.0 at p+2 is captured, got {}",
            rep_at_65.golden_fib.anchor_high
        );

        let full_rep = evaluate_manipulation_and_toolkit(&bars, &[], &[], &[]);
        assert!(
            !full_rep.breaker_blocks.is_empty(),
            "breaking bullish Order Block on bars 80..94 must flip into a BreakerBlock"
        );
        assert!(
            full_rep
                .sr_pro_zones
                .iter()
                .any(|z| z.strength >= 2 && (z.center_price - 2670.1).abs() < 1.5),
            "two 10/10 pivots near 2670 must form an S/R Pro cluster zone with strength >= 2"
        );
        assert!(full_rep.premium_discount.is_some());
    }
}
