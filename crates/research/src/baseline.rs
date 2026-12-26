//! Simple alternatives the strategy has to beat.
use crate::RunOutput;
use crate::lane::Lane;
use crate::report::{rs, stats_of};
use crate::significance::difference;
use traddy_domain::*;

pub const RANDOM: &str = "Random entries";
pub const RANDOM_SEEDS: u64 = 20;

/// Chance of a random entry per strategy bar while flat that gives the strategy's own trade frequency.
pub fn frequency(base: &[Lane]) -> f64 {
    let closes: u32 = base.iter().map(|l| l.flat_closes).sum();
    let entries: u32 = base.iter().map(|l| l.out.filled_entries).sum();
    if closes == 0 { 0.0 } else { (entries as f64 / closes as f64).min(1.0) }
}

/// Averages runs with different seeds. Counts and money are per run; the average R and its interval pool all
/// runs, because one run's interval would mostly show the noise of that seed.
pub fn average_random(runs: &[RunOutput], base: &RunOutput, balance_micros: i64, seed: u64) -> VariantResult {
    let each: Vec<PerfStats> = runs.iter().map(|r| stats_of(r, balance_micros, seed)).collect();
    let k = each.len().max(1) as f64;
    let mean = |f: &dyn Fn(&PerfStats) -> f64| each.iter().map(f).sum::<f64>() / k;
    let some = |f: &dyn Fn(&PerfStats) -> Option<f64>| {
        let v: Vec<f64> = each.iter().filter_map(f).collect();
        (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
    };
    let trades: Vec<Trade> = runs.iter().flat_map(|r| r.trades.iter().cloned()).collect();
    // Pooled first for every per-trade figure, then per-run averages for totals.
    let pooled = RunOutput { trades, ..Default::default() };
    let mut stats = stats_of(&pooled, balance_micros, seed);
    stats.n = mean(&|s| s.n as f64).round() as u32;
    stats.wins = mean(&|s| s.wins as f64).round() as u32;
    stats.losses = mean(&|s| s.losses as f64).round() as u32;
    stats.net_micros = mean(&|s| s.net_micros as f64).round() as i64;
    stats.gross_micros = mean(&|s| s.gross_micros as f64).round() as i64;
    stats.costs_micros = stats.gross_micros - stats.net_micros;
    stats.max_drawdown_micros = mean(&|s| s.max_drawdown_micros as f64).round() as i64;
    stats.max_drawdown_pct = mean(&|s| s.max_drawdown_pct);
    stats.max_consecutive_losses = mean(&|s| s.max_consecutive_losses as f64).round() as u32;
    stats.max_consecutive_wins = mean(&|s| s.max_consecutive_wins as f64).round() as u32;
    stats.underwater_pct = some(&|s| s.underwater_pct);
    stats.sharpe = some(&|s| s.sharpe);
    stats.sortino = some(&|s| s.sortino);
    stats.exposure_pct = some(&|s| s.exposure_pct);
    stats.fill_rate_pct = some(&|s| s.fill_rate_pct);
    // The pooled trades never formed one equity curve; the runs did.
    if let Some(first) = each.first() {
        stats.assumptions = first.assumptions.clone();
    }
    stats.assumptions.push(format!("Totals are averages of {} runs; averages per trade use all their trades.", each.len()));
    VariantResult {
        name: RANDOM.into(),
        detail: format!("Coin-flip entries as often as the strategy, with its own stop and target distances and management. Average of {} seeds.", each.len()),
        delta_r: difference(&rs(&pooled.trades), &rs(&base.trades), seed),
        stats,
    }
}
