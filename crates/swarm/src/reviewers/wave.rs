//! Checks that the wave really is one. Anything short of a confirmed wave is a veto, not a weak vote.
use super::{opinion, side};
use crate::Case;
use traddy_domain::*;

/// The first reason why this is not a confirmed, current wave in the asked direction.
fn fault(case: &Case, leg: &WaveLeg, d: Direction) -> Option<String> {
    let beyond = |a: f64, b: f64| (a - b) * d.sign() as f64 > 0.0;
    if leg.direction != d {
        return Some(format!("The wave points {} and the trade is {}.", side(leg.direction), side(d)));
    }
    if !beyond(leg.indication_close, leg.broken_swing_price) {
        return Some(format!("The break was only a wick: the bar closed at {} and the swing is at {}.", leg.indication_close, leg.broken_swing_price));
    }
    let Some(back) = leg.retrace_frac.filter(|r| r.is_finite() && *r > 0.0 && leg.correction_price.is_some()) else {
        return Some("There was no correction to measure.".into());
    };
    if back >= 1.0 {
        return Some(format!("The correction gave back {:.0}% of the move, so the move is gone.", back * 100.0));
    }
    let (Some(at), Some(close)) = (leg.confirmed_at, leg.confirmed_close) else {
        return Some("The continuation has no confirming close.".into());
    };
    if at > case.at || leg.indication_at > case.at {
        return Some("The wave was confirmed after the moment being judged.".into());
    }
    if !leg.trigger_price.is_some_and(|t| beyond(close, t)) {
        return Some(format!("The confirming bar closed at {close}, not beyond its trigger."));
    }
    if let Some(e) = leg.expires_at.filter(|e| *e <= case.at) {
        return Some(format!("The wave expired on {} UTC.", iso_minute(e)));
    }
    let price = case.market.price?;
    beyond(leg.invalidation_price, price).then(|| format!("Price {price} is already past the invalidation at {}.", leg.invalidation_price))
}

pub fn review(case: &Case) -> Opinion {
    let w = &case.market.wave;
    let veto = |why: String| opinion(ReviewerRole::Wave, Vote::Veto, 1.0, why, w.abstain_reasons.clone(), vec![w.next.clone()].into_iter().filter(|s| !s.is_empty()).collect());
    if !matches!(w.state, WaveState::WaveConfirmed | WaveState::PaperProposal) {
        let state = serde_json::to_value(w.state).ok().and_then(|v| v.as_str().map(|s| s.to_lowercase().replace('_', " "))).unwrap_or_default();
        return veto(format!("There is no confirmed wave. The state is \"{state}\"."));
    }
    if !matches!(case.market.quality.status, FeedStatus::Fresh | FeedStatus::Gap) {
        return veto(format!("The data is not current. {}", case.market.quality.note).trim_end().into());
    }
    let (Some(leg), Some(d)) = (&w.leg, case.direction) else {
        return veto("The wave has no direction or no geometry on record.".into());
    };
    if let Some(why) = fault(case, leg, d) {
        return veto(why);
    }
    let back = leg.retrace_frac.unwrap_or_default();
    let evidence = vec![
        format!("The body closed at {} beyond the swing at {}.", leg.indication_close, leg.broken_swing_price),
        format!("The correction gave back {:.0}% of the leg from {} to {}.", back * 100.0, leg.origin_price, leg.extreme_price),
        format!("The confirming bar closed at {}.", leg.confirmed_close.unwrap_or_default()),
    ];
    let mut counter = Vec::new();
    if case.market.quality.status == FeedStatus::Gap {
        counter.push("Bars are missing nearby, so a swing may have been missed.".into());
    }
    if !w.unapproved_rules.is_empty() {
        counter.push(format!("{} of the rules behind this wave are not approved.", w.unapproved_rules.len()));
    }
    let recent = w.rejected.iter().filter(|r| r.at <= case.at && case.at - r.at <= DAY).count();
    if recent > 0 {
        counter.push(format!("{recent} setups here failed in the last 24 hours."));
    }
    // A shallow or nearly complete correction is legal but less typical than one in the middle.
    let centred = 1.0 - (back - 0.5).abs() * 2.0;
    let confidence = 0.5 + 0.3 * centred - 0.05 * counter.len() as f64;
    opinion(ReviewerRole::Wave, Vote::Support, confidence, format!("The {} wave is confirmed by closed bars.", side(d)), evidence, counter)
}
