//! Indicator state for one bar length, fed one closed bar at a time. Everything is in ticks, so mirrored
//! prices give mirrored numbers.
use std::collections::VecDeque;
use traddy_domain::*;

/// Longest window a rule may ask for.
pub const MAX_LENGTH: u32 = 500;
pub const ATR_LENGTH: u32 = 14;
/// Volatility is ranked against this many earlier bars.
pub const RANK_WINDOW: usize = 100;
/// A channel or a crossing also needs the bar before its window.
const KEEP: usize = MAX_LENGTH as usize + 2;

/// Wilder's running average, seeded with the plain average of its first `n` values.
#[derive(Debug, Clone)]
struct Smooth {
    n: u32,
    alpha: f64,
    seen: u32,
    value: f64,
    prev: Option<f64>,
}

impl Smooth {
    fn new(n: u32, alpha: f64) -> Self {
        Self { n, alpha, seen: 0, value: 0.0, prev: None }
    }
    fn push(&mut self, x: f64) {
        self.prev = self.get();
        self.seen = self.seen.saturating_add(1);
        // Written as a correction so a flat market gives exactly the price, without rounding noise.
        let step = if self.seen <= self.n { 1.0 / self.seen as f64 } else { self.alpha };
        self.value += step * (x - self.value);
    }
    fn get(&self) -> Option<f64> {
        (self.seen >= self.n).then_some(self.value)
    }
}

#[derive(Debug, Clone)]
struct RsiState {
    n: u32,
    gain: Smooth,
    loss: Smooth,
}

/// The last confirmed swing on one side and how long ago a bar first closed beyond it.
#[derive(Debug, Clone, Default)]
struct BreakState {
    broken: Option<Ms>,
    age: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct TfState {
    pub tf: Tf,
    bars: VecDeque<Bar>,
    atr: Smooth,
    atr_history: VecDeque<f64>,
    emas: Vec<Smooth>,
    rsis: Vec<RsiState>,
    up: BreakState,
    down: BreakState,
}

impl TfState {
    pub fn new(tf: Tf) -> Self {
        Self {
            tf,
            bars: VecDeque::new(),
            atr: Smooth::new(ATR_LENGTH, 1.0 / ATR_LENGTH as f64),
            atr_history: VecDeque::new(),
            emas: Vec::new(),
            rsis: Vec::new(),
            up: BreakState::default(),
            down: BreakState::default(),
        }
    }

    pub fn need_ema(&mut self, n: u32) {
        if !self.emas.iter().any(|e| e.n == n) {
            self.emas.push(Smooth::new(n, 2.0 / (n as f64 + 1.0)));
        }
    }
    pub fn need_rsi(&mut self, n: u32) {
        if !self.rsis.iter().any(|r| r.n == n) {
            let s = Smooth::new(n, 1.0 / n as f64);
            self.rsis.push(RsiState { n, gain: s.clone(), loss: s });
        }
    }

    /// Takes in every bar not seen yet. Bars that repeat or go back in time are ignored.
    pub fn feed(&mut self, bars: &[Bar], swings: &[Swing], instrument: &Instrument) {
        let last = self.bars.back().map_or(Ms::MIN, |b| b.t);
        for b in &bars[bars.partition_point(|b| b.t <= last)..] {
            self.push(b, swings, instrument);
        }
    }

    fn push(&mut self, b: &Bar, swings: &[Swing], instrument: &Instrument) {
        let prev = self.bars.back().copied();
        let (hi, lo) = match prev {
            Some(p) => (b.h.max(p.c), b.l.min(p.c)),
            None => (b.h, b.l),
        };
        self.atr.push((hi - lo) as f64);
        if let Some(a) = self.atr.get() {
            self.atr_history.push_back(a);
            if self.atr_history.len() > RANK_WINDOW + 1 {
                self.atr_history.pop_front();
            }
        }
        for e in &mut self.emas {
            e.push(b.c as f64);
        }
        if let Some(p) = prev {
            let d = (b.c - p.c) as f64;
            for r in &mut self.rsis {
                r.gain.push(d.max(0.0));
                r.loss.push((-d).max(0.0));
            }
        }
        // A swing counts only once its confirming bars have closed, so a late caller cannot see it early.
        let known = b.t + self.tf.ms();
        for (kind, sign, state) in [(SwingKind::High, 1, &mut self.up), (SwingKind::Low, -1, &mut self.down)] {
            state.age = state.age.map(|a| a.saturating_add(1));
            let level = swings.iter().rev().find(|s| s.kind == kind && s.confirmed_at <= known && s.t < b.t);
            if let Some(s) = level
                && state.broken != Some(s.t)
                && (b.c - instrument.to_ticks(s.price)) * sign > 0
            {
                *state = BreakState { broken: Some(s.t), age: Some(0) };
            }
        }
        self.bars.push_back(*b);
        if self.bars.len() > KEEP {
            self.bars.pop_front();
        }
    }

