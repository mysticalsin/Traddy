//! Asks the risk gate, with everything the session knows at its clock.
use super::core::{Core, Signals};
use super::record::AccountFacts;
use traddy_domain::*;
use traddy_risk::{RiskInput, account_with_pending, day_loss, drawdown, evaluate, loss_at_stop, policy, suggest_size};
use traddy_signals::StateContext;

impl Core {
    /// True when the contract numbers that decide about money are no longer those the books are kept in.
    pub fn contract_changed(&self) -> bool {
        let (a, b) = (&self.setup.instrument, &self.facts.instrument);
        (a.tick_size, a.qty_step, a.tick_value_micros, a.convert_by_price, a.commission_micros) != (b.tick_size, b.qty_step, b.tick_value_micros, b.convert_by_price, b.commission_micros)
    }

    /// The present for a live session, the clock for a replay.
    fn present(&self, now: Ms) -> Ms {
        if self.setup.live { now.max(self.clock) } else { self.clock }
    }

    pub fn context(&self, now: Ms, blockers: Vec<String>) -> StateContext {
        // The trader's own limit wins over the number on the rule card.
        let window = self.facts.limits.news_blackout_min.unwrap_or(self.facts.rules.config.news_blackout_min);
        StateContext {
            dataset_id: self.setup.dataset_id.clone(),
            provenance: self.setup.provenance,
            now: if self.setup.live { now } else { self.clock },
            live: self.setup.live,
            max_quote_age_ms: self.facts.limits.max_quote_age_ms,
            news: self.news.context(self.present(now), window),
            correlations: Vec::new(),
            blockers,
        }
    }

    /// The funded account at the clock, with this session's trades added to those made elsewhere.
    pub fn account_status(&self) -> Option<AccountStatus> {
        let f: &AccountFacts = self.account.as_deref()?;
        let mut p = f.policy.clone();
        // The rules were judged against the real calendar. Dated like this they are judged the same at the clock.
        p.verified_at = match f.status {
            PolicyStatus::Verified => Some(self.clock),
            PolicyStatus::Stale => Some(self.clock - (p.stale_after_days as i64 + 1) * DAY),
            PolicyStatus::Unverified => None,
        };
        let trades: Vec<Trade> = f.trades.iter().cloned().chain(self.trades.iter().map(|t| t.as_ref().clone())).collect();
        Some(policy::account_status(&f.account, &p, &trades, &self.news, self.clock))
    }

    fn spread(&self) -> i64 {
        let own = self.last.map(|b| b.s as i64).filter(|s| *s > 0);
        self.broker.config().spread_ticks.or(own).unwrap_or(self.setup.instrument.typical_spread_ticks)
    }

    pub fn price(&self) -> Option<f64> {
        self.last.map(|b| self.setup.instrument.to_price(b.c))
    }

