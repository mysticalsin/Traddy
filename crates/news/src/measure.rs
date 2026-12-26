//! Price moves after a moment, in units of the 15-minute average range known just before it.
use traddy_domain::*;

const ATR_BARS: usize = 14;
const M15: Ms = 15 * MINUTE;

/// Bars that had closed by the study's clock. Nothing here can see further.
pub struct Market<'a> {
    pub bars: &'a [Bar],
    pub tf: Ms,
    pub clock: Ms,
}

pub struct Anchor<'a> {
    market: &'a Market<'a>,
    at: Ms,
    /// First bar that opens at or after the release.
    first: usize,
    base: f64,
    atr: f64,
}

pub struct Reading {
    pub moved: f64,
    pub up: f64,
    pub down: f64,
}

/// 17:00 New York at the end of the trading day that contains `t`.
pub fn session_end(t: Ms) -> Ms {
    let start = trading_day_start(t);
    Zone::NewYork.from_local(Zone::NewYork.to_local(start) + DAY)
}

impl<'a> Market<'a> {
    /// Number of bars closed by `t`.
    fn closed_by(&self, t: Ms) -> usize {
        self.bars.partition_point(|b| b.t + self.tf <= t)
    }

    /// Average true range of the last complete 15-minute bars before `t`, in ticks.
    fn atr(&self, t: Ms) -> Option<f64> {
        let mut buckets: Vec<(Ms, i64, i64, i64)> = Vec::with_capacity(ATR_BARS + 2); // start, high, low, close
        for b in self.bars[..self.closed_by(t)].iter().rev() {
            let start = b.t.div_euclid(M15) * M15;
            if start + M15 > t {
                continue;
            }
            let full = buckets.len() == ATR_BARS + 1;
            match buckets.last_mut() {
                Some(k) if k.0 == start => (k.1, k.2) = (k.1.max(b.h), k.2.min(b.l)),
                _ if full => break,
                _ => buckets.push((start, b.h, b.l, b.c)),
            }
        }
        if buckets.len() < ATR_BARS + 1 {
            return None;
        }
        let sum: f64 = buckets.windows(2).map(|w| (w[0].1.max(w[1].3) - w[0].2.min(w[1].3)) as f64).sum();
        Some(sum / ATR_BARS as f64).filter(|a| *a > 0.0)
    }

    /// Baseline and range for a release at `at`, or why it cannot be measured.
    pub fn anchor(&'a self, at: Ms) -> Result<Anchor<'a>, String> {
        let known = self.closed_by(at);
        let fresh = known.checked_sub(1).map(|i| self.bars[i]).filter(|b| at - (b.t + self.tf) < M15);
        let Some(last) = fresh else {
            return Err("There is no price in the 15 minutes before the release.".into());
        };
        let atr = self.atr(at).ok_or("There are not enough earlier bars to measure the usual range.")?;
        let first = known + usize::from(self.bars.get(known).is_some_and(|b| b.t < at));
        Ok(Anchor { market: self, at, first, base: last.c as f64, atr })
    }
}

impl Anchor<'_> {
    /// Move and excursions after `minutes`. `None` when the bars do not reach that far, have a hole there, or
    /// are longer than the window.
    pub fn after(&self, minutes: u32) -> Option<Reading> {
        let span = minutes as i64 * MINUTE;
        // One missing minute should not cost a four-hour window, but a one-minute window needs its own bar.
        let slack = self.market.tf.max((span / 3).min(5 * MINUTE));
        if span < self.market.tf { None } else { self.until(self.at + span, slack) }
    }

    /// Until 17:00 New York. Markets that close up to an hour earlier use their last price.
    pub fn to_session_end(&self) -> Option<Reading> {
        self.until(session_end(self.at), HOUR + 1)
    }

