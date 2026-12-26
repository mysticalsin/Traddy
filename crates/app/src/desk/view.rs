//! The session as the interface sees it.
use super::Session;
use traddy_domain::*;

const RECENT_ORDERS: usize = 50;
const RECENT_FILLS: usize = 100;
const RECENT_TRADES: usize = 200;

pub(super) fn view(s: &Session, now: Ms, related: Vec<Correlation>, paused_on: Option<String>) -> SessionView {
    let c = &s.core;
    let sig = s.signals();
    let blockers = c.blockers(sig, now);
    let mut context = c.context(now, blockers.clone());
    context.correlations = related;
    let (open, done): (Vec<&Order>, Vec<&Order>) = c.broker.orders().iter().rev().partition(|o| o.state.is_open());
    let fills = c.broker.fills();
    SessionView {
        meta: s.meta.clone(),
        instrument: c.setup.instrument.clone(),
        account: c.broker.account().clone(),
        market: sig.engine.market_state(&context),
        positions: c.broker.positions().to_vec(),
        orders: open.into_iter().chain(done.into_iter().take(RECENT_ORDERS)).cloned().collect(),
        fills: fills.iter().skip(fills.len().saturating_sub(RECENT_FILLS)).cloned().collect(),
        trades: c.trades.iter().skip(c.trades.len().saturating_sub(RECENT_TRADES)).map(|t| t.as_ref().clone()).collect(),
        proposals: c.proposals.iter().map(|p| p.as_ref().clone()).collect(),
        events: c.events.iter().cloned().collect(),
        equity: c.equity(),
        reconciliation: c.broker.reconcile(c.clock),
        breaker: c.breaker.view(c.clock),
        blockers,
        paused_on,
    }
}
