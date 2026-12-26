use crate::desk::{self, Action, forward};
use crate::params::*;
use crate::{App, Ctx};
use traddy_domain::*;

/// `session.list`: Paper sessions, newest first.
pub fn list(app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<SessionMeta>> {
    let mut all = app.session_metas()?;
    all.sort_by(|a, b| b.created_at.cmp(&a.created_at).then_with(|| b.id.cmp(&a.id)));
    all.into_iter().map(|m| desk::public_meta(app, m)).collect()
}

/// `session.create`: Starts a paper session on stored or live data.
pub fn create(app: &mut App, ctx: &Ctx, p: SessionCreate) -> ApiResult<SessionView> {
    app.measure("total", |app| desk::create(app, ctx, p))
}

/// `session.get`: One session as it stands.
pub fn get(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<SessionView> {
    desk::get(app, ctx, &p.id)
}

/// `session.activate`: Makes a session the one shown in the top bar.
pub fn activate(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<SessionView> {
    let v = desk::get(app, ctx, &p.id)?;
    app.save("state", "active_session", &p.id)?;
    Ok(v)
}

/// `session.step`: Moves a replay forward.
pub fn step(app: &mut App, ctx: &Ctx, p: SessionStepParams) -> ApiResult<SessionView> {
    app.measure("total", |app| desk::with(app, ctx, &p.id, |app, s| s.step(app, ctx, p.bars, p.stop_on.unwrap_or(StopOn::Nothing))))
}

/// `session.seek`: Moves a replay to an instant.
pub fn seek(app: &mut App, ctx: &Ctx, p: SessionSeekParams) -> ApiResult<SessionView> {
    desk::with(app, ctx, &p.id, |app, s| s.seek(app, ctx, p.to))
}

/// `session.bars`: Bars known at the session clock.
pub fn bars(app: &mut App, ctx: &Ctx, p: SessionBarsParams) -> ApiResult<BarsCol> {
    desk::with(app, ctx, &p.id, |app, s| {
        let b = s.bars(app, &p)?;
        desk::Veil::of(app, s).show(b)
    })
}

/// `session.overlays`: Chart layers known at the session clock.
pub fn overlays(app: &mut App, ctx: &Ctx, p: SessionOverlayParams) -> ApiResult<Overlays> {
    desk::with(app, ctx, &p.id, |app, s| desk::Veil::of(app, s).show(s.overlays(p.tf, p.from)))
}

/// `session.check`: Runs the risk gate without placing anything.
pub fn check(app: &mut App, ctx: &Ctx, p: SessionCheckParams) -> ApiResult<RiskDecision> {
    app.measure("risk", |app| {
        desk::with(app, ctx, &p.id, |app, s| {
            s.must_be_open()?;
            desk::Veil::of(app, s).show(s.check(ctx.now, &p.order))
        })
    })
}

/// `session.size`: Largest size the limits allow.
pub fn size(app: &mut App, ctx: &Ctx, p: SessionSizeParams) -> ApiResult<SizeSuggestion> {
    desk::with(app, ctx, &p.id, |app, s| {
        s.must_be_open()?;
        let entry = p.entry.or(s.core.price()).ok_or_else(|| ApiError::unavailable("There is no price yet."))?;
        if (entry - p.stop_loss) * p.side.direction().sign() as f64 <= 0.0 {
            let (word, side) = if p.side == Side::Buy { ("buy", "below") } else { ("sell", "above") };
            return Err(ApiError::invalid(format!("The stop of a {word} must be {side} its entry.")).hint("Move the stop to the other side."));
        }
        let risk = p.risk_pct.unwrap_or(s.meta.config.risk_pct);
        desk::Veil::of(app, s).show(s.core.size(entry, p.stop_loss, risk))
    })
}

fn short(id: &str, max: usize) -> bool {
    id.chars().count() <= max && !id.chars().any(char::is_control)
}

/// `session.order`: Places a simulated order.
pub fn order(app: &mut App, ctx: &Ctx, p: SessionOrderParams) -> ApiResult<OrderOutcome> {
    app.measure("total", |app| {
        desk::with(app, ctx, &p.id, |app, s| {
            let o = &p.order;
            if o.client_key.trim().is_empty() || !short(&o.client_key, 100) || o.client_key.starts_with("proposal:") {
                return Err(ApiError::invalid("The order needs its own key of at most 100 characters.").hint("The key lets Traddy notice an order that was sent twice."));
            }
            if o.proposal_id.is_some() {
                return Err(ApiError::invalid("A proposal is executed by approving it, not by an order.").hint("Approve the proposal instead."));
            }
            if !short(o.setup.as_deref().unwrap_or(""), 80) || o.note.as_deref().unwrap_or("").chars().count() > 2_000 {
                return Err(ApiError::invalid("The setup name or the note is too long.").hint("Use up to 80 characters for the setup and 2,000 for the note."));
            }
            let veil = desk::Veil::of(app, s);
            if let Some(first) = s.first_order(ctx, o) {
                return veil.show(first);
            }
            s.must_be_open()?;
            let out = s.act(app, ctx, Action::Order { order: p.order.clone() })?.ok_or_else(|| ApiError::internal("The order gave no result."))?;
            let out = veil.show(out)?;
            let side = if p.order.side == Side::Buy { "buy" } else { "sell" };
            let subject = out.order.as_ref().map_or(p.id.clone(), |o| format!("{}/{}", p.id, o.id));
            let result = if out.accepted { "It was accepted." } else { "It was refused." };
            let why = if out.accepted { String::new() } else { format!(" {}", out.risk.reasons.join(" ")) };
            app.audit(ctx, "order", &subject, format!("Asked for a simulated {side} of {}. {result}{why}", p.order.qty), None)?;
            Ok(out)
        })
    })
}

/// Applies one action of the trader, writes it to the audit log and shows the session.
fn act(app: &mut App, ctx: &Ctx, id: &str, action: Action, kind: &str, subject: &str, said: String) -> ApiResult<SessionView> {
    desk::with(app, ctx, id, |app, s| {
        s.must_be_open()?;
        s.act(app, ctx, action)?;
        app.audit(ctx, kind, subject, said, None)?;
        s.view(app, ctx, None)
    })
}

/// `session.cancel`: Cancels a simulated order.
pub fn cancel(app: &mut App, ctx: &Ctx, p: SessionTargetParams) -> ApiResult<SessionView> {
    let said = format!("Cancelled the simulated order {}.", p.target_id);
    act(app, ctx, &p.id, Action::Cancel { target: p.target_id.clone() }, "order", &format!("{}/{}", p.id, p.target_id), said)
}

/// `session.modify`: Moves a price, stop or target.
pub fn modify(app: &mut App, ctx: &Ctx, p: SessionModifyParams) -> ApiResult<SessionView> {
    let parts = [("price", p.price), ("stop", p.stop_loss), ("target", p.take_profit)];
    let text: Vec<String> = parts.iter().filter_map(|(n, v)| v.map(|v| format!("{n} {v}"))).collect();
    let said = format!("Changed {} to {}.", p.target_id, text.join(", "));
    let action = Action::Modify { target: p.target_id.clone(), price: p.price, stop: p.stop_loss, take: p.take_profit };
    act(app, ctx, &p.id, action, "order", &format!("{}/{}", p.id, p.target_id), said)
}

/// `session.close`: Closes a simulated position, fully or in part.
pub fn close(app: &mut App, ctx: &Ctx, p: SessionTargetParams) -> ApiResult<SessionView> {
    let part = p.qty.map_or("all".to_string(), |q| q.to_string());
    let said = format!("Asked to close {part} of the simulated position {}.", p.target_id);
    act(app, ctx, &p.id, Action::Close { target: p.target_id.clone(), qty: p.qty }, "order", &format!("{}/{}", p.id, p.target_id), said)
}

/// `session.flatten`: Cancels every order and closes every position.
pub fn flatten(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<SessionView> {
    act(app, ctx, &p.id, Action::Flatten, "order", &p.id, "Cancelled every waiting entry and asked to close every simulated position.".into())
}

/// `session.decide`: Approves or rejects a paper proposal.
pub fn decide(app: &mut App, ctx: &Ctx, p: ProposalDecisionParams) -> ApiResult<SessionView> {
    let reason = p.reason.map(|r| r.trim().to_string()).filter(|r| !r.is_empty());
    if reason.as_ref().is_some_and(|r| r.chars().count() > 2_000) {
        return Err(ApiError::invalid("The reason is too long.").hint("Keep it under 2,000 characters."));
    }
    app.measure("total", |app| {
        desk::with(app, ctx, &p.id, |app, s| {
            s.must_be_open()?;
            s.act(app, ctx, Action::Decide { proposal: p.proposal_id.clone(), approve: p.approve, reason, by: "person".into() })?;
            let v = s.view(app, ctx, None)?;
            let now = v.proposals.iter().find(|x| x.id == p.proposal_id);
            let said = match now.map(|x| x.status) {
                Some(ProposalStatus::Executed) => "Approved a paper proposal. It passed every check again and was executed in the simulation.".to_string(),
                Some(ProposalStatus::Rejected) => "Rejected a paper proposal.".into(),
                _ => format!("Approved a paper proposal, but it was blocked. {}", now.and_then(|x| x.reason.clone()).unwrap_or_default()),
            };
            app.audit(ctx, "proposal", &p.proposal_id, said, None)?;
            Ok(v)
        })
    })
}

/// `session.prove`: Replays the session from its log and compares.
pub fn prove(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<ReplayProof> {
    desk::with(app, ctx, &p.id, |app, s| s.prove(app, ctx))
}

/// `session.finish`: Settles and ends a session.
pub fn finish(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<SessionView> {
    act(app, ctx, &p.id, Action::Finish, "order", &p.id, "Finished a paper session. Open positions were settled at the last known price.".into())
}

/// `session.delete`: Deletes a session and its trades.
pub fn delete(app: &mut App, ctx: &Ctx, p: IdParams) -> ApiResult<Empty> {
    desk::delete(app, ctx, &p.id)?;
    Ok(Empty {})
}

/// `forward.report`: TradingView alerts received for paper observation.
pub fn forward_report(app: &mut App, ctx: &Ctx, _p: Empty) -> ApiResult<ForwardReport> {
    forward::report(app, ctx)
}

/// `forward.rotate_secret`: Issues a new alert secret.
pub fn forward_rotate(app: &mut App, ctx: &Ctx, _p: Empty) -> ApiResult<ForwardReport> {
    forward::rotate(app, ctx)?;
    app.audit(ctx, "system", "forward", "Issued a new secret for incoming alerts. The old one no longer works.", None)?;
    forward::report(app, ctx)
}

/// `forward.ingest`: Records one alert in the paper ledger.
pub fn forward_ingest(app: &mut App, ctx: &Ctx, p: ForwardIngestParams) -> ApiResult<ForwardAlert> {
    forward::ingest(app, ctx, &p.secret, &p.body)
}
