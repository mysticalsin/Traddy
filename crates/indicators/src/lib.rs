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

pub mod crystal_ball;
pub mod manipulation;
pub mod tony_vfi;

pub use crystal_ball::*;
pub use manipulation::*;
pub use tony_vfi::*;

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

    /// Returns the running exponential moving average even before `period` bars have elapsed (matching Pine `ta.ema`).
    pub fn latest_any_warmup(&self) -> Option<f64> {
        self.value.map(sanitize_f64)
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

    pub fn latest_any_warmup(&self) -> Option<f64> {
        if self.window.is_empty() {
            None
        } else {
            Some(sanitize_f64(self.sum / self.window.len() as f64))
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

    /// Returns the Wilder ATR once warmed up, or the causal running TR mean during warmup.
    pub fn latest_or_warmup(&self) -> Option<f64> {
        if let Some(a) = self.atr {
            Some(sanitize_f64(a))
        } else if !self.warmup.is_empty() {
            Some(sanitize_f64(
                self.warmup.iter().sum::<f64>() / self.warmup.len() as f64,
            ))
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct IncrementalVwap {
    cum_pv: f64,
    cum_vol: f64,
}

impl IncrementalVwap {
    pub fn reset(&mut self) {
        self.cum_pv = 0.0;
        self.cum_vol = 0.0;
    }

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

#[inline]
pub(crate) fn sanitize_f64(v: f64) -> f64 {
    if v.is_finite() {
        v
    } else {
        0.0
    }
}

#[inline]
pub(crate) fn candle_ohlcv(candle: &Candle) -> (f64, f64, f64, f64, f64) {
    let o = sanitize_f64(candle.open.to_f64().unwrap_or(0.0));
    let raw_h = sanitize_f64(candle.high.to_f64().unwrap_or(o));
    let raw_l = sanitize_f64(candle.low.to_f64().unwrap_or(o));
    let h = raw_h.max(raw_l);
    let l = raw_l.min(raw_h);
    let c = sanitize_f64(candle.close.to_f64().unwrap_or(o));
    let v = sanitize_f64(candle.volume.to_f64().unwrap_or(0.0)).max(0.0);
    (o, h, l, c, v)
}

/// Strictly filters to closed candles with `close_time_ms <= max_close_ms` in chronological order.
pub(crate) fn filter_causal_closed(bars: &[Candle], max_close_ms: i64) -> Vec<&Candle> {
    let mut out: Vec<&Candle> = bars
        .iter()
        .filter(|b| b.is_closed && b.close_time_ms <= max_close_ms)
        .collect();
    if !out
        .windows(2)
        .all(|w| w[0].close_time_ms <= w[1].close_time_ms)
    {
        out.sort_by_key(|b| b.close_time_ms);
    }
    out
}

/// Incremental Wilder RSI (`O(1)` per bar), returning deterministic neutral `50.0` when flat (`gain == 0 && loss == 0`).
#[derive(Debug, Clone)]
pub(crate) struct IncrementalWilderRsi {
    period: usize,
    prev_close: Option<f64>,
    warmup_gains: f64,
    warmup_losses: f64,
    delta_count: usize,
    avg_gain: Option<f64>,
    avg_loss: Option<f64>,
}

impl IncrementalWilderRsi {
    pub(crate) fn new(period: usize) -> Self {
        Self {
            period: period.max(1),
            prev_close: None,
            warmup_gains: 0.0,
            warmup_losses: 0.0,
            delta_count: 0,
            avg_gain: None,
            avg_loss: None,
        }
    }

    pub(crate) fn update(&mut self, close: f64) -> Option<f64> {
        let Some(pc) = self.prev_close else {
            self.prev_close = Some(close);
            return None;
        };
        self.prev_close = Some(close);
        let delta = close - pc;
        let gain = delta.max(0.0);
        let loss = (-delta).max(0.0);
        self.delta_count += 1;

        let (ag, al) = if let (Some(prev_ag), Some(prev_al)) = (self.avg_gain, self.avg_loss) {
            let p = self.period as f64;
            let next_ag = (prev_ag * (p - 1.0) + gain) / p;
            let next_al = (prev_al * (p - 1.0) + loss) / p;
            self.avg_gain = Some(next_ag);
            self.avg_loss = Some(next_al);
            (next_ag, next_al)
        } else {
            self.warmup_gains += gain;
            self.warmup_losses += loss;
            let denom = self.delta_count as f64;
            let prov_ag = self.warmup_gains / denom;
            let prov_al = self.warmup_losses / denom;
            if self.delta_count >= self.period {
                self.avg_gain = Some(prov_ag);
                self.avg_loss = Some(prov_al);
            }
            (prov_ag, prov_al)
        };

        let rsi = if ag <= 1e-12 && al <= 1e-12 {
            50.0
        } else if al <= 1e-12 {
            100.0
        } else {
            100.0 - 100.0 / (1.0 + ag / al)
        };
        Some(sanitize_f64(rsi.clamp(0.0, 100.0)))
    }
}

/// Incremental Wilder DMI / ADX (`O(1)` per bar), returning `Some(0.0)` on flat zero-range series once `period` deltas exist.
#[derive(Debug, Clone)]
pub(crate) struct IncrementalWilderAdx {
    period: usize,
    prev_hlc: Option<(f64, f64, f64)>,
    dm_count: usize,
    warmup_tr: f64,
    warmup_pdm: f64,
    warmup_mdm: f64,
    sm_tr: Option<f64>,
    sm_pdm: Option<f64>,
    sm_mdm: Option<f64>,
    dx_count: usize,
    dx_warmup_sum: f64,
    adx: Option<f64>,
}

impl IncrementalWilderAdx {
    pub(crate) fn new(period: usize) -> Self {
        Self {
            period: period.max(1),
            prev_hlc: None,
            dm_count: 0,
            warmup_tr: 0.0,
            warmup_pdm: 0.0,
            warmup_mdm: 0.0,
            sm_tr: None,
            sm_pdm: None,
            sm_mdm: None,
            dx_count: 0,
            dx_warmup_sum: 0.0,
            adx: None,
        }
    }

    pub(crate) fn update(&mut self, high: f64, low: f64, close: f64) -> Option<f64> {
        let Some((ph, pl, pc)) = self.prev_hlc else {
            self.prev_hlc = Some((high, low, close));
            return None;
        };
        self.prev_hlc = Some((high, low, close));

        let up_move = high - ph;
        let down_move = pl - low;
        let pdm = if up_move > down_move && up_move > 0.0 {
            up_move
        } else {
            0.0
        };
        let mdm = if down_move > up_move && down_move > 0.0 {
            down_move
        } else {
            0.0
        };
        let tr = (high - low).max((high - pc).abs()).max((low - pc).abs());

        self.dm_count += 1;
        let p = self.period as f64;
        let (sm_tr, sm_pdm, sm_mdm) =
            if let (Some(pt), Some(pp), Some(pm)) = (self.sm_tr, self.sm_pdm, self.sm_mdm) {
                let nt = (pt * (p - 1.0) + tr) / p;
                let np = (pp * (p - 1.0) + pdm) / p;
                let nm = (pm * (p - 1.0) + mdm) / p;
                self.sm_tr = Some(nt);
                self.sm_pdm = Some(np);
                self.sm_mdm = Some(nm);
                (nt, np, nm)
            } else {
                self.warmup_tr += tr;
                self.warmup_pdm += pdm;
                self.warmup_mdm += mdm;
                if self.dm_count < self.period {
                    return None;
                }
                let nt = self.warmup_tr / p;
                let np = self.warmup_pdm / p;
                let nm = self.warmup_mdm / p;
                self.sm_tr = Some(nt);
                self.sm_pdm = Some(np);
                self.sm_mdm = Some(nm);
                (nt, np, nm)
            };

        let dx = if sm_tr <= 1e-12 {
            0.0
        } else {
            let pdi = 100.0 * sm_pdm / sm_tr;
            let mdi = 100.0 * sm_mdm / sm_tr;
            let s = pdi + mdi;
            if s <= 1e-12 {
                0.0
            } else {
                100.0 * (pdi - mdi).abs() / s
            }
        };

        self.dx_count += 1;
        let out = if let Some(prev_adx) = self.adx {
            let next_adx = (prev_adx * (p - 1.0) + dx) / p;
            self.adx = Some(next_adx);
            next_adx
        } else {
            self.dx_warmup_sum += dx;
            let prov = self.dx_warmup_sum / self.dx_count as f64;
            if self.dx_count >= self.period {
                self.adx = Some(prov);
            }
            prov
        };
        Some(sanitize_f64(out.clamp(0.0, 100.0)))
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

/// Quantized price bucket in the institutional orderflow footprint imbalance ladder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FootprintPriceBin {
    pub price_low: f64,
    pub price_high: f64,
    pub buy_vol: f64,
    pub sell_vol: f64,
    pub delta: f64,
    pub imbalance_ratio: f64,
    pub diagonal_buy_imbalance: bool,
    pub diagonal_sell_imbalance: bool,
}

/// Orderflow & Microstructure Footprint Imbalance Engine output.
///
/// Ontological honesty & provenance invariants:
/// - `hypothesis_only` is ALWAYS `true` and `provenance` is ALWAYS `"RESEARCH_HYPOTHESIS"`.
/// - `delta_estimation_method` explicitly distinguishes `"M1_INTRABAR_TICK_RULE"` (when overlapping
///   closed M1 bars exist) from `"OHLCV_CLV_PROXY"` (close-location value `(2*C - H - L)/(H - L + eps)`).
/// - Strictly observational/diagnostic: never fabricated as an instructor rule and never silently
///   mutates verified ICC `WaveStateMachine` trade signals.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MicrostructureFootprintState {
    pub hypothesis_only: bool,
    pub provenance: String,
    pub delta_estimation_method: String,
    pub last_bar_delta: f64,
    pub cvd_20: f64,
    pub cvd_slope: f64,
    pub price_cvd_divergence: Option<String>,
    pub poc_price: f64,
    pub vah_price: f64,
    pub val_price: f64,
    pub stacked_imbalance_count: usize,
    pub absorption_score: f64,
    pub vpin_toxicity_0_1: f64,
    pub bins: Vec<FootprintPriceBin>,
}

impl Default for MicrostructureFootprintState {
    fn default() -> Self {
        Self {
            hypothesis_only: true,
            provenance: "RESEARCH_HYPOTHESIS".to_string(),
            delta_estimation_method: "OHLCV_CLV_PROXY".to_string(),
            last_bar_delta: 0.0,
            cvd_20: 0.0,
            cvd_slope: 0.0,
            price_cvd_divergence: None,
            poc_price: 0.0,
            vah_price: 0.0,
            val_price: 0.0,
            stacked_imbalance_count: 0,
            absorption_score: 0.0,
            vpin_toxicity_0_1: 0.0,
            bins: Vec::new(),
        }
    }
}

/// Computes strictly causal Orderflow & Microstructure Footprint Imbalance state over up to 20
/// closed bars, utilizing overlapping closed M1 sub-bars via the intrabar tick rule when available
/// and transparently falling back to the OHLCV Close-Location-Value (CLV) proxy otherwise.
pub fn compute_microstructure_footprint(
    bars: &[Candle],
    m1_bars: Option<&[Candle]>,
    tick_size: f64,
) -> MicrostructureFootprintState {
    let closed_bars: Vec<&Candle> = bars.iter().filter(|b| b.is_closed).collect();
    if closed_bars.is_empty() {
        return MicrostructureFootprintState::default();
    }

    let eff_tick = if tick_size.is_finite() && tick_size > 0.0 {
        tick_size
    } else {
        0.01
    };
    let eps = (eff_tick * 1e-6).max(1e-9);
    let last_close_ms = closed_bars.last().map_or(0, |b| b.close_time_ms);
    let window = &closed_bars[closed_bars.len().saturating_sub(20)..];

    // Filter M1 bars causally (strictly closed and <= last_close_ms) and ensure chronological order
    let causal_m1: Vec<&Candle> = match m1_bars {
        Some(slice) => {
            let mut v: Vec<&Candle> = slice
                .iter()
                .filter(|m| m.is_closed && m.close_time_ms <= last_close_ms)
                .collect();
            v.sort_by_key(|m| m.close_time_ms);
            v
        }
        None => Vec::new(),
    };

    #[derive(Clone, Copy)]
    struct VolumeSlice {
        low: f64,
        high: f64,
        buy_vol: f64,
        sell_vol: f64,
    }

    let mut bar_deltas = Vec::with_capacity(window.len());
    let mut bar_vols = Vec::with_capacity(window.len());
    let mut bar_ranges = Vec::with_capacity(window.len());
    let mut bar_closes = Vec::with_capacity(window.len());
    let mut bar_opens = Vec::with_capacity(window.len());
    let mut elem_slices: Vec<VolumeSlice> = Vec::with_capacity(window.len() * 5);
    let mut last_bar_used_m1 = false;
    let mut prev_m1_tick_dir = 0.0f64;

    for (w_idx, bar) in window.iter().enumerate() {
        let b_open = bar.open.to_f64().unwrap_or(0.0);
        let b_high = bar.high.to_f64().unwrap_or(b_open);
        let b_low = bar.low.to_f64().unwrap_or(b_open);
        let b_close = bar.close.to_f64().unwrap_or(b_open);
        let b_vol = bar.volume.to_f64().unwrap_or(0.0).max(0.0);

        bar_opens.push(b_open);
        bar_closes.push(b_close);
        bar_ranges.push((b_high - b_low).max(0.0));
        bar_vols.push(b_vol);

        // Locate overlapping M1 bars in O(log M): m.close_time_ms in (bar.open_time_ms, bar.close_time_ms]
        let m1_start = causal_m1.partition_point(|m| m.close_time_ms <= bar.open_time_ms);
        let m1_end = causal_m1.partition_point(|m| m.close_time_ms <= bar.close_time_ms);
        let overlapping_m1 = if m1_end > m1_start {
            &causal_m1[m1_start..m1_end]
        } else {
            &[]
        };

        if !overlapping_m1.is_empty() {
            if w_idx + 1 == window.len() {
                last_bar_used_m1 = true;
            }
            let mut bar_buy = 0.0f64;
            let mut bar_sell = 0.0f64;
            for (j, m1) in overlapping_m1.iter().enumerate() {
                let mo = m1.open.to_f64().unwrap_or(0.0);
                let mh = m1.high.to_f64().unwrap_or(mo);
                let ml = m1.low.to_f64().unwrap_or(mo);
                let mc = m1.close.to_f64().unwrap_or(mo);
                let mv = m1.volume.to_f64().unwrap_or(0.0).max(0.0);
                let prev_mc = if j > 0 {
                    overlapping_m1[j - 1].close.to_f64().unwrap_or(mo)
                } else if m1_start > 0 {
                    causal_m1[m1_start - 1].close.to_f64().unwrap_or(mo)
                } else {
                    mo
                };

                let tick_dir = if mc > mo + eps {
                    1.0
                } else if mc < mo - eps {
                    -1.0
                } else if mc > prev_mc + eps {
                    1.0
                } else if mc < prev_mc - eps {
                    -1.0
                } else {
                    prev_m1_tick_dir
                };
                if tick_dir.abs() > 0.0 {
                    prev_m1_tick_dir = tick_dir;
                }
                let clv_m1 = ((2.0 * mc - mh - ml) / ((mh - ml).max(0.0) + eps)).clamp(-1.0, 1.0);
                let signed_frac = (0.70 * tick_dir + 0.30 * clv_m1).clamp(-1.0, 1.0);
                let buy_frac = 0.5 * (1.0 + signed_frac);
                let buy_v = mv * buy_frac;
                let sell_v = mv * (1.0 - buy_frac);
                bar_buy += buy_v;
                bar_sell += sell_v;
                elem_slices.push(VolumeSlice {
                    low: ml.min(mh),
                    high: mh.max(ml),
                    buy_vol: buy_v,
                    sell_vol: sell_v,
                });
            }
            bar_deltas.push(bar_buy - bar_sell);
        } else {
            // OHLCV Close-Location-Value proxy: CLV = (2*C - H - L) / (H - L + eps)
            let clv = ((2.0 * b_close - b_high - b_low) / ((b_high - b_low).max(0.0) + eps))
                .clamp(-1.0, 1.0);
            let buy_frac = 0.5 * (1.0 + clv);
            let buy_v = b_vol * buy_frac;
            let sell_v = b_vol * (1.0 - buy_frac);
            bar_deltas.push(buy_v - sell_v);
            elem_slices.push(VolumeSlice {
                low: b_low.min(b_high),
                high: b_high.max(b_low),
                buy_vol: buy_v,
                sell_vol: sell_v,
            });
        }
    }

    let delta_estimation_method = if last_bar_used_m1 {
        "M1_INTRABAR_TICK_RULE".to_string()
    } else {
        "OHLCV_CLV_PROXY".to_string()
    };

    let last_bar_delta = bar_deltas.last().copied().unwrap_or(0.0);
    let mut cvd_series = Vec::with_capacity(bar_deltas.len());
    let mut running_cvd = 0.0f64;
    for &d in &bar_deltas {
        running_cvd += d;
        cvd_series.push(running_cvd);
    }
    let cvd_20 = running_cvd;

    // OLS slope of cumulative volume delta across the window
    let w_len = cvd_series.len();
    let cvd_slope = if w_len >= 2 {
        let x_mean = (w_len - 1) as f64 / 2.0;
        let y_mean = cvd_series.iter().sum::<f64>() / w_len as f64;
        let mut num = 0.0f64;
        let mut den = 0.0f64;
        for (i, &y) in cvd_series.iter().enumerate() {
            let dx = i as f64 - x_mean;
            num += dx * (y - y_mean);
            den += dx * dx;
        }
        if den > 1e-12 {
            num / den
        } else {
            0.0
        }
    } else {
        0.0
    };

    let mean_vol = (bar_vols.iter().sum::<f64>() / w_len.max(1) as f64).max(eps);
    let mean_range = (bar_ranges.iter().sum::<f64>() / w_len.max(1) as f64).max(eff_tick);

    // Price vs CVD divergence classification (mutually exclusive by construction):
    // - "BULLISH_ABSORPTION": net price falls while estimated CVD rises (passive sellers absorbed).
    // - "BEARISH_EXHAUSTION": net price rises while estimated CVD falls (aggressive buying fading).
    let price_cvd_divergence = if w_len >= 4 {
        let price_net = bar_closes[w_len - 1] - bar_closes[0];
        if price_net < -0.25 * mean_range && cvd_slope > 0.02 * mean_vol {
            Some("BULLISH_ABSORPTION".to_string())
        } else if price_net > 0.25 * mean_range && cvd_slope < -0.02 * mean_vol {
            Some("BEARISH_EXHAUSTION".to_string())
        } else {
            None
        }
    } else {
        None
    };

    // Build 10-bin quantized price footprint ladder across [min_low, max_high]
    let num_bins = 10usize;
    let raw_min_low = elem_slices
        .iter()
        .map(|s| s.low)
        .fold(f64::INFINITY, f64::min);
    let raw_max_high = elem_slices
        .iter()
        .map(|s| s.high)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_span = eff_tick * (num_bins as f64);
    let (base_low, base_high) = if !raw_min_low.is_finite() || !raw_max_high.is_finite() {
        (0.0, min_span)
    } else if raw_max_high - raw_min_low < min_span {
        let mid = 0.5 * (raw_max_high + raw_min_low);
        (mid - 0.5 * min_span, mid + 0.5 * min_span)
    } else {
        (raw_min_low, raw_max_high)
    };
    let bin_width = ((base_high - base_low) / num_bins as f64).max(eps);

    let mut buy_bins = vec![0.0f64; num_bins];
    let mut sell_bins = vec![0.0f64; num_bins];

    for sl in &elem_slices {
        let span = sl.high - sl.low;
        if span <= eps {
            let idx = (((sl.low - base_low) / bin_width).floor() as isize)
                .clamp(0, (num_bins - 1) as isize) as usize;
            buy_bins[idx] += sl.buy_vol;
            sell_bins[idx] += sl.sell_vol;
        } else {
            let mut overlaps = [0.0f64; 10];
            let mut ov_sum = 0.0f64;
            for (k, ov_slot) in overlaps.iter_mut().enumerate() {
                let lo_k = base_low + (k as f64) * bin_width;
                let hi_k = if k + 1 == num_bins {
                    base_high
                } else {
                    base_low + ((k + 1) as f64) * bin_width
                };
                let ov = (sl.high.min(hi_k) - sl.low.max(lo_k)).max(0.0);
                *ov_slot = ov;
                ov_sum += ov;
            }
            if ov_sum > 0.0 {
                for k in 0..num_bins {
                    if overlaps[k] > 0.0 {
                        let w = overlaps[k] / ov_sum;
                        buy_bins[k] += sl.buy_vol * w;
                        sell_bins[k] += sl.sell_vol * w;
                    }
                }
            } else {
                let idx = (((0.5 * (sl.low + sl.high) - base_low) / bin_width).floor() as isize)
                    .clamp(0, (num_bins - 1) as isize) as usize;
                buy_bins[idx] += sl.buy_vol;
                sell_bins[idx] += sl.sell_vol;
            }
        }
    }

    let total_profile_vol: f64 = (0..num_bins).map(|k| buy_bins[k] + sell_bins[k]).sum();
    let min_active_bin_vol = (total_profile_vol / (num_bins as f64 * 20.0)).max(1e-6);
    let vol_floor = (total_profile_vol * 1e-4).max(1e-9);

    let mut bins = Vec::with_capacity(num_bins);
    for k in 0..num_bins {
        let p_lo = base_low + (k as f64) * bin_width;
        let p_hi = if k + 1 == num_bins {
            base_high
        } else {
            base_low + ((k + 1) as f64) * bin_width
        };
        let bv = buy_bins[k];
        let sv = sell_bins[k];
        // 3:1 diagonal footprint comparison: Ask[k] (buy_vol[k]) vs Bid[k-1] (sell_vol[k-1]),
        // and Bid[k] (sell_vol[k]) vs Ask[k+1] (buy_vol[k+1]).
        let diag_buy_ratio = if k > 0 {
            bv / sell_bins[k - 1].max(vol_floor)
        } else {
            1.0
        };
        let diag_sell_ratio = if k + 1 < num_bins {
            sv / buy_bins[k + 1].max(vol_floor)
        } else {
            1.0
        };
        let diagonal_buy_imbalance = k > 0 && bv >= min_active_bin_vol && diag_buy_ratio >= 3.0;
        let diagonal_sell_imbalance =
            k + 1 < num_bins && sv >= min_active_bin_vol && diag_sell_ratio >= 3.0;

        let raw_ratio = if diagonal_buy_imbalance {
            diag_buy_ratio
        } else if diagonal_sell_imbalance {
            diag_sell_ratio
        } else if bv + sv <= 1e-12 {
            0.0
        } else {
            bv.max(sv) / bv.min(sv).max(vol_floor)
        };

        bins.push(FootprintPriceBin {
            price_low: p_lo,
            price_high: p_hi,
            buy_vol: bv,
            sell_vol: sv,
            delta: bv - sv,
            imbalance_ratio: raw_ratio.min(99.0),
            diagonal_buy_imbalance,
            diagonal_sell_imbalance,
        });
    }

    // Count stacked diagonal imbalances (contiguous runs of >= 2 adjacent same-side diagonal imbalances)
    let mut stacked_imbalance_count = 0usize;
    let mut buy_run = 0usize;
    let mut sell_run = 0usize;
    for b in &bins {
        if b.diagonal_buy_imbalance {
            buy_run += 1;
        } else {
            if buy_run >= 2 {
                stacked_imbalance_count += buy_run;
            }
            buy_run = 0;
        }
        if b.diagonal_sell_imbalance {
            sell_run += 1;
        } else {
            if sell_run >= 2 {
                stacked_imbalance_count += sell_run;
            }
            sell_run = 0;
        }
    }
    if buy_run >= 2 {
        stacked_imbalance_count += buy_run;
    }
    if sell_run >= 2 {
        stacked_imbalance_count += sell_run;
    }

    // Volume Profile: Point of Control (POC) + 70% Value Area (VAL <= POC <= VAH)
    let mut poc_idx = num_bins / 2;
    let mut best_vol = -1.0f64;
    for (k, bin) in bins.iter().enumerate() {
        let tot = bin.buy_vol + bin.sell_vol;
        if tot > best_vol {
            best_vol = tot;
            poc_idx = k;
        }
    }
    let mut lo_idx = poc_idx;
    let mut hi_idx = poc_idx;
    let mut va_vol = bins[poc_idx].buy_vol + bins[poc_idx].sell_vol;
    let target_va_vol = 0.70 * total_profile_vol;
    while va_vol < target_va_vol && (lo_idx > 0 || hi_idx + 1 < num_bins) {
        let up_v = if hi_idx + 1 < num_bins {
            bins[hi_idx + 1].buy_vol + bins[hi_idx + 1].sell_vol
        } else {
            -1.0
        };
        let dn_v = if lo_idx > 0 {
            bins[lo_idx - 1].buy_vol + bins[lo_idx - 1].sell_vol
        } else {
            -1.0
        };
        if up_v >= dn_v && hi_idx + 1 < num_bins {
            hi_idx += 1;
            va_vol += up_v.max(0.0);
        } else if lo_idx > 0 {
            lo_idx -= 1;
            va_vol += dn_v.max(0.0);
        } else {
            break;
        }
    }
    let val_price = bins[lo_idx].price_low;
    let vah_price = bins[hi_idx].price_high.max(val_price);
    let poc_price = (0.5 * (bins[poc_idx].price_low + bins[poc_idx].price_high))
        .clamp(val_price, vah_price);

    // Key-Level Absorption Ratio in [0.0, 1.0]: effort (relative volume & wick rejection near extremes) vs net body move
    let recent_k = w_len.min(5);
    let mut abs_acc = 0.0f64;
    for i in (w_len - recent_k)..w_len {
        let rel_vol = bar_vols[i] / mean_vol;
        let rng = bar_ranges[i].max(eps);
        let body = (bar_closes[i] - bar_opens[i]).abs();
        let wick_frac = (1.0 - (body / rng)).clamp(0.0, 1.0);
        let near_va_edge = {
            let px = bar_closes[i];
            let dist_edge = (px - val_price).abs().min((px - vah_price).abs());
            if dist_edge <= mean_range {
                1.25
            } else {
                0.85
            }
        };
        let effort_vs_result = (rel_vol * (0.35 + 0.65 * wick_frac) * near_va_edge)
            / (0.5 + (body / mean_range));
        abs_acc += effort_vs_result;
    }
    let mean_effort = abs_acc / recent_k.max(1) as f64;
    let absorption_score = (1.0 - (-0.45 * mean_effort).exp()).clamp(0.0, 1.0);

    // Easley-Lopez de Prado volume-clock bucketed VPIN-lite Flow Toxicity in [0.0, 1.0]
    let vpin_toxicity_0_1 = if total_profile_vol <= 1e-12 {
        0.0
    } else {
        let n_vpin_buckets = 8usize;
        let bucket_cap = total_profile_vol / n_vpin_buckets as f64;
        let mut bucket_buy = 0.0f64;
        let mut bucket_sell = 0.0f64;
        let mut bucket_fill = 0.0f64;
        let mut abs_imb_sum = 0.0f64;

        for sl in &elem_slices {
            let mut rem_buy = sl.buy_vol;
            let mut rem_sell = sl.sell_vol;
            let mut rem_tot = rem_buy + rem_sell;
            while rem_tot > 1e-12 {
                let space = (bucket_cap - bucket_fill).max(0.0);
                if rem_tot >= space && space > 1e-12 {
                    let frac = space / rem_tot;
                    bucket_buy += rem_buy * frac;
                    bucket_sell += rem_sell * frac;
                    abs_imb_sum += (bucket_buy - bucket_sell).abs();
                    rem_buy *= 1.0 - frac;
                    rem_sell *= 1.0 - frac;
                    rem_tot = rem_buy + rem_sell;
                    bucket_buy = 0.0;
                    bucket_sell = 0.0;
                    bucket_fill = 0.0;
                } else {
                    bucket_buy += rem_buy;
                    bucket_sell += rem_sell;
                    bucket_fill += rem_tot;
                    break;
                }
            }
        }
        if bucket_fill > 1e-12 {
            abs_imb_sum += (bucket_buy - bucket_sell).abs();
        }
        (abs_imb_sum / total_profile_vol).clamp(0.0, 1.0)
    };

    MicrostructureFootprintState {
        hypothesis_only: true,
        provenance: "RESEARCH_HYPOTHESIS".to_string(),
        delta_estimation_method,
        last_bar_delta,
        cvd_20,
        cvd_slope,
        price_cvd_divergence,
        poc_price,
        vah_price,
        val_price,
        stacked_imbalance_count,
        absorption_score,
        vpin_toxicity_0_1,
        bins,
    }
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

        #[test]
        fn microstructure_footprint_invariants_hold_for_arbitrary_ohlcv(
            bases in proptest::collection::vec(1000i64..50_000i64, 5..30),
            ranges in proptest::collection::vec(2i64..400i64, 5..30),
            vols in proptest::collection::vec(10i64..5000i64, 5..30),
            clv_pct in proptest::collection::vec(0i64..100i64, 5..30),
        ) {
            let n = bases.len().min(ranges.len()).min(vols.len()).min(clv_pct.len());
            let mut bars = Vec::with_capacity(n);
            for i in 0..n {
                let lo = Decimal::new(bases[i], 2);
                let span = Decimal::new(ranges[i], 2);
                let hi = lo + span;
                let close = lo + (span * Decimal::from(clv_pct[i])) / dec!(100);
                let open = lo + span / dec!(2);
                bars.push(Candle {
                    symbol: "XAUUSD".into(),
                    timeframe: Timeframe::M5,
                    open_time_ms: (i as i64) * 300_000,
                    close_time_ms: ((i as i64) + 1) * 300_000,
                    open,
                    high: hi,
                    low: lo,
                    close,
                    volume: Decimal::from(vols[i]),
                    spread_ticks: 8,
                    is_closed: true,
                    source: "PROP".into(),
                    is_synthetic: true,
                });
            }
            let fp = compute_microstructure_footprint(&bars, None, 0.01);
            proptest::prop_assert!(fp.hypothesis_only);
            proptest::prop_assert_eq!(fp.provenance.as_str(), "RESEARCH_HYPOTHESIS");
            proptest::prop_assert_eq!(fp.delta_estimation_method.as_str(), "OHLCV_CLV_PROXY");
            proptest::prop_assert!((8..=12).contains(&fp.bins.len()));
            proptest::prop_assert!(fp.val_price <= fp.poc_price && fp.poc_price <= fp.vah_price);
            proptest::prop_assert!(fp.vpin_toxicity_0_1.is_finite() && (0.0..=1.0).contains(&fp.vpin_toxicity_0_1));
            proptest::prop_assert!(fp.absorption_score.is_finite() && (0.0..=1.0).contains(&fp.absorption_score));
        }
    }

    #[test]
    fn microstructure_footprint_distinguishes_m1_tick_rule_vs_clv_proxy_and_ignores_future_m1() {
        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 24, 42);
        let fp_clv = compute_microstructure_footprint(&bars, None, 0.01);
        assert!(fp_clv.hypothesis_only);
        assert_eq!(fp_clv.provenance, "RESEARCH_HYPOTHESIS");
        assert_eq!(fp_clv.delta_estimation_method, "OHLCV_CLV_PROXY");
        assert!((8..=12).contains(&fp_clv.bins.len()));
        assert!(fp_clv.val_price <= fp_clv.poc_price && fp_clv.poc_price <= fp_clv.vah_price);
        assert!((0.0..=1.0).contains(&fp_clv.vpin_toxicity_0_1));
        assert!((0.0..=1.0).contains(&fp_clv.absorption_score));

        // Construct overlapping M1 sub-bars for the final M5 bar with strong aggressive buying
        let last = bars.last().unwrap();
        let mut m1_bars = Vec::new();
        for k in 0..5i64 {
            let t_open = last.open_time_ms + k * 60_000;
            let t_close = t_open + 60_000;
            let base = last.low + Decimal::new(k * 20, 2);
            m1_bars.push(Candle {
                symbol: "XAUUSD".into(),
                timeframe: Timeframe::M1,
                open_time_ms: t_open,
                close_time_ms: t_close,
                open: base,
                high: base + dec!(0.60),
                low: base,
                close: base + dec!(0.58), // Strong uptick M1 close near high
                volume: dec!(400),
                spread_ticks: 6,
                is_closed: true,
                source: "M1_TEST".into(),
                is_synthetic: true,
            });
        }
        let fp_m1 = compute_microstructure_footprint(&bars, Some(&m1_bars), 0.01);
        assert!(fp_m1.hypothesis_only);
        assert_eq!(fp_m1.provenance, "RESEARCH_HYPOTHESIS");
        assert_eq!(fp_m1.delta_estimation_method, "M1_INTRABAR_TICK_RULE");
        assert!(fp_m1.last_bar_delta > 0.0);
        assert!((fp_m1.last_bar_delta - fp_clv.last_bar_delta).abs() > 1.0);
        assert!(fp_m1.val_price <= fp_m1.poc_price && fp_m1.poc_price <= fp_m1.vah_price);
        assert!((0.0..=1.0).contains(&fp_m1.vpin_toxicity_0_1));

        // Appending future M1 bars (close_time_ms > last.close_time_ms) MUST be strictly ignored (zero lookahead!)
        let mut m1_with_future = m1_bars.clone();
        m1_with_future.push(Candle {
            symbol: "XAUUSD".into(),
            timeframe: Timeframe::M1,
            open_time_ms: last.close_time_ms,
            close_time_ms: last.close_time_ms + 60_000,
            open: dec!(2700.00),
            high: dec!(2750.00),
            low: dec!(2600.00),
            close: dec!(2601.00),
            volume: dec!(999_999),
            spread_ticks: 50,
            is_closed: true,
            source: "FUTURE_LEAK".into(),
            is_synthetic: true,
        });
        let fp_m1_future = compute_microstructure_footprint(&bars, Some(&m1_with_future), 0.01);
        assert_eq!(fp_m1, fp_m1_future);
    }

    #[test]
    fn microstructure_footprint_detects_stacked_diagonal_imbalances_and_divergence() {
        // Price climbs monotonically in price across 8 bars while closing near bar lows on heavy volume -> negative CVD slope while price rises => BEARISH_EXHAUSTION
        let mut bars = Vec::new();
        for i in 0..8i64 {
            let base = dec!(2650.00) + Decimal::new(i * 100, 2); // +1.00 higher each bar
            bars.push(Candle {
                symbol: "XAUUSD".into(),
                timeframe: Timeframe::M5,
                open_time_ms: i * 300_000,
                close_time_ms: (i + 1) * 300_000,
                open: base + dec!(1.80),
                high: base + dec!(2.00),
                low: base,
                close: base + dec!(0.10), // CLV strongly negative (-0.90) despite rising price!
                volume: dec!(1000),
                spread_ticks: 8,
                is_closed: true,
                source: "DIV_TEST".into(),
                is_synthetic: true,
            });
        }
        let fp = compute_microstructure_footprint(&bars, None, 0.01);
        assert!(fp.cvd_20 < 0.0);
        assert!(fp.cvd_slope < 0.0);
        assert_eq!(
            fp.price_cvd_divergence.as_deref(),
            Some("BEARISH_EXHAUSTION")
        );
        assert!(fp.vpin_toxicity_0_1 > 0.70 && fp.vpin_toxicity_0_1 <= 1.0);

        // One-sided aggressive staircase rally -> stacked 3:1 diagonal buy imbalances
        let mut rally = Vec::new();
        for i in 0..10i64 {
            let lo = dec!(2650.00) + Decimal::new(i * 100, 2);
            rally.push(Candle {
                symbol: "XAUUSD".into(),
                timeframe: Timeframe::M5,
                open_time_ms: i * 300_000,
                close_time_ms: (i + 1) * 300_000,
                open: lo,
                high: lo + dec!(1.00),
                low: lo,
                close: lo + dec!(0.99), // ~99% buy volume in every price bin!
                volume: dec!(1500),
                spread_ticks: 6,
                is_closed: true,
                source: "RALLY_TEST".into(),
                is_synthetic: true,
            });
        }
        let fp_rally = compute_microstructure_footprint(&rally, None, 0.01);
        assert!(fp_rally.stacked_imbalance_count >= 2);
        assert!(fp_rally.bins.iter().any(|b| b.diagonal_buy_imbalance));
    }
}
