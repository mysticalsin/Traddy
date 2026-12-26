//! Checks the calendar. Stated beliefs are shown as context and never move the vote, because nobody has proven them.
use super::opinion;
use crate::Case;
use traddy_domain::*;

/// A release this close leaves the trade no time to work.
const SOON: Ms = HOUR;

/// "45 minutes", "5 hours", "3 days": as exact as the distance deserves.
fn distance(ms: Ms) -> String {
    let (n, unit) = match ms.max(0) {
        t if t < 2 * HOUR => (t / MINUTE, "minute"),
        t if t < 2 * DAY => (t / HOUR, "hour"),
        t => (t / DAY, "day"),
    };
    format!("{n} {unit}{}", if n == 1 { "" } else { "s" })
}

pub fn review(case: &Case) -> Opinion {
    let role = ReviewerRole::Fundamental;
    let news = &case.market.news;
    let mut evidence = Vec::new();
    let mut counter = Vec::new();
    if let Some(e) = &news.next {
        evidence.push(format!("Next: {} ({}, {:?} impact) in {}.", e.title, e.currency, e.impact, distance(e.at - case.at)));
    }
    if let Some(e) = &news.last {
        evidence.push(format!("Last: {} ({}, {:?} impact) {} ago.", e.title, e.currency, e.impact, distance(case.at - e.at)));
    }
    let near: Vec<String> = [&news.next, &news.last].into_iter().flatten().filter(|e| (e.at - case.at).abs() <= DAY).map(|e| e.title.to_lowercase()).collect();
    for b in case.beliefs.iter().filter(|b| b.instrument_id == case.instrument.id || b.instrument_id == case.instrument.underlying) {
        let name = b.event.trim().to_lowercase();
        if name.is_empty() || !near.iter().any(|t| t.contains(&name)) {
            continue;
        }
        let text = match b.verdict {
            HypothesisVerdict::Agrees => format!("A belief about {} fits the recorded releases so far.", b.event),
            HypothesisVerdict::Disagrees => format!("A belief about {} does not fit the recorded releases.", b.event),
            HypothesisVerdict::NoClearEffect => format!("No clear effect of {} was measured.", b.event),
            HypothesisVerdict::NotTested | HypothesisVerdict::TooFewEvents => format!("A belief about {} has not been shown by data.", b.event),
        };
        if b.verdict == HypothesisVerdict::Agrees { evidence.push(text) } else { counter.push(text) }
        if evidence.len() + counter.len() >= 8 {
            break;
        }
    }
    if news.blackout {
        evidence.insert(0, news.note.clone());
        return opinion(role, Vote::Veto, 1.0, "A high-impact release is inside the no-trade window.", evidence, counter);
    }
    if !news.calendar_covers {
        return opinion(role, Vote::Abstain, 0.0, "No calendar covers this moment, so upcoming news is unknown.", evidence, counter);
    }
    if let Some(e) = news.next.as_ref().filter(|e| e.impact == Impact::High && e.at > case.at && e.at - case.at <= SOON) {
        let minutes = (e.at - case.at) / MINUTE;
        return opinion(role, Vote::Oppose, 0.6, format!("{} is due in {minutes} minutes, before the trade has had time to work.", e.title), evidence, counter);
    }
    counter.push("Unscheduled news is never on a calendar.".into());
    opinion(role, Vote::Support, 0.55, "The calendar is clear around this moment.", evidence, counter)
}
