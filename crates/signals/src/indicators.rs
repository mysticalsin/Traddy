//! Incremental indicators. Each takes one closed value at a time and never looks ahead. A value that is not a
//! finite number is skipped, so one bad input cannot poison everything after it.
use std::collections::VecDeque;

#[derive(Debug, Clone)]
pub struct Sma {
    period: usize,
    window: VecDeque<f64>,
    sum: f64,
}

impl Sma {
    pub fn new(period: usize) -> Self {
        let period = period.max(1);
        Self { period, window: VecDeque::with_capacity(period.min(4096)), sum: 0.0 }
    }
    pub fn update(&mut self, x: f64) -> Option<f64> {
        if x.is_finite() {
            if self.window.len() == self.period {
                self.sum -= self.window.pop_front().unwrap_or(0.0);
            }
            self.window.push_back(x);
            self.sum += x;
        }
        self.value()
    }
    pub fn value(&self) -> Option<f64> {
        (self.window.len() == self.period).then_some(self.sum / self.period as f64)
    }
}

/// Exponential average, started from the simple average of its first `period` values.
#[derive(Debug, Clone)]
pub struct Ema {
    period: usize,
    seen: usize,
    acc: f64,
}

impl Ema {
    pub fn new(period: usize) -> Self {
        Self { period: period.max(1), seen: 0, acc: 0.0 }
    }
    pub fn update(&mut self, x: f64) -> Option<f64> {
        if x.is_finite() {
            if self.seen < self.period {
                self.seen += 1;
                self.acc += (x - self.acc) / self.seen as f64;
            } else {
                self.acc += (x - self.acc) * 2.0 / (self.period as f64 + 1.0);
            }
        }
        self.value()
    }
    pub fn value(&self) -> Option<f64> {
        (self.seen >= self.period).then_some(self.acc)
    }
}

/// Wilder's running average: the simple average first, then each new value weighs one part in `period`.
#[derive(Debug, Clone)]
struct Wilder {
    period: usize,
    seen: usize,
    acc: f64,
}

impl Wilder {
    fn new(period: usize) -> Self {
        Self { period: period.max(1), seen: 0, acc: 0.0 }
    }
    fn update(&mut self, x: f64) {
        self.seen = (self.seen + 1).min(self.period);
        self.acc += (x - self.acc) / self.seen as f64;
    }
    fn value(&self) -> Option<f64> {
        (self.seen >= self.period).then_some(self.acc)
    }
}

/// Average true range.
#[derive(Debug, Clone)]
pub struct Atr {
    prev_close: Option<f64>,
    avg: Wilder,
}

impl Atr {
    pub fn new(period: usize) -> Self {
        Self { prev_close: None, avg: Wilder::new(period) }
    }
    pub fn update(&mut self, h: f64, l: f64, c: f64) -> Option<f64> {
        if h.is_finite() && l.is_finite() && c.is_finite() {
            let p = self.prev_close.unwrap_or(c);
            self.avg.update((h - l).max((h - p).abs()).max((l - p).abs()));
            self.prev_close = Some(c);
        }
        self.value()
    }
    pub fn value(&self) -> Option<f64> {
        self.avg.value()
    }
}

/// Relative strength index, 0 to 100. A market that has not moved reads 50.
#[derive(Debug, Clone)]
pub struct Rsi {
    prev: Option<f64>,
    up: Wilder,
    down: Wilder,
}

impl Rsi {
    pub fn new(period: usize) -> Self {
        Self { prev: None, up: Wilder::new(period), down: Wilder::new(period) }
    }
    pub fn update(&mut self, c: f64) -> Option<f64> {
        if c.is_finite() {
            if let Some(p) = self.prev {
                self.up.update((c - p).max(0.0));
                self.down.update((p - c).max(0.0));
            }
            self.prev = Some(c);
        }
        self.value()
    }
    pub fn value(&self) -> Option<f64> {
        let (u, d) = (self.up.value()?, self.down.value()?);
        Some(if u + d > 0.0 { 100.0 * u / (u + d) } else { 50.0 })
    }
}

/// Net movement divided by total movement over the last `period` steps, 0 to 1.
#[derive(Debug, Clone)]
pub struct Efficiency {
    period: usize,
    closes: VecDeque<f64>,
}

