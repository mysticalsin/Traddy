//! Costs, marking positions and keeping the account figures.
use crate::PaperBroker;
use crate::book::{Book, average_price, money, tidy};
use traddy_domain::*;

pub fn opening(inst: &Instrument, balance: i64) -> AccountState {
    AccountState {
        // Profit in yen is converted by the price, which gives dollars.
        currency: if inst.convert_by_price { "USD".into() } else { inst.quote_ccy.clone() },
        starting_balance_micros: balance,
        balance_micros: balance,
        equity_micros: balance,
        unrealized_micros: 0,
        day_start_equity_micros: balance,
        day_pnl_micros: 0,
        peak_equity_micros: balance,
        drawdown_micros: 0,
        drawdown_pct: 0.0,
        notional_micros: 0,
        open_risk_micros: 0,
        trades_today: 0,
        commissions_micros: 0,
    }
}

impl PaperBroker {
    /// One side's commission.
    pub(crate) fn commission(&self, steps: i64) -> i64 {
        (self.inst.commission_micros as f64 * steps as f64 * self.config.commission_factor).round() as i64
    }

    pub(crate) fn spread_of(&self, bar: Option<&Bar>) -> i64 {
        let own = bar.map(|b| b.s as i64).filter(|s| *s > 0);
        self.config.spread_ticks.or(own).unwrap_or(self.inst.typical_spread_ticks.max(0))
    }

    /// Estimated round-trip cost of `qty` in micros: spread, slippage and commission. Uses the last bar's spread
    /// when no fixed one is set. A quantity or price that makes no sense costs 0 here and is refused by `submit`.
    pub fn estimate_cost(&self, qty: f64, price: f64) -> i64 {
        let usable = qty.is_finite() && price.is_finite() && price > 0.0 && crate::checks::instrument_usable(&self.inst).is_ok();
        if !usable {
            return 0;
        }
        let steps = self.inst.to_steps(qty).clamp(0, crate::book::MAX_STEPS);
        let ticks = self.spread_of(self.last.as_ref().map(|l| &l.bar)) + 2 * self.config.slippage_ticks;
        money(&self.inst, ticks * steps, self.inst.to_ticks(price)).saturating_add(2 * self.commission(steps))
    }

    /// Loss at `stop` for the whole entered quantity, costs of both sides included.
    pub(crate) fn original_risk(&self, b: &Book) -> Option<i64> {
        let stop = b.original_stop?;
        if b.dir.sign() * (b.entered_cost - stop * b.entered) <= 0 {
            return None;
        }
        let px = (stop - b.dir.sign() * self.config.slippage_ticks).max(1);
        let loss = -money(&self.inst, b.dir.sign() * (px * b.entered - b.entered_cost), px);
        Some(loss.saturating_add(2 * self.commission(b.entered)))
    }

    /// Price at which a position could be closed at the last close: longs at bid, shorts at ask.
    pub(crate) fn mark(&self, dir: Direction) -> Option<i64> {
        self.last.as_ref().map(|l| if dir == Direction::Long { l.bar.c } else { l.bar.c + l.spread })
    }

    pub(crate) fn sync_position(&mut self, i: usize, mark: i64) {
        let (b, inst) = (&self.books[i], &self.inst);
        let p = &mut self.positions[i];
        p.qty = inst.to_qty(b.steps);
        p.avg_price = average_price(inst, b.cost, b.steps);
        p.stop_loss = b.stop.as_ref().map(|l| inst.to_price(l.price));
        p.take_profit = b.target.as_ref().map(|l| inst.to_price(l.price));
        p.mark_price = inst.to_price(mark);
        p.unrealized_micros = b.open_at(inst, mark);
        p.realized_micros = b.gross.saturating_sub(b.commission);
        p.risk_micros = b.risk;
        p.open_r = b.risk.filter(|r| *r > 0).map(|r| tidy(p.realized_micros.saturating_add(p.unrealized_micros) as f64 / r as f64));
        p.mae_micros = -b.worst;
        p.mfe_micros = b.best;
    }

    /// Marks everything at the last close and refreshes the account.
    pub(crate) fn mark_all(&mut self) {
        let (mut unrealized, mut notional, mut risk) = (0i64, 0i64, 0i64);
        for i in 0..self.books.len() {
            let Some(mark) = self.mark(self.books[i].dir) else { continue };
            self.sync_position(i, mark);
            let b = &self.books[i];
            unrealized = unrealized.saturating_add(self.positions[i].unrealized_micros);
            notional = notional.saturating_add(money(&self.inst, mark * b.steps, mark).abs());
            if let Some(stop) = &b.stop {
                let px = (b.worse(stop.price, if stop.triggered { mark } else { stop.price }) - b.dir.sign() * self.config.slippage_ticks).max(1);
                let lost = self.positions[i].unrealized_micros.saturating_sub(b.open_at(&self.inst, px));
                risk = risk.saturating_add(lost.max(0).saturating_add(self.commission(b.steps)));
            }
        }
        let a = &mut self.account;
        a.unrealized_micros = unrealized;
        a.equity_micros = a.balance_micros.saturating_add(unrealized);
        a.day_pnl_micros = a.equity_micros.saturating_sub(a.day_start_equity_micros);
        a.peak_equity_micros = a.peak_equity_micros.max(a.equity_micros);
        a.drawdown_micros = a.peak_equity_micros.saturating_sub(a.equity_micros);
        a.drawdown_pct = if a.peak_equity_micros > 0 { tidy(a.drawdown_micros as f64 / a.peak_equity_micros as f64 * 100.0) } else { 0.0 };
        a.notional_micros = notional;
        a.open_risk_micros = risk;
    }

    /// Starts a new trading day when `t` belongs to one. The day starts from the equity of the last close.
    pub(crate) fn roll_day(&mut self, t: Ms) {
        if self.day.is_some_and(|(from, to)| (from..to).contains(&t)) {
            return;
        }
        let from = trading_day_start(t);
        // A trading day lasts 23 to 25 hours, so 26 hours later is always inside the next one.
        self.day = Some((from, trading_day_start(from + 26 * HOUR)));
        self.account.day_start_equity_micros = self.account.equity_micros;
        self.account.day_pnl_micros = 0;
        self.account.trades_today = 0;
    }
}
