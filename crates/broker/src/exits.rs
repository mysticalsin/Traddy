//! Everything that takes quantity out of a position.
use crate::book::{MAX_STEPS, average_price, cost_share, money, tidy};
use crate::{BrokerEvent, PaperBroker};
use traddy_domain::*;

pub struct Exit<'a> {
    /// Most steps to take; never more than what is open.
    pub q: i64,
    pub px: i64,
    pub slip: i64,
    pub spread: i64,
    pub at: Ms,
    pub why: &'a str,
    pub reason: ExitReason,
}

impl PaperBroker {
    /// Fills the stop or the target of a position.
    pub(crate) fn exit_leg(&mut self, i: usize, e: Exit, events: &mut Vec<BrokerEvent>) {
        let b = &mut self.books[i];
        let q = e.q.min(b.steps);
        let is_target = e.reason == ExitReason::Target;
        let (leg, role) = if is_target { (&mut b.target, OrderRole::TakeProfit) } else { (&mut b.stop, OrderRole::StopLoss) };
        let Some(leg) = leg else { return };
        if q <= 0 {
            return;
        }
        leg.filled += q;
        leg.cost += e.px * q;
        let (order, filled, cost) = (leg.order, leg.filled, leg.cost);
        self.take(i, q, order, role, &e, events);
        self.progress(order, filled, cost, filled + self.books[i].steps, e.at, events);
        self.after_exit(i, &e, events);
    }

    /// Fills an order made by `close` at the open.
    pub(crate) fn fill_close(&mut self, w: usize, bar: &Bar, spread: i64, cap: i64, events: &mut Vec<BrokerEvent>) {
        let Some(i) = self.books.iter().position(|b| Some(&b.id) == self.work[w].position.as_ref()) else { return };
        let slip = self.config.slippage_ticks;
        let long = self.books[i].dir == Direction::Long;
        let px = if long { (bar.o - slip).max(1) } else { bar.o + spread + slip };
        let e = Exit { q: cap, px, slip, spread, at: bar.t, why: "Closed at the open", reason: self.work[w].reason };
        self.exit_work(w, i, e, events);
    }

    fn exit_work(&mut self, w: usize, i: usize, e: Exit, events: &mut Vec<BrokerEvent>) {
        let work = &mut self.work[w];
        let q = e.q.min(work.steps - work.filled).min(self.books[i].steps);
        if q <= 0 || work.done {
            return;
        }
        work.filled += q;
        work.cost += e.px * q;
        work.done = work.filled == work.steps;
        let (order, filled, cost, total) = (work.order, work.filled, work.cost, work.steps);
        self.take(i, q, order, OrderRole::Close, &e, events);
        self.progress(order, filled, cost, total, e.at, events);
        self.after_exit(i, &e, events);
    }

    /// Moves the quantity, the money and the ledger.
    fn take(&mut self, i: usize, q: i64, order: usize, role: OrderRole, e: &Exit, events: &mut Vec<BrokerEvent>) {
        let commission = self.commission(q);
        let b = &mut self.books[i];
        b.touch(&self.inst, e.px);
        let share = cost_share(b.cost, q, b.steps);
        let gross = money(&self.inst, b.dir.sign() * (e.px * q - share), e.px);
        b.steps -= q;
        b.cost -= share;
        b.exited += q;
        b.exit_sum += e.px * q;
        b.gross = b.gross.saturating_add(gross);
        b.commission += commission;
        let (position_id, side) = (b.id.clone(), Side::of(b.dir).flip());
        self.pay(gross, commission);
        self.record_fill(events, Fill {
            id: String::new(),
            order_id: self.orders[order].id.clone(),
            position_id,
            at: e.at,
            side,
            role,
            qty: self.inst.to_qty(q),
            price: self.inst.to_price(e.px),
            slippage_ticks: e.slip,
            spread_ticks: e.spread,
            commission_micros: commission,
            reason: e.why.into(),
        });
    }