    /// Runs every check. `skip` leaves out the waiting order or the position that the request would replace.
    pub fn gate(&self, order: &OrderRequest, skip: Option<&str>, sig: &Signals, now: Ms) -> RiskDecision {
        let i = &self.facts.instrument;
        let quality = sig.engine.market_state(&self.context(now, Vec::new())).quality;
        let mut account = self.broker.account().clone();
        let mut positions = self.broker.positions().to_vec();
        if let Some(p) = positions.iter().find(|p| Some(p.id.as_str()) == skip) {
            let price = p.mark_price;
            let staked = p.stop_loss.and_then(|s| loss_at_stop(i, price, s, p.qty)).unwrap_or(0);
            account.open_risk_micros = (account.open_risk_micros - staked).max(0);
            account.notional_micros = (account.notional_micros - i.notional_micros(price, i.to_steps(p.qty))).max(0);
            account.trades_today = account.trades_today.saturating_sub(1);
        }
        positions.retain(|p| Some(p.id.as_str()) != skip);
        let waiting: Vec<Order> = self.waiting().filter(|o| Some(o.id.as_str()) != skip).cloned().collect();
        let status = self.account_status();
        let ref_price = if order.kind == OrderType::Market { self.price() } else { order.price };
        let input = RiskInput {
            now: self.clock,
            limits: &self.facts.limits,
            kill: &self.facts.kill,
            breaker: &self.breaker.view(self.clock),
            instrument: i,
            account: &account,
            positions: &positions,
            open_entry_orders: &waiting,
            order,
            // An order with a price enters at its own. This one is for whatever waits at the market.
            ref_price: self.price(),
            spread_ticks: Some(self.spread()),
            slippage_ticks: self.broker.config().slippage_ticks,
            quote_age_ms: self.last.map(|_| if self.setup.live { now - self.clock } else { 0 }),
            feed: quality.status,
            minutes_to_news: self.news.minutes_to_nearest(self.present(now)),
            reconciliation_ok: self.broker.halted().is_none() && self.broker.reconcile(self.clock).ok,
            policy: status.as_ref(),
            est_cost_micros: self.broker.estimate_cost(order.qty, ref_price.or(self.price()).unwrap_or(0.0)),
        };
        let mut d = evaluate(&input);
        if self.contract_changed() {
            let why = "The instrument's numbers changed after this session began, so its books and the risk check no longer agree. Start a new session.";
            d.allowed = false;
            d.reasons.push(why.into());
            if let Some(c) = d.checks.iter_mut().find(|c| c.id == "spec") {
                c.status = CheckStatus::Fail;
                c.message = why.into();
            }
        }
        d
    }

    pub fn waiting(&self) -> impl Iterator<Item = &Order> {
        self.broker.waiting()
    }

    /// The account as it would be with every waiting entry filled, costs included.
    fn with_waiting(&self) -> Option<AccountState> {
        let waiting: Vec<Order> = self.waiting().cloned().collect();
        let cost = self.spread() + 2 * self.broker.config().slippage_ticks;
        account_with_pending(&self.facts.instrument, self.broker.account(), &waiting, self.price(), cost)
    }

    /// True when stopping out everything open and waiting would by now break the daily loss or the drawdown. That
    /// comes about without a new order, when the price jumps past a stop.
    pub fn overspent(&self) -> bool {
        let l = &self.facts.limits;
        let beyond = |loss: i64, limit: Option<i64>| limit.is_none_or(|m| loss > m);
        self.with_waiting().is_none_or(|a| beyond(day_loss(&a, 0), l.max_daily_loss_micros) || beyond(drawdown(&a, 0), l.max_drawdown_micros))
    }

    /// Largest size for an entry, counting what is open and what is waiting.
    pub fn size(&self, entry: f64, stop: f64, risk_pct: f64) -> SizeSuggestion {
        let i = &self.facts.instrument;
        let Some(account) = self.with_waiting() else {
            let note = "A waiting order has no stop, so what is already at risk has no bound. Cancel it or give it a stop.";
            return SizeSuggestion { qty: 0.0, risk_micros: 0, stop_ticks: 0, limited_by: "stop".into(), note: note.into() };
        };
        suggest_size(&self.facts.limits, i, &account, entry, stop, risk_pct, self.broker.estimate_cost(i.qty_step, entry))
    }

    /// Why even the smallest sensible order would be refused now. Empty when one could be accepted.
    pub fn blockers(&self, sig: &Signals, now: Ms) -> Vec<String> {
        if self.status == SessionStatus::Finished {
            return vec!["The session is finished.".into()];
        }
        let Some(price) = self.price() else { return vec!["There is no price yet.".into()] };
        let i = &self.facts.instrument;
        let room = sig.engine.atr(Tf::M15.max(self.setup.tf)).unwrap_or(0.0).max((self.spread() * 4).max(20) as f64 * i.tick_size);
        let probe = OrderRequest {
            client_key: "probe".into(),
            side: Side::Buy,
            kind: OrderType::Market,
            qty: i.min_qty,
            price: None,
            stop_loss: Some(i.to_price(i.to_ticks(price - room).max(1))),
            take_profit: None,
            expires_bars: None,
            setup: None,
            note: None,
            proposal_id: None,
        };
        self.gate(&probe, None, sig, now).reasons
    }
}
