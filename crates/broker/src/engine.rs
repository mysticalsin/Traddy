//! One closed bar at a time: closes at the open, then entries, then protective orders, then the account.
use crate::book::{Book, Fresh, LastBar, Leg, MAX_TICKS, average_price};
use crate::{BrokerEvent, PaperBroker};
use traddy_domain::*;

/// Times outside this are not dates anyone means, and adding a day to them must not overflow.
const MAX_TIME: Ms = 1_000_000_000_000_000;

impl PaperBroker {
    /// Processes one closed base bar of length `tf`. A bar that is broken, or not later than the last one, is
    /// ignored: replaying it would fill orders twice.
    pub fn on_bar(&mut self, bar: &Bar, tf: Tf) -> Vec<BrokerEvent> {
        let mut events = Vec::new();
        let usable = bar.is_valid() && bar.h <= MAX_TICKS && (-MAX_TIME..MAX_TIME).contains(&bar.t) && self.last.is_none_or(|l| bar.t > l.bar.t);
        if !usable {
            return events;
        }
        let spread = self.spread_of(Some(bar));
        self.roll_day(bar.t);
        self.last = Some(LastBar { bar: *bar, spread, close_at: bar.t + tf.ms() });
        if !(self.work.is_empty() && self.books.is_empty()) {
            let ready = self.age_orders(bar);
            let cap = self.volume_cap(bar);
            let (closes, entries): (Vec<usize>, Vec<usize>) =
                ready.iter().partition(|w| self.orders[self.work[**w].order].role == OrderRole::Close);
            for w in closes {
                self.fill_close(w, bar, spread, cap, &mut events);
            }
            for w in entries {
                if !self.work[w].done {
                    self.fill_entry(w, bar, spread, cap, &mut events);
                }
            }
            let mut i = 0;
            while i < self.books.len() {
                if !self.protect(i, cap, &mut events) {
                    self.books[i].fresh = None;
                    i += 1;
                }
            }
            self.expire(&ready, &mut events);
            self.work.retain(|w| !w.done);
            self.mark_all();
        }
        self.announce_halt(&mut events);
        events
    }

    /// Counts the bar for every order that existed when it opened. Returns the ones that may fill in it.
    fn age_orders(&mut self, bar: &Bar) -> Vec<usize> {
        let mut ready = Vec::new();
        for (i, w) in self.work.iter_mut().enumerate() {
            if bar.t < w.created {
                continue;
            }
            if w.skip > 0 {
                w.skip -= 1;
            } else {
                w.seen = w.seen.saturating_add(1);
                ready.push(i);
            }
        }
        ready
    }

    /// Most steps one order may take from this bar.
    fn volume_cap(&self, bar: &Bar) -> i64 {
        match self.config.volume_share {
            Some(share) if bar.v > 0 => self.inst.to_steps(bar.v as f64 * share).max(0),
            _ => i64::MAX,
        }
    }

