//! Turning outside input into ticks and steps, or into a sentence about what is wrong with it.
use crate::book::{MAX_STEPS, MAX_TICKS};
use traddy_domain::*;

pub fn sane_config(mut c: BrokerConfig) -> BrokerConfig {
    const MOST: i64 = 1_000_000;
    c.slippage_ticks = c.slippage_ticks.clamp(0, MOST);
    c.spread_ticks = c.spread_ticks.map(|s| s.clamp(0, MOST));
    // An unreadable share fills nothing rather than everything.
    c.volume_share = c.volume_share.map(|s| if s.is_finite() { s.clamp(0.0, 1.0) } else { 0.0 });
    if !(c.commission_factor.is_finite() && (0.0..=1e6).contains(&c.commission_factor)) {
        c.commission_factor = 1.0;
    }
    c
}

pub fn instrument_usable(i: &Instrument) -> ApiResult<()> {
    let good = |x: f64| x.is_finite() && x > 0.0;
    if good(i.tick_size)
        && good(i.qty_step)
        && good(i.min_qty)
        && i.max_qty >= i.min_qty
        && i.max_qty.is_finite()
        && i.tick_value_micros > 0
        && i.commission_micros >= 0
    {
        return Ok(());
    }
    Err(ApiError::invalid(format!("The specification of {} is incomplete, so nothing can be traded with it.", i.symbol))
        .hint("Tick size, quantity step, sizes and tick value must be above zero."))
}

pub fn price_ticks(i: &Instrument, price: f64, what: &str) -> ApiResult<i64> {
    let raw = price / i.tick_size;
    if !raw.is_finite() || raw <= 0.0 || raw > MAX_TICKS as f64 {
        return Err(ApiError::invalid(format!("The {what} must be a price above zero."))
            .hint(format!("Enter a price for {} in steps of {}.", i.symbol, i.tick_size)));
    }
    let ticks = raw.round();
    if (raw - ticks).abs() > 1e-3 || ticks < 1.0 {
        return Err(ApiError::invalid(format!("The {what} {price} is not on the price grid of {}.", i.symbol))
            .hint(format!("Prices move in steps of {}; the nearest is {}.", i.tick_size, i.to_price(ticks.max(1.0) as i64))));
    }
    Ok(ticks as i64)
}

/// Whole steps of a positive quantity on the grid. Does not look at the smallest and largest order size.
pub fn qty_steps(i: &Instrument, qty: f64) -> ApiResult<i64> {
    let raw = qty / i.qty_step;
    if !raw.is_finite() || raw <= 0.0 {
        return Err(ApiError::invalid("The quantity must be above zero.")
            .hint(format!("The smallest order is {} {}.", i.min_qty, i.qty_label)));
    }
    if raw > MAX_STEPS as f64 {
        return Err(ApiError::invalid(format!("The quantity {qty} is far larger than any order Traddy can simulate."))
            .hint(format!("The largest order is {} {}.", i.max_qty, i.qty_label)));
    }
    if (raw - raw.round()).abs() > 1e-4 || raw.round() < 1.0 {
        return Err(ApiError::invalid(format!("The quantity {qty} is not a whole number of steps."))
            .hint(format!("Use steps of {} {}.", i.qty_step, i.qty_label)));
    }
    Ok(raw.round() as i64)
}

pub fn order_steps(i: &Instrument, qty: f64) -> ApiResult<i64> {
    let steps = qty_steps(i, qty)?;
    let slack = i.qty_step * 1e-3;
    if qty < i.min_qty - slack || qty > i.max_qty + slack {
        return Err(ApiError::invalid(format!("The quantity {qty} is outside the allowed size for {}.", i.symbol))
            .hint(format!("Use between {} and {} {}.", i.min_qty, i.max_qty, i.qty_label)));
    }
    Ok(steps)
}

/// The stop must lose and the target must win, seen from `from` (or from each other when there is no price yet).
pub fn sides(i: &Instrument, dir: Direction, from: Option<i64>, stop: Option<i64>, target: Option<i64>) -> ApiResult<()> {
    let (below, above) = if dir == Direction::Long { ("below", "above") } else { ("above", "below") };
    let word = if dir == Direction::Long { "buy" } else { "sell" };
    let s = dir.sign();
    if let (Some(f), Some(x)) = (from, stop)
        && s * (f - x) <= 0
    {
        return Err(ApiError::invalid(format!("The stop {} is on the wrong side of {} for a {word}.", i.to_price(x), i.to_price(f)))
            .hint(format!("Put it {below} that price, or close the position instead.")));
    }
    if let (Some(f), Some(x)) = (from, target)
        && s * (x - f) <= 0
    {
        return Err(ApiError::invalid(format!("The target {} is on the wrong side of {} for a {word}.", i.to_price(x), i.to_price(f)))
            .hint(format!("Put it {above} that price.")));
    }
    if let (Some(x), Some(t)) = (stop, target)
        && s * (t - x) <= 0
    {
        return Err(ApiError::invalid("The stop and the target are the wrong way round.")
            .hint(format!("For a {word} the stop goes {below} the target.")));
    }
    Ok(())
}
