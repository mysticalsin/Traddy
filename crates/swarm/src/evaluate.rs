//! Replays the end of a dataset, lets the reviewers judge every confirmed wave with what was known then, and
//! compares their verdicts with what came next.
use crate::{Case, review, reviewers::name};
use traddy_domain::*;
use traddy_market::Dataset;
use traddy_signals::{SignalConfig, SignalEngine, StateContext};
use traddy_stats::share_ci;

/// Most recent finished waves handed to the statistician.
const PRECEDENTS: usize = 60;
const ROLES: [ReviewerRole; 8] = [
    ReviewerRole::Bull,
    ReviewerRole::Bear,
    ReviewerRole::Wave,
    ReviewerRole::Fundamental,
    ReviewerRole::Confluence,
    ReviewerRole::Statistician,
    ReviewerRole::Skeptic,
    ReviewerRole::Risk,
];

/// One confirmed wave with its review and, once known, how it ended.
#[derive(Debug, Clone)]
pub(crate) struct Judged {
    pub at: Ms,
    /// Whether the wave was confirmed inside the part being scored.
    pub scored: bool,
    pub review: Option<SwarmReview>,
    pub ended_at: Option<Ms>,
    pub won: Option<bool>,
}

/// Which came first after bar `i`: one R or the stop. When one bar touches both, the stop counts, because the
/// order inside a bar is unknown.
fn outcome(bars: &[Bar], tf: Tf, i: usize, d: Direction, entry: i64, stop: i64) -> Option<(Ms, bool)> {
    let one_r = entry + (entry - stop);
    bars[i + 1..].iter().find_map(|b| {
        let (lost, won) = match d {
            Direction::Long => (b.l <= stop, b.h >= one_r),
            Direction::Short => (b.h >= stop, b.l <= one_r),
        };
        (lost || won).then_some((b.t + tf.ms(), !lost))
    })
}

/// What can be checked about risk without an account: that the loss is defined, the cost bearable and the news
/// window clear. Nothing here stands in for the trader's own limits.
fn plan_checks(at: Ms, risk: f64, state: &MarketState) -> RiskDecision {
    let cost = state.liquidity.spread.map(|s| s / risk);
    let check = |id: &str, label: &str, ok: bool, value: Option<f64>, limit: Option<f64>, message: &str| RiskCheck {
        id: id.into(),
        label: label.into(),
        status: if ok { CheckStatus::Pass } else { CheckStatus::Fail },
        value,
        limit,
        unit: if value.is_some() { "ratio".into() } else { String::new() },
        message: message.into(),
    };
    let checks = vec![
        check("stop", "Stop", risk > 0.0, None, None, "The stop is on the losing side of the entry."),
        check("cost", "Spread against risk", cost.is_none_or(|c| c <= 0.25), cost, Some(0.25), "The spread as a share of the risk."),
        check("news", "News window", !state.news.blackout, None, None, &state.news.note),
    ];
    RiskDecision { allowed: checks.iter().all(|c| c.status == CheckStatus::Pass), at, reasons: vec![], checks, risk_micros: None, est_cost_micros: None, limits_hash: String::new() }
}

fn precedent(j: &Judged, k: usize, instrument: &Instrument, d: Direction) -> Option<RecallHit> {
    let (won, ended) = (j.won?, j.ended_at?);
    let item = MemoryItem {
        id: format!("wave-{k}"),
        bank: if won { Bank::WaveExamples } else { Bank::Counterexamples },
        text: "Confirmed wave earlier in this data.".into(),
        known_at: j.at,
        created_at: j.at,
        instrument_id: Some(instrument.id.clone()),
        tf: None,
        market_session: None,
        regime: None,
        direction: Some(d),
        rule: None,
        source_ref: None,
        confidence: 1.0,
        outcome_r: Some(if won { 1.0 } else { -1.0 }),
        outcome_known_at: Some(ended),
        tags: vec![],
        status: None,
    };
    Some(RecallHit { item, score: 1.0, lexical: 0.0, vector: 0.0, freshness: 1.0, why: "same direction".into(), outcome_hidden: false })
}

