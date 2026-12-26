//! Eight independent reviewers, a judge and their scorecard.
//!
//! The reviewers are plain rules over facts. Their agreement is not proof: they all read the same picture.
use traddy_domain::*;
use traddy_market::Dataset;
use traddy_signals::SignalConfig;

mod advice;
mod commit;
mod evaluate;
mod judge;
mod reviewers;

pub use commit::{commitment, commitments_match};

/// Everything the reviewers may see. Each gets the same facts and none sees another's vote first.
#[derive(Debug, Clone)]
pub struct Case<'a> {
    pub at: Ms,
    pub instrument: &'a Instrument,
    pub market: &'a MarketState,
    pub direction: Option<Direction>,
    pub entry: Option<f64>,
    pub stop: Option<f64>,
    pub target: Option<f64>,
    pub risk: Option<&'a RiskDecision>,
    /// Similar past cases, all known before `at`.
    pub precedents: &'a [RecallHit],
    pub beliefs: &'a [NewsHypothesis],
}

pub fn review(case: &Case, id: &str, created_at: Ms) -> SwarmReview {
    let opinions: Vec<Opinion> = reviewers::ALL.iter().map(|r| commit::seal(r(case))).collect();
    let commitments_ok = commitments_match(&opinions);
    let mut verdict = judge(&opinions);
    if !commitments_ok {
        verdict.outcome = JudgeOutcome::Reject;
        verdict.reasons.insert(0, "A vote was changed after it was committed.".into());
    }
    SwarmReview {
        id: id.into(),
        at: case.at,
        created_at,
        session_id: None,
        proposal_id: None,
        instrument_id: case.instrument.id.clone(),
        direction: case.direction,
        opinions,
        verdict,
        commitments_ok,
    }
}
/// The rule the judge follows, exposed so it can be tested on its own. Risk and wave vetoes always win.
pub fn judge(opinions: &[Opinion]) -> JudgeVerdict {
    judge::judge(opinions)
}
/// Adds a language model's opinion as advice. The verdict does not change.
pub fn attach_advice(review: &mut SwarmReview, opinion: Opinion) {
    let mut opinion = commit::seal(opinion);
    opinion.advisory = true;
    review.opinions.push(opinion);
}
/// Prompt for a command-line model. Contains market facts only, no account details.
pub fn advice_prompt(case: &Case) -> String {
    advice::prompt(case)
}
/// Reads a model's reply strictly. Anything malformed is an error, never a guess.
pub fn parse_advice(reply: &str, provider: &str) -> ApiResult<Opinion> {
    advice::parse(reply, provider)
}
/// Scores the reviewers on every confirmed wave in the last `holdout_pct` of a dataset.
pub fn evaluate(dataset: &Dataset, instrument: &Instrument, signals: &SignalConfig, news: &NewsIndex, holdout_pct: f64, id: &str, now: Ms) -> ApiResult<SwarmEvaluation> {
    evaluate::evaluate(dataset, instrument, signals, news, holdout_pct, id, now)
}

#[cfg(test)]
mod testkit;
#[cfg(test)]
mod tests;
