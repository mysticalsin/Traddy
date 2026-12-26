//! The headline numbers. Definitions are on each step so that a reader can recompute them by hand.
use crate::bootstrap::{block_length, mean_ci};
use crate::equity::{daily_returns, drawdown, equity_from_trades};
use traddy_domain::*;

/// Fewer daily returns than this (about a month) make an annualised ratio meaningless.
const MIN_DAYS: usize = 20;
const YEAR_DAYS: f64 = 252.0;

/// What `perf` needs besides the trades.
#[derive(Debug, Clone, Default)]
pub struct PerfInput {
    pub starting_balance_micros: i64,
    /// Marked-to-market equity when available. Empty rebuilds it from closed trades and says so.
    pub equity: Vec<EquityPoint>,
    pub bars_total: Option<u32>,
    pub bars_in_position: Option<u32>,
    pub entry_orders: Option<u32>,
    pub filled_entries: Option<u32>,
    pub seed: u64,
}

fn mean(sum: i64, n: usize) -> Option<i64> {
    (n > 0).then(|| (sum as f64 / n as f64).round() as i64)
}

fn share(part: Option<u32>, whole: Option<u32>) -> Option<f64> {
    match (part, whole) {
        (Some(p), Some(w)) if w > 0 => Some(p as f64 / w as f64 * 100.0),
        _ => None,
    }
}

/// Mean daily return over its sample deviation, and over the downside deviation (root mean square of the
/// negative returns, taken over all days), both times the square root of 252. Empty without variation.
fn ratios(returns: &[f64]) -> (Option<f64>, Option<f64>) {
    if returns.len() < MIN_DAYS {
        return (None, None);
    }
    let n = returns.len() as f64;
    let m = returns.iter().sum::<f64>() / n;
    let sd = (returns.iter().map(|r| (r - m).powi(2)).sum::<f64>() / (n - 1.0)).sqrt();
    let down = (returns.iter().map(|r| r.min(0.0).powi(2)).sum::<f64>() / n).sqrt();
    let ratio = |d: f64| (d > 1e-12).then(|| m / d * YEAR_DAYS.sqrt()).filter(|x| x.is_finite());
    (ratio(sd), ratio(down))
}