    pub fn last(&self) -> Option<&Bar> {
        self.bars.back()
    }
    pub fn before_last(&self) -> Option<&Bar> {
        self.bars.len().checked_sub(2).map(|i| &self.bars[i])
    }
    /// Open time of the bar `n` places from the end; the oldest one kept when there are fewer.
    pub fn open_of_last(&self, n: u32) -> Option<Ms> {
        let i = self.bars.len().saturating_sub(n.max(1) as usize);
        self.bars.get(i).map(|b| b.t)
    }
    pub fn atr(&self) -> Option<f64> {
        self.atr.get()
    }

    /// Average now and one bar earlier.
    pub fn ma(&self, kind: MaKind, n: u32) -> (Option<f64>, Option<f64>) {
        match kind {
            MaKind::Ema => self.emas.iter().find(|e| e.n == n).map_or((None, None), |e| (e.get(), e.prev)),
            MaKind::Sma => (self.sma(n, 0), self.sma(n, 1)),
        }
    }
    fn sma(&self, n: u32, back: usize) -> Option<f64> {
        let end = self.bars.len().checked_sub(back)?;
        let from = end.checked_sub(n as usize)?;
        // Summed as i128 so absurd prices cannot overflow.
        let sum: i128 = self.bars.range(from..end).map(|b| b.c as i128).sum();
        (n > 0).then_some(sum as f64 / n as f64)
    }

    /// 50 when nothing moved, so a flat market looks neither strong nor weak.
    pub fn rsi(&self, n: u32) -> Option<f64> {
        let r = self.rsis.iter().find(|r| r.n == n)?;
        let (g, l) = (r.gain.get()?, r.loss.get()?);
        Some(if g + l > 0.0 { 100.0 * g / (g + l) } else { 50.0 })
    }

    /// Highest high and lowest low of the `n` bars before the last one.
    pub fn channel(&self, n: u32) -> Option<(i64, i64)> {
        let end = self.bars.len().checked_sub(1)?;
        let from = end.checked_sub(n as usize)?;
        let window = || self.bars.range(from..end);
        Some((window().map(|b| b.h).max()?, window().map(|b| b.l).min()?))
    }

    /// Net movement divided by the distance travelled over `n` bars. 0 when nothing moved.
    pub fn efficiency(&self, n: u32) -> Option<f64> {
        let last = self.bars.len().checked_sub(1)?;
        let from = last.checked_sub(n as usize)?;
        let net = (self.bars[last].c - self.bars[from].c).unsigned_abs() as f64;
        let path: f64 = (from..last).map(|i| (self.bars[i + 1].c - self.bars[i].c).unsigned_abs() as f64).sum();
        Some(if path > 0.0 { net / path } else { 0.0 })
    }

    /// Share of the previous [`RANK_WINDOW`] average true ranges that were no larger than this one.
    pub fn atr_rank(&self) -> Option<f64> {
        if self.atr_history.len() <= RANK_WINDOW {
            return None;
        }
        let now = *self.atr_history.back()?;
        let n = self.atr_history.iter().take(RANK_WINDOW).filter(|a| **a <= now + 1e-9).count();
        Some(100.0 * n as f64 / RANK_WINDOW as f64)
    }

    /// Bars since a close first went beyond the last confirmed swing. 0 means the last bar did it.
    pub fn break_age(&self, direction: Direction) -> Option<u32> {
        match direction {
            Direction::Long => self.up.age,
            Direction::Short => self.down.age,
        }
    }
}
