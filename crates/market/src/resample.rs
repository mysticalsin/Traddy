//! Builds longer bars from shorter ones, all at once or one bar at a time, with identical results.
use traddy_domain::*;

/// Instant at which the `tf` bar opening at `open` ends. Four-hour and daily bars stop at the end of the trading
/// day, which is 23 or 25 hours long when New York changes its clocks.
pub fn period_end(tf: Tf, open: Ms) -> Ms {
    let end = open + tf.ms();
    if tf.minutes() <= 60 {
        return end;
    }
    // 26 hours after the day began is inside the next trading day, whatever the clocks did.
    end.min(trading_day_start(trading_day_start(open) + 26 * HOUR))
}

/// Complete longer bars only: a period still open at the last base bar is left out. Empty when `to` is shorter
/// than `from`, because detail that was never recorded cannot be rebuilt.
pub fn resample(bars: &[Bar], from: Tf, to: Tf) -> Vec<Bar> {
    let mut r = Resampler::new(from, to);
    let ratio = (to.minutes() / from.minutes()).max(1) as usize;
    let mut out = Vec::with_capacity(bars.len() / ratio + 1);
    for b in bars {
        r.step(b, |x| out.push(x));
    }
    out
}

/// Adds a base bar to the longer bar it belongs to. The spread kept is the latest one, because that is what an
/// order at the close of the longer bar would pay.
pub(crate) fn merge(into: &mut Bar, b: &Bar) {
    into.h = into.h.max(b.h);
    into.l = into.l.min(b.l);
    into.c = b.c;
    into.v = into.v.saturating_add(b.v);
    if b.s > 0 {
        into.s = b.s;
    }
}

/// Incremental version. Feed base bars in order; a longer bar comes out once it is certain to be complete.
#[derive(Debug, Clone)]
pub struct Resampler {
    pub from: Tf,
    pub to: Tf,
    forming: Option<Bar>,
    /// End of the forming bar's period.
    end: Ms,
    /// Open of the last bar accepted, so repeated or late bars cannot be counted twice.
    last: Option<Ms>,
}

impl Resampler {
    pub fn new(from: Tf, to: Tf) -> Self {
        Self { from, to, forming: None, end: Ms::MIN, last: None }
    }
    /// Returns bars that closed at or before the close of `bar`: at most one that a gap left unfinished, then the
    /// current one if `bar` completes it. A bar that is not newer than the last one is ignored.
    pub fn push(&mut self, bar: &Bar) -> Vec<Bar> {
        let mut out = Vec::new();
        self.step(bar, |b| out.push(b));
        out
    }
    pub fn forming(&self) -> Option<&Bar> {
        self.forming.as_ref()
    }

