//! Replays the fill ledger. Uses nothing but the fills, so it can catch any other number being wrong.
use crate::PaperBroker;
use crate::book::{cost_share, money};
use serde::{Deserialize, Serialize};
use traddy_domain::*;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Held {
    id: String,
    sign: i64,
    steps: i64,
    cost: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Ledger {
    /// Fills already replayed.
    seen: usize,
    /// Everything the fills earned and cost.
    cash: i64,
    held: Vec<Held>,
    /// Positions that had more taken out than ever came in. That never heals.
    overdrawn: Vec<String>,
}

fn steps_of(inst: &Instrument, qty: f64) -> i64 {
    (qty / inst.qty_step).round() as i64
}

impl Ledger {
    fn advance(&mut self, inst: &Instrument, fills: &[Fill]) {
        for f in fills.get(self.seen..).unwrap_or_default() {
            let (q, px) = (steps_of(inst, f.qty), inst.to_ticks(f.price));
            self.cash = self.cash.saturating_sub(f.commission_micros);
            let at = self.held.iter().position(|h| h.id == f.position_id);
            if f.role == OrderRole::Entry {
                let i = at.unwrap_or_else(|| {
                    self.held.push(Held { id: f.position_id.clone(), sign: f.side.direction().sign(), steps: 0, cost: 0 });
                    self.held.len() - 1
                });
                self.held[i].steps += q;
                self.held[i].cost += px * q;
            } else if let Some(i) = at {
                let h = &mut self.held[i];
                if q > h.steps {
                    self.overdrawn.push(h.id.clone());
                }
                let share = cost_share(h.cost, q, h.steps);
                self.cash = self.cash.saturating_add(money(inst, h.sign * (px * q - share), px));
                h.steps -= q;
                h.cost -= share;
                if h.steps <= 0 {
                    self.held.remove(i);
                }
            } else {
                self.overdrawn.push(f.position_id.clone());
            }
        }
        self.seen = fills.len();
    }
}

impl PaperBroker {
    /// Brings the running replay up to date and compares. Cheap enough to do after every bar.
    pub(crate) fn verify(&mut self) -> Vec<String> {
        if self.ledger.seen != self.fills.len() {
            self.ledger.advance(&self.inst, &self.fills);
        }
        self.differences(&self.ledger)
    }

    fn differences(&self, ledger: &Ledger) -> Vec<String> {
        let mut out = Vec::new();
        let cash = self.account.balance_micros.saturating_sub(self.account.starting_balance_micros);
        if cash != ledger.cash {
            out.push(format!("The account shows a result of {cash} micros, but the fills add up to {}.", ledger.cash));
        }
        for id in &ledger.overdrawn {
            out.push(format!("More of position {id} was closed than was ever opened."));
        }
        for h in &ledger.held {
            if !self.books.iter().any(|b| b.id == h.id) {
                out.push(format!("The fills leave {} open, but the account does not have it.", h.id));
            }
        }
        for (b, p) in self.books.iter().zip(&self.positions) {
            let (steps, cost) = ledger.held.iter().find(|h| h.id == b.id).map_or((0, 0), |h| (h.steps, h.cost));
            if b.steps != steps || steps_of(&self.inst, p.qty) != steps {
                out.push(format!("Position {} shows {}, but its fills add up to {}.", b.id, p.qty, self.inst.to_qty(steps)));
            } else if b.cost != cost {
                out.push(format!("The entry price of position {} does not match its fills.", b.id));
            }
            for leg in [&b.stop, &b.target].into_iter().flatten() {
                let o = &self.orders[leg.order];
                let covered = steps_of(&self.inst, o.qty) - steps_of(&self.inst, o.filled_qty);
                if covered != steps {
                    out.push(format!("Protective order {} covers {}, but position {} holds {}.", o.id, self.inst.to_qty(covered), b.id, self.inst.to_qty(steps)));
                }
            }
        }
        out
    }

    /// Recomputes positions and cash from the fill ledger and compares.
    pub fn reconcile(&self, now: Ms) -> Reconciliation {
        let mut l = Ledger::default();
        l.advance(&self.inst, &self.fills);
        let mut issues = self.differences(&l);
        if let Some(h) = &self.halted
            && issues.is_empty()
        {
            issues.push(format!("New orders are still refused after an earlier difference: {h}"));
        }
        let start = self.account.starting_balance_micros;
        Reconciliation {
            ok: issues.is_empty(),
            checked_at: now,
            ledger_qty: self.inst.to_qty(l.held.iter().map(|h| h.steps).sum()),
            position_qty: self.inst.to_qty(self.positions.iter().map(|p| steps_of(&self.inst, p.qty)).sum()),
            ledger_cash_micros: start.saturating_add(l.cash),
            account_cash_micros: self.account.balance_micros,
            issues,
        }
    }

    /// Refuses new orders while the ledger disagrees, and accepts them again once it agrees.
    pub(crate) fn update_halt(&mut self, now: Ms) -> Vec<usize> {
        let found = self.verify();
        if found.is_empty() {
            self.halted = None;
            self.halt_announced = false;
            return Vec::new();
        }
        self.halted = Some(found.join(" "));
        let mut changed = Vec::new();
        for i in 0..self.work.len() {
            let order = self.work[i].order;
            if self.orders[order].role == OrderRole::Entry && !self.work[i].done {
                self.work[i].done = true;
                self.set_state(order, OrderState::Unknown, now, "The fills and the account disagree, so this order was taken out.");
                changed.push(order);
            }
        }
        self.work.retain(|w| !w.done);
        changed
    }

    /// Breaks the books on purpose so tests can prove that a difference stops trading.
    #[doc(hidden)]
    pub fn corrupt_for_test(&mut self, cash_micros: i64, steps: i64) {
        self.account.balance_micros += cash_micros;
        if let (Some(b), Some(p)) = (self.books.first_mut(), self.positions.first_mut()) {
            b.steps += steps;
            p.qty = self.inst.to_qty(b.steps);
        }
    }
}
