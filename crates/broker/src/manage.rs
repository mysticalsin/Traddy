//! Changing what already exists: cancel, modify, close, flatten.
use crate::checks::{price_ticks, qty_steps, sides};
use crate::{BrokerEvent, PaperBroker};
use traddy_domain::*;

fn words(r: ExitReason) -> &'static str {
    match r {
        ExitReason::Stop => "stop",
        ExitReason::Target => "target",
        ExitReason::Manual => "closed by hand",
        ExitReason::TimeStop => "time limit",
        ExitReason::Trail => "trailing stop",
        ExitReason::KillSwitch => "kill switch",
        ExitReason::SessionEnd => "end of the session",
        ExitReason::Reported => "reported",
    }
}

impl PaperBroker {
    fn order_ix(&self, id: &str) -> Option<usize> {
        // Ids are the position in the list, so no search is needed.
        let i = id.strip_prefix('O')?.parse::<usize>().ok()?.checked_sub(1)?;
        self.orders.get(i).filter(|o| o.id == id).map(|_| i)
    }

    /// Cancels what is not yet filled. What did fill stays open.
    pub fn cancel(&mut self, order_id: &str, now: Ms) -> ApiResult<Order> {
        let i = self.order_ix(order_id).ok_or_else(|| ApiError::not_found("order", order_id))?;
        let o = &self.orders[i];
        if !o.state.is_open() {
            return Err(ApiError::invalid(format!("Order {order_id} can no longer be cancelled; it is already finished."))
                .hint("Look at its history for what happened."));
        }
        match o.role {
            OrderRole::StopLoss => {
                return Err(ApiError::refused("A protective stop cannot be cancelled, because the position would lose its protection.")
                    .hint("Move the stop, or close the position."));
            }
            OrderRole::TakeProfit => {
                for (b, p) in self.books.iter_mut().zip(&mut self.positions) {
                    if b.target.as_ref().is_some_and(|l| l.order == i) {
                        b.target = None;
                        p.take_profit = None;
                    }
                }
            }
            OrderRole::Entry | OrderRole::Close => self.work.retain(|w| w.order != i),
        }
        self.set_state(i, OrderState::Canceled, now, "Cancelled on request.");
        Ok(self.orders[i].clone())
    }

    /// Moves an open order's price or an order's or position's stop and target. Empty leaves a value as it is.
    ///
    /// `target_id` is an entry order, a protective order (its price is the stop or target) or a position. Stops may
    /// be widened, but the risk for R stays the original one and every move is written to the history of the entry
    /// and the stop order.
    pub fn modify(&mut self, target_id: &str, price: Option<f64>, stop: Option<f64>, target: Option<f64>, now: Ms) -> ApiResult<()> {
        if price.is_none() && stop.is_none() && target.is_none() {
            return Err(ApiError::invalid("Nothing to change was given.").hint("Send a new price, stop or target."));
        }
        if let Some(i) = self.books.iter().position(|b| b.id == target_id) {
            if price.is_some() {
                return Err(ApiError::invalid("The entry price of an open position cannot be changed.").hint("Change its stop or target."));
            }
            return self.modify_position(i, stop, target, now);
        }
        let order = self.order_ix(target_id).ok_or_else(|| ApiError::not_found("open order or position", target_id))?;
        let o = &self.orders[order];
        if !o.state.is_open() {
            return Err(ApiError::invalid(format!("Order {target_id} is already finished and cannot be changed."))
                .hint("Change the stop or target of its position instead."));
        }
        match o.role {
            OrderRole::Entry => self.modify_entry(order, price, stop, target, now),
            OrderRole::Close => Err(ApiError::invalid("A closing order has no price to change.").hint("Cancel it if you want to keep the position.")),
            role => {
                let is_stop = role == OrderRole::StopLoss;
                let (own, other) = if is_stop { (stop, target) } else { (target, stop) };
                if other.is_some() || (price.is_some() && own.is_some()) {
                    return Err(ApiError::invalid("Send one new price for a protective order.").hint("Change the position to move both."));
                }
                let p = price.or(own);
                let i = self.books.iter().position(|b| Some(&b.id) == o.position_id.as_ref());
                let i = i.ok_or_else(|| ApiError::not_found("open position for order", target_id))?;
                if is_stop { self.modify_position(i, p, None, now) } else { self.modify_position(i, None, p, now) }
            }
        }
    }

