use crate::params::*;
use crate::{App, Ctx};
use std::collections::HashSet;
use traddy_domain::*;
use traddy_swarm::Case;

/// Reviews whose facts are kept, so a model can still be asked about them.
const KEEP_FACTS: usize = 50;
/// Enough bars for a stable answer within a few seconds.
const MAX_EVALUATED_BARS: usize = 400_000;

/// Everything a review was based on. Kept beside it in `review_facts`, because the session moves on.
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct Facts {
    at: Ms,
    instrument: Instrument,
    market: MarketState,
    direction: Option<Direction>,
    entry: Option<f64>,
    stop: Option<f64>,
    target: Option<f64>,
    risk: Option<RiskDecision>,
    precedents: Vec<RecallHit>,
    beliefs: Vec<NewsHypothesis>,
}

impl Facts {
    pub(crate) fn case(&self) -> Case<'_> {
        Case {
            at: self.at,
            instrument: &self.instrument,
            market: &self.market,
            direction: self.direction,
            entry: self.entry,
            stop: self.stop,
            target: self.target,
            risk: self.risk.as_ref(),
            precedents: &self.precedents,
            beliefs: &self.beliefs,
        }
    }
}

/// The facts at the session's clock, and the proposal they are about when one is waiting.
fn gather(app: &mut App, ctx: &Ctx, session_id: &str) -> ApiResult<(Facts, Option<Proposal>)> {
    let view = super::desk::get(app, ctx, IdParams { id: session_id.into() })?;
    let proposal = view.proposals.iter().filter(|p| p.status == ProposalStatus::Pending).max_by_key(|p| p.created_at).cloned();
    let direction = proposal.as_ref().map(|p| p.direction).or(view.market.wave.direction);
    // A blind session shows a disguised market and moved dates. The real ones are used for looking things up and
    // never passed on.
    let stored: SessionMeta = app.need("sessions", "session", session_id)?;
    let blind = stored.veiled();
    let ask = RecallParams {
        query: direction.map_or("wave", |d| if d == Direction::Long { "long wave" } else { "short wave" }).into(),
        banks: Some(vec![Bank::WaveExamples, Bank::Counterexamples, Bank::PaperTrades, Bank::RejectedSetups]),
        as_of: Some(stored.clock),
        instrument_id: Some(stored.instrument_id.clone()),
        market_session: Some(view.market.session.name),
        regime: Some(view.market.volatility.regime),
        direction,
        limit: Some(40),
    };
    let mut precedents = app.memory()?.recall(&ask, "precedents", stored.clock).hits;
    let mut beliefs: Vec<NewsHypothesis> = app.all("beliefs")?;
    beliefs.retain(|b| b.instrument_id == stored.instrument_id && !blind);
    if blind {
        let shift = view.meta.clock - stored.clock;
        for h in &mut precedents {
            h.item.instrument_id = None;
            h.item.text = "A past case.".into();
            h.item.source_ref = None;
            h.item.tags.clear();
            h.item.known_at += shift;
            h.item.outcome_known_at = h.item.outcome_known_at.map(|t| t + shift);
        }
    }
    let facts = Facts {
        at: view.meta.clock,
        instrument: view.instrument,
        market: view.market,
        direction,
        entry: proposal.as_ref().map(|p| p.entry),
        stop: proposal.as_ref().map(|p| p.stop),
        target: proposal.as_ref().map(|p| p.target),
        risk: proposal.as_ref().map(|p| p.risk.clone()),
        precedents,
        beliefs,
    };
    Ok((facts, proposal))
}

/// The review as it may be shown. The desk stores the reviews of its own proposals with real names and dates, so
/// for a blind session its disguised copy is used. `None` when there is no such copy any more.
pub(crate) fn shown(app: &mut App, ctx: &Ctx, r: SwarmReview) -> ApiResult<Option<SwarmReview>> {
    let (Some(session), Some(_)) = (&r.session_id, &r.proposal_id) else { return Ok(Some(r)) };
    let blind = app.load::<SessionMeta>("sessions", session)?.is_some_and(|s| s.veiled());
    if !blind || !r.id.contains("-proposal-") {
        return Ok(Some(r));
    }
    let view = super::desk::get(app, ctx, IdParams { id: session.clone() })?;
    let copy = view.proposals.into_iter().filter_map(|p| p.review).find(|c| c.id == r.id);
    Ok(copy.map(|mut c| {
        c.created_at = r.created_at;
        c.opinions.extend(r.opinions.into_iter().filter(|o| o.advisory));
        c
    }))
}

