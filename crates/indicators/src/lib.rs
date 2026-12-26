//! Incremental O(1) Rust technical indicators, strictly causal swing/pivot detection,
//! ICC 3-candle Fair Value Gap (FVG) tracking, Key Level Reaction classification,
//! and research-hypothesis Wave Quality metrics.
//!
//! Zero lookahead guarantee: every indicator and swing confirmation uses ONLY closed bars
//! at or before the current bar index. Confirmed pivots emit at `i + right_bars`, never retroactively.

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, VecDeque};
use traddy_domain::{Candle, Side, Timeframe};

#[derive(Debug, Clone)]
pub struct IncrementalEma {
    period: usize,
    alpha: f64,
    value: Option<f64>,
    count: usize,
}

impl IncrementalEma {
    pub fn new(period: usize) -> Self {
        let p = period.max(1);
        Self {
            period: p,
            alpha: 2.0 / (p as f64 + 1.0),
            value: None,
            count: 0,
        }
    }

    pub fn update(&mut self, close: f64) -> Option<f64> {
        self.count += 1;
        let v = match self.value {
            None => close,
            Some(prev) => self.alpha * close + (1.0 - self.alpha) * prev,
        };
        self.value = Some(v);
        if self.count >= self.period {
            self.value
        } else {
            None
        }
    }