    fn until(&self, end: Ms, slack: Ms) -> Option<Reading> {
        let m = self.market;
        if end > m.clock {
            return None;
        }
        let bars = m.bars.get(self.first..m.closed_by(end))?;
        let last = bars.last().filter(|b| end - (b.t + m.tf) < slack)?;
        let high = bars.iter().map(|b| b.h).max()? as f64;
        let low = bars.iter().map(|b| b.l).min()? as f64;
        Some(Reading {
            moved: (last.c as f64 - self.base) / self.atr,
            up: ((high - self.base) / self.atr).max(0.0),
            down: ((self.base - low) / self.atr).max(0.0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Flat minute bars with a range of 10 ticks around 1000.
    pub fn flat(from: Ms, n: i64) -> Vec<Bar> {
        (0..n).map(|i| Bar { t: from + i * MINUTE, o: 1000, h: 1005, l: 995, c: 1000, v: 0, s: 0 }).collect()
    }

    #[test]
    fn moves_are_measured_from_the_last_close_before_the_release() {
        let from = utc(2026, 3, 10, 6, 0);
        let mut bars = flat(from, 600);
        let at = from + 300 * MINUTE;
        // The bar that opens at the release jumps; the one before it is the baseline.
        for b in &mut bars[300..] {
            (b.o, b.h, b.l, b.c) = (1000, 1040, 990, 1030);
        }
        let m = Market { bars: &bars, tf: MINUTE, clock: from + 600 * MINUTE };
        let a = m.anchor(at).unwrap();
        let r = a.after(1).unwrap();
        assert_eq!((r.moved, r.up, r.down), (3.0, 4.0, 1.0));
        assert!(a.after(240).is_some());
    }

    #[test]
    fn nothing_after_the_clock_and_no_holes() {
        let from = utc(2026, 3, 10, 6, 0);
        let mut bars = flat(from, 400);
        let at = from + 300 * MINUTE;
        let m = Market { bars: &bars, tf: MINUTE, clock: at + 5 * MINUTE };
        let a = m.anchor(at).unwrap();
        assert!(a.after(5).is_some() && a.after(15).is_none() && a.to_session_end().is_none());
        assert!(m.anchor(from).is_err() && m.anchor(from + 30 * MINUTE).is_err());
        assert!(m.anchor(from + 1000 * MINUTE).is_err(), "stale baseline");
        bars.drain(310..330);
        let m = Market { bars: &bars, tf: MINUTE, clock: from + 400 * MINUTE };
        let a = m.anchor(at).unwrap();
        assert!(a.after(15).is_none() && a.after(30).is_none() && a.after(60).is_some());
    }

    #[test]
    fn long_bars_cannot_answer_short_windows_and_flat_prices_have_no_unit() {
        let from = utc(2026, 3, 9, 0, 0);
        let bars: Vec<Bar> = (0..60).map(|i| Bar { t: from + i * M15, o: 100, h: 101, l: 99, c: 100, v: 0, s: 0 }).collect();
        let m = Market { bars: &bars, tf: M15, clock: from + 60 * M15 };
        let a = m.anchor(from + 30 * M15).unwrap();
        assert!(a.after(5).is_none() && a.after(15).is_some());
        let dead: Vec<Bar> = bars.iter().map(|b| Bar { h: 100, l: 100, ..*b }).collect();
        assert!(Market { bars: &dead, tf: M15, clock: m.clock }.anchor(from + 30 * M15).is_err());
        assert!(Market { bars: &[], tf: M15, clock: m.clock }.anchor(from).is_err());
    }

    #[test]
    fn session_ends_at_five_in_new_york_on_both_sides_of_the_clock_change() {
        assert_eq!(session_end(utc(2026, 3, 6, 13, 30)), utc(2026, 3, 6, 22, 0));
        assert_eq!(session_end(utc(2026, 3, 9, 12, 30)), utc(2026, 3, 9, 21, 0));
        assert_eq!(session_end(utc(2026, 3, 8, 12, 0)), utc(2026, 3, 8, 21, 0));
    }
}
