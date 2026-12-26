//! Checks an experiment before any of it runs.
use crate::job::task_count;
use crate::layout::layout;
use crate::sweep::{combinations, spec_for};
use crate::{RunContext, gate};
use crate::record::setup_hash;
use traddy_domain::*;
use traddy_strategy::{StrategyRunner, seal, validate};

pub const MAX_CELLS: usize = 400;

fn bad<T>(message: impl Into<String>, hint: &str) -> ApiResult<T> {
    Err(ApiError::invalid(message).hint(hint))
}

/// Refuses data, costs or a strategy that cannot give a meaningful run.
pub fn check_run(ctx: &RunContext, spec: &StrategySpec, costs: &BrokerConfig, balance_micros: i64) -> ApiResult<()> {
    if ctx.instrument.id != ctx.dataset.meta.instrument_id {
        return bad(
            format!("The data is for {} but the run is set to {}.", ctx.dataset.meta.instrument_id, ctx.instrument.id),
            "Choose the instrument the data belongs to.",
        );
    }
    if ctx.dataset.bars.is_empty() {
        return bad("The dataset has no bars.", "Import or generate data first.");
    }
    if balance_micros <= 0 {
        return bad("The starting balance must be above zero.", "Enter an account size.");
    }
    if !(spec.risk_pct.is_finite() && spec.risk_pct > 0.0 && spec.risk_pct <= 100.0) {
        return bad("Risk per trade must be above 0 and at most 100 percent.", "Try 0.5 percent.");
    }
    if costs.slippage_ticks < 0 || costs.spread_ticks.is_some_and(|s| s < 0) {
        return bad("Spread and slippage cannot be negative.", "Use 0 or more ticks.");
    }
    if !(costs.commission_factor.is_finite() && costs.commission_factor >= 0.0) {
        return bad("The commission factor must be 0 or more.", "Use 1 for the quoted commission.");
    }
    if costs.volume_share.is_some_and(|v| !(v > 0.0 && v <= 1.0)) {
        return bad("The volume share must be above 0 and at most 1.", "Leave it empty for no partial fills.");
    }
    if let Some(issue) = validate(spec).into_iter().find(|i| i.level == IssueLevel::Error) {
        return bad(format!("The strategy is not valid: {} ({})", issue.message, issue.at), "Fix it in the strategy editor and try again.");
    }
    StrategyRunner::new(spec.clone(), &ctx.instrument, ctx.dataset.meta.base_tf).map(|_| ())
}