    fn fill_entry(&mut self, w: usize, bar: &Bar, spread: i64, cap: i64, events: &mut Vec<BrokerEvent>) {
        let order = &self.orders[self.work[w].order];
        let (side, kind) = (order.side, order.kind);
        let buy = side == Side::Buy;
        let slip = self.config.slippage_ticks;
        let slipped = |px: i64| if buy { px + slip } else { (px - slip).max(1) };
        // Buyers pay the ask, sellers get the bid.
        let half = if buy { spread } else { 0 };
        let (open, high, low) = (bar.o + half, bar.h + half, bar.l + half);
        let other_side = |p: i64| if buy { p - spread } else { p + spread };
        let work = &mut self.work[w];
        let (px, fresh, paid) = match (kind, work.price) {
            (OrderType::Market, _) => (slipped(open), Fresh::MarketAtOpen, slip),
            _ if work.triggered => (slipped(open), Fresh::AtOpen, slip),
            (OrderType::Stop, Some(p)) => {
                if if buy { high < p } else { low > p } {
                    return;
                }
                work.triggered = true;
                let gapped = if buy { open >= p } else { open <= p };
                (slipped(if gapped { open } else { p }), if gapped { Fresh::AtOpen } else { Fresh::Touched(other_side(p)) }, slip)
            }
            (OrderType::Limit, Some(p)) => {
                let through = |x: i64| if buy { x < p } else { x > p };
                if !through(if buy { low } else { high }) {
                    return;
                }
                (p, if through(open) { Fresh::AtOpen } else { Fresh::Inside(other_side(p)) }, 0)
            }
            _ => return,
        };
        let q = (work.steps - work.filled).min(cap);
        if q <= 0 {
            return;
        }
        work.filled += q;
        work.cost += px * q;
        let (at_open, order_ix) = (matches!(fresh, Fresh::MarketAtOpen | Fresh::AtOpen), work.order);
        let (filled, cost, total) = (work.filled, work.cost, work.steps);
        work.done = filled == total;
        let at = self.fill_time(at_open);
        let first = self.work[w].position.is_none();
        let i = if first { self.open_book(w, at) } else { self.books.iter().position(|b| Some(&b.id) == self.work[w].position.as_ref()).unwrap_or(0) };
        let commission = self.commission(q);
        let b = &mut self.books[i];
        b.steps += q;
        b.cost += px * q;
        b.entered += q;
        b.entered_cost += px * q;
        b.commission += commission;
        b.fresh = Some(fresh);
        let id = b.id.clone();
        self.books[i].risk = self.original_risk(&self.books[i]);
        self.pay(0, commission);
        let why = match (kind, at_open) {
            (OrderType::Market, _) => "Market order at the open",
            (OrderType::Stop, true) => "Stop entry at the open, at or beyond its trigger",
            (OrderType::Stop, false) => "Stop entry touched",
            (OrderType::Limit, _) => "Price traded through the limit",
        };
        self.record_fill(events, Fill {
            id: String::new(),
            order_id: self.orders[order_ix].id.clone(),
            position_id: id,
            at,
            side,
            role: OrderRole::Entry,
            qty: self.inst.to_qty(q),
            price: self.inst.to_price(px),
            slippage_ticks: paid,
            spread_ticks: spread,
            commission_micros: commission,
            reason: why.into(),
        });
        self.progress(order_ix, filled, cost, total, at, events);
        self.sync_legs(i);
        self.sync_position(i, px);
        if first {
            self.entries_filled += 1;
            self.account.trades_today += 1;
            events.push(BrokerEvent::Opened(self.positions[i].clone()));
            for leg in [&self.books[i].stop, &self.books[i].target].into_iter().flatten() {
                events.push(BrokerEvent::Order(self.orders[leg.order].clone()));
            }
        }
    }

    /// Creates the position of an entry order, with its protective orders, still empty.
    fn open_book(&mut self, w: usize, at: Ms) -> usize {
        let entry = self.work[w].order;
        let id = format!("P{}", self.next_position);
        self.next_position += 1;
        self.work[w].position = Some(id.clone());
        self.orders[entry].position_id = Some(id.clone());
        let o = self.orders[entry].clone();
        let dir = o.side.direction();
        let stop = o.stop_loss.map(|p| self.add_leg(&o, &id, OrderRole::StopLoss, p, at));
        let target = o.take_profit.map(|p| self.add_leg(&o, &id, OrderRole::TakeProfit, p, at));
        self.positions.push(Position {
            id: id.clone(),
            direction: dir,
            qty: 0.0,
            avg_price: 0.0,
            opened_at: at,
            stop_loss: None,
            take_profit: None,
            mark_price: 0.0,
            unrealized_micros: 0,
            realized_micros: 0,
            risk_micros: None,
            open_r: None,
            mae_micros: 0,
            mfe_micros: 0,
            setup: o.setup,
            proposal_id: o.proposal_id,
        });
        self.books.push(Book {
            id,
            entry_order: entry,
            dir,
            opened_at: at,
            steps: 0,
            cost: 0,
            entered: 0,
            entered_cost: 0,
            exited: 0,
            exit_sum: 0,
            gross: 0,
            commission: 0,
            original_stop: stop.as_ref().map(|l| l.price),
            risk: None,
            stop,
            target,
            worst: 0,
            best: 0,
            fresh: None,
        });
        self.books.len() - 1
    }