/// Every confirmed wave in order. Bars before `from` only warm the engine up and supply precedents.
pub(crate) fn replay(dataset: &Dataset, instrument: &Instrument, signals: &SignalConfig, news: &NewsIndex, from: usize) -> Vec<Judged> {
    let tf = dataset.meta.base_tf;
    // This measures the definitions. Whether the trader approved them is a permission, not a forecast.
    let mut cfg = signals.clone();
    cfg.approved = cfg.required.clone();
    let blackout = cfg.news_blackout_min;
    let mut engine = SignalEngine::new(instrument, tf, cfg);
    let mut out: Vec<Judged> = Vec::new();
    let mut ways: Vec<Direction> = Vec::new();
    for (i, bar) in dataset.bars.iter().enumerate() {
        if !engine.on_bar(bar).iter().any(|t| t.to == WaveState::WaveConfirmed) {
            continue;
        }
        // A wave can be confirmed and dropped by the same bar; then there is nothing to judge.
        let Some(plan) = engine.plan(1.0) else { continue };
        let at = engine.clock();
        let (entry, stop) = (instrument.to_ticks(plan.entry), instrument.to_ticks(plan.stop));
        let mut judged = Judged { at, scored: i >= from, review: None, ended_at: None, won: None };
        if judged.scored {
            let ctx = StateContext {
                dataset_id: dataset.meta.id.clone(),
                provenance: dataset.meta.provenance,
                now: at,
                live: false,
                max_quote_age_ms: None,
                news: news.context(at, blackout),
                correlations: vec![],
                blockers: vec![],
            };
            let state = engine.market_state(&ctx);
            let risk = plan_checks(at, (plan.entry - plan.stop).abs(), &state);
            // Only waves that had already ended by now.
            let precedents: Vec<RecallHit> = out
                .iter()
                .enumerate()
                .rev()
                .filter(|(k, j)| ways[*k] == plan.direction && j.ended_at.is_some_and(|t| t <= at))
                .take(PRECEDENTS)
                .filter_map(|(k, j)| precedent(j, k, instrument, plan.direction))
                .collect();
            let case = Case {
                at,
                instrument,
                market: &state,
                direction: Some(plan.direction),
                entry: Some(plan.entry),
                stop: Some(plan.stop),
                // The question asked is the one that is scored: one R before the stop.
                target: Some(instrument.to_price(2 * entry - stop)),
                risk: Some(&risk),
                precedents: &precedents,
                beliefs: &[],
            };
            judged.review = Some(review(&case, &format!("wave-{}", out.len()), at));
        }
        // The answer is looked up after the review exists and never reaches it.
        if let Some((t, won)) = outcome(&dataset.bars, tf, i, plan.direction, entry, stop) {
            (judged.ended_at, judged.won) = (Some(t), Some(won));
        }
        out.push(judged);
        ways.push(plan.direction);
    }
    out
}

/// The chance of success the votes imply: confidence for, against all confidence, pulled towards one half.
fn implied(review: &SwarmReview) -> f64 {
    let sum = |f: fn(Vote) -> bool| review.opinions.iter().filter(|o| !o.advisory && f(o.vote)).map(|o| o.confidence).sum::<f64>();
    let (yes, no) = (sum(|v| v == Vote::Support), sum(|v| matches!(v, Vote::Oppose | Vote::Veto)));
    (yes + 1.0) / (yes + no + 2.0)
}

