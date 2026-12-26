//! The one look at data nobody has seen.
use crate::job::same_data;
use crate::record::{refresh_gate, result_hash};
use crate::report::stats_of;
use crate::run::detailed;
use crate::{RunContext, RunOutput};
use traddy_domain::*;

/// The strategy as written, on the holdout range.
pub fn run_holdout(ctx: &RunContext, e: &Experiment) -> ApiResult<(RunOutput, PerfStats)> {
    let parts = same_data(ctx, e)?;
    let c = &e.config;
    let out = detailed(ctx, &c.strategy, &c.costs, c.starting_balance_micros, parts.holdout.0, parts.holdout.1)?.out;
    let stats = stats_of(&out, c.starting_balance_micros, c.seed);
    Ok((out, stats))
}

/// Adds the holdout to the report. Shared with `reproduce`, so both build exactly the same record.
pub fn attach(e: &mut Experiment, out: RunOutput, stats: PerfStats) {
    if let Some(r) = &mut e.report {
        r.segments.push(SegmentResult { name: "holdout".into(), from: e.holdout.from, to: e.holdout.to, stats: stats.clone() });
        let room = 5_000usize.saturating_sub(r.trades.len());
        r.trades.extend(out.trades.into_iter().take(room).map(|mut t| {
            t.id = format!("holdout-{}", t.id);
            t
        }));
    }
    e.holdout.result = Some(stats);
    e.result_hash = Some(result_hash(e));
}

/// Runs the holdout once and records that it was opened.
pub fn open_holdout(ctx: &RunContext, experiment: &mut Experiment, now: Ms) -> ApiResult<()> {
    if !experiment.holdout.sealed {
        return Err(ApiError::refused("This holdout has already been opened. A second look would not be a test any more.")
            .hint("Use data from a later period for the next test."));
    }
    if experiment.status != JobStatus::Done {
        return Err(ApiError::refused("The experiment has to finish before its holdout can be opened.").hint("Run it to the end first."));
    }
    let (out, stats) = run_holdout(ctx, experiment)?;
    experiment.holdout.sealed = false;
    experiment.holdout.opened_at = Some(now);
    experiment.holdout.times_opened = experiment.holdout.times_opened.saturating_add(1);
    attach(experiment, out, stats);
    // An earlier proof covered a record without the holdout.
    experiment.reproduction = None;
    refresh_gate(experiment);
    Ok(())
}
