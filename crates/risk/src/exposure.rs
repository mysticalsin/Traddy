//! What a stop would cost, and what is already at stake. The gate and the sizing use the same numbers, so a size
//! suggested here is a size the gate accepts.
use traddy_domain::*;

/// Sizes and prices beyond these are refused, so that products stay inside 64 bits.
const MAX_TICKS: f64 = 1e10;
pub const MAX_STEPS: i64 = 100_000_000;

pub fn usable(i: &Instrument) -> bool {
    let good = |x: f64| x.is_finite() && x > 0.0;
    good(i.tick_size) && good(i.qty_step) && good(i.min_qty) && i.max_qty >= i.min_qty && i.max_qty.is_finite() && i.tick_value_micros > 0
}

pub fn ticks(i: &Instrument, price: f64) -> Option<i64> {
    let t = price / i.tick_size;
    (t.is_finite() && (0.5..=MAX_TICKS).contains(&t)).then(|| i.to_ticks(price))
}

/// Loss in micros between two prices, without costs. The conversion uses the stop, where it would happen. A value
/// too large to count comes back as the largest number, which no limit accepts.
pub fn move_micros(i: &Instrument, entry: i64, stop: i64, steps: i64) -> i64 {
    let quote = (entry - stop).unsigned_abs() as i128 * steps as i128 * i.tick_value_micros as i128;
    if quote > (i64::MAX / 8) as i128 { i64::MAX / 8 } else { i.pnl_micros((entry - stop).abs(), steps, i.to_price(stop)) }
}

pub fn notional(i: &Instrument, price: i64, steps: i64) -> i64 {
    move_micros(i, 2 * price, price, steps)
}

/// Loss in micros if `qty` entered at `entry` is stopped at `stop`, without costs. Empty when it cannot be said.
pub fn loss_at_stop(i: &Instrument, entry: f64, stop: f64, qty: f64) -> Option<i64> {
    if !usable(i) || !qty.is_finite() || qty <= 0.0 || qty / i.qty_step > MAX_STEPS as f64 {
        return None;
    }
    Some(move_micros(i, ticks(i, entry)?, ticks(i, stop)?, i.to_steps(qty)))
}

/// The account as it would look if every waiting entry filled: their loss at the stop with its costs joins the open
/// risk, their size joins the notional, and each counts as a trade. Give this to `suggest_size` when entries are
/// waiting. `cost_ticks` is the spread and the slippage of both sides. Empty when one of them has no stop or no known
/// price, because then what is at stake has no bound.
pub fn account_with_pending(i: &Instrument, account: &AccountState, orders: &[Order], last_price: Option<f64>, cost_ticks: i64) -> Option<AccountState> {
    let mut a = account.clone();
    for o in orders.iter().filter(|o| o.role == OrderRole::Entry && o.state.is_open()) {
        let (price, left) = (o.price.or(last_price)?, o.qty - o.filled_qty);
        if left < i.qty_step / 2.0 {
            continue;
        }
        let loss = loss_at_stop(i, price, o.stop_loss?, left)?;
        let entry = ticks(i, price)?;
        let cost = move_micros(i, entry + cost_ticks.max(0), entry, i.to_steps(left)).saturating_add(i.commission_micros.saturating_mul(2).saturating_mul(i.to_steps(left)));
        a.open_risk_micros = a.open_risk_micros.saturating_add(loss).saturating_add(cost);
        a.notional_micros = a.notional_micros.saturating_add(notional(i, entry, i.to_steps(left)));
        // A partly filled order already opened its position and was already counted.
        a.trades_today = a.trades_today.saturating_add(u32::from(o.position_id.is_none()));
    }
    Some(a)
}

/// Today's loss if everything open is stopped and this trade too. A profit earlier today does not buy more risk.
pub fn day_loss(a: &AccountState, trade: i64) -> i64 {
    a.day_pnl_micros.saturating_neg().max(0).saturating_add(a.open_risk_micros.max(0)).saturating_add(trade)
}

/// Distance from the peak if everything open is stopped and this trade too.
pub fn drawdown(a: &AccountState, trade: i64) -> i64 {
    a.drawdown_micros.max(0).saturating_add(a.open_risk_micros.max(0)).saturating_add(trade)
}

/// Empty when there is no equity left to stand on.
pub fn leverage(a: &AccountState, added: i64) -> Option<f64> {
    (a.equity_micros > 0).then(|| (a.notional_micros.max(0) as f64 + added as f64) / a.equity_micros as f64)
}