/// The facts behind a stored review. The desk's own reviews have none stored, but their session may still stand at
/// the same instant.
pub(crate) fn facts_of(app: &mut App, ctx: &Ctx, review: SwarmReview) -> ApiResult<Facts> {
    if let Some(f) = app.load::<Facts>("review_facts", &review.id)? {
        return Ok(f);
    }
    if let Some(review) = shown(app, ctx, review)?
        && let Some(session) = &review.session_id
    {
        let (facts, _) = gather(app, ctx, session)?;
        if facts.at == review.at && facts.direction == review.direction {
            return Ok(facts);
        }
    }
    Err(ApiError::unavailable("The market has moved on since this review, and its facts are not kept any more.").hint("Run a new review, then ask."))
}

/// Facts are large, so only those of the newest reviews stay.
fn keep_facts(app: &mut App, id: &str, facts: &Facts) -> ApiResult<()> {
    app.save("review_facts", id, facts)?;
    let mut reviews: Vec<SwarmReview> = app.all("reviews")?;
    reviews.sort_by(|a, b| (b.created_at, &b.id).cmp(&(a.created_at, &a.id)));
    let keep: HashSet<String> = reviews.into_iter().take(KEEP_FACTS).map(|r| r.id).collect();
    for (old, _) in app.store.list("review_facts")? {
        if old != id && !keep.contains(&old) {
            app.remove("review_facts", &old)?;
        }
    }
    Ok(())
}

/// The same judgement of the same facts, leaving out names, save time and advice.
fn same(a: &SwarmReview, b: &SwarmReview) -> bool {
    let own = |r: &SwarmReview| r.opinions.iter().filter(|o| !o.advisory).cloned().collect::<Vec<_>>();
    (a.at, &a.session_id, &a.proposal_id, a.direction, &a.verdict) == (b.at, &b.session_id, &b.proposal_id, b.direction, &b.verdict) && own(a) == own(b)
}

/// `swarm.review`: Eight reviewers judge the session's current setup.
pub fn review(app: &mut App, ctx: &Ctx, p: SwarmReviewParams) -> ApiResult<SwarmReview> {
    let (facts, proposal) = gather(app, ctx, &p.session_id)?;
    let mut review = app.measure("review", |_| traddy_swarm::review(&facts.case(), "", ctx.now));
    // The desk already had a new proposal judged at this very moment.
    if let Some(id) = proposal.as_ref().filter(|p| p.created_at == facts.at).and_then(|p| p.review.as_ref()).map(|r| r.id.clone())
        && let Some(own) = app.load::<SwarmReview>("reviews", &id)?
        && let Some(own) = shown(app, ctx, own)?
    {
        keep_facts(app, &id, &facts)?;
        return Ok(own);
    }
    review.session_id = Some(p.session_id);
    review.proposal_id = proposal.map(|p| p.id);
    // Asking twice about the same moment gives the same review, with any advice it has collected.
    if let Some(old) = app.all::<SwarmReview>("reviews")?.into_iter().find(|r| same(r, &review)) {
        return Ok(old);
    }
    review.id = app.new_id("review")?;
    app.save("reviews", &review.id, &review)?;
    keep_facts(app, &review.id, &facts)?;
    let word = match review.verdict.outcome {
        JudgeOutcome::Proceed => "to proceed",
        JudgeOutcome::Wait => "to wait",
        JudgeOutcome::Reject => "to reject the setup",
    };
    app.audit(
        ctx,
        "model",
        &review.id,
        format!("Eight reviewers judged a setup {word}: {} for, {} against, {} vetoes.", review.verdict.supporting, review.verdict.opposing, review.verdict.vetoes),
        None,
    )?;
    Ok(review)
}

/// `swarm.history`: Past reviews, newest first.
pub fn history(app: &mut App, ctx: &Ctx, p: LimitParams) -> ApiResult<Vec<SwarmReview>> {
    let mut all: Vec<SwarmReview> = app.all("reviews")?;
    all.sort_by(|a, b| (b.created_at, &b.id).cmp(&(a.created_at, &a.id)));
    all.truncate(p.limit.unwrap_or(50).min(500) as usize);
    let mut out = Vec::new();
    for r in all {
        out.extend(shown(app, ctx, r)?);
    }
    Ok(out)
}