/// Summarises trades.
///
/// * profit factor: net profit of the winners divided by net loss of the losers;
/// * expectancy: average net profit per trade, and average R with a block-bootstrap interval;
/// * tail loss: average net result of the worst 5 percent of trades, at least one trade;
/// * streaks follow exit time;
/// * costs: gross minus net, which is commission. Spread and slippage are already in the fill prices.
pub fn perf(trades: &[Trade], input: &PerfInput) -> PerfStats {
    let n = trades.len();
    let mut order: Vec<&Trade> = trades.iter().collect();
    order.sort_by_key(|t| t.exit_at);
    let (mut wins, mut losses, mut won, mut lost, mut gross) = (0usize, 0usize, 0i64, 0i64, 0i64);
    let (mut win_run, mut loss_run, mut best_run, mut worst_run) = (0u32, 0u32, 0u32, 0u32);
    let mut held = 0i128;
    for t in &order {
        gross = gross.saturating_add(t.gross_micros);
        held += (t.exit_at as i128 - t.entry_at as i128).max(0);
        match t.net_micros.signum() {
            1 => {
                wins += 1;
                won = won.saturating_add(t.net_micros);
                (win_run, loss_run) = (win_run + 1, 0);
            }
            -1 => {
                losses += 1;
                lost = lost.saturating_add(t.net_micros);
                (win_run, loss_run) = (0, loss_run + 1);
            }
            _ => (win_run, loss_run) = (0, 0),
        }
        best_run = best_run.max(win_run);
        worst_run = worst_run.max(loss_run);
    }
    let net = won.saturating_add(lost);
    let rs: Vec<f64> = order.iter().filter_map(|t| t.r).filter(|r| r.is_finite()).collect();

    let mut worst: Vec<i64> = order.iter().map(|t| t.net_micros).collect();
    worst.sort_unstable();
    let tail = &worst[..n.div_ceil(20)];
    let tail_sum = tail.iter().fold(0i64, |a, x| a.saturating_add(*x));

    let marked = !input.equity.is_empty();
    let rebuilt;
    let equity = if marked {
        &input.equity
    } else {
        rebuilt = equity_from_trades(trades, input.starting_balance_micros);
        &rebuilt
    };
    let (max_drawdown_micros, max_drawdown_pct, underwater_pct) = drawdown(equity, input.starting_balance_micros);
    let returns = daily_returns(equity, input.starting_balance_micros);
    let (sharpe, sortino) = ratios(&returns);

    let mut assumptions = vec![
        if marked {
            "Drawdown is measured on equity marked at bar closes, open positions included.".to_string()
        } else {
            "Drawdown is measured on closed trades only, so falls while a trade was open are not seen.".to_string()
        },
        "Costs are commissions. Spread and slippage are already inside the fill prices.".into(),
    ];
    if input.starting_balance_micros <= 0 {
        assumptions.push("No starting balance is known, so ratios and percentages of equity are not reliable or left empty.".into());
    } else if returns.len() < MIN_DAYS {
        assumptions.push(format!("Sharpe and Sortino need at least {MIN_DAYS} trading days; there are {}.", returns.len()));
    } else {
        assumptions.push(format!(
            "Sharpe and Sortino use {} daily returns, Monday to Friday, days without trades included, zero risk-free rate, annualised by the square root of 252.",
            returns.len()
        ));
    }
    if n > 0 && losses == 0 {
        assumptions.push("There are no losing trades, so the profit factor is undefined.".into());
    }
    if rs.len() < n {
        assumptions.push(format!("{} of {n} trades have no planned risk and are left out of R figures.", n - rs.len()));
    }

    PerfStats {
        n: n as u32,
        wins: wins as u32,
        losses: losses as u32,
        win_rate_pct: (n > 0).then_some(wins as f64 / n as f64 * 100.0),
        net_micros: net,
        gross_micros: gross,
        costs_micros: gross.saturating_sub(net),
        avg_win_micros: mean(won, wins),
        avg_loss_micros: mean(lost, losses),
        profit_factor: (losses > 0).then_some(won as f64 / -(lost as f64)),
        expectancy_micros: mean(net, n),
        expectancy_r: mean_ci(&rs, block_length(rs.len()), input.seed),
        max_drawdown_micros,
        max_drawdown_pct,
        underwater_pct,
        sharpe,
        sortino,
        tail_loss_micros: mean(tail_sum, tail.len()),
        max_consecutive_losses: worst_run,
        max_consecutive_wins: best_run,
        avg_hold_ms: (n > 0).then(|| (held / n as i128) as i64),
        exposure_pct: share(input.bars_in_position, input.bars_total),
        fill_rate_pct: share(input.filled_entries, input.entry_orders),
        assumptions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    fn input(balance: i64) -> PerfInput {
        PerfInput { starting_balance_micros: balance, seed: 1, ..Default::default() }
    }

    #[test]
    fn five_trades_by_hand() {
        let nets = [100, -50, 200, -100, 0];
        let mut ts: Vec<Trade> = nets.iter().enumerate().map(|(i, x)| trade(i as i64 * HOUR, (i as i64 + 1) * HOUR, *x, Some(*x as f64 / 100.0))).collect();
        for t in &mut ts {
            t.commission_micros = 10;
            t.gross_micros = t.net_micros + 10;
        }
        ts.reverse(); // order of the input must not matter
        let p = perf(&ts, &PerfInput { bars_total: Some(200), bars_in_position: Some(50), entry_orders: Some(8), filled_entries: Some(6), ..input(1_000) });
        assert_eq!((p.n, p.wins, p.losses, p.net_micros, p.gross_micros, p.costs_micros), (5, 2, 2, 150, 200, 50));
        assert_eq!(p.win_rate_pct, Some(40.0));
        assert_eq!((p.avg_win_micros, p.avg_loss_micros, p.expectancy_micros), (Some(150), Some(-75), Some(30)));
        assert_eq!(p.profit_factor, Some(2.0));
        assert!((p.expectancy_r.unwrap().value - 0.3).abs() < 1e-12);
        // 1000, 1100, 1050, 1250, 1150, 1150: worst fall 100 from 1250, which is 8 percent.
        assert_eq!(p.max_drawdown_micros, 100);
        assert!((p.max_drawdown_pct - 8.0).abs() < 1e-12);
        // Five hours in all; under the peak from hour 2 to 3 and 4 to 5.
        assert!((p.underwater_pct.unwrap() - 40.0).abs() < 1e-12);
        assert_eq!(p.tail_loss_micros, Some(-100));
        assert_eq!((p.max_consecutive_losses, p.max_consecutive_wins), (1, 1));
        assert_eq!((p.avg_hold_ms, p.exposure_pct, p.fill_rate_pct), (Some(HOUR), Some(25.0), Some(75.0)));
        assert!(p.sharpe.is_none());
        assert!(p.assumptions.iter().any(|a| a.contains("closed trades only")));
    }

    #[test]
    fn marked_equity_wins_over_closed_trades() {
        let ts = [trade(0, 2 * HOUR, 100, Some(1.0))];
        let at = |t, e| EquityPoint { t, equity_micros: e, drawdown_micros: 0 };
        let p = perf(&ts, &PerfInput { equity: vec![at(0, 1_000), at(HOUR, 700), at(2 * HOUR, 1_100)], ..input(1_000) });
        assert_eq!((p.max_drawdown_micros, p.max_drawdown_pct), (300, 30.0));
        assert_eq!(p.profit_factor, None);
        assert_eq!(perf(&ts, &input(1_000)).max_drawdown_micros, 0);
    }

    #[test]
    fn sharpe_and_sortino_by_hand() {
        // 20 weekdays from Monday 1 June 2026 with returns alternating +2 and -1 percent.
        let mut e = 1_000_000_000.0f64;
        let (mut points, mut day, mut i) = (vec![], 0, 0);
        while i < 20 {
            let t = utc(2026, 6, 1, 15, 0) + day * DAY;
            day += 1;
            if matches!(weekday(t.div_euclid(DAY)), 0 | 6) {
                continue;
            }
            e *= if i % 2 == 0 { 1.02 } else { 0.99 };
            i += 1;
            points.push(EquityPoint { t, equity_micros: e.round() as i64, drawdown_micros: 0 });
        }
        let short = PerfInput { equity: points[..19].to_vec(), ..input(1_000_000_000) };
        let p = perf(&[], &PerfInput { equity: points, ..input(1_000_000_000) });
        // Mean 0.005; sample deviation 0.015 * sqrt(20/19); downside sqrt(0.0001 / 2).
        let root = 252f64.sqrt();
        assert!((p.sharpe.unwrap() - 0.005 / (0.015 * (20.0f64 / 19.0).sqrt()) * root).abs() < 1e-3);
        assert!((p.sortino.unwrap() - 0.005 / 0.00005f64.sqrt() * root).abs() < 1e-3);
        assert!(perf(&[], &short).sharpe.is_none(), "19 days are not enough");
    }

    #[test]
    fn flat_days_lower_the_ratio() {
        let p = |gap: i64| {
            let ts: Vec<Trade> = (0..30).map(|i| trade(i * gap * 7 * DAY, i * gap * 7 * DAY + 20 * HOUR, if i % 3 == 0 { -100 } else { 100 }, None)).collect();
            perf(&ts, &input(100_000)).sharpe.unwrap()
        };
        assert!(p(1) > 1.2 * p(4));
    }

    #[test]
    fn empty_single_and_extreme_inputs() {
        let p = perf(&[], &PerfInput::default());
        assert_eq!((p.n, p.net_micros, p.max_drawdown_micros), (0, 0, 0));
        assert!(p.win_rate_pct.is_none() && p.expectancy_r.is_none() && p.tail_loss_micros.is_none() && p.profit_factor.is_none());
        let one = perf(&[trade(0, 1, -5, Some(-1.0))], &input(100));
        assert_eq!((one.profit_factor, one.max_consecutive_losses, one.tail_loss_micros), (Some(0.0), 1, Some(-5)));
        let wild = [trade(0, 1, i64::MAX, Some(f64::INFINITY)), trade(1, 2, i64::MAX, Some(f64::NAN)), trade(5, 2, i64::MIN + 1, None)];
        let p = perf(&wild, &input(i64::MAX));
        assert!(p.expectancy_r.is_none() && p.max_drawdown_pct.is_finite());
        assert!(serde_json::to_string(&p).is_ok());
    }

    #[test]
    fn tail_is_the_worst_twentieth() {
        let ts: Vec<Trade> = (0..40).map(|i| trade(i, i + 1, -i, None)).collect();
        assert_eq!(perf(&ts, &input(1_000_000)).tail_loss_micros, Some(-39)); // -39 and -38 average -38.5
        assert_eq!(perf(&ts, &input(1_000_000)).max_consecutive_losses, 39);
    }
}
