//! The live file: another program appends bars to it, Traddy reads what was added.
use crate::{App, Ctx};
use traddy_domain::*;

pub(crate) fn status(_app: &mut App, _ctx: &Ctx) -> ApiResult<FeedStatusView> {
    todo!()
}

pub(crate) fn configure(_app: &mut App, _ctx: &Ctx, _p: FeedConfigureParams) -> ApiResult<FeedStatusView> {
    todo!()
}