    pub fn current(&self) -> Option<f64> {
        if self.count >= self.period {
            self.value
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
pub struct IncrementalSma {
    period: usize,
    window: VecDeque<f64>,
    sum: f64,
}

impl IncrementalSma {
    pub fn new(period: usize) -> Self {
        let p = period.max(1);
        Self {
            period: p,
            window: VecDeque::with_capacity(p + 1),
            sum: 0.0,
        }
    }

    pub fn update(&mut self, value: f64) -> Option<f64> {
        self.window.push_back(value);
        self.sum += value;
        if self.window.len() > self.period {
            if let Some(old) = self.window.pop_front() {
                self.sum -= old;
            }
        }
        if self.window.len() == self.period {
            Some(self.sum / self.period as f64)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone)]
pub struct IncrementalAtr {
    period: usize,
    prev_close: Option<f64>,
    atr: Option<f64>,
    warmup: Vec<f64>,
}

impl IncrementalAtr {
    pub fn new(period: usize) -> Self {
        Self {
            period: period.max(1),
            prev_close: None,
            atr: None,
            warmup: Vec::with_capacity(period.max(1)),
        }
    }

    pub fn update(&mut self, candle: &Candle) -> Option<f64> {
        if !candle.is_closed {
            return self.atr;
        }
        let h = candle.high.to_f64().unwrap_or(0.0);
        let l = candle.low.to_f64().unwrap_or(0.0);
        let c = candle.close.to_f64().unwrap_or(0.0);
        let tr = match self.prev_close {
            None => h - l,
            Some(pc) => (h - l).max((h - pc).abs()).max((l - pc).abs()),
        };
        self.prev_close = Some(c);

        if let Some(prev_atr) = self.atr {
            let next = ((prev_atr * (self.period as f64 - 1.0)) + tr) / self.period as f64;
            self.atr = Some(next);
            self.atr
        } else {
            self.warmup.push(tr);
            if self.warmup.len() >= self.period {
                let mean = self.warmup.iter().sum::<f64>() / self.warmup.len() as f64;
                self.atr = Some(mean);
                self.atr
            } else {
                None
            }
        }
    }

    pub fn current(&self) -> Option<f64> {
        self.atr
    }
}

#[derive(Debug, Clone, Default)]
pub struct IncrementalVwap {
    cum_pv: f64,
    cum_vol: f64,
}

impl IncrementalVwap {
    pub fn update(&mut self, candle: &Candle) -> Option<f64> {
        if !candle.is_closed {
            return self.current();
        }
        let typical = (candle.high.to_f64().unwrap_or(0.0)
            + candle.low.to_f64().unwrap_or(0.0)
            + candle.close.to_f64().unwrap_or(0.0))
            / 3.0;
        let vol = candle.volume.to_f64().unwrap_or(0.0).max(0.0);
        self.cum_pv += typical * vol;
        self.cum_vol += vol;
        self.current()
    }

    pub fn current(&self) -> Option<f64> {
        if self.cum_vol > 0.0 {
            Some(self.cum_pv / self.cum_vol)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SwingKind {
    High,
    Low,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConfirmedSwing {
    pub kind: SwingKind,
    pub timeframe: Timeframe,
    pub pivot_index: usize,
    pub confirmed_at_index: usize,
    pub pivot_time_ms: i64,
    pub confirmed_time_ms: i64,
    pub price: Decimal,
}

#[derive(Debug, Clone, Copy)]
struct SwingBarLite {
    index: usize,
    close_time_ms: i64,
    high: Decimal,
    low: Decimal,
    timeframe: Timeframe,
}

/// Strictly causal swing/pivot detector (O(1) fixed ring buffer, zero per-bar String clones).
/// A pivot at bar `p` is ONLY emitted once `right_bars` subsequent closed bars have completed,
/// guaranteeing zero repainting and zero lookahead bias.
#[derive(Debug, Clone)]
pub struct CausalSwingDetector {
    left_bars: usize,
    right_bars: usize,
    ring: VecDeque<SwingBarLite>,
    seen_count: usize,
    swings: Vec<ConfirmedSwing>,
}

impl CausalSwingDetector {
    pub fn new(left_bars: usize, right_bars: usize) -> Self {
        let l = left_bars.max(1);
        let r = right_bars.max(1);
        Self {
            left_bars: l,
            right_bars: r,
            ring: VecDeque::with_capacity(l + r + 2),
            seen_count: 0,
            swings: Vec::new(),
        }
    }

    /// Processes a closed candle and returns any newly confirmed swings at this exact close time.
    pub fn push_closed(&mut self, candle: &Candle) -> Vec<ConfirmedSwing> {
        if !candle.is_closed {
            return Vec::new();
        }
        let needed = self.left_bars + self.right_bars + 1;
        let current_idx = self.seen_count;
        self.seen_count += 1;

        self.ring.push_back(SwingBarLite {
            index: current_idx,
            close_time_ms: candle.close_time_ms,
            high: candle.high,
            low: candle.low,
            timeframe: candle.timeframe,
        });
        if self.ring.len() > needed {
            self.ring.pop_front();
        }
        if self.ring.len() < needed {
            return Vec::new();
        }

        let p_slot = self.left_bars;
        let pivot = self.ring[p_slot];
        let mut is_high = true;
        let mut is_low = true;

        for (slot, b) in self.ring.iter().enumerate() {
            if slot == p_slot {
                continue;
            }
            if b.high >= pivot.high {
                is_high = false;
            }
            if b.low <= pivot.low {
                is_low = false;
            }
            if !is_high && !is_low {
                return Vec::new();
            }
        }

        let mut emitted = Vec::new();
        if is_high {
            let sw = ConfirmedSwing {
                kind: SwingKind::High,
                timeframe: pivot.timeframe,
                pivot_index: pivot.index,
                confirmed_at_index: current_idx,
                pivot_time_ms: pivot.close_time_ms,
                confirmed_time_ms: candle.close_time_ms,
                price: pivot.high,
            };
            self.swings.push(sw.clone());
            emitted.push(sw);
        }
        if is_low {
            let sw = ConfirmedSwing {
                kind: SwingKind::Low,
                timeframe: pivot.timeframe,
                pivot_index: pivot.index,
                confirmed_at_index: current_idx,
                pivot_time_ms: pivot.close_time_ms,
                confirmed_time_ms: candle.close_time_ms,
                price: pivot.low,
            };
            self.swings.push(sw.clone());
            emitted.push(sw);
        }
        emitted
    }

    pub fn swings(&self) -> &[ConfirmedSwing] {
        &self.swings
    }

    pub fn latest_high(&self) -> Option<&ConfirmedSwing> {
        self.swings.iter().rev().find(|s| s.kind == SwingKind::High)
    }

    pub fn latest_low(&self) -> Option<&ConfirmedSwing> {
        self.swings.iter().rev().find(|s| s.kind == SwingKind::Low)
    }
}

/// ICC Operational Manual Section 3.2 exact 3-candle Fair Value Gap (FVG).
/// Bullish FVG: Candle 3 low > Candle 1 high (untraded imbalance between wick 1 high and wick 3 low).
/// Bearish FVG: Candle 3 high < Candle 1 low.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FairValueGap {
    pub id: String,
    pub timeframe: Timeframe,
    pub direction: Side,
    pub zone_low: Decimal,
    pub zone_high: Decimal,
    pub created_at_ms: i64,
    pub mitigated: bool,
    pub mitigated_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Copy)]
struct FvgBarLite {
    high: Decimal,
    low: Decimal,
    close_time_ms: i64,
}

#[derive(Debug, Clone, Default)]
pub struct FvgDetector {
    recent: VecDeque<FvgBarLite>,
    gaps: Vec<FairValueGap>,
    /// Max-heap by zone_high for active bullish FVGs: mitigated iff candle.low <= zone_high (amortized O(log K))
    bull_heap: BinaryHeap<(Decimal, usize)>,
    /// Min-heap by zone_low for active bearish FVGs: mitigated iff candle.high >= zone_low (amortized O(log K))
    bear_heap: BinaryHeap<Reverse<(Decimal, usize)>>,
    seq: u64,
}

impl FvgDetector {
    pub fn push_closed(&mut self, candle: &Candle) -> Option<FairValueGap> {
        if !candle.is_closed {
            return None;
        }
        // Amortized O(log K): pop ONLY newly mitigated bullish FVGs whose zone_high >= candle.low
        while let Some(&(zone_high, idx)) = self.bull_heap.peek() {
            if candle.low <= zone_high {
                self.bull_heap.pop();
                let g = &mut self.gaps[idx];
                if !g.mitigated {
                    g.mitigated = true;
                    g.mitigated_at_ms = Some(candle.close_time_ms);
                }
            } else {
                break;
            }
        }
        // Amortized O(log K): pop ONLY newly mitigated bearish FVGs whose zone_low <= candle.high
        while let Some(&Reverse((zone_low, idx))) = self.bear_heap.peek() {
            if candle.high >= zone_low {
                self.bear_heap.pop();
                let g = &mut self.gaps[idx];
                if !g.mitigated {
                    g.mitigated = true;
                    g.mitigated_at_ms = Some(candle.close_time_ms);
                }
            } else {
                break;
            }
        }

        self.recent.push_back(FvgBarLite {
            high: candle.high,
            low: candle.low,
            close_time_ms: candle.close_time_ms,
        });
        if self.recent.len() > 3 {
            self.recent.pop_front();
        }
        if self.recent.len() < 3 {
            return None;
        }
        let c1 = self.recent[0];
        let c3 = self.recent[2];

        let created = if c3.low > c1.high {
            self.seq += 1;
            Some(FairValueGap {
                id: format!("FVG-{:?}-B-{}", candle.timeframe, self.seq),
                timeframe: candle.timeframe,
                direction: Side::Buy,
                zone_low: c1.high,
                zone_high: c3.low,
                created_at_ms: c3.close_time_ms,
                mitigated: false,
                mitigated_at_ms: None,
            })
        } else if c3.high < c1.low {
            self.seq += 1;
            Some(FairValueGap {
                id: format!("FVG-{:?}-S-{}", candle.timeframe, self.seq),
                timeframe: candle.timeframe,
                direction: Side::Sell,
                zone_low: c3.high,
                zone_high: c1.low,
                created_at_ms: c3.close_time_ms,
                mitigated: false,
                mitigated_at_ms: None,
            })
        } else {
            None
        };

        if let Some(ref g) = created {
            let idx = self.gaps.len();
            match g.direction {
                Side::Buy => self.bull_heap.push((g.zone_high, idx)),
                Side::Sell => self.bear_heap.push(Reverse((g.zone_low, idx))),
            }
            self.gaps.push(g.clone());
        }
        created
    }

    pub fn active_gaps(&self) -> Vec<&FairValueGap> {
        let mut out: Vec<&FairValueGap> = self
            .bull_heap
            .iter()
            .map(|&(_, idx)| &self.gaps[idx])
            .chain(self.bear_heap.iter().map(|&Reverse((_, idx))| &self.gaps[idx]))
            .collect();
        out.sort_by_key(|g| g.created_at_ms);
        out
    }

    pub fn all_gaps(&self) -> &[FairValueGap] {
        &self.gaps
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LevelKind {
    SwingHighBoss,
    SwingLowBoss,
    PriorSessionHigh,
    PriorSessionLow,
    SupportResistance,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LevelReactionKind {
    None,
    Approach,
    WickSweep,
    Rejection,
    Acceptance,
    BodyBreak,
    Retest,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LevelLifecycle {
    Untested,
    Approached,
    Rejected,
    Broken,
    Accepted,
    Retested,
    Invalidated,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyLevel {
    pub id: String,
    pub kind: LevelKind,
    pub timeframe: Timeframe,
    pub price: Decimal,
    pub created_at_ms: i64,
    pub touch_count: u32,
    pub wick_sweep_count: u32,
    pub invalidated: bool,
    pub source_rule_id: String,
    #[serde(default = "default_lifecycle")]
    pub lifecycle: LevelLifecycle,
    #[serde(default)]
    pub broken_at_ms: Option<i64>,
    #[serde(default)]
    pub retest_count: u32,
}

fn default_lifecycle() -> LevelLifecycle {
    LevelLifecycle::Untested
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LevelReaction {
    pub level_id: String,
    pub level_price: Decimal,
    pub level_kind: LevelKind,
    pub reaction: LevelReactionKind,
    pub observed_at_ms: i64,
}

/// Evaluates how a closed candle reacted to a confirmed key level (distinguishing wick sweeps from body breaks,
/// post-break retests, and multi-bar acceptance beyond broken levels).
pub fn classify_level_reaction(
    candle: &Candle,
    level: &KeyLevel,
    approach_tolerance: Decimal,
) -> LevelReactionKind {
    if !candle.is_closed {
        return LevelReactionKind::None;
    }
    let body_hi = candle.body_high();
    let body_lo = candle.body_low();
    let is_resistance = matches!(level.kind, LevelKind::SwingHighBoss | LevelKind::PriorSessionHigh);

    // Post-break lifecycle: detect Retest & Acceptance once a level has already been BodyBroken
    if level.broken_at_ms.is_some() {
        if is_resistance {
            if candle.low <= level.price + approach_tolerance && candle.close > level.price {
                return LevelReactionKind::Retest;
            }
            if candle.low > level.price && candle.close > level.price {
                return LevelReactionKind::Acceptance;
            }
        } else {
            if candle.high >= level.price - approach_tolerance && candle.close < level.price {
                return LevelReactionKind::Retest;
            }
            if candle.high < level.price && candle.close < level.price {
                return LevelReactionKind::Acceptance;
            }
        }
    }

    if is_resistance {
        if candle.close > level.price && body_hi > level.price {
            LevelReactionKind::BodyBreak
        } else if candle.high > level.price && candle.close <= level.price {
            LevelReactionKind::WickSweep
        } else if (level.price - candle.high).abs() <= approach_tolerance && candle.close < candle.open {
            LevelReactionKind::Rejection
        } else if (level.price - candle.high).abs() <= approach_tolerance {
            LevelReactionKind::Approach
        } else {
            LevelReactionKind::None
        }
    } else if candle.close < level.price && body_lo < level.price {
        LevelReactionKind::BodyBreak
    } else if candle.low < level.price && candle.close >= level.price {
        LevelReactionKind::WickSweep
    } else if (candle.low - level.price).abs() <= approach_tolerance && candle.close > candle.open {
        LevelReactionKind::Rejection
    } else if (candle.low - level.price).abs() <= approach_tolerance {
        LevelReactionKind::Approach
    } else {
        LevelReactionKind::None
    }
}

/// Persistent multi-bar Key Level Map tracking Approach, Rejection, WickSweep, BodyBreak, Acceptance & Retest.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LevelMap {
    levels: Vec<KeyLevel>,
    max_levels: usize,
}

impl LevelMap {
    pub fn new(max_levels: usize) -> Self {
        Self {
            levels: Vec::new(),
            max_levels: max_levels.max(4),
        }
    }

    pub fn upsert_level(&mut self, level: KeyLevel) {
        if self.levels.iter().any(|l| l.id == level.id) {
            return;
        }
        self.levels.push(level);
        if self.levels.len() > self.max_levels {
            let excess = self.levels.len() - self.max_levels;
            self.levels.drain(0..excess);
        }
    }

    pub fn update_bar(&mut self, candle: &Candle, tolerance: Decimal) -> Vec<LevelReaction> {
        if !candle.is_closed {
            return Vec::new();
        }
        let mut reactions = Vec::new();
        for lvl in &mut self.levels {
            if lvl.created_at_ms >= candle.close_time_ms {
                continue;
            }
            let rx = classify_level_reaction(candle, lvl, tolerance);
            if rx != LevelReactionKind::None {
                match rx {
                    LevelReactionKind::Approach => {
                        lvl.touch_count += 1;
                        if lvl.lifecycle == LevelLifecycle::Untested {
                            lvl.lifecycle = LevelLifecycle::Approached;
                        }
                    }
                    LevelReactionKind::WickSweep => {
                        lvl.touch_count += 1;
                        lvl.wick_sweep_count += 1;
                        lvl.lifecycle = LevelLifecycle::Rejected;
                    }
                    LevelReactionKind::Rejection => {
                        lvl.touch_count += 1;
                        lvl.lifecycle = LevelLifecycle::Rejected;
                    }
                    LevelReactionKind::BodyBreak => {
                        lvl.touch_count += 1;
                        lvl.broken_at_ms = Some(candle.close_time_ms);
                        lvl.lifecycle = LevelLifecycle::Broken;
                    }
                    LevelReactionKind::Acceptance => {
                        lvl.lifecycle = LevelLifecycle::Accepted;
                    }
                    LevelReactionKind::Retest => {
                        lvl.touch_count += 1;
                        lvl.retest_count += 1;
                        lvl.lifecycle = LevelLifecycle::Retested;
                    }
                    LevelReactionKind::None => {}
                }
                reactions.push(LevelReaction {
                    level_id: lvl.id.clone(),
                    level_price: lvl.price,
                    level_kind: lvl.kind,
                    reaction: rx,
                    observed_at_ms: candle.close_time_ms,
                });
            }
        }
        reactions
    }

    pub fn levels(&self) -> &[KeyLevel] {
        &self.levels
    }
}

/// Candidate Wave Quality metrics (explicitly tagged as quantitative research hypotheses,
/// NOT claims about instructor course definitions).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaveQualityMetrics {
    pub hypothesis_only: bool,
    pub atr: f64,
    pub displacement_atr_multiple: f64,
    pub directional_efficiency: f64,
    pub bar_overlap_ratio: f64,
    pub retracement_depth: f64,
    pub spread_to_atr_ratio: f64,
}

pub fn compute_wave_quality(recent_closed: &[Candle], atr: f64, tick_size: Decimal) -> WaveQualityMetrics {
    let n = recent_closed.len();
    if n < 3 || atr <= 0.0 {
        return WaveQualityMetrics {
            hypothesis_only: true,
            atr,
            displacement_atr_multiple: 0.0,
            directional_efficiency: 0.0,
            bar_overlap_ratio: 1.0,
            retracement_depth: 0.0,
            spread_to_atr_ratio: 0.0,
        };
    }

    let first_open = recent_closed[0].open.to_f64().unwrap_or(0.0);
    let last_close = recent_closed[n - 1].close.to_f64().unwrap_or(0.0);
    let net_move = (last_close - first_open).abs();
    let total_path: f64 = recent_closed
        .iter()
        .map(|c| (c.high - c.low).to_f64().unwrap_or(0.0).max(1e-9))
        .sum();

    let mut overlap_sum = 0.0;
    for pair in recent_closed.windows(2) {
        let a_hi = pair[0].high.to_f64().unwrap_or(0.0);
        let a_lo = pair[0].low.to_f64().unwrap_or(0.0);
        let b_hi = pair[1].high.to_f64().unwrap_or(0.0);
        let b_lo = pair[1].low.to_f64().unwrap_or(0.0);
        let ov = (a_hi.min(b_hi) - a_lo.max(b_lo)).max(0.0);
        let union = (a_hi.max(b_hi) - a_lo.min(b_lo)).max(1e-9);
        overlap_sum += ov / union;
    }

    let max_hi = recent_closed
        .iter()
        .map(|c| c.high.to_f64().unwrap_or(0.0))
        .fold(f64::NEG_INFINITY, f64::max);
    let min_lo = recent_closed
        .iter()
        .map(|c| c.low.to_f64().unwrap_or(0.0))
        .fold(f64::INFINITY, f64::min);
    let span = (max_hi - min_lo).max(1e-9);
    let retracement_depth = if last_close >= first_open {
        (max_hi - last_close) / span
    } else {
        (last_close - min_lo) / span
    };

    let last_spread_px =
        (Decimal::from(recent_closed[n - 1].spread_ticks) * tick_size).to_f64().unwrap_or(0.0);

    WaveQualityMetrics {
        hypothesis_only: true,
        atr,
        displacement_atr_multiple: net_move / atr,
        directional_efficiency: (net_move / total_path.max(1e-9)).clamp(0.0, 1.0),
        bar_overlap_ratio: (overlap_sum / (n - 1) as f64).clamp(0.0, 1.0),
        retracement_depth: retracement_depth.clamp(0.0, 1.0),
        spread_to_atr_ratio: last_spread_px / atr,
    }
}

/// Helper to create a test/reference key level from a confirmed swing.
pub fn swing_to_level(swing: &ConfirmedSwing, rule_id: &str) -> KeyLevel {
    KeyLevel {
        id: format!("LVL-{:?}-{:?}-{}", swing.timeframe, swing.kind, swing.pivot_index),
        kind: match swing.kind {
            SwingKind::High => LevelKind::SwingHighBoss,
            SwingKind::Low => LevelKind::SwingLowBoss,
        },
        timeframe: swing.timeframe,
        price: swing.price,
        created_at_ms: swing.confirmed_time_ms,
        touch_count: 1,
        wick_sweep_count: 0,
        invalidated: false,
        source_rule_id: rule_id.to_string(),
        lifecycle: LevelLifecycle::Untested,
        broken_at_ms: None,
        retest_count: 0,
    }
}

pub fn default_tolerance(atr: f64) -> Decimal {
    Decimal::from_f64_retain((atr * 0.25 * 100.0).round() / 100.0).unwrap_or(dec!(0.50))
}

#[cfg(test)]
mod tests {
    use super::*;
    use traddy_market_data::generate_synthetic_icc_dataset;

    #[test]
    fn causal_swing_detector_has_zero_lookahead() {
        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 120, 42);
        // Running on prefix 0..k must produce identical swings as running on full series truncated at confirmed_at_index < k
        let mut full = CausalSwingDetector::new(2, 2);
        for b in &bars {
            full.push_closed(b);
        }
        let cutoff = 65;
        let mut prefix = CausalSwingDetector::new(2, 2);
        for b in &bars[..cutoff] {
            prefix.push_closed(b);
        }
        let expected: Vec<_> = full
            .swings()
            .iter()
            .filter(|s| s.confirmed_at_index < cutoff)
            .cloned()
            .collect();
        assert_eq!(prefix.swings(), expected.as_slice());
        // Verify every confirmed swing's confirmed_time_ms > pivot_time_ms
        for s in full.swings() {
            assert!(s.confirmed_time_ms > s.pivot_time_ms);
            assert_eq!(s.confirmed_at_index, s.pivot_index + 2);
        }
    }

    #[test]
    fn wick_only_break_classified_as_wick_sweep_not_body_break() {
        let level = KeyLevel {
            id: "BOSS-1".into(),
            kind: LevelKind::SwingHighBoss,
            timeframe: Timeframe::M15,
            price: dec!(2660.00),
            created_at_ms: 1_000,
            touch_count: 1,
            wick_sweep_count: 0,
            invalidated: false,
            source_rule_id: "ICC-2.2".into(),
            lifecycle: LevelLifecycle::Untested,
            broken_at_ms: None,
            retest_count: 0,
        };
        let wick_sweep = Candle {
            symbol: "XAUUSD".into(),
            timeframe: Timeframe::M15,
            open_time_ms: 2_000,
            close_time_ms: 902_000,
            open: dec!(2658.00),
            high: dec!(2664.50), // Wick above 2660!
            low: dec!(2657.00),
            close: dec!(2659.20), // Body closed BELOW 2660!
            volume: dec!(500),
            spread_ticks: 10,
            is_closed: true,
            source: "TEST".into(),
            is_synthetic: true,
        };
        assert_eq!(
            classify_level_reaction(&wick_sweep, &level, dec!(0.50)),
            LevelReactionKind::WickSweep
        );

        let body_break = Candle {
            close: dec!(2662.40), // Genuine body close above 2660!
            ..wick_sweep.clone()
        };
        assert_eq!(
            classify_level_reaction(&body_break, &level, dec!(0.50)),
            LevelReactionKind::BodyBreak
        );

        // Persistent LevelMap tracks WickSweep -> BodyBreak -> Acceptance -> Retest!
        let mut map = LevelMap::new(8);
        map.upsert_level(level);
        let r1 = map.update_bar(&wick_sweep, dec!(0.50));
        assert_eq!(r1[0].reaction, LevelReactionKind::WickSweep);
        assert_eq!(map.levels()[0].wick_sweep_count, 1);

        let b2 = Candle {
            open_time_ms: 902_000,
            close_time_ms: 1_802_000,
            close: dec!(2662.40),
            ..wick_sweep.clone()
        };
        let r2 = map.update_bar(&b2, dec!(0.50));
        assert_eq!(r2[0].reaction, LevelReactionKind::BodyBreak);
        assert_eq!(map.levels()[0].lifecycle, LevelLifecycle::Broken);

        let b3 = Candle {
            open_time_ms: 1_802_000,
            close_time_ms: 2_702_000,
            open: dec!(2662.40),
            high: dec!(2665.00),
            low: dec!(2661.20),
            close: dec!(2664.10),
            ..wick_sweep.clone()
        };
        let r3 = map.update_bar(&b3, dec!(0.50));
        assert_eq!(r3[0].reaction, LevelReactionKind::Acceptance);
        assert_eq!(map.levels()[0].lifecycle, LevelLifecycle::Accepted);

        let b4 = Candle {
            open_time_ms: 2_702_000,
            close_time_ms: 3_602_000,
            open: dec!(2664.00),
            high: dec!(2664.20),
            low: dec!(2660.20), // Retests broken 2660.00 Boss within 0.50 tolerance and holds above!
            close: dec!(2662.80),
            ..wick_sweep
        };
        let r4 = map.update_bar(&b4, dec!(0.50));
        assert_eq!(r4[0].reaction, LevelReactionKind::Retest);
        assert_eq!(map.levels()[0].lifecycle, LevelLifecycle::Retested);
        assert_eq!(map.levels()[0].retest_count, 1);
    }

    #[test]
    fn fvg_detector_matches_icc_section_3_2_exact_three_candle_rule() {
        let mk = |t: i64, o, h, l, c| Candle {
            symbol: "XAUUSD".into(),
            timeframe: Timeframe::M15,
            open_time_ms: t,
            close_time_ms: t + 900_000,
            open: o,
            high: h,
            low: l,
            close: c,
            volume: dec!(100),
            spread_ticks: 10,
            is_closed: true,
            source: "TEST".into(),
            is_synthetic: true,
        };
        let mut det = FvgDetector::default();
        assert!(det.push_closed(&mk(0, dec!(100), dec!(102), dec!(99), dec!(101))).is_none());
        assert!(det.push_closed(&mk(900_000, dec!(101), dec!(110), dec!(101), dec!(109))).is_none());
        let gap = det
            .push_closed(&mk(1_800_000, dec!(109), dec!(113), dec!(105), dec!(112)))
            .expect("must detect bullish FVG when c3.low (105) > c1.high (102)");
        assert_eq!(gap.direction, Side::Buy);
        assert_eq!(gap.zone_low, dec!(102));
        assert_eq!(gap.zone_high, dec!(105));
    }

    proptest::proptest! {
        #[test]
        fn ema_always_stays_within_observed_price_convex_hull(
            prices in proptest::collection::vec(100i64..10_000i64, 8..40),
        ) {
            let mut ema = IncrementalEma::new(5);
            let mut min_p = f64::INFINITY;
            let mut max_p = f64::NEG_INFINITY;
            for p in prices {
                let d = (p as f64) / 10.0;
                min_p = min_p.min(d);
                max_p = max_p.max(d);
                if let Some(v) = ema.update(d) {
                    proptest::prop_assert!(v.is_finite());
                    proptest::prop_assert!(v >= min_p - 1e-6 && v <= max_p + 1e-6);
                }
            }
        }

        #[test]
        fn atr_is_strictly_non_negative_for_valid_ohlc(
            bases in proptest::collection::vec(500i64..5000i64, 16..32),
            spreads in proptest::collection::vec(1i64..100i64, 16..32),
        ) {
            let mut atr = IncrementalAtr::new(14);
            let n = bases.len().min(spreads.len());
            for i in 0..n {
                let c = Decimal::new(bases[i], 1);
                let sp = Decimal::new(spreads[i], 1);
                let h = c + sp;
                let l = (c - sp).max(dec!(0.1));
                let bar = Candle {
                    symbol: "XAUUSD".into(),
                    timeframe: Timeframe::M15,
                    open_time_ms: (i as i64) * 900_000,
                    close_time_ms: ((i as i64) + 1) * 900_000,
                    open: c,
                    high: h,
                    low: l,
                    close: c,
                    volume: dec!(100),
                    spread_ticks: 10,
                    is_closed: true,
                    source: "PROP".into(),
                    is_synthetic: true,
                };
                if let Some(val) = atr.update(&bar) {
                    proptest::prop_assert!(val.is_finite() && val >= 0.0);
                }
            }
        }
    }
}
