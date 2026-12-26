//! Trying many settings, and paying for it in the significance of the winner.
use crate::RunOutput;
use crate::report::rs;
use crate::significance::{deflated_sharpe, max_statistic_p, normal_cdf, sharpe, sidak};
use std::collections::BTreeMap;
use traddy_domain::*;
use traddy_strategy::with_number;

/// A combination with fewer training trades than this can never be chosen.
pub const MIN_TRADES: u32 = 20;

/// Every combination, last axis fastest.
pub fn combinations(axes: &[SweepAxis]) -> Vec<Vec<f64>> {
    let mut out = vec![Vec::new()];
    for a in axes {
        out = out.iter().flat_map(|c: &Vec<f64>| a.values.iter().map(move |v| [c.as_slice(), &[*v]].concat())).collect();
    }
    out
}

pub fn spec_for(base: &StrategySpec, axes: &[SweepAxis], values: &[f64]) -> Result<StrategySpec, String> {
    let mut spec = base.clone();
    for (a, v) in axes.iter().zip(values) {
        spec = with_number(&spec, &a.path, *v)?;
    }
    Ok(spec)
}

/// Training result of one combination.
pub struct Tried {
    pub cell: SweepCell,
    rs: Vec<f64>,
    /// R earned per trading day, by day.
    days: BTreeMap<Ms, f64>,
}

impl Tried {
    pub fn new(values: Vec<f64>, out: &RunOutput, stats: &PerfStats) -> Self {
        let mut days = BTreeMap::new();
        for t in &out.trades {
            if let Some(r) = t.r.filter(|r| r.is_finite()) {
                *days.entry(trading_day_start(t.exit_at)).or_insert(0.0) += r;
            }
        }
        Self {
            cell: SweepCell {
                values,
                n: stats.n,
                net_micros: stats.net_micros,
                expectancy_r: stats.expectancy_r.as_ref().map(|e| e.value),
                profit_factor: stats.profit_factor,
                max_drawdown_pct: stats.max_drawdown_pct,
                validation_r: None,
                validation_n: None,
            },
            rs: rs(&out.trades),
            days,
        }
    }
}

/// Indices of eligible cells, best training expectancy first. Ties go to more trades, then to the earlier cell.
pub fn ranking(cells: &[&SweepCell]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..cells.len()).filter(|i| cells[*i].n >= MIN_TRADES && cells[*i].expectancy_r.is_some()).collect();
    let key = |i: usize| cells[i].expectancy_r.unwrap_or(f64::MIN);
    order.sort_by(|a, b| key(*b).total_cmp(&key(*a)).then(cells[*b].n.cmp(&cells[*a].n)).then(a.cmp(b)));
    order
}

/// Share of cells one step away on the grid (diagonals included) that made money. A lone peak is luck.
fn neighbour_support(axes: &[SweepAxis], cells: &[Tried], best: usize) -> Option<f64> {
    let place = |mut i: usize| {
        let mut p = vec![0i64; axes.len()];
        for (k, a) in axes.iter().enumerate().rev() {
            // Values may be listed in any order; steps are between neighbouring VALUES.
            let v = a.values[i % a.values.len()];
            p[k] = a.values.iter().filter(|x| **x < v).count() as i64;
            i /= a.values.len();
        }
        p
    };
    let centre = place(best);
    let near: Vec<&Tried> = cells
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != best && place(*i).iter().zip(&centre).all(|(a, b)| (a - b).abs() <= 1))
        .map(|(_, c)| c)
        .collect();
    (!near.is_empty()).then(|| near.iter().filter(|c| c.cell.net_micros > 0).count() as f64 / near.len() as f64 * 100.0)
}

