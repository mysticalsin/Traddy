//! What became of the engine's own calls: did confirmed waves work, and were rejected setups worth missing?
use crate::RunContext;
use traddy_domain::*;
use traddy_signals::SignalEngine;
use traddy_stats::share_ci;

/// A call to be judged later: from the close of bar `index`, does price reach one R before the stop?
struct Call {
    index: usize,
    direction: Direction,
    risk: i64,
}

/// Collects confirmed waves and rejected setups inside the given ranges.
pub struct Watcher {
    tick_size: f64,
    ranges: Vec<(Ms, Ms)>,
    waves: Vec<Call>,
    refused: Vec<Call>,
    pub rejected: Vec<RejectedSetup>,
    last: Option<RejectedSetup>,
}

impl Watcher {
    pub fn new(ranges: Vec<(Ms, Ms)>, tick_size: f64) -> Self {
        Self { tick_size, ranges, waves: Vec::new(), refused: Vec::new(), rejected: Vec::new(), last: None }
    }

    pub fn watch(&mut self, index: usize, bar: &Bar, engine: &SignalEngine, transitions: &[WaveTransition]) {
        let inside = self.ranges.iter().any(|(a, b)| bar.t >= *a && bar.t < *b);
        let config = engine.config();
        let ticks = |price: f64| (price / self.tick_size).round() as i64;
        if inside
            && transitions.iter().any(|t| t.to == WaveState::WaveConfirmed)
            && let Some(leg) = engine.confirmed_waves().last()
            && let Some(stop) = leg.correction_price
        {
            let risk = (bar.c - ticks(stop)) * leg.direction.sign();
            if risk > 0 {
                self.waves.push(Call { index, direction: leg.direction, risk });
            }
        }
        // The list is newest first and capped, so take what is new since the last look.
        let list = &engine.wave().rejected;
        if list.first() == self.last.as_ref() {
            return;
        }
        let fresh = list.iter().take_while(|r| Some(*r) != self.last.as_ref()).count();
        self.last = list.first().cloned();
        if !inside {
            return;
        }
        let atr = engine.atr(config.structure_tf).map_or(0, |a| ticks(a));
        for r in list[..fresh].iter().rev() {
            if let Some(direction) = r.direction.filter(|_| atr > 0) {
                self.refused.push(Call { index, direction, risk: atr });
            }
            self.rejected.push(r.clone());
        }
    }

    /// Share of confirmed waves that hit the correction extreme before one R. Unfinished ones are left out.
    pub fn false_wave_rate(&self, ctx: &RunContext) -> Option<Estimate> {
        let (won, lost) = self.judge(&self.waves, ctx);
        let mut e = share_ci(lost, won + lost)?;
        e.method = "Wilson score interval; stop at the correction extreme, both in one bar counts as the stop".into();
        Some(e)
    }

    /// Share of rejected setups that reached one R first. They have no stop of their own, so one R is one
    /// average true range of the structure bars, on both sides.
    pub fn missed_winners(&self, ctx: &RunContext) -> Option<Estimate> {
        let (won, lost) = self.judge(&self.refused, ctx);
        let mut e = share_ci(won, won + lost)?;
        e.method = "Wilson score interval; one R is one average true range, both in one bar counts as a loss".into();
        Some(e)
    }

    fn judge(&self, calls: &[Call], ctx: &RunContext) -> (u32, u32) {
        let bars = &ctx.dataset.bars;
        let (mut won, mut lost) = (0, 0);
        for call in calls {
            let entry = bars[call.index].c;
            let until = self.ranges.iter().find(|(a, b)| bars[call.index].t >= *a && bars[call.index].t < *b).map_or(0, |r| r.1);
            for b in bars[call.index + 1..].iter().take_while(|b| b.t < until) {
                let (against, along) = match call.direction {
                    Direction::Long => (entry - b.l, b.h - entry),
                    Direction::Short => (b.h - entry, entry - b.l),
                };
                if against >= call.risk {
                    lost += 1;
                    break;
                }
                if along >= call.risk {
                    won += 1;
                    break;
                }
            }
        }
        (won, lost)
    }
}
