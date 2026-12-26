//! Everything kept for one bar length: bars, swings, averages. Memory is bounded.
use crate::indicators::{Atr, Efficiency, Ema};
use crate::swings::{RawSwing, SwingDetector};
use traddy_domain::*;

const KEEP_BARS: usize = 1_000;
const KEEP_SWINGS: usize = 200;

pub(crate) struct Series {
    tf: Tf,
    bars: Vec<Bar>,
    swings: Vec<Swing>,
    detector: SwingDetector,
    ema_fast: Ema,
    ema_slow: Ema,
    atr: Atr,
    efficiency: Efficiency,
    /// Last swing price in ticks: high, low.
    last: [Option<i64>; 2],
}

/// Drops the oldest items in blocks, so the average cost of a push stays constant.
pub(crate) fn push_bounded<T>(v: &mut Vec<T>, item: T, keep: usize) {
    v.push(item);
    if v.len() >= keep * 2 {
        v.drain(..v.len() - keep);
    }
}

pub(crate) fn tail<T>(v: &[T], keep: usize) -> &[T] {
    &v[v.len().saturating_sub(keep)..]
}

impl Series {
    pub fn new(tf: Tf, cfg: &crate::SignalConfig) -> Self {
        Self {
            tf,
            bars: Vec::new(),
            swings: Vec::new(),
            detector: SwingDetector::new(cfg.swing_left, cfg.swing_right),
            ema_fast: Ema::new(20),
            ema_slow: Ema::new(50),
            atr: Atr::new(14),
            efficiency: Efficiency::new(20),
            last: [None, None],
        }
    }

    pub fn push(&mut self, bar: &Bar, known_at: Ms, inst: &Instrument) -> [Option<RawSwing>; 2] {
        push_bounded(&mut self.bars, *bar, KEEP_BARS);
        self.ema_fast.update(bar.c as f64);
        self.ema_slow.update(bar.c as f64);
        self.atr.update(bar.h as f64, bar.l as f64, bar.c as f64);
        self.efficiency.update(bar.c as f64);
        let found = self.detector.push(bar);
        for s in found.iter().flatten() {
            let slot = &mut self.last[usize::from(s.kind == SwingKind::Low)];
            let label = match (slot.map(|p| s.ticks.cmp(&p)), s.kind) {
                (None, _) => "",
                (Some(std::cmp::Ordering::Equal), _) => "EQ",
                (Some(std::cmp::Ordering::Greater), SwingKind::High) => "HH",
                (Some(std::cmp::Ordering::Less), SwingKind::High) => "LH",
                (Some(std::cmp::Ordering::Greater), SwingKind::Low) => "HL",
                (Some(std::cmp::Ordering::Less), SwingKind::Low) => "LL",
            };
            *slot = Some(s.ticks);
            let swing = Swing { tf: self.tf, t: s.t, price: inst.to_price(s.ticks), kind: s.kind, confirmed_at: known_at, label: label.into() };
            push_bounded(&mut self.swings, swing, KEEP_SWINGS);
        }
        found
    }

    pub fn reset_swing_window(&mut self) {
        self.detector.reset();
    }
    pub fn bars(&self) -> &[Bar] {
        &self.bars
    }
    pub fn swings(&self) -> &[Swing] {
        tail(&self.swings, KEEP_SWINGS)
    }
    pub fn atr_ticks(&self) -> Option<f64> {
        self.atr.value()
    }

    pub fn structure(&self, inst: &Instrument) -> TfStructure {
        let last_two = |kind: SwingKind| {
            let mut it = self.swings.iter().rev().filter(move |s| s.kind == kind);
            (it.next(), it.next())
        };
        let ((h1, h0), (l1, l0)) = (last_two(SwingKind::High), last_two(SwingKind::Low));
        let trend = match (h1, h0, l1, l0, self.bars.last()) {
            (Some(h1), Some(h0), Some(l1), Some(l0), Some(b)) => {
                let close = inst.to_price(b.c);
                if h1.price > h0.price && l1.price > l0.price && close >= l1.price {
                    Trend::Up
                } else if h1.price < h0.price && l1.price < l0.price && close <= h1.price {
                    Trend::Down
                } else {
                    // Also a trend whose last swing has just been closed through: it is no longer a clean trend.
                    Trend::Range
                }
            }
            _ => Trend::Unknown,
        };
        let price = |x: Option<f64>| x.map(|v| v * inst.tick_size).filter(|v| v.is_finite());
        TfStructure {
            tf: self.tf,
            trend,
            last_high: h1.map(|s| s.price),
            last_low: l1.map(|s| s.price),
            efficiency: self.efficiency.value(),
            ema_fast: price(self.ema_fast.value()),
            ema_slow: price(self.ema_slow.value()),
            atr: price(self.atr.value()),
        }
    }
}

pub(crate) fn unknown_structure(tf: Tf) -> TfStructure {
    TfStructure { tf, trend: Trend::Unknown, last_high: None, last_low: None, efficiency: None, ema_fast: None, ema_slow: None, atr: None }
}
