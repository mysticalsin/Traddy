//! Hunts for the most likely way this trade fails. It never supports: finding nothing is not evidence of quality.
use super::{noise, opinion, plan, structure};
use crate::Case;
use traddy_domain::*;

/// How bad it is, 0 to 1, and the story.
type Story = (f64, String);

/// From here on a story is strong enough to vote against the trade.
const STRONG: f64 = 0.5;

fn stories(case: &Case) -> Vec<Story> {
    let m = case.market;
    let mut out = Vec::new();
    let Some(d) = case.direction else { return out };
    let s = d.sign() as f64;
    let atr = noise(case);

    let sweeps = m.wave.rejected.iter().filter(|r| r.kind == RejectKind::WickOnlyBreak && r.direction.is_none_or(|x| x == d) && r.at <= case.at && case.at - r.at <= 12 * HOUR).count();
    if sweeps > 0 {
        out.push(((0.35 + 0.15 * sweeps as f64).min(0.8), format!("Wick sweep: {sweeps} breaks in this direction were only wicks in the last 12 hours.")));
    }
    // Every wave contains a correction, which already lowers the 15-minute number. It is chop only when the hour
    // ranges as well; otherwise this story would fit every wave and mean nothing.
    let ranging = structure(case, Tf::H1).is_some_and(|x| x.trend == Trend::Range);
    if let Some(e) = structure(case, Tf::M15).and_then(|x| x.efficiency).filter(|e| ranging && *e < 0.25) {
        out.push((0.75 - e, format!("Chop: the last 20 bars of 15 minutes kept only {:.0}% of their movement and the 1 hour chart is ranging.", e * 100.0)));
    }
    let against: Vec<&str> = [Tf::H1, Tf::H4, Tf::D1]
        .into_iter()
        .filter(|tf| structure(case, *tf).is_some_and(|x| x.trend == if d == Direction::Long { Trend::Down } else { Trend::Up }))
        .map(Tf::label)
        .collect();
    if !against.is_empty() {
        out.push((0.3 + 0.2 * against.len() as f64, format!("Conflicting timeframes: {} structure points the other way.", against.join(" and "))));
    }
    let Some(p) = plan(case) else {
        out.push((0.6, "There is no usable entry and stop, so the loss cannot be stated.".into()));
        return out;
    };
    if let Some(a) = atr {
        let room = p.risk / a;
        if room < 1.0 {
            out.push(((1.1 - room * 0.6).min(0.9), format!("Stop inside noise: the stop is {room:.2} average 15-minute ranges away.")));
        }
        if let Some(t) = m.wave.leg.as_ref().and_then(|l| l.trigger_price) {
            let late = (p.entry - t) * s;
            if late > 0.75 * a {
                out.push(((0.4 + 0.2 * late / a).min(0.85), format!("Late entry: price has already run {:.2} average ranges past the trigger at {t}.", late / a)));
            }
        }
    }
    if let (Some(target), Some(_)) = (case.target, p.reward_r) {
        let opposing = |l: &&Level| match l.kind {
            LevelKind::PriorDayHigh | LevelKind::PriorWeekHigh | LevelKind::SessionHigh | LevelKind::SwingHigh => d == Direction::Long,
            LevelKind::PriorDayLow | LevelKind::PriorWeekLow | LevelKind::SessionLow | LevelKind::SwingLow => d == Direction::Short,
            _ => true,
        };
        let first = m
            .levels
            .iter()
            .filter(|l| l.status != LevelStatus::Broken && l.created_at <= case.at && (l.price - p.entry) * s > 0.0 && (target - l.price) * s > 0.0)
            .filter(opposing)
            .min_by(|a, b| (a.price - p.entry).abs().total_cmp(&(b.price - p.entry).abs()));
        if let Some(l) = first {
            let r = (l.price - p.entry) * s / p.risk;
            out.push((if r < 1.0 { 0.45 + 0.25 * l.strength.clamp(0.0, 1.0) } else { 0.3 }, format!("Target beyond a level: {} at {} stands {r:.1} R from the entry, before the target.", l.label, l.price)));
        }
    }
    if let Some(cost) = m.liquidity.spread.map(|x| x / p.risk).filter(|c| *c > 0.1) {
        out.push(((0.3 + cost).min(0.9), format!("Cost: the spread alone is {:.0}% of the risk.", cost * 100.0)));
    }
    out
}

pub fn review(case: &Case) -> Opinion {
    let mut found = stories(case);
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    let role = ReviewerRole::Skeptic;
    match found.first().cloned() {
        Some((bad, story)) if bad >= STRONG => {
            let rest = found.into_iter().skip(1).map(|f| f.1).collect();
            opinion(role, Vote::Oppose, bad, "There is a likely way for this to fail.", vec![story], rest)
        }
        _ => opinion(role, Vote::Abstain, 0.2, "No strong failure story was found. That is not a reason to trade.", vec![], found.into_iter().map(|f| f.1).collect()),
    }
}
