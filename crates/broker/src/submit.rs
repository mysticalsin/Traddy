//! Taking in new entry orders.
use crate::PaperBroker;
use crate::book::{MAX_STEPS, MAX_TICKS, Work};
use crate::checks::{instrument_usable, order_steps, price_ticks, sides};
use traddy_domain::*;

struct Checked {
    steps: i64,
    price: Option<i64>,
    stop: Option<i64>,
    target: Option<i64>,
}

impl PaperBroker {
    /// Registers an order at `now`. The boolean is true when this key was already used and the first order came
    /// back. Fills happen only in `on_bar`, never here.
    ///
    /// A refused order is kept as Rejected with its reason, so the key is used up, and the call returns the error.
    pub fn submit(&mut self, req: &OrderRequest, now: Ms) -> ApiResult<(Order, bool)> {
        if req.client_key.trim().is_empty() {
            return Err(ApiError::invalid("The order has no key, so sending it twice could not be noticed.")
                .hint("Give every new order its own client_key."));
        }
        let hash = hash_json(req);
        if let Some((i, first)) = self.keys.get(&req.client_key) {
            let mut order = self.orders[*i].clone();
            if *first != hash {
                let warning = "This key was already used for a different order. This is that first order; nothing new was created.";
                order.note = Some(order.note.map_or(warning.into(), |n| format!("{n} {warning}")));
            }
            return Ok((order, true));
        }
        self.update_halt(now);
        let i = self.record_entry(req, now);
        self.keys.insert(req.client_key.clone(), (i, hash));
        let checked = match &self.halted {
            Some(why) => Err(ApiError::refused(format!("New orders are refused because the fills and the account disagree. {why}"))
                .hint("Positions can still be closed. Start a new session once they are.")),
            None => self.check(req),
        };
        let c = match checked {
            Ok(c) => c,
            Err(e) => {
                self.orders[i].reject_reason = Some(e.message.clone());
                self.set_state(i, OrderState::Rejected, now, &e.message);
                return Err(e);
            }
        };
        let o = &mut self.orders[i];
        o.qty = self.inst.to_qty(c.steps);
        o.price = c.price.map(|p| self.inst.to_price(p));
        o.stop_loss = c.stop.map(|p| self.inst.to_price(p));
        o.take_profit = c.target.map(|p| self.inst.to_price(p));
        self.set_state(i, OrderState::Validated, now, "Quantity and prices are valid.");
        self.set_state(i, OrderState::Accepted, now, "Waiting for a later bar.");
        self.entries_submitted += 1;
        self.queue(i, c.steps, c.price, ExitReason::Manual, None, now);
        Ok((self.orders[i].clone(), false))
    }

    pub(crate) fn queue(&mut self, order: usize, steps: i64, price: Option<i64>, reason: ExitReason, position: Option<String>, now: Ms) {
        let skip = self.config.latency_bars.max(1) - 1;
        self.work.push(Work { order, price, steps, filled: 0, cost: 0, created: now, skip, seen: 0, triggered: false, reason, position, done: false });
    }

    fn record_entry(&mut self, req: &OrderRequest, now: Ms) -> usize {
        // Values that are not numbers would not survive being saved.
        let real = |x: f64| x.is_finite().then_some(x);
        self.orders.push(Order {
            id: format!("O{}", self.orders.len() + 1),
            client_key: req.client_key.clone(),
            side: req.side,
            kind: req.kind,
            role: OrderRole::Entry,
            qty: real(req.qty).unwrap_or(0.0),
            filled_qty: 0.0,
            price: req.price.and_then(real).filter(|_| req.kind != OrderType::Market),
            stop_loss: req.stop_loss.and_then(real),
            take_profit: req.take_profit.and_then(real),
            avg_fill_price: None,
            state: OrderState::Proposed,
            created_at: now,
            updated_at: now,
            expires_bars: req.expires_bars,
            position_id: None,
            proposal_id: req.proposal_id.clone(),
            setup: req.setup.clone(),
            note: req.note.clone(),
            reject_reason: None,
            history: vec![OrderEvent { at: now, state: OrderState::Proposed, note: "Received.".into() }],
        });
        self.orders.len() - 1
    }

    fn check(&self, req: &OrderRequest) -> ApiResult<Checked> {
        let i = &self.inst;
        instrument_usable(i)?;
        let steps = order_steps(i, req.qty)?;
        let price = match (req.kind, req.price) {
            (OrderType::Market, _) => None,
            (_, Some(p)) => Some(price_ticks(i, p, "order price")?),
            (_, None) => {
                return Err(ApiError::invalid("A limit or stop order needs a price.").hint("Add the price, or send a market order."));
            }
        };
        let stop = req.stop_loss.map(|p| price_ticks(i, p, "stop")).transpose()?;
        let target = req.take_profit.map(|p| price_ticks(i, p, "target")).transpose()?;
        let dir = req.side.direction();
        sides(i, dir, price.or_else(|| self.mark(dir)), stop, target)?;
        if req.expires_bars == Some(0) {
            return Err(ApiError::invalid("An order that expires after 0 bars can never fill.").hint("Use 1 or more, or leave it empty."));
        }
        // A position's whole value must fit the money type with room for the account around it.
        let top = price.or_else(|| self.mark(dir)).unwrap_or(MAX_TICKS.min(1_000_000));
        let value = top as i128 * steps as i128 * i.tick_value_micros as i128;
        if value > 100_000_000_000_000_000 || steps > MAX_STEPS {
            return Err(ApiError::invalid("The order is worth more than Traddy can count exactly.").hint("Use a smaller quantity."));
        }
        Ok(Checked { steps, price, stop, target })
    }
}
