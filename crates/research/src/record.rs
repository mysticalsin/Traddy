//! The permanent record: hashes, reproduction and a manifest a person can read.
use crate::holdout::{attach, run_holdout};
use crate::{Job, RunContext, gate};
use std::fmt::Write;
use traddy_domain::*;

/// Covers the whole report (trades, equity and every statistic) and the holdout result when there is one.
pub fn result_hash(e: &Experiment) -> String {
    hash_json(&(&e.report, &e.holdout.result))
}

/// Everything outside the configuration that can move a result. Labels that cannot are blanked, so confirming an
/// instrument against the broker without changing a number does not void old experiments.
pub fn setup_hash(ctx: &RunContext) -> String {
    let instrument =
        Instrument { name: String::new(), aliases: vec![], not_equivalent: vec![], verified_at: None, note: None, ..ctx.instrument.clone() };
    hash_json(&(instrument, &ctx.signals, ctx.news.events()))
}

/// Recomputes the gate after something changed here. The forward count lives with the caller, so its last known
/// check is kept instead of being reset to zero.
pub fn refresh_gate(e: &mut Experiment) {
    let forward = e.gate.checks.iter().find(|c| c.id == crate::gate::FORWARD).cloned();
    let mut fresh = gate(e, 0);
    if let Some(f) = forward
        && let Some(slot) = fresh.checks.iter_mut().find(|c| c.id == f.id)
    {
        *slot = f;
    }
    fresh.status = crate::gate::status_of(&fresh.checks, e.gate.status);
    e.gate = fresh;
}

/// Runs everything again from the stored configuration and compares result hashes.
///
/// An opened holdout is run again too. That shows nothing new, so it does not count as another opening.
pub fn reproduce(ctx: &RunContext, experiment: &mut Experiment, now: Ms) -> ApiResult<()> {
    let (Some(first), JobStatus::Done) = (experiment.result_hash.clone(), experiment.status) else {
        return Err(ApiError::refused("Only a finished experiment can be reproduced.").hint("Run it to the end first."));
    };
    let mut copy = experiment.clone();
    copy.status = JobStatus::Queued;
    copy.holdout.result = None;
    let mut job = Job::new(ctx.clone(), copy)?;
    while !job.advance(u32::MAX, now) {}
    let mut again = job.experiment;
    if let Some(e) = again.error {
        return Err(ApiError::internal(format!("The second run failed: {e}")));
    }
    if !experiment.holdout.sealed {
        let (out, stats) = run_holdout(ctx, &again)?;
        attach(&mut again, out, stats);
    }
    let second = again.result_hash.unwrap_or_default();
    // The stored report is hashed again as well, so an edited record cannot pass as reproduced.
    let equal = first == second && result_hash(experiment) == first;
    experiment.reproduction = Some(Reproduction { at: now, equal, first_hash: first, second_hash: second });
    refresh_gate(experiment);
    Ok(())
}

fn line(s: &mut String, name: &str, value: impl std::fmt::Display) {
    // Writing to a string cannot fail.
    let _ = writeln!(s, "{name:<20} {value}");
}

/// Everything needed to repeat the experiment, as readable text.
pub fn manifest(e: &Experiment) -> String {
    let mut s = format!("TRADDY EXPERIMENT {}\n\n", e.id);
    let when = |t: Option<Ms>| t.map_or("not yet".into(), |t| format!("{} UTC", iso_minute(t)));
    let word = |x: serde_json::Result<String>| x.unwrap_or_default().trim_matches('"').to_string();
    line(&mut s, "Name", &e.config.name);
    line(&mut s, "Status", word(serde_json::to_string(&e.status)));
    line(&mut s, "Hypothesis", if e.config.hypothesis.trim().is_empty() { "none was written" } else { &e.config.hypothesis });
    line(&mut s, "Planned", when(Some(e.created_at)));
    line(&mut s, "Finished", when(e.finished_at));
    line(&mut s, "Code version", &e.code_version);
    line(&mut s, "Data", format!("{} ({})", e.config.dataset_id, word(serde_json::to_string(&e.provenance))));
    line(&mut s, "Seed", e.config.seed);
    line(&mut s, "Bars processed", e.bars_processed);
    line(&mut s, "Earlier trials", e.prior_trials.unwrap_or(0));
    if let Some(err) = &e.error {
        line(&mut s, "Error", err);
    }
    s.push_str("\nHASHES (SHA-256)\n");
    for (name, h) in [("Configuration", &e.config_hash), ("Strategy", &e.strategy_hash), ("Dataset", &e.dataset_hash)] {
        line(&mut s, name, h);
    }
    line(&mut s, "Market and rules", e.setup_hash.as_deref().unwrap_or("not recorded"));
    line(&mut s, "Result", e.result_hash.as_deref().unwrap_or("none"));
    if let Some(r) = &e.reproduction {
        line(&mut s, "Reproduced", format!("{}, {} ({})", when(Some(r.at)), if r.equal { "equal" } else { "DIFFERENT" }, r.second_hash));
    }
    s.push_str("\nTIME RANGES (bar open times, end not included)\n");
    let report = e.report.iter().flat_map(|r| r.segments.iter().chain(&r.walk_forward));
    for g in report.filter(|g| g.name != "holdout") {
        line(&mut s, &g.name, format!("{} to {}, {}", iso_minute(g.from), iso_minute(g.to), summary(&g.stats)));
    }
    let holdout = match &e.holdout.result {
        Some(r) => format!("opened {}, {}", when(e.holdout.opened_at), summary(r)),
        None => "sealed".into(),
    };
    line(&mut s, "holdout", format!("{} to {}, {holdout}", iso_minute(e.holdout.from), iso_minute(e.holdout.to)));
    line(&mut s, "holdout openings", e.holdout.times_opened);
    s.push_str("\nPROMOTION CHECKS\n");
    for c in &e.gate.checks {
        let mark = match c.pass {
            Some(true) => "pass",
            Some(false) => "FAIL",
            None => "not measured",
        };
        let _ = writeln!(s, "[{mark}] {}: {}", c.label, c.detail);
    }
    if let Some(r) = &e.report {
        s.push_str("\nWARNINGS\n");
        for w in &r.warnings {
            let _ = writeln!(s, "- {w}");
        }
    }
    s.push_str("\nFULL CONFIGURATION\n");
    s.push_str(&serde_json::to_string_pretty(&e.config).unwrap_or_default());
    s.push('\n');
    s
}

fn summary(p: &PerfStats) -> String {
    let r = p.expectancy_r.as_ref().map_or("no R".into(), |e| format!("{:.3} R per trade ({:.3} to {:.3})", e.value, e.low, e.high));
    format!("{} trades, net {:.2}, {r}", p.n, p.net_micros as f64 / 1e6)
}