    fn step(&mut self, bar: &Bar, mut emit: impl FnMut(Bar)) {
        if self.to < self.from || self.last.is_some_and(|l| bar.t <= l) {
            return;
        }
        self.last = Some(bar.t);
        if self.to == self.from {
            emit(*bar);
            return;
        }
        match &mut self.forming {
            Some(f) if bar.t < self.end => merge(f, bar),
            f => {
                if let Some(unfinished) = f.take() {
                    emit(unfinished);
                }
                let t = self.to.open_of(bar.t);
                self.end = period_end(self.to, t);
                *f = Some(Bar { t, ..*bar });
            }
        }
        if bar.t + self.from.ms() >= self.end
            && let Some(done) = self.forming.take()
        {
            emit(done);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(t: Ms, p: i64) -> Bar {
        Bar { t, o: p, h: p + 3, l: p - 3, c: p + 1, v: 2, s: 1 }
    }

    /// Slow, obviously right version to compare with.
    fn reference(bars: &[Bar], from: Tf, to: Tf) -> Vec<Bar> {
        let mut groups: Vec<Vec<Bar>> = Vec::new();
        for b in bars {
            match groups.last_mut() {
                Some(g) if to.open_of(g[0].t) == to.open_of(b.t) => g.push(*b),
                _ => groups.push(vec![*b]),
            }
        }
        if let Some(g) = groups.last() {
            let next = g[g.len() - 1].t + from.ms();
            if to.open_of(next) == to.open_of(g[0].t) {
                groups.pop();
            }
        }
        let one = |g: &Vec<Bar>| Bar {
            t: to.open_of(g[0].t),
            o: g[0].o,
            h: g.iter().map(|b| b.h).max().unwrap(),
            l: g.iter().map(|b| b.l).min().unwrap(),
            c: g[g.len() - 1].c,
            v: g.iter().map(|b| b.v).sum(),
            s: g[g.len() - 1].s,
        };
        groups.iter().map(one).collect()
    }

    #[test]
    fn matches_reference_with_gaps_and_clock_changes() {
        let mut rng = Rng::new(4);
        for start in [utc(2026, 3, 6, 0, 0), utc(2026, 10, 30, 0, 0), utc(2026, 6, 1, 0, 0)] {
            // Includes the Sundays on which New York changes its clocks, with trading around the clock.
            let bars: Vec<Bar> =
                (0..5 * 1440).filter(|_| rng.f64() > 0.3).map(|i| bar(start + i * MINUTE, 1000 + i % 97)).collect();
            for to in Tf::ALL {
                let batch = resample(&bars, Tf::M1, to);
                assert_eq!(batch, reference(&bars, Tf::M1, to), "{to:?}");
                let mut r = Resampler::new(Tf::M1, to);
                let mut steps = Vec::new();
                for b in &bars {
                    for x in r.push(b) {
                        assert!(x.t < b.t + MINUTE && period_end(to, x.t) <= b.t + MINUTE, "early bar {to:?}");
                        steps.push(x);
                    }
                }
                assert_eq!(batch, steps, "{to:?}");
            }
        }
    }

    #[test]
    fn a_long_bar_waits_until_it_is_certain() {
        let t = utc(2026, 6, 1, 10, 0);
        let mut r = Resampler::new(Tf::M1, Tf::M5);
        for i in 0..4 {
            assert!(r.push(&bar(t + i * MINUTE, 100 + i)).is_empty());
        }
        assert_eq!(r.forming().map(|b| (b.t, b.c, b.v)), Some((t, 104, 8)));
        let done = r.push(&bar(t + 4 * MINUTE, 110));
        assert_eq!(done, vec![Bar { t, o: 100, h: 113, l: 97, c: 111, v: 10, s: 1 }]);
        assert!(r.forming().is_none());
        // Minute 8 is the last of its period to trade; the bar comes out when minute 14 shows the period is over,
        // together with the bar minute 14 completes.
        assert!(r.push(&bar(t + 8 * MINUTE, 100)).is_empty());
        let both = r.push(&bar(t + 14 * MINUTE, 200));
        assert_eq!(both.iter().map(|b| b.t).collect::<Vec<_>>(), [t + 5 * MINUTE, t + 10 * MINUTE]);
        // The same bar again, or an older one, changes nothing.
        assert!(r.push(&bar(t + 14 * MINUTE, 200)).is_empty() && r.push(&bar(t, 1)).is_empty());
        assert!(r.forming().is_none());
    }

    #[test]
    fn edge_cases() {
        assert!(resample(&[], Tf::M1, Tf::D1).is_empty());
        let t = utc(2026, 6, 1, 10, 0);
        assert!(resample(&[bar(t, 5)], Tf::M1, Tf::M5).is_empty());
        assert_eq!(resample(&[bar(t, 5)], Tf::M1, Tf::M1), vec![bar(t, 5)]);
        assert!(resample(&[bar(t, 5)], Tf::H1, Tf::M5).is_empty(), "short bars cannot be made from long ones");
        let big = Bar { v: i64::MAX, ..bar(t, 5) };
        let out = resample(&[big, Bar { t: t + 4 * MINUTE, ..big }], Tf::M1, Tf::M5);
        assert_eq!(out[0].v, i64::MAX);
    }
}