    pub(crate) fn add_leg(&mut self, entry: &Order, position: &str, role: OrderRole, price: f64, at: Ms) -> Leg {
        let (kind, name) = if role == OrderRole::StopLoss { (OrderType::Stop, "stop") } else { (OrderType::Limit, "target") };
        let ticks = self.inst.to_ticks(price);
        let id = format!("O{}", self.orders.len() + 1);
        self.orders.push(Order {
            id,
            client_key: format!("{}:{name}", entry.client_key),
            side: entry.side.flip(),
            kind,
            role,
            qty: 0.0,
            filled_qty: 0.0,
            price: Some(self.inst.to_price(ticks)),
            stop_loss: None,
            take_profit: None,
            avg_fill_price: None,
            state: OrderState::Accepted,
            created_at: at,
            updated_at: at,
            expires_bars: None,
            position_id: Some(position.into()),
            proposal_id: entry.proposal_id.clone(),
            setup: entry.setup.clone(),
            note: None,
            reject_reason: None,
            history: vec![OrderEvent { at, state: OrderState::Accepted, note: format!("Protects position {position}.") }],
        });
        Leg { order: self.orders.len() - 1, price: ticks, filled: 0, cost: 0, triggered: false }
    }

    fn expire(&mut self, ready: &[usize], events: &mut Vec<BrokerEvent>) {
        let at = self.fill_time(false);
        for w in ready.iter().copied() {
            let (work, order) = (&self.work[w], self.work[w].order);
            if !work.done && self.orders[order].expires_bars.is_some_and(|n| work.seen >= n) {
                let note = format!("Not filled completely within {} bars.", work.seen);
                self.work[w].done = true;
                self.set_state(order, OrderState::Expired, at, &note);
                events.push(BrokerEvent::Order(self.orders[order].clone()));
            }
        }
    }

    fn announce_halt(&mut self, events: &mut Vec<BrokerEvent>) {
        let now = self.fill_time(false);
        self.update_halt(now);
        if let Some(why) = &self.halted
            && !self.halt_announced
        {
            events.extend(self.orders.iter().filter(|o| o.state == OrderState::Unknown).cloned().map(BrokerEvent::Order));
            events.push(BrokerEvent::Halted(why.clone()));
            self.halt_announced = true;
        }
    }

    /// The open of the last bar, or its last millisecond when the moment inside the bar is unknown.
    pub(crate) fn fill_time(&self, at_open: bool) -> Ms {
        self.last.as_ref().map_or(0, |l| if at_open { l.bar.t } else { l.close_at - 1 })
    }

    pub(crate) fn pay(&mut self, gross: i64, commission: i64) {
        let a = &mut self.account;
        a.balance_micros = a.balance_micros.saturating_add(gross).saturating_sub(commission);
        a.commissions_micros = a.commissions_micros.saturating_add(commission);
    }

    pub(crate) fn record_fill(&mut self, events: &mut Vec<BrokerEvent>, mut fill: Fill) {
        fill.id = format!("F{}", self.fills.len() + 1);
        self.fills.push(fill.clone());
        events.push(BrokerEvent::Fill(fill));
    }

    /// Writes the filled quantity and average price to an order and moves it to Partial or Filled.
    pub(crate) fn progress(&mut self, order: usize, filled: i64, cost: i64, total: i64, at: Ms, events: &mut Vec<BrokerEvent>) {
        let (qty, whole) = (self.inst.to_qty(filled), self.inst.to_qty(total));
        let average = average_price(&self.inst, cost, filled);
        let o = &mut self.orders[order];
        o.filled_qty = qty;
        o.avg_fill_price = Some(average);
        let (state, note) = if filled >= total {
            (OrderState::Filled, format!("Filled {qty} at {average}."))
        } else {
            (OrderState::Partial, format!("Filled {qty} of {whole} so far at {average}."))
        };
        self.set_state(order, state, at, &note);
        events.push(BrokerEvent::Order(self.orders[order].clone()));
    }

    pub(crate) fn set_state(&mut self, order: usize, state: OrderState, at: Ms, note: &str) {
        let o = &mut self.orders[order];
        o.state = state;
        o.updated_at = at;
        o.history.push(OrderEvent { at, state, note: note.into() });
    }

    /// Protective orders cover exactly what is open.
    pub(crate) fn sync_legs(&mut self, i: usize) {
        let b = &self.books[i];
        for leg in [&b.stop, &b.target].into_iter().flatten() {
            self.orders[leg.order].qty = self.inst.to_qty(leg.filled + b.steps);
        }
    }
}
