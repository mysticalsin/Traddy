//! The largest size that every limit accepts.
use crate::exposure::{MAX_STEPS, day_loss, drawdown, leverage, move_micros, notional, ticks, usable};
use traddy_domain::*;

fn dollars(micros: i64) -> String {
    format!("{:.2}", micros as f64 / 1e6)
}

/// Largest number of steps from 0 to `most` that `fits`. Every limit gets harder with size, so halving works.
fn largest(most: i64, fits: impl Fn(i64) -> bool) -> i64 {
    let (mut lo, mut hi) = (0, most);
    while lo < hi {
        let mid = lo + (hi - lo + 1) / 2;
        if fits(mid) { lo = mid } else { hi = mid - 1 }
    }
    lo
}

/// Largest size that respects the risk budget and every limit, rounded down. Zero when none fits.
///
/// `limited_by` is `risk_budget`, `min_qty`, `instrument_max`, `input`, or the id of the check in the gate that
/// decided. The loss at the stop includes `cost_per_step_micros`. Waiting entries are not visible here: pass the
/// result of [`crate::account_with_pending`] when there are any.
pub fn suggest_size(
    limits: &RiskLimits,
    instrument: &Instrument,
    account: &AccountState,
    entry: f64,
    stop: f64,
    risk_pct: f64,
    cost_per_step_micros: i64,
) -> SizeSuggestion {
    let none = |by: &str, stop_ticks: i64, note: String| SizeSuggestion { qty: 0.0, risk_micros: 0, stop_ticks, limited_by: by.into(), note };
    let prices = if usable(instrument) { ticks(instrument, entry).zip(ticks(instrument, stop)) } else { None };
    let Some((e, s)) = prices.filter(|(e, s)| e != s) else {
        return none("input", 0, "The entry and the stop must be two different prices above zero.".into());
    };
    let distance = (e - s).abs();
    if !(risk_pct.is_finite() && risk_pct > 0.0 && risk_pct <= 100.0) {
        return none("input", distance, "The risk per trade must be above 0 and at most 100 percent.".into());
    }
    let missing = [
        ("size", limits.max_position_qty.is_none()),
        ("trade_loss", limits.max_trade_loss_micros.is_none()),
        ("daily_loss", limits.max_daily_loss_micros.is_none()),
        ("drawdown", limits.max_drawdown_micros.is_none()),
        ("leverage", limits.max_leverage.is_none()),
        ("trades_day", limits.max_trades_per_day.is_none()),
    ];
    if let Some((id, _)) = missing.iter().find(|m| m.1) {
        return none(id, distance, format!("The limit \"{id}\" is not set, and without it every order is refused."));
    }
    let cost = cost_per_step_micros.max(0);
    // The cost of many steps can round to slightly more than many times the rounded cost of one: half a micro for
    // the price part and for each commission. Two micros a step cover that.
    let loss = |steps: i64| move_micros(instrument, e, s, steps).saturating_add(cost.saturating_add(2).saturating_mul(steps));
    let within = |limit: Option<i64>, value: i64| limit.is_some_and(|l| value <= l);
    let budget = (account.equity_micros.max(0) as f64 * risk_pct / 100.0).floor() as i64;
    let top = instrument.to_steps(instrument.max_qty).clamp(0, MAX_STEPS);
    let size_cap = limits.max_position_qty.filter(|q| q.is_finite() && *q > 0.0).map_or(0, |q| instrument.to_steps(q.min(instrument.max_qty)));
    let trade_left = limits.max_trades_per_day.is_some_and(|m| account.trades_today < m);
    let by_limit = [
        ("risk_budget", largest(top, |n| loss(n) <= budget)),
        ("trade_loss", largest(top, |n| within(limits.max_trade_loss_micros, loss(n)))),
        ("daily_loss", largest(top, |n| within(limits.max_daily_loss_micros, day_loss(account, loss(n))))),
        ("drawdown", largest(top, |n| within(limits.max_drawdown_micros, drawdown(account, loss(n))))),
        ("leverage", largest(top, |n| leverage(account, notional(instrument, e, n)).is_some_and(|x| limits.max_leverage.is_some_and(|m| x <= m)))),
        ("size", size_cap.clamp(0, top)),
        ("trades_day", if trade_left { top } else { 0 }),
        ("instrument_max", top),
    ];
    let (mut by, mut steps) = ("instrument_max", top);
    for (id, n) in by_limit {
        if n < steps {
            (by, steps) = (id, n);
        }
    }
    if instrument.to_qty(steps) + instrument.qty_step * 1e-3 < instrument.min_qty {
        let by = if steps == 0 { by } else { "min_qty" };
        return none(by, distance, format!("Even the smallest size of {} {} is more than the limits allow here.", instrument.min_qty, instrument.qty_label));
    }
    let risk = move_micros(instrument, e, s, steps).saturating_add(cost.saturating_mul(steps));
    let qty = instrument.to_qty(steps);
    let note = format!("{qty} {} would lose about {} at the stop, costs included. The budget is {}.", instrument.qty_label, dollars(risk), dollars(budget));
    SizeSuggestion { qty, risk_micros: risk, stop_ticks: distance, limited_by: by.into(), note }
}