impl Efficiency {
    pub fn new(period: usize) -> Self {
        Self { period: period.max(1), closes: VecDeque::with_capacity(period.min(4096) + 2) }
    }
    pub fn update(&mut self, c: f64) {
        if c.is_finite() {
            self.closes.push_back(c);
            if self.closes.len() > self.period + 1 {
                self.closes.pop_front();
            }
        }
    }
    /// Summed on demand: it is read far less often than it is fed, and a running sum would drift.
    pub fn value(&self) -> Option<f64> {
        if self.closes.len() <= self.period {
            return None;
        }
        let total: f64 = self.closes.iter().zip(self.closes.iter().skip(1)).map(|(a, b)| (b - a).abs()).sum();
        let net = (self.closes.back()? - self.closes.front()?).abs();
        Some(if total > 0.0 { net / total } else { 0.0 })
    }
}

/// Volume-weighted average price since the last reset.
#[derive(Debug, Clone, Default)]
pub struct Vwap {
    pv: f64,
    v: f64,
}

impl Vwap {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    pub fn update(&mut self, price: f64, volume: f64) {
        if price.is_finite() && volume.is_finite() && volume > 0.0 {
            self.pv += price * volume;
            self.v += volume;
        }
    }
    pub fn value(&self) -> Option<f64> {
        (self.v > 0.0).then_some(self.pv / self.v)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Option<f64>, b: f64) {
        assert!(a.is_some_and(|a| (a - b).abs() < 1e-9), "{a:?} is not {b}");
    }

    #[test]
    fn averages_match_hand_calculation() {
        let mut s = Sma::new(3);
        let mut e = Ema::new(3);
        assert_eq!(s.update(1.0), None);
        s.update(2.0);
        near(s.update(6.0), 3.0);
        near(s.update(7.0), 5.0);
        for x in [1.0, 2.0] {
            assert_eq!(e.update(x), None);
        }
        near(e.update(6.0), 3.0);
        near(e.update(7.0), 5.0); // 3 + (7 - 3) / 2
    }

    #[test]
    fn atr_uses_the_previous_close_and_wilder_smoothing() {
        let mut a = Atr::new(2);
        assert_eq!(a.update(10.0, 8.0, 9.0), None); // 2
        near(a.update(15.0, 14.0, 15.0), 4.0); // gap up: 15 - 9 = 6, average (2 + 6) / 2
        near(a.update(15.0, 13.0, 14.0), 3.0); // 4 + (2 - 4) / 2
    }

    #[test]
    fn rsi_limits_and_flat_market() {
        let feed = |xs: &[f64]| {
            let mut r = Rsi::new(3);
            xs.iter().fold(None, |_, x| r.update(*x))
        };
        assert_eq!(feed(&[1.0, 2.0, 3.0]), None);
        near(feed(&[1.0, 2.0, 3.0, 4.0]), 100.0);
        near(feed(&[4.0, 3.0, 2.0, 1.0]), 0.0);
        near(feed(&[4.0; 9]), 50.0);
        near(feed(&[1.0, 3.0, 2.0, 2.0]), 100.0 * 2.0 / 3.0);
    }

    #[test]
    fn efficiency_and_vwap_never_divide_by_zero() {
        let mut e = Efficiency::new(2);
        for x in [5.0, 5.0, 5.0] {
            e.update(x);
        }
        near(e.value(), 0.0);
        e.update(7.0);
        near(e.value(), 1.0);
        e.update(6.0);
        near(e.value(), 1.0 / 3.0);
        let mut v = Vwap::default();
        v.update(100.0, 0.0);
        assert_eq!(v.value(), None);
        v.update(100.0, 1.0);
        v.update(103.0, 2.0);
        near(v.value(), 102.0);
    }

    #[test]
    fn numbers_that_are_not_numbers_are_skipped() {
        let (mut e, mut s, mut a, mut r) = (Ema::new(1), Sma::new(1), Atr::new(1), Rsi::new(1));
        for x in [1.0, f64::NAN, f64::INFINITY, 2.0] {
            e.update(x);
            s.update(x);
            a.update(x, x, x);
            r.update(x);
        }
        near(e.value(), 2.0);
        near(s.value(), 2.0);
        near(a.value(), 1.0);
        near(r.value(), 100.0);
    }
}