pub fn evaluate(dataset: &Dataset, instrument: &Instrument, signals: &SignalConfig, news: &NewsIndex, holdout_pct: f64, id: &str, now: Ms) -> ApiResult<SwarmEvaluation> {
    if !(holdout_pct > 0.0 && holdout_pct <= 100.0) {
        return Err(ApiError::invalid("The held-back share must be above 0 and at most 100 percent.").hint("20 is a common choice."));
    }
    if dataset.meta.instrument_id != instrument.id {
        return Err(ApiError::invalid("This data belongs to another instrument.").hint("Choose the instrument the data was imported for."));
    }
    let bars = &dataset.bars;
    let first = ((bars.len() as f64 * (1.0 - holdout_pct / 100.0)).round() as usize).min(bars.len());
    let (Some(start), Some(end)) = (bars.get(first), bars.last()) else {
        return Err(ApiError::invalid("There are no bars in the held-back part.").hint("Import more data or hold back a larger share."));
    };
    let all = replay(dataset, instrument, signals, news, first);
    let open = all.iter().filter(|j| j.scored && j.won.is_none()).count();
    let rows: Vec<(&SwarmReview, bool)> = all.iter().filter_map(|j| Some((j.review.as_ref()?, j.won?))).collect();
    let share = |of: &dyn Fn(&(&SwarmReview, bool)) -> bool, hit: &dyn Fn(&(&SwarmReview, bool)) -> bool| {
        let base: Vec<_> = rows.iter().filter(|r| of(r)).collect();
        share_ci(base.iter().filter(|r| hit(r)).count() as u32, base.len() as u32)
    };
    let went = |r: &(&SwarmReview, bool)| r.0.verdict.outcome == JudgeOutcome::Proceed;
    let count = |o: JudgeOutcome| rows.iter().filter(|r| r.0.verdict.outcome == o).count() as u32;

    let guesses: Vec<(f64, f64)> = rows.iter().map(|r| (implied(r.0), f64::from(u8::from(r.1)))).collect();
    let n = guesses.len();
    let brier = (n > 0).then(|| guesses.iter().map(|(p, y)| (p - y).powi(2)).sum::<f64>() / n as f64);
    let calibration = (0..5)
        .filter_map(|b| {
            let mine: Vec<&(f64, f64)> = guesses.iter().filter(|g| ((g.0 * 5.0) as usize).min(4) == b).collect();
            let k = mine.len() as f64;
            (!mine.is_empty()).then(|| CalibrationBin {
                from: b as f64 / 5.0,
                to: (b + 1) as f64 / 5.0,
                n: mine.len() as u32,
                predicted: mine.iter().map(|g| g.0).sum::<f64>() / k,
                observed: mine.iter().map(|g| g.1).sum::<f64>() / k,
            })
        })
        .collect();
    let roles = ROLES
        .iter()
        .map(|role| {
            let votes: Vec<(Vote, bool)> = rows.iter().filter_map(|r| r.0.opinions.iter().find(|o| o.role == *role).map(|o| (o.vote, r.1))).collect();
            let cast: Vec<&(Vote, bool)> = votes.iter().filter(|v| v.0 != Vote::Abstain).collect();
            let right = cast.iter().filter(|v| (v.0 == Vote::Support) == v.1).count();
            RoleScore { role: *role, votes: cast.len() as u32, abstained: (votes.len() - cast.len()) as u32, right_pct: share_ci(right as u32, cast.len() as u32) }
        })
        .collect::<Vec<_>>();

    let (win_rate_all, win_rate_proceeded) = (share(&|_| true, &|r| r.1), share(&went, &|r| r.1));
    let mut notes = Vec::new();
    if let (Some(a), Some(p)) = (&win_rate_all, &win_rate_proceeded) {
        // The plain question behind all the numbers below: was listening to the reviewers worth it?
        let verdict = if p.low > a.value { "The reviewers picked clearly better waves" } else { "The reviewers did not show that they pick better waves" };
        notes.push(format!("{verdict}: {:.0}% of those let through worked, {:.0}% to {:.0}%, against {:.0}% of all.", p.value, p.low, p.high, a.value));
    }
    if n == 0 {
        notes.push("No wave was confirmed and finished in the held-back part, so nothing was measured.".into());
    } else if n < 30 {
        notes.push(format!("Only {n} waves were measured. Read the intervals, not the averages."));
    }
    if dataset.meta.provenance == Provenance::Synthetic {
        notes.push("The data is synthetic. It shows that the parts work together and says nothing about a real market.".into());
    }
    if let Some(b) = brier {
        let rate = guesses.iter().map(|g| g.1).sum::<f64>() / n as f64;
        notes.push(format!("Brier score {b:.3}. Always answering the average rate would score {:.3}; lower is better.", rate * (1.0 - rate)));
    }
    notes.push("A wave counts as good when price reached one R before the stop. If one bar touched both, it counts as failed. Spread, commission and slippage are not included.".into());
    notes.push("Every rule card was treated as approved, and account limits were not part of this. The risk reviewer saw only the stop, the spread and the news window.".into());
    if open > 0 {
        notes.push(format!("Not finished when the data ended, and left out: {open}."));
    }
    if !news.covers(start.t) || !news.covers(end.t) {
        notes.push("The news calendar does not cover the whole period, so the fundamental reviewer abstained where it had none.".into());
    }
    let silent: Vec<&str> = roles.iter().filter(|r| r.votes == 0).map(|r| name(r.role)).collect();
    if n > 0 && !silent.is_empty() {
        notes.push(format!("Never cast a vote here: {}.", silent.join(", ")));
    }
    notes.push("The part before the held-back data was used to warm up and for earlier cases. Trying many settings on the same held-back part makes it worthless as a test.".into());

    Ok(SwarmEvaluation {
        id: id.into(),
        dataset_id: dataset.meta.id.clone(),
        provenance: dataset.meta.provenance,
        at: now,
        from: start.t,
        to: end.t + dataset.meta.base_tf.ms(),
        cases: n as u32,
        proceeded: count(JudgeOutcome::Proceed),
        waited: count(JudgeOutcome::Wait),
        rejected: count(JudgeOutcome::Reject),
        false_waves_rejected: share(&|r| !r.1, &|r| !went(r)),
        true_waves_kept: share(&|r| r.1, &went),
        win_rate_all,
        win_rate_proceeded,
        brier,
        calibration,
        roles,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stop_wins_when_one_bar_touches_both() {
        let bar = |t: Ms, h: i64, l: i64| Bar { t, o: 100, h, l, c: 100, v: 0, s: 0 };
        let run = |b: Bar, d, stop| outcome(&[bar(0, 101, 99), b], Tf::M5, 0, d, 100, stop);
        assert_eq!(run(bar(300_000, 110, 90), Direction::Long, 90), Some((600_000, false)));
        assert_eq!(run(bar(300_000, 110, 91), Direction::Long, 90), Some((600_000, true)));
        assert_eq!(run(bar(300_000, 109, 91), Direction::Long, 90), None);
        assert_eq!(run(bar(300_000, 109, 90), Direction::Short, 110), Some((600_000, true)));
        assert_eq!(run(bar(300_000, 110, 90), Direction::Short, 110), Some((600_000, false)));
        // The confirming bar itself never decides.
        assert_eq!(outcome(&[bar(0, 200, 1)], Tf::M5, 0, Direction::Long, 100, 90), None);
    }
}
