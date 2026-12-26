//! Equity curves: rebuilding, thinning, drawdown and daily returns.
use traddy_domain::*;

/// Equity after each closed trade, starting with the opening balance.
///
/// The opening point carries the first entry time. Trades are ordered by exit time.
pub fn equity_from_trades(trades: &[Trade], starting_balance_micros: i64) -> Vec<EquityPoint> {
    let Some(start) = trades.iter().map(|t| t.entry_at.min(t.exit_at)).min() else { return Vec::new() };
    let mut order: Vec<&Trade> = trades.iter().collect();
    order.sort_by_key(|t| t.exit_at);
    let (mut equity, mut peak) = (starting_balance_micros, starting_balance_micros);
    let mut out = vec![EquityPoint { t: start, equity_micros: equity, drawdown_micros: 0 }];
    for t in order {
        equity = equity.saturating_add(t.net_micros);
        peak = peak.max(equity);
        out.push(EquityPoint { t: t.exit_at, equity_micros: equity, drawdown_micros: peak.saturating_sub(equity) });
    }
    out
}

/// Keeps the shape (first, last, highs and lows) while cutting to at most `max` points.
///
/// The curve is cut into stretches and each one keeps its lowest and highest point, so the overall high and low
/// always survive once `max` is 4 or more.
pub fn thin(points: &[EquityPoint], max: usize) -> Vec<EquityPoint> {
    let n = points.len();
    if n <= max {
        return points.to_vec();
    }
    match max {
        0 => return Vec::new(),
        1 => return vec![points[n - 1].clone()],
        2 | 3 => return vec![points[0].clone(), points[n - 1].clone()],
        _ => {}
    }
    let inner = &points[1..n - 1];
    let groups = (max - 2) / 2;
    let mut out = Vec::with_capacity(max);
    out.push(points[0].clone());
    for g in 0..groups {
        let (a, b) = (g * inner.len() / groups, (g + 1) * inner.len() / groups);
        let (mut lo, mut hi) = (a, a);
        for i in a..b {
            if inner[i].equity_micros < inner[lo].equity_micros {
                lo = i;
            }
            if inner[i].equity_micros > inner[hi].equity_micros {
                hi = i;
            }
        }
        if a < b {
            out.push(inner[lo.min(hi)].clone());
            if lo != hi {
                out.push(inner[lo.max(hi)].clone());
            }
        }
    }
    out.push(points[n - 1].clone());
    out
}

/// Largest fall from an earlier peak in micros, largest fall as a percentage of the peak it fell from (the two
/// may come from different moments), and the share of elapsed time spent below the peak. The starting balance is
/// the first peak. The stored `drawdown_micros` is not trusted; it is recomputed.
pub fn drawdown(points: &[EquityPoint], starting_balance_micros: i64) -> (i64, f64, Option<f64>) {
    let (mut peak, mut worst, mut worst_pct) = (starting_balance_micros, 0i64, 0.0f64);
    let (mut under, mut total) = (0i64, 0i64);
    for (i, p) in points.iter().enumerate() {
        peak = peak.max(p.equity_micros);
        let dd = peak.saturating_sub(p.equity_micros);
        worst = worst.max(dd);
        if peak > 0 {
            worst_pct = worst_pct.max(dd as f64 / peak as f64 * 100.0);
        }
        if let Some(next) = points.get(i + 1) {
            let dt = next.t.saturating_sub(p.t).max(0);
            total = total.saturating_add(dt);
            if dd > 0 {
                under = under.saturating_add(dt);
            }
        }
    }
    (worst, worst_pct, (total > 0).then_some(under as f64 / total as f64 * 100.0))
}

/// Trading date as days since 1970. The markets here are closed from Friday 17:00 New York, so an instant that
/// falls on a weekend date (such as a close stamped exactly 17:00 on Friday) belongs to that Friday.
pub(crate) fn trading_day_number(t: Ms) -> i64 {
    let day = days_from_civil(trading_date(t));
    match weekday(day) {
        6 => day - 1,
        0 => day - 2,
        _ => day,
    }
}