fn check_config(ctx: &RunContext, c: &ExperimentConfig) -> ApiResult<()> {
    if c.dataset_id != ctx.dataset.meta.id {
        return bad("The experiment names a different dataset from the one that was loaded.", "Pick the dataset again.");
    }
    if ctx.dataset.quality.verdict == QualityVerdict::Rejected {
        return bad("This data failed its quality checks, so no conclusion could be drawn from it.", "Open the quality report and import better data.");
    }
    let s = &c.split;
    let parts = [s.train_pct, s.validation_pct, s.holdout_pct];
    if parts.iter().any(|p| !p.is_finite() || *p <= 0.0) {
        return bad("Training, validation and holdout must each have a share above zero.", "Try 60, 20 and 20.");
    }
    let sum: f64 = parts.iter().sum();
    if (sum - 100.0).abs() > 0.01 {
        return bad(format!("The shares add up to {sum:.2} percent instead of 100."), "Try 60, 20 and 20.");
    }
    if let Some(w) = &c.walk_forward {
        if !(2..=20).contains(&w.folds) {
            return bad("Walk-forward needs 2 to 20 folds.", "Try 5.");
        }
        if !(w.train_ratio.is_finite() && (0.5..=20.0).contains(&w.train_ratio)) {
            return bad("The training window must be 0.5 to 20 times the test window.", "Try 3.");
        }
    }
    if let Some(m) = &c.monte_carlo
        && (!(100..=5_000).contains(&m.runs) || !(1..=1_000).contains(&m.block))
    {
        return bad("Monte Carlo needs 100 to 5,000 runs and blocks of 1 to 1,000 trades.", "Try 1,000 runs with blocks of 5.");
    }
    if c.sweep.len() > 3 {
        return bad(format!("A sweep can vary at most 3 numbers; this one varies {}.", c.sweep.len()), "Remove an axis.");
    }
    for (i, axis) in c.sweep.iter().enumerate() {
        if axis.values.is_empty() || axis.values.iter().any(|v| !v.is_finite()) {
            return bad(format!("The sweep of {} needs at least one valid number.", axis.label), "List the values to try.");
        }
        if c.sweep[..i].iter().any(|a| a.path == axis.path) {
            return bad(format!("{} is swept twice.", axis.label), "Keep one of the two axes.");
        }
        if (1..axis.values.len()).any(|k| axis.values[..k].contains(&axis.values[k])) {
            return bad(format!("The sweep of {} lists a value twice.", axis.label), "Remove the duplicate.");
        }
    }
    // Counted with saturation: long axes must not overflow into a small number.
    let cells = c.sweep.iter().fold(1usize, |n, a| n.saturating_mul(a.values.len()));
    if cells > MAX_CELLS {
        return bad(format!("That is {cells} combinations; at most {MAX_CELLS} are allowed."), "Use fewer values. More tries also make luck look like skill.");
    }
    if !c.sweep.is_empty() {
        for values in combinations(&c.sweep) {
            let problem = match spec_for(&c.strategy, &c.sweep, &values) {
                Err(e) => Some(e),
                Ok(s) => validate(&s).into_iter().find(|i| i.level == IssueLevel::Error).map(|i| i.message),
            };
            if let Some(why) = problem {
                return bad(format!("The combination {values:?} gives an invalid strategy: {why}"), "Change the sweep values so every combination works.");
            }
        }
    }
    Ok(())
}

/// Checks a configuration and returns a queued experiment with its holdout sealed. `prior_trials` counts earlier
/// trials of this strategy family on this data; `prior_openings` counts earlier looks at this holdout.
pub fn plan(
    ctx: &RunContext,
    mut config: ExperimentConfig,
    id: &str,
    code_version: &str,
    prior_trials: u32,
    prior_openings: u32,
    now: Ms,
) -> ApiResult<Experiment> {
    check_run(ctx, &config.strategy, &config.costs, config.starting_balance_micros)?;
    check_config(ctx, &config)?;
    // The hash must describe what will run, whatever the caller sent.
    config.strategy.hash = seal(config.strategy.clone(), now).hash;
    let parts = layout(&ctx.dataset.bars, ctx.dataset.meta.base_tf, &config)?;
    let mut experiment = Experiment {
        id: id.into(),
        config_hash: hash_json(&config),
        strategy_hash: config.strategy.hash.clone(),
        dataset_hash: ctx.dataset.meta.content_hash.clone(),
        provenance: ctx.dataset.meta.provenance,
        code_version: code_version.into(),
        created_at: now,
        finished_at: None,
        status: JobStatus::Queued,
        progress: Progress { done: 0, total: task_count(&config), label: "Waiting to start".into() },
        holdout: Holdout { sealed: true, opened_at: None, times_opened: prior_openings, from: parts.holdout.0, to: parts.holdout.1, result: None },
        report: None,
        result_hash: None,
        gate: PromotionGate { status: GateStatus::NotEligible, checks: Vec::new(), approved_by: None, approved_at: None, note: None },
        reproduction: None,
        error: None,
        bars_processed: 0,
        prior_trials: Some(prior_trials),
        data_verdict: Some(ctx.dataset.quality.verdict),
        setup_hash: Some(setup_hash(ctx)),
        config,
    };
    experiment.gate = gate(&experiment, 0);
    Ok(experiment)
}
