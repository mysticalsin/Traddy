//! The promotion checks. Every one must pass, and "not measured" is not a pass.
use crate::baseline::RANDOM;
use crate::significance::{normal_cdf, sidak};
use crate::stress::BOTH;
use traddy_domain::*;

pub const FORWARD: &str = "forward";
const MIN_OOS: u32 = 100;
const MIN_FORWARD: u32 = 30;

fn check(id: &str, label: &str, pass: Option<bool>, detail: impl Into<String>) -> GateCheck {
    GateCheck { id: id.into(), label: label.into(), pass, detail: detail.into() }
}

/// Measured from an optional number, with a sentence for either case.
fn measured<T>(id: &str, label: &str, value: Option<T>, judge: impl FnOnce(T) -> (bool, String), missing: &str) -> GateCheck {
    match value.map(judge) {
        Some((pass, detail)) => check(id, label, Some(pass), detail),
        None => check(id, label, None, missing),
    }
}

pub fn status_of(checks: &[GateCheck], before: GateStatus) -> GateStatus {
    match (checks.iter().all(|c| c.pass == Some(true)), before) {
        (false, _) => GateStatus::NotEligible,
        (true, GateStatus::Promoted) => GateStatus::Promoted,
        (true, _) => GateStatus::Eligible,
    }
}

/// One-sided chance of an average this high without an edge, read from the width of its interval.
fn p_from(e: &Estimate) -> Option<f64> {
    let se = (e.high - e.low) / (2.0 * 1.96);
    (se > 0.0 && e.n > 1).then(|| 1.0 - normal_cdf(e.value / se))
}

