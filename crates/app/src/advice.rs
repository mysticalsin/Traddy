//! Asking a command-line model for a second opinion. A model can take a minute to answer, so the host makes the
//! call between these two steps without holding the application.
use crate::handlers::news::clip;
use crate::handlers::swarm::{Record, facts_of, provider, shown};
use crate::params::AskParams;
use crate::{App, Ctx};
use traddy_domain::*;

const KEEP_TIMES: usize = 200;

/// These two do not pass through the table of methods, so the rule for tools is repeated here.
fn person_only(ctx: &Ctx) -> ApiResult<()> {
    match ctx.actor {
        Actor::Person => Ok(()),
        Actor::Tool => Err(ApiError::refused("\"swarm.ask\" needs a person. Tools can read and suggest, never decide.")),
    }
}

impl App {
    /// Step one: the text to send. Refuses when the model is off or unknown, or the review does not exist.
    pub fn advice_request(&mut self, ctx: &Ctx, p: &AskParams) -> ApiResult<String> {
        person_only(ctx)?;
        self.transaction(ctx, |app| {
            let model = provider(app, ctx, &p.provider)?;
            if !model.enabled {
                return Err(match model.status {
                    ProviderStatus::Disabled => ApiError::refused(format!("{} is switched off.", model.name)).hint("Switch it on first. Market facts are then sent to it when you ask."),
                    _ => ApiError::unavailable(format!("{} is not ready to use.", model.name)).hint("Install it and sign in with its own program, then try again."),
                });
            }
            let review: SwarmReview = app.need("reviews", "review", &p.review_id)?;
            let prompt = traddy_swarm::advice_prompt(&facts_of(app, ctx, review)?.case());
            let data = serde_json::to_string(&serde_json::json!({ "provider": p.provider, "prompt_sha256": sha256(prompt.as_bytes()), "characters": prompt.chars().count() })).ok();
            app.audit(ctx, "model", &p.review_id, format!("Asked {} for advice on a review.", model.name), data)?;
            Ok(prompt)
        })
    }

    /// Step two: records the answer, or why there is none. The verdict never changes.
    pub fn advice_result(&mut self, ctx: &Ctx, p: &AskParams, reply: Result<String, String>, elapsed_ms: Ms) -> ApiResult<SwarmReview> {
        person_only(ctx)?;
        self.transaction(ctx, |app| {
            let mut review: SwarmReview = app.need("reviews", "review", &p.review_id)?;
            let model = provider(app, ctx, &p.provider)?;
            let parsed = match reply {
                Ok(text) => traddy_swarm::parse_advice(&text, &p.provider).map_err(|e| e.message),
                Err(why) => Err(why),
            };
            let mut record: Record = app.load("providers", &p.provider)?.unwrap_or_default();
            record.calls = record.calls.saturating_add(1);
            let opinion = match parsed {
                Ok(o) => {
                    record.times_ms.push(elapsed_ms.max(0));
                    let extra = record.times_ms.len().saturating_sub(KEEP_TIMES);
                    record.times_ms.drain(..extra);
                    app.audit(ctx, "model", &p.review_id, format!("{} answered in {:.1} seconds. The verdict did not change.", model.name, elapsed_ms.max(0) as f64 / 1_000.0), None)?;
                    o
                }
                Err(why) => {
                    record.failures = record.failures.saturating_add(1);
                    app.audit(ctx, "model", &p.review_id, format!("{} gave no advice that could be used.", model.name), None)?;
                    // Kept on the review, so a missing opinion is not mistaken for silence.
                    let why: String = why.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
                    Opinion {
                        role: ReviewerRole::Skeptic,
                        vote: Vote::Abstain,
                        confidence: 0.0,
                        headline: format!("{} gave no advice that could be used.", model.name),
                        evidence: vec![clip(why.trim(), 300)],
                        counterexamples: Vec::new(),
                        commitment: String::new(),
                        provider: p.provider.clone(),
                        advisory: true,
                    }
                }
            };
            traddy_swarm::attach_advice(&mut review, opinion);
            app.save("providers", &p.provider, &record)?;
            app.save("reviews", &review.id, &review)?;
            shown(app, ctx, review)?.ok_or_else(|| ApiError::unavailable("This proposal of a blind session is not shown any more, so the advice was not kept."))
        })
    }
}