    fn modify_entry(&mut self, order: usize, price: Option<f64>, stop: Option<f64>, target: Option<f64>, now: Ms) -> ApiResult<()> {
        let inst = &self.inst;
        let o = &self.orders[order];
        let (dir, kind) = (o.side.direction(), o.kind);
        let old = |x: Option<f64>| x.map(|p| inst.to_ticks(p));
        let was = (old(o.price), old(o.stop_loss), old(o.take_profit));
        let new_price = price.map(|p| price_ticks(inst, p, "order price")).transpose()?;
        if new_price.is_some() && kind == OrderType::Market {
            return Err(ApiError::invalid("A market order has no price to change.").hint("Cancel it and send a limit or stop order."));
        }
        let now_price = new_price.or(was.0);
        let Some(w) = self.work.iter().position(|w| w.order == order) else {
            return Err(ApiError::not_found("open order", &self.orders[order].id));
        };
        if new_price.is_some() && self.work[w].triggered {
            return Err(ApiError::invalid("The stop entry was already touched and is filling at the market.").hint("Cancel the rest instead."));
        }
        let new_stop = stop.map(|p| price_ticks(inst, p, "stop")).transpose()?;
        let new_target = target.map(|p| price_ticks(inst, p, "target")).transpose()?;
        let filled = self.books.iter().position(|b| b.entry_order == order);
        if new_price.is_some() {
            sides(inst, dir, now_price, new_stop.or(was.1), new_target.or(was.2))?;
        }
        match filled {
            // Partly filled: the levels belong to the position, and a rejected change must change nothing.
            Some(i) if stop.is_some() || target.is_some() => self.modify_position(i, stop, target, now)?,
            Some(_) => {}
            None => sides(inst, dir, now_price.or_else(|| self.mark(dir)), new_stop.or(was.1), new_target.or(was.2))?,
        }
        let mut moves = Vec::new();
        if let Some(p) = new_price {
            moves.push(self.moved("Price", was.0, p, None));
            self.work[w].price = Some(p);
            self.orders[order].price = Some(self.inst.to_price(p));
        }
        if filled.is_none() {
            if let Some(p) = new_stop {
                moves.push(self.moved("Stop", was.1, p, Some(dir)));
                self.orders[order].stop_loss = Some(self.inst.to_price(p));
            }
            if let Some(p) = new_target {
                moves.push(self.moved("Target", was.2, p, None));
                self.orders[order].take_profit = Some(self.inst.to_price(p));
            }
        }
        self.write_history(order, now, &moves);
        Ok(())
    }

    fn modify_position(&mut self, i: usize, stop: Option<f64>, target: Option<f64>, now: Ms) -> ApiResult<()> {
        let inst = &self.inst;
        let new_stop = stop.map(|p| price_ticks(inst, p, "stop")).transpose()?;
        let new_target = target.map(|p| price_ticks(inst, p, "target")).transpose()?;
        let b = &self.books[i];
        if b.stop.as_ref().is_some_and(|l| l.triggered) {
            return Err(ApiError::invalid("The stop was already hit and the rest closes at the next open.").hint("Nothing can be changed any more."));
        }
        let (dir, entry, id) = (b.dir, b.entry_order, b.id.clone());
        let (old_stop, old_target) = (b.stop.as_ref().map(|l| l.price), b.target.as_ref().map(|l| l.price));
        // Only what changes is checked: price may already have moved past a level that is about to fill.
        sides(inst, dir, self.mark(dir), new_stop, new_target)?;
        sides(inst, dir, None, new_stop.or(old_stop), new_target.or(old_target))?;
        let mut moves = Vec::new();
        for (role, name, new, old) in [(OrderRole::StopLoss, "Stop", new_stop, old_stop), (OrderRole::TakeProfit, "Target", new_target, old_target)] {
            let Some(p) = new else { continue };
            let is_stop = role == OrderRole::StopLoss;
            let text = self.moved(name, old, p, is_stop.then_some(dir));
            let real = self.inst.to_price(p);
            let leg = if is_stop { &mut self.books[i].stop } else { &mut self.books[i].target };
            if let Some(leg) = leg {
                leg.price = p;
                let order = leg.order;
                self.orders[order].price = Some(real);
                self.write_history(order, now, std::slice::from_ref(&text));
            } else {
                let from = self.orders[entry].clone();
                let leg = self.add_leg(&from, &id, role, real, now);
                let b = &mut self.books[i];
                if is_stop { b.stop = Some(leg) } else { b.target = Some(leg) }
            }
            if is_stop {
                self.positions[i].stop_loss = Some(real);
                self.orders[entry].stop_loss = Some(real);
            } else {
                self.positions[i].take_profit = Some(real);
                self.orders[entry].take_profit = Some(real);
            }
            moves.push(text);
        }
        self.sync_legs(i);
        self.write_history(entry, now, &moves);
        self.mark_all();
        Ok(())
    }

