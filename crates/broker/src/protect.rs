//! Stops and targets of one position against one bar.
use crate::book::{Fresh, LastBar};
use crate::exits::Exit;
use crate::{BrokerEvent, PaperBroker};
use traddy_domain::*;

impl PaperBroker {
    /// Returns true when the position is gone afterwards.
    pub(crate) fn protect(&mut self, i: usize, cap: i64, events: &mut Vec<BrokerEvent>) -> bool {
        let Some(LastBar { bar, spread, .. }) = self.last else { return false };
        let b = &self.books[i];
        let (long, sign, fresh) = (b.dir == Direction::Long, b.dir.sign(), b.fresh);
        // Prices this position would be closed at: longs sell at bid, shorts buy at ask.
        let (open, adverse, favour, close) =
            if long { (bar.o, bar.l, bar.h, bar.c) } else { (bar.o + spread, bar.h + spread, bar.l + spread, bar.c + spread) };
        // Was the position open for the whole bar?
        let whole = matches!(fresh, None | Some(Fresh::MarketAtOpen | Fresh::AtOpen));
        let stop = b.stop.as_ref().map(|l| (l.price, l.triggered));
        let target = b.target.as_ref().map(|l| l.price);
        let id = b.id.clone();

        let running = stop.is_some_and(|(_, t)| t);
        let stop_hit = running || stop.is_some_and(|(p, _)| sign * (adverse - p) <= 0);
        let gap = whole && stop.is_some_and(|(p, _)| sign * (open - p) <= 0);
        let reached = target.is_some_and(|p| sign * (favour - p) >= 1);
        let target_hit = reached && !running && matches!(fresh, None | Some(Fresh::MarketAtOpen));
        let stop_first = stop_hit && (gap || running || fresh.is_some() || !target_hit || self.config.ambiguous_bar == AmbiguousBar::StopFirst);

        if whole {
            self.books[i].touch(&self.inst, open);
        }
        if let Some(px) = target
            && target_hit
            && !stop_first
        {
            let bound = stop.map_or(adverse, |(p, _)| self.books[i].better(adverse, p));
            self.books[i].touch(&self.inst, bound);
            let why = if stop_hit { "Target reached. The bar also touched the stop; the target is assumed first." } else { "Target reached" };
            let at = self.fill_time(sign * (open - px) >= 1);
            self.exit_leg(i, Exit { q: cap, px, slip: 0, spread, at, why, reason: ExitReason::Target }, events);
            if !self.holds(i, &id) {
                return true;
            }
        }
        if let Some((level, _)) = stop
            && stop_hit
        {
            let b = &mut self.books[i];
            let base = match fresh {
                _ if running => open,
                // A stop closer than the spread is already passed when the entry fills.
                Some(Fresh::Touched(p) | Fresh::Inside(p)) => b.worse(level, p),
                _ if stop_first => b.worse(level, open),
                _ => level,
            };
            let slip = self.config.slippage_ticks;
            let px = (base - sign * slip).max(1);
            let trailed = b.original_stop.is_some_and(|o| sign * (level - o) > 0);
            if let Some(leg) = &mut b.stop {
                leg.triggered = true;
            }
            let why = match (running, reached && stop_first && !gap, gap) {
                (true, ..) => "Rest of the stop order at the open",
                (_, true, _) => "Stop touched. The bar also reached the target; the stop is assumed first.",
                (_, _, true) => "The bar opened at or beyond the stop",
                _ => "Stop touched",
            };
            let at = self.fill_time(running || (gap && stop_first));
            let reason = if trailed { ExitReason::Trail } else { ExitReason::Stop };
            self.exit_leg(i, Exit { q: cap, px, slip, spread, at, why, reason }, events);
            if !self.holds(i, &id) {
                return true;
            }
            self.books[i].touch(&self.inst, adverse);
            return false;
        }
        // Still open: only what can have happened after the entry counts, and nothing beyond a resting target.
        let b = &mut self.books[i];
        b.touch(&self.inst, adverse);
        let seen = if matches!(fresh, Some(Fresh::Inside(_))) { close } else { favour };
        let seen = target.map_or(seen, |t| b.worse(seen, t));
        b.touch(&self.inst, seen);
        false
    }

    fn holds(&self, i: usize, id: &str) -> bool {
        self.books.get(i).is_some_and(|b| b.id == id)
    }
}