/// Recomputes the promotion checks. Synthetic data can never pass.
///
/// Out of sample means the joined walk-forward tests when there are any, otherwise the validation part.
/// `Promoted` is kept while everything still passes; setting it is a person's decision and happens elsewhere.
pub fn gate(experiment: &Experiment, forward_trades: u32) -> PromotionGate {
    let e = experiment;
    let report = e.report.as_ref().filter(|_| e.status == JobStatus::Done);
    let not_run = "The experiment has not finished, or this part was switched off.";
    let oos = report.and_then(|r| r.walk_forward_total.as_ref().or_else(|| r.segments.iter().find(|s| s.name == "validation").map(|s| &s.stats)));
    let oos_r = oos.and_then(|s| s.expectancy_r.as_ref());
    let prior = e.prior_trials.unwrap_or(0);

    let synthetic = e.provenance == Provenance::Synthetic;
    let mut checks = vec![
        check(
            "real_data",
            "Real market data",
            Some(!synthetic),
            if synthetic { "The data is synthetic. It can show that the software works, never that a strategy does." } else { "The data was recorded from a market." },
        ),
        measured(
            "data_quality",
            "Data quality is usable",
            e.data_verdict,
            |v| (v == QualityVerdict::Usable, if v == QualityVerdict::Usable { "No serious gaps or errors.".into() } else { "The quality report lists problems.".into() }),
            "The quality of the data was not recorded.",
        ),
        check(
            "hypothesis",
            "Hypothesis written before running",
            Some(!e.config.hypothesis.trim().is_empty()),
            if e.config.hypothesis.trim().is_empty() { "Nothing was written down. It cannot be added afterwards." } else { "It was fixed when the experiment was planned." },
        ),
        measured("oos_trades", "At least 100 out-of-sample trades", oos.map(|s| s.n), |n| (n >= MIN_OOS, format!("{n} trades.")), not_run),
        measured(
            "oos_expectancy",
            "Out-of-sample average above zero after costs",
            oos.map(|_| oos_r),
            |r| r.map_or((false, "There are no trades with a known risk.".into()), |r| (r.low > 0.0, format!("{:.3} R per trade, interval {:.3} to {:.3}.", r.value, r.low, r.high))),
            not_run,
        ),
        measured(
            "costs",
            "Still profitable with doubled costs",
            report.and_then(|r| r.cost_stress.iter().find(|v| v.name == BOTH)),
            |v| {
                let r = v.stats.expectancy_r.as_ref().map(|r| r.value);
                (r.is_some_and(|r| r > 0.0) && v.stats.net_micros > 0, format!("{} {}", v.detail, r.map_or("No trades.".into(), |r| format!("Average {r:.3} R."))))
            },
            not_run,
        ),
        measured(
            "random",
            "Beats random entries",
            report.and_then(|r| r.baselines.iter().find(|v| v.name == RANDOM)).map(|v| v.delta_r.as_ref()),
            |d| {
                d.map_or((false, "There are too few trades to compare.".into()), |d| {
                    (d.high < 0.0, format!("Random entries differ by {:.3} R per trade, interval {:.3} to {:.3}. All of it must be below zero.", d.value, d.low, d.high))
                })
            },
            not_run,
        ),
        measured(
            "walk_forward",
            "Positive in most walk-forward folds",
            report.filter(|r| r.walk_forward_total.is_some()),
            |r| {
                let tests: Vec<&SegmentResult> = r.walk_forward.iter().filter(|s| s.name.ends_with("test")).collect();
                let good = tests.iter().filter(|s| s.stats.net_micros > 0).count();
                (good * 2 > tests.len(), format!("{good} of {} folds made money.", tests.len()))
            },
            not_run,
        ),
    ];

    let label = "Unlikely to be luck after counting every try (p below 0.05)";
    if !e.config.sweep.is_empty() {
        let sweep = report.and_then(|r| r.sweep.as_ref());
        checks.push(measured(
            "adjusted_p",
            label,
            sweep.and_then(|s| s.adjusted_p.map(|p| (p, s.trials))),
            |(p, n)| (p < 0.05, format!("Adjusted p is {p:.3} after {n} tries.")),
            "No combination had enough trades, or the experiment has not finished.",
        ));
        // Without this, evidence for the winning values could promote a strategy that does not use them.
        checks.push(measured(
            "chosen_values",
            "The strategy already uses the sweep's best values",
            sweep.and_then(|s| s.best.and_then(|b| s.cells.get(b as usize)).map(|c| (s, c))),
            |(s, c)| {
                let same = crate::sweep::spec_for(&e.config.strategy, &s.axes, &c.values).is_ok_and(|x| traddy_strategy::seal(x, 0).hash == e.strategy_hash);
                (same, if same { "It does.".into() } else { "It does not. Save the best values as a new version and give it its own experiment; these tries will count against it.".into() })
            },
            "No combination was chosen.",
        ));
    } else if prior > 0 {
        checks.push(measured(
            "adjusted_p",
            label,
            oos_r.and_then(p_from).map(|p| sidak(p, prior as f64 + 1.0)),
            |p| (p < 0.05, format!("Adjusted p is {p:.3} after {} tries of this strategy family on this data (Sidak).", prior + 1)),
            not_run,
        ));
    }

    let h = &e.holdout;
    checks.push(measured(
        "holdout",
        "Holdout opened once, and positive",
        h.result.as_ref().filter(|_| !h.sealed),
        |r| {
            let average = r.expectancy_r.as_ref().map_or(0.0, |x| x.value);
            (h.times_opened == 1 && r.net_micros > 0 && average > 0.0, format!("Opened {} time(s). {} trades, average {average:.3} R.", h.times_opened, r.n))
        },
        "The holdout is still sealed.",
    ));
    checks.push(measured(
        "reproduced",
        "Reproduced with an identical result",
        e.reproduction.as_ref(),
        |r| (r.equal && e.result_hash.as_ref() == Some(&r.first_hash), if r.equal { "The second run gave the same hash.".into() } else { "The second run gave a different hash.".into() }),
        if h.sealed { "It has not been run a second time." } else { "It has not been run a second time since the holdout was opened." },
    ));
    checks.push(check(
        FORWARD,
        "At least 30 forward paper trades",
        Some(forward_trades >= MIN_FORWARD),
        format!("{forward_trades} trades on data that arrived after the strategy was fixed."),
    ));

    PromotionGate {
        status: status_of(&checks, e.gate.status),
        checks,
        approved_by: e.gate.approved_by.clone(),
        approved_at: e.gate.approved_at,
        note: e.gate.note.clone(),
    }
}
