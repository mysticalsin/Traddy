//! Feeds bars once through one signal engine and every lane.
use crate::RunContext;
use crate::lane::Lane;
use crate::waves::Watcher;
use traddy_domain::*;
use traddy_signals::SignalEngine;

/// Longest stretch of history a rule looks back on, in milliseconds of open market.
fn lookback(rule: &Rule) -> Ms {
    let span = |tf: Tf, n: u32| tf.ms().saturating_mul(n.max(1) as i64);
    match &rule.when {
        Condition::All { rules } | Condition::Any { rules } => rules.iter().map(lookback).max().unwrap_or(0),
        Condition::Not { rule } => lookback(rule),
        Condition::MaSide { tf, length, .. } | Condition::Rsi { tf, length, .. } | Condition::Channel { tf, length } | Condition::Efficiency { tf, length, .. } => span(*tf, *length),
        Condition::MaCross { tf, fast, slow, .. } => span(*tf, *fast.max(slow)),
        _ => 0,
    }
}

/// History fed before a range so that averages have settled: three times the longest lookback (after which an
/// exponential average has forgotten 99.7 percent of its start), stretched for nights and weekends, and at least
/// 30 days because the volatility rank compares with the last 20 trading days.
fn warm_up(spec: &StrategySpec) -> Ms {
    lookback(&spec.entry_when).saturating_mul(9).div_euclid(2).clamp(30 * DAY, 2_000 * DAY)
}

/// Runs all lanes over the bars they need. Returns the number of bars processed.
pub fn drive(ctx: &RunContext, lanes: &mut [Lane], mut watcher: Option<&mut Watcher>) -> u32 {
    let (Some(from), Some(to)) = (lanes.iter().map(|l| l.cfg.from).min(), lanes.iter().map(|l| l.cfg.to).max()) else { return 0 };
    let warm = lanes.iter().map(|l| warm_up(l.spec())).max().unwrap_or(0);
    let bars = &ctx.dataset.bars;
    let start = bars.partition_point(|b| b.t < from.saturating_sub(warm));
    let end = bars.partition_point(|b| b.t < to).max(start);
    let mut engine = SignalEngine::new(&ctx.instrument, ctx.dataset.meta.base_tf, ctx.signals.clone());
    for i in start..end {
        let bar = &bars[i];
        let transitions = engine.on_bar(bar);
        if let Some(w) = watcher.as_deref_mut() {
            w.watch(i, bar, &engine, &transitions);
        }
        let next = bars[..end].get(i + 1).map(|b| b.t);
        for lane in lanes.iter_mut() {
            lane.step(bar, next, &engine, ctx);
        }
    }
    (end - start) as u32
}