/// `swarm.evaluate`: Scores the reviewers on held-back data.
pub fn evaluate(app: &mut App, ctx: &Ctx, p: SwarmEvaluateParams) -> ApiResult<SwarmEvaluation> {
    let pct = p.holdout_pct.unwrap_or(30.0);
    if !(5.0..=100.0).contains(&pct) {
        return Err(ApiError::invalid("The held-back share must be between 5 and 100 percent.").hint("30 is a common choice."));
    }
    let data = app.dataset(&p.dataset_id)?;
    let instrument = app.instrument(&data.meta.instrument_id)?;
    let (signals, news) = (app.signal_config()?, app.news_index(&instrument)?);
    let id = app.new_id("evaluation")?;
    let skipped = data.bars.len().saturating_sub(MAX_EVALUATED_BARS);
    let mut out = if skipped == 0 {
        traddy_swarm::evaluate(&data, &instrument, &signals, &news, pct, &id, ctx.now)?
    } else {
        let mut recent = data.as_ref().clone();
        recent.bars.drain(..skipped);
        traddy_swarm::evaluate(&recent, &instrument, &signals, &news, pct, &id, ctx.now)?
    };
    if skipped > 0 {
        out.notes.insert(0, format!("Only the newest {MAX_EVALUATED_BARS} bars were used, to answer in one go. The first {skipped} were left out."));
    }
    app.save("evaluations", &id, &out)?;
    app.audit(ctx, "model", &id, format!("Scored the reviewers on {} waves of held-back data.", out.cases), None)?;
    Ok(out)
}

/// `swarm.evaluations`: Past scorecards.
pub fn evaluations(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<SwarmEvaluation>> {
    let mut all: Vec<SwarmEvaluation> = app.all("evaluations")?;
    all.sort_by(|a, b| (b.at, &b.id).cmp(&(a.at, &a.id)));
    Ok(all)
}

/// What is remembered about one model on this computer: the trader's choice and how its answers went.
#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Record {
    pub enabled: bool,
    pub calls: u32,
    pub failures: u32,
    /// Answer times of the most recent calls that worked.
    pub times_ms: Vec<Ms>,
}

/// `swarm.providers`: Command-line models found on this computer.
pub fn providers(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<Provider>> {
    let mut found = app.services.providers();
    for f in &mut found {
        let r: Record = app.load("providers", &f.id)?.unwrap_or_default();
        // Off until the trader switches it on, whatever the host says.
        f.enabled = r.enabled && f.status == ProviderStatus::Ready;
        if f.status == ProviderStatus::Ready && !r.enabled {
            f.status = ProviderStatus::Disabled;
        }
        f.calls = r.calls;
        f.failures = r.failures;
        let mut t = r.times_ms;
        t.sort_unstable();
        let at = |p: f64| t.get(((t.len() as f64 * p).ceil() as usize).saturating_sub(1)).map(|v| *v as f64);
        f.p50_ms = at(0.5);
        f.p95_ms = at(0.95);
    }
    Ok(found)
}

pub(crate) fn provider(app: &mut App, ctx: &Ctx, id: &str) -> ApiResult<Provider> {
    providers(app, ctx, Empty {})?.into_iter().find(|f| f.id == id).ok_or_else(|| {
        ApiError::new("not_found", format!("No model called \"{}\" was found on this computer.", super::news::clip(id, 60)))
            .hint("Models run on your own computer, so they need the Traddy server and the model's own program installed.")
    })
}

/// `swarm.set_provider`: Switches a model on or off.
pub fn set_provider(app: &mut App, ctx: &Ctx, p: ProviderParams) -> ApiResult<Provider> {
    let now = provider(app, ctx, &p.id)?;
    if p.enabled && !matches!(now.status, ProviderStatus::Ready | ProviderStatus::Disabled) {
        return Err(ApiError::unavailable(format!("{} is not ready to use. {}", now.name, now.note).trim().to_string()).hint("Install it and sign in with its own program, then try again."));
    }
    let mut r: Record = app.load("providers", &p.id)?.unwrap_or_default();
    if r.enabled != p.enabled {
        r.enabled = p.enabled;
        app.save("providers", &p.id, &r)?;
        let end = match (p.enabled, now.local) {
            (true, false) => " Market facts will leave this computer when it is asked.",
            _ => "",
        };
        app.audit(ctx, "model", &p.id, format!("Switched the model {} {}.{end}", now.name, if p.enabled { "on" } else { "off" }), None)?;
    }
    provider(app, ctx, &p.id)
}

/// `swarm.ask`: Asks one model for advice on a review. Advice never changes the verdict.
///
/// The server catches this method and uses `App::advice_request` and `App::advice_result`, because the call can
/// take a minute. What reaches this function runs where no model can.
pub fn ask(_app: &mut App, _ctx: &Ctx, _p: AskParams) -> ApiResult<SwarmReview> {
    Err(ApiError::unavailable("Models run on your own computer, so asking one needs the Traddy server.")
        .hint("Start the server and open Traddy there. The eight built-in reviewers work everywhere."))
}
