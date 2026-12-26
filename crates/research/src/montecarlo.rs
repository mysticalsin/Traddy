//! What else could have happened with these trades in another order?
use traddy_domain::*;

/// Trade numbers kept for the fan chart. Longer histories are sampled evenly.
const POINTS: usize = 500;

/// Redraws the trades in blocks with replacement and follows equity. Results are added as fixed amounts, so sizes
/// are not recomputed. The first point is the starting balance.
pub fn monte_carlo(trades: &[Trade], start_micros: i64, config: &MonteCarloConfig, seed: u64) -> Option<MonteCarloResult> {
    let n = trades.len();
    if n < 2 || start_micros <= 0 || config.runs == 0 {
        return None;
    }
    let (runs, block) = (config.runs as usize, (config.block as usize).clamp(1, n));
    let marks = n.min(POINTS);
    let mut paths = vec![Vec::with_capacity(runs); marks + 1];
    let (mut falls, mut lost) = (Vec::with_capacity(runs), 0u32);
    let mut rng = Rng::new(seed);
    for _ in 0..runs {
        let (mut equity, mut peak, mut worst) = (start_micros, start_micros, 0.0f64);
        paths[0].push(equity);
        let (mut at, mut left, mut mark) = (0, 0, 1);
        for i in 1..=n {
            if left == 0 {
                (at, left) = (rng.below(n as u64) as usize, block);
            }
            equity = equity.saturating_add(trades[at].net_micros);
            (at, left) = ((at + 1) % n, left - 1);
            peak = peak.max(equity);
            worst = worst.max((peak as f64 - equity as f64) / peak as f64 * 100.0);
            if i == mark * n / marks {
                paths[mark].push(equity);
                mark += 1;
            }
        }
        lost += u32::from(equity < start_micros);
        falls.push(worst);
    }
    falls.sort_by(f64::total_cmp);
    paths.iter_mut().for_each(|p| p.sort_unstable());
    let rank = |q: f64| ((q * runs as f64) as usize).min(runs - 1);
    let curve = |q: f64| paths.iter().map(|p| p[rank(q)]).collect();
    Some(MonteCarloResult {
        runs: config.runs,
        block: block as u32,
        p5: curve(0.05),
        p50: curve(0.5),
        p95: curve(0.95),
        loss_probability_pct: lost as f64 / runs as f64 * 100.0,
        drawdown_p50_pct: falls[rank(0.5)],
        drawdown_p95_pct: falls[rank(0.95)],
    })
}