    /// `Stop widened from 1990 to 1980.` The coach reads this.
    fn moved(&self, what: &str, old: Option<i64>, new: i64, stop_of: Option<Direction>) -> String {
        let new_price = self.inst.to_price(new);
        let Some(old) = old else { return format!("{what} set to {new_price}.") };
        let verb = match stop_of.map(|d| d.sign() * (new - old)) {
            Some(x) if x < 0 => "widened",
            Some(x) if x > 0 => "tightened",
            _ => "moved",
        };
        format!("{what} {verb} from {} to {new_price}.", self.inst.to_price(old))
    }

    fn write_history(&mut self, order: usize, now: Ms, moves: &[String]) {
        if !moves.is_empty() {
            let state = self.orders[order].state;
            self.set_state(order, state, now, &moves.join(" "));
        }
    }

    /// Queues a market close of all or part of a position for the next bar (later when `latency_bars` is above 1).
    /// Asking twice for a full close returns the closing order that is already waiting. The unfilled rest of the
    /// position's entry is cancelled. Works while new orders are refused.
    pub fn close(&mut self, position_id: &str, qty: Option<f64>, reason: ExitReason, now: Ms) -> ApiResult<Order> {
        let i = self.books.iter().position(|b| b.id == position_id).ok_or_else(|| ApiError::not_found("open position", position_id))?;
        let open = self.books[i].steps;
        let mine = |w: &&crate::book::Work| w.position.as_deref() == Some(position_id) && self.orders[w.order].role == OrderRole::Close;
        let pending: i64 = self.work.iter().filter(mine).map(|w| w.steps - w.filled).sum();
        let left = (open - pending).max(0);
        let steps = match qty {
            None => left,
            Some(q) => {
                let s = qty_steps(&self.inst, q)?;
                if s > left {
                    return Err(ApiError::invalid(format!("Only {} of position {position_id} is left to close.", self.inst.to_qty(left)))
                        .hint("Leave the quantity empty to close all of it."));
                }
                s
            }
        };
        if steps == 0 {
            let waiting = self.work.iter().rfind(mine).map(|w| self.orders[w.order].clone());
            return waiting.ok_or_else(|| ApiError::not_found("open quantity in position", position_id));
        }
        self.cancel_entry_rest(i, now, "The position is being closed.", &mut Vec::new());
        self.work.retain(|w| !w.done);
        let order = self.queue_close(position_id, steps, reason, now);
        Ok(self.orders[order].clone())
    }

    pub(crate) fn queue_close(&mut self, position_id: &str, steps: i64, reason: ExitReason, now: Ms) -> usize {
        let n = self.orders.len();
        let p = self.positions.iter().find(|p| p.id == position_id);
        let why = format!("Close {position_id}: {}.", words(reason));
        self.orders.push(Order {
            id: format!("O{}", n + 1),
            client_key: format!("close:{position_id}:{}", n + 1),
            side: p.map_or(Side::Sell, |p| Side::of(p.direction).flip()),
            kind: OrderType::Market,
            role: OrderRole::Close,
            qty: self.inst.to_qty(steps),
            filled_qty: 0.0,
            price: None,
            stop_loss: None,
            take_profit: None,
            avg_fill_price: None,
            state: OrderState::Accepted,
            created_at: now,
            updated_at: now,
            expires_bars: None,
            position_id: Some(position_id.into()),
            proposal_id: p.and_then(|p| p.proposal_id.clone()),
            setup: p.and_then(|p| p.setup.clone()),
            note: Some(why.clone()),
            reject_reason: None,
            history: vec![OrderEvent { at: now, state: OrderState::Accepted, note: why }],
        });
        self.queue(n, steps, None, reason, Some(position_id.into()), now);
        n
    }

    /// Cancels all resting entries and queues a close for every position. Safe to call again.
    pub fn flatten(&mut self, reason: ExitReason, now: Ms) -> Vec<BrokerEvent> {
        let mut events = Vec::new();
        let entries: Vec<String> =
            self.work.iter().map(|w| &self.orders[w.order]).filter(|o| o.role == OrderRole::Entry).map(|o| o.id.clone()).collect();
        for id in entries {
            events.extend(self.cancel(&id, now).map(BrokerEvent::Order));
        }
        let open: Vec<String> = self.books.iter().map(|b| b.id.clone()).collect();
        for id in open {
            let before = self.orders.len();
            if let Ok(o) = self.close(&id, None, reason, now)
                && self.orders.len() > before
            {
                events.push(BrokerEvent::Order(o));
            }
        }
        events
    }
}