pub fn summarise(axes: &[SweepAxis], tried: Vec<Tried>, prior_trials: u32, seed: u64) -> SweepResult {
    let trials = prior_trials.saturating_add(tried.len() as u32);
    let order = ranking(&tried.iter().map(|t| &t.cell).collect::<Vec<_>>());
    let best = order.first().copied();
    let (mut adjusted_p, mut deflated, mut support) = (None, None, None);
    let mut note = format!(
        "No combination reached {MIN_TRADES} training trades, so none was chosen. More history or looser rules are needed."
    );
    if let Some(b) = best {
        let mut dates: Vec<Ms> = tried.iter().flat_map(|t| t.days.keys().copied()).collect();
        dates.sort_unstable();
        dates.dedup();
        let columns: Vec<Vec<f64>> =
            order.iter().map(|i| dates.iter().map(|d| tried[*i].days.get(d).copied().unwrap_or(0.0)).collect()).collect();
        // Earlier trials left no daily results here, so they are charged as independent tries (Sidak).
        let factor = trials as f64 / tried.len() as f64;
        adjusted_p = max_statistic_p(&columns, 0, seed).map(|p| sidak(p, factor));
        let mut method = format!("a max-statistic block bootstrap over daily R of {} combinations", order.len());
        if prior_trials > 0 {
            method += &format!(", raised by Sidak for {prior_trials} earlier trials");
        }
        if adjusted_p.is_none() {
            // Treating every try as independent overstates the search, which is the safe direction.
            let rs = &tried[b].rs;
            adjusted_p = sharpe(rs).map(|s| sidak(1.0 - normal_cdf(s * (rs.len() as f64).sqrt()), trials as f64));
            method = format!("Sidak on {trials} tries, because there are too few trading days for a bootstrap");
        }
        let sharpes: Vec<f64> = order.iter().filter_map(|i| sharpe(&tried[*i].rs)).collect();
        deflated = deflated_sharpe(&tried[b].rs, &sharpes, trials);
        support = neighbour_support(axes, &tried, b);
        note = format!(
            "Chosen on training data only, by average R with at least {MIN_TRADES} trades. The adjusted p comes from {method}. The deflated Sharpe is a probability from 0 to 1 that the edge is more than luck."
        );
    }
    SweepResult {
        axes: axes.to_vec(),
        best: best.map(|b| b as u32),
        trials,
        adjusted_p,
        deflated_sharpe: deflated,
        neighbour_support_pct: support,
        note,
        cells: tried.into_iter().map(|t| t.cell).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis(values: &[f64]) -> SweepAxis {
        SweepAxis { path: "p".into(), label: "p".into(), values: values.to_vec() }
    }
    fn tried(n: u32, e: f64, net: i64) -> Tried {
        let cell = SweepCell { values: vec![], n, net_micros: net, expectancy_r: Some(e), profit_factor: None, max_drawdown_pct: 0.0, validation_r: None, validation_n: None };
        Tried { cell, rs: vec![], days: BTreeMap::new() }
    }

    #[test]
    fn few_trades_never_win() {
        let cells = [tried(19, 9.0, 1), tried(20, 0.1, 1), tried(50, 0.1, 1), tried(30, -1.0, -1)];
        assert_eq!(ranking(&cells.iter().map(|t| &t.cell).collect::<Vec<_>>()), [2, 1, 3]);
        let r = summarise(&[axis(&[1.0])], vec![tried(19, 9.0, 1)], 3, 1);
        assert_eq!((r.best, r.trials, r.adjusted_p), (None, 4, None));
    }

    #[test]
    fn neighbours_follow_values_not_list_order() {
        // Two axes, 3 x 3, first axis listed out of order. The best cell is the middle value of both.
        let axes = [axis(&[3.0, 1.0, 2.0]), axis(&[1.0, 2.0, 3.0])];
        assert_eq!(combinations(&axes)[7], [2.0, 2.0]);
        let cells: Vec<Tried> = (0..9).map(|i| tried(30, 0.0, if i < 4 || i == 7 { 1 } else { -1 })).collect();
        assert_eq!(neighbour_support(&axes, &cells, 7), Some(50.0));
        // From value 3 of the first axis only values 3 and 2 are near: cells 0 to 2 and 6 to 8.
        let s = neighbour_support(&axes, &cells, 1).unwrap();
        assert!((s - 60.0).abs() < 1e-9, "{s}");
        assert_eq!(neighbour_support(&[axis(&[1.0])], &cells[..1], 0), None);
    }
}