/// Return of every trading date from the first point to the last, Monday to Friday, including dates on which
/// nothing happened (they are zero, and leaving them out would inflate every ratio). Holidays count as flat.
pub fn daily_returns(points: &[EquityPoint], starting_balance_micros: i64) -> Vec<f64> {
    if starting_balance_micros <= 0 {
        return Vec::new();
    }
    let mut closes: Vec<(i64, i64)> = Vec::new();
    // Working out a trading date costs a time-zone lookup; points of one day share the answer. 23 hours is safe
    // in weeks when the clocks change.
    let mut known: Option<(Ms, i64)> = None;
    for p in points {
        let day = match known {
            Some((start, day)) if p.t >= start && p.t < start + 23 * HOUR => day,
            _ => {
                let day = trading_day_number(p.t);
                known = Some((trading_day_start(p.t), day));
                day
            }
        };
        match closes.last_mut() {
            Some(last) if last.0 >= day => last.1 = p.equity_micros,
            _ => closes.push((day, p.equity_micros)),
        }
    }
    let (Some(first), Some(last)) = (closes.first().map(|c| c.0), closes.last().map(|c| c.0)) else { return Vec::new() };
    // Outside input can hold absurd dates; no real history needs more than 400 years of days.
    if last - first > 146_097 {
        return Vec::new();
    }
    let (mut out, mut previous, mut at) = (Vec::new(), starting_balance_micros, 0);
    for day in first..=last {
        if matches!(weekday(day), 0 | 6) {
            continue;
        }
        let mut close = previous;
        if at < closes.len() && closes[at].0 == day {
            close = closes[at].1;
            at += 1;
        }
        // Once equity is gone there is no base for a return.
        if previous <= 0 {
            break;
        }
        out.push((close as f64 - previous as f64) / previous as f64);
        previous = close;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    fn pts(xs: &[(Ms, i64)]) -> Vec<EquityPoint> {
        xs.iter().map(|&(t, e)| EquityPoint { t, equity_micros: e, drawdown_micros: 0 }).collect()
    }

    #[test]
    fn equity_starts_at_the_balance_and_sorts_by_exit() {
        let ts = [trade(2 * HOUR, 3 * HOUR, -50, None), trade(0, HOUR, 100, None)];
        let e = equity_from_trades(&ts, 1_000);
        assert_eq!(e.iter().map(|p| p.equity_micros).collect::<Vec<_>>(), [1_000, 1_100, 1_050]);
        assert_eq!(e[2].drawdown_micros, 50);
        assert_eq!(e[0].t, 0);
        assert!(equity_from_trades(&[], 1_000).is_empty());
    }

    #[test]
    fn thinning_keeps_ends_and_extremes() {
        let mut r = Rng::new(4);
        let mut p: Vec<EquityPoint> = pts(&(0..5_000).map(|i| (i, r.below(1_000) as i64)).collect::<Vec<_>>());
        p[1_234].equity_micros = 99_999;
        p[4_321].equity_micros = -99_999;
        for max in [4, 5, 50, 501] {
            let t = thin(&p, max);
            assert!(t.len() <= max);
            assert_eq!((t[0].t, t[t.len() - 1].t), (0, 4_999));
            assert!(t.iter().any(|x| x.equity_micros == 99_999) && t.iter().any(|x| x.equity_micros == -99_999), "{max}");
            assert!(t.windows(2).all(|w| w[0].t < w[1].t));
        }
        assert_eq!(thin(&p, 0).len(), 0);
        assert_eq!(thin(&p, 1).len(), 1);
        assert_eq!(thin(&p[..3], 10).len(), 3);
        assert!(thin(&[], 10).is_empty());
    }

    #[test]
    fn drawdown_by_hand() {
        // Peak 1200 falls to 900 (300, 25 percent). Below the peak from t=20 to t=40 out of 40.
        let (dd, pct, under) = drawdown(&pts(&[(0, 1_000), (10, 1_200), (20, 900), (30, 1_100), (40, 1_300)]), 1_000);
        assert_eq!(dd, 300);
        assert!((pct - 25.0).abs() < 1e-12);
        assert!((under.unwrap() - 50.0).abs() < 1e-12);
        // Falling straight away counts from the starting balance.
        assert_eq!(drawdown(&pts(&[(0, 800)]), 1_000), (200, 20.0, None));
        assert_eq!(drawdown(&[], 1_000), (0, 0.0, None));
    }

    #[test]
    fn daily_returns_include_flat_days_and_skip_weekends() {
        // Monday 2 March 2026 to Monday 9 March, across the start of daylight saving: six trading dates.
        let p = pts(&[(utc(2026, 3, 2, 15, 0), 1_100), (utc(2026, 3, 9, 15, 0), 1_210)]);
        let r = daily_returns(&p, 1_000);
        assert_eq!(r.len(), 6);
        assert!((r[0] - 0.1).abs() < 1e-12 && (r[5] - 0.1).abs() < 1e-12);
        assert!(r[1..5].iter().all(|x| *x == 0.0));
        // Friday 17:00 New York exactly is Friday, not a sixth day.
        assert_eq!(daily_returns(&pts(&[(utc(2026, 3, 6, 22, 0), 1_100)]), 1_000).len(), 1);
        assert!(daily_returns(&p, 0).is_empty());
        assert!(daily_returns(&[], 1_000).is_empty());
    }
}
