//! Single runs: the raw one and the quick look for the strategy editor.
use crate::lane::{Lane, LaneConfig};
use crate::pass::drive;
use crate::plan::check_run;
use crate::report::{lane_warnings, stats_of};
use crate::waves::Watcher;
use crate::{RunContext, RunOutput};
use traddy_domain::*;
use traddy_stats::thin;

/// One strategy over one range, with everything the caller may want to look at afterwards.
pub fn detailed(ctx: &RunContext, spec: &StrategySpec, costs: &BrokerConfig, balance_micros: i64, from: Ms, to: Ms) -> ApiResult<Lane> {
    check_run(ctx, spec, costs, balance_micros)?;
    if to <= from {
        return Err(ApiError::invalid("The range ends before it begins.").hint("Choose an end after the start."));
    }
    let cfg = LaneConfig { from, to, costs: costs.clone(), balance_micros, spread_factor: 1, enrich: true };
    let mut lanes = [Lane::strategy(ctx, spec, cfg)?];
    let mut watcher = Watcher::new(vec![(from, to)], ctx.instrument.tick_size);
    drive(ctx, &mut lanes, Some(&mut watcher));
    let [mut lane] = lanes;
    if lane.out.bars == 0 {
        return Err(ApiError::invalid("There are no bars in the chosen range.").hint("Choose dates the dataset covers."));
    }
    lane.out.rejected = watcher.rejected;
    Ok(lane)
}

/// Runs a strategy over `from..to` (bar open times). Bars before `from` warm the indicators up but cannot trade.
pub fn run(ctx: &RunContext, spec: &StrategySpec, costs: &BrokerConfig, balance_micros: i64, from: Ms, to: Ms) -> ApiResult<RunOutput> {
    detailed(ctx, spec, costs, balance_micros, from, to).map(|l| l.out)
}

/// One pass over the whole dataset for the strategy editor. At most 2,000 trades and 1,000 equity points are
/// returned; the statistics always cover everything.
pub fn quick(ctx: &RunContext, spec: &StrategySpec, costs: &BrokerConfig, balance_micros: i64) -> ApiResult<QuickResult> {
    let from = ctx.dataset.bars.first().map_or(0, |b| b.t);
    let to = ctx.dataset.bars.last().map_or(1, |b| b.t + ctx.dataset.meta.base_tf.ms());
    let lane = detailed(ctx, spec, costs, balance_micros, from, to)?;
    let stats = stats_of(&lane.out, balance_micros, costs.seed);
    let mut warnings = lane_warnings(ctx, &[&lane]);
    warnings.push("A quick run sees all of the data at once, so it is never evidence. Plan an experiment for that.".into());
    let mut trades = lane.out.trades;
    if trades.len() > 2_000 {
        warnings.push(format!("The list shows the first 2,000 of {} trades. The statistics cover all of them.", trades.len()));
        trades.truncate(2_000);
    }
    Ok(QuickResult { stats, trades, equity: thin(&lane.out.equity, 1_000), signals: lane.out.signals, bars: lane.out.bars, warnings })
}
