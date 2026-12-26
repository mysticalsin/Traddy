use crate::params::*;
use crate::{App, Ctx};
use traddy_domain::*;

/// `session.list`: Paper sessions, newest first.
pub fn list(_app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<Vec<SessionMeta>> {
    todo!()
}

/// `session.create`: Starts a paper session on stored or live data.
pub fn create(_app: &mut App, _ctx: &Ctx, _p: SessionCreate) -> ApiResult<SessionView> {
    todo!()
}

/// `session.get`: One session as it stands.
pub fn get(_app: &mut App, _ctx: &Ctx, _p: IdParams) -> ApiResult<SessionView> {
    todo!()
}

/// `session.activate`: Makes a session the one shown in the top bar.
pub fn activate(_app: &mut App, _ctx: &Ctx, _p: IdParams) -> ApiResult<SessionView> {
    todo!()
}

/// `session.step`: Moves a replay forward.
pub fn step(_app: &mut App, _ctx: &Ctx, _p: SessionStepParams) -> ApiResult<SessionView> {
    todo!()
}

/// `session.seek`: Moves a replay to an instant.
pub fn seek(_app: &mut App, _ctx: &Ctx, _p: SessionSeekParams) -> ApiResult<SessionView> {
    todo!()
}

/// `session.bars`: Bars known at the session clock.
pub fn bars(_app: &mut App, _ctx: &Ctx, _p: SessionBarsParams) -> ApiResult<BarsCol> {
    todo!()
}

/// `session.overlays`: Chart layers known at the session clock.
pub fn overlays(_app: &mut App, _ctx: &Ctx, _p: SessionOverlayParams) -> ApiResult<Overlays> {
    todo!()
}

/// `session.check`: Runs the risk gate without placing anything.
pub fn check(_app: &mut App, _ctx: &Ctx, _p: SessionCheckParams) -> ApiResult<RiskDecision> {
    todo!()
}

/// `session.size`: Largest size the limits allow.
pub fn size(_app: &mut App, _ctx: &Ctx, _p: SessionSizeParams) -> ApiResult<SizeSuggestion> {
    todo!()
}

/// `session.order`: Places a simulated order.
pub fn order(_app: &mut App, _ctx: &Ctx, _p: SessionOrderParams) -> ApiResult<OrderOutcome> {
    todo!()
}

/// `session.cancel`: Cancels a simulated order.
pub fn cancel(_app: &mut App, _ctx: &Ctx, _p: SessionTargetParams) -> ApiResult<SessionView> {
    todo!()
}

/// `session.modify`: Moves a price, stop or target.
pub fn modify(_app: &mut App, _ctx: &Ctx, _p: SessionModifyParams) -> ApiResult<SessionView> {
    todo!()
}

/// `session.close`: Closes a simulated position, fully or in part.
pub fn close(_app: &mut App, _ctx: &Ctx, _p: SessionTargetParams) -> ApiResult<SessionView> {
    todo!()
}

/// `session.flatten`: Cancels every order and closes every position.
pub fn flatten(_app: &mut App, _ctx: &Ctx, _p: IdParams) -> ApiResult<SessionView> {
    todo!()
}

/// `session.decide`: Approves or rejects a paper proposal.
pub fn decide(_app: &mut App, _ctx: &Ctx, _p: ProposalDecisionParams) -> ApiResult<SessionView> {
    todo!()
}

/// `session.prove`: Replays the session from its log and compares.
pub fn prove(_app: &mut App, _ctx: &Ctx, _p: IdParams) -> ApiResult<ReplayProof> {
    todo!()
}

/// `session.finish`: Settles and ends a session.
pub fn finish(_app: &mut App, _ctx: &Ctx, _p: IdParams) -> ApiResult<SessionView> {
    todo!()
}

/// `session.delete`: Deletes a session and its trades.
pub fn delete(_app: &mut App, _ctx: &Ctx, _p: IdParams) -> ApiResult<Empty> {
    todo!()
}

/// `forward.report`: TradingView alerts received for paper observation.
pub fn forward_report(_app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<ForwardReport> {
    todo!()
}

/// `forward.rotate_secret`: Issues a new alert secret.
pub fn forward_rotate(_app: &mut App, _ctx: &Ctx, _p: Empty) -> ApiResult<ForwardReport> {
    todo!()
}

/// `forward.ingest`: Records one alert in the paper ledger.
pub fn forward_ingest(_app: &mut App, _ctx: &Ctx, _p: ForwardIngestParams) -> ApiResult<ForwardAlert> {
    todo!()
}