    /// Whoever takes quantity out does not want more of it coming in, so the rest of the entry goes. When nothing
    /// is left the position becomes a trade.
    fn after_exit(&mut self, i: usize, e: &Exit, events: &mut Vec<BrokerEvent>) {
        self.cancel_entry_rest(i, e.at, "The position was reduced before the rest was filled.", events);
        if self.books[i].steps > 0 {
            self.sync_legs(i);
            self.sync_position(i, e.px);
            return;
        }
        let b = self.books.remove(i);
        let p = self.positions.remove(i);
        for leg in [&b.stop, &b.target].into_iter().flatten() {
            self.finish_open(leg.order, e.at, "The position is closed.", events);
        }
        for w in 0..self.work.len() {
            if self.work[w].position.as_ref() == Some(&b.id) && !self.work[w].done {
                self.work[w].done = true;
                self.finish_open(self.work[w].order, e.at, "The position is closed.", events);
            }
        }
        let net = b.gross.saturating_sub(b.commission);
        let asked = &self.orders[b.entry_order];
        let in_r = |x: i64| b.risk.filter(|r| *r > 0).map(|r| tidy(x as f64 / r as f64));
        events.push(BrokerEvent::Closed(Box::new(Trade {
            id: b.id.clone(),
            source: TradeSource::Paper,
            provenance: Provenance::Paper,
            session_id: None,
            account_id: None,
            dataset_id: None,
            instrument_id: self.inst.id.clone(),
            direction: b.dir,
            qty: self.inst.to_qty(b.entered),
            entry_at: b.opened_at,
            entry_price: average_price(&self.inst, b.entered_cost, b.entered),
            exit_at: e.at,
            exit_price: average_price(&self.inst, b.exit_sum, b.exited),
            // The stop the risk was measured against, not where it was moved to later.
            stop_loss: b.original_stop.map(|s| self.inst.to_price(s)),
            take_profit: b.target.as_ref().map(|l| self.inst.to_price(l.price)),
            exit_reason: e.reason,
            gross_micros: b.gross,
            commission_micros: b.commission,
            net_micros: net,
            risk_micros: b.risk,
            r: in_r(net),
            mae_r: in_r(-b.worst),
            mfe_r: in_r(b.best),
            market_session: session_at(b.opened_at),
            regime: VolRegime::Unknown,
            setup: p.setup,
            wave_state: None,
            evidence_score: None,
            news_minutes: None,
            proposal_id: p.proposal_id,
            // What was asked for before the entry, whatever was changed later.
            plan: Some(TradePlan { entry: asked.price, stop: asked.stop_loss, target: asked.take_profit, qty: Some(asked.qty), reason: asked.note.clone().unwrap_or_default() }),
            tags: Vec::new(),
            mistakes: Vec::new(),
            note: String::new(),
            rating: None,
            playbook_id: None,
            screenshots: Vec::new(),
            reviewed_at: None,
        })));
    }

    pub(crate) fn cancel_entry_rest(&mut self, i: usize, at: Ms, why: &str, events: &mut Vec<BrokerEvent>) {
        let order = self.books[i].entry_order;
        if let Some(w) = self.work.iter_mut().find(|w| w.order == order && !w.done) {
            w.done = true;
            self.finish_open(order, at, why, events);
        }
    }

    fn finish_open(&mut self, order: usize, at: Ms, why: &str, events: &mut Vec<BrokerEvent>) {
        if self.orders[order].state.is_open() {
            self.set_state(order, OrderState::Canceled, at, why);
            events.push(BrokerEvent::Order(self.orders[order].clone()));
        }
    }

    /// Closes everything at the last known price, for the end of a session or backtest: longs at the last bid,
    /// shorts at the last ask, with slippage and commission like any market order, and without a volume limit.
    /// This is the only fill outside `on_bar`; it adds no price that was not already known.
    pub fn settle(&mut self, reason: ExitReason) -> Vec<BrokerEvent> {
        let mut events = Vec::new();
        let now = self.last.as_ref().map_or_else(|| self.work.iter().map(|w| w.created).max().unwrap_or(0), |l| l.close_at - 1);
        for w in 0..self.work.len() {
            let (order, done) = (self.work[w].order, self.work[w].done);
            if self.orders[order].role == OrderRole::Entry && !done {
                self.work[w].done = true;
                self.finish_open(order, now, "The session ended.", &mut events);
            }
        }
        while !self.books.is_empty() {
            let b = &self.books[0];
            let (id, dir, steps) = (b.id.clone(), b.dir, b.steps);
            let Some(mark) = self.mark(dir) else { break };
            let order = self.queue_close(&id, steps.max(1), reason, now);
            let w = self.work.len() - 1;
            events.push(BrokerEvent::Order(self.orders[order].clone()));
            let slip = self.config.slippage_ticks;
            let spread = self.last.as_ref().map_or(0, |l| l.spread);
            let px = (mark - dir.sign() * slip).max(1);
            let e = Exit { q: MAX_STEPS, px, slip, spread, at: now, why: "Closed at the last known price", reason };
            self.exit_work(w, 0, e, &mut events);
            if self.books.first().is_some_and(|b| b.id == id) {
                break; // Only possible with corrupted books; reconciliation reports those.
            }
        }
        self.work.retain(|w| !w.done);
        self.mark_all();
        self.update_halt(now);
        events
    }
}
