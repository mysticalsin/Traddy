//! Looks at what happened in similar cases and says how little that proves.
use super::{opinion, plan};
use crate::Case;
use std::collections::BTreeSet;
use traddy_domain::*;

const MIN_CASES: usize = 8;

pub fn review(case: &Case) -> Opinion {
    let role = ReviewerRole::Statistician;
    let mut seen = BTreeSet::new();
    let results: Vec<f64> = case
        .precedents
        .iter()
        .filter(|h| !h.outcome_hidden && h.item.known_at <= case.at && h.item.outcome_known_at.is_some_and(|t| t <= case.at))
        // A case for the other direction or another market answers another question.
        .filter(|h| h.item.direction.is_none() || h.item.direction == case.direction)
        .filter(|h| h.item.instrument_id.as_ref().is_none_or(|i| *i == case.instrument.id))
        // One trade can sit in two banks.
        .filter(|h| seen.insert(h.item.source_ref.as_deref().unwrap_or(&h.item.id)))
        .filter_map(|h| h.item.outcome_r.filter(|r| r.is_finite()))
        .collect();
    let n = results.len();
    if n < MIN_CASES {
        return opinion(role, Vote::Abstain, 0.0, format!("{n} similar cases with a known result are too few; {MIN_CASES} is the minimum."), vec![], vec![]);
    }
    let wins = results.iter().filter(|r| **r > 0.0).count();
    let mean = results.iter().sum::<f64>() / n as f64;
    let Some(share) = traddy_stats::share_ci(wins as u32, n as u32) else {
        return opinion(role, Vote::Abstain, 0.0, "The share of winners could not be measured.", vec![], vec![]);
    };
    // The share of winners at which a trade with this reward only pays for itself, before costs.
    let reward = plan(case).and_then(|p| p.reward_r).unwrap_or(1.0);
    let base = 100.0 / (1.0 + reward);
    let evidence = vec![
        format!("{wins} of {n} similar cases ended in profit: {:.0}%, 95% interval {:.0}% to {:.0}%.", share.value, share.low, share.high),
        format!("A reward of {reward:.1} R needs {base:.0}% just to break even."),
        format!("The average result was {mean:+.2} R."),
    ];
    let losses = n - wins;
    let counter = vec![format!("{losses} of the {n} similar cases lost."), "Similar cases were picked by a search and may not be typical.".into()];
    if share.low > base && mean > 0.0 {
        opinion(role, Vote::Support, (share.low / 100.0).min(0.9), "Similar cases did better than break-even, even at the low end.", evidence, counter)
    } else if share.high < base {
        opinion(role, Vote::Oppose, ((100.0 - share.high) / 100.0).min(0.9), "Similar cases did worse than break-even, even at the high end.", evidence, counter)
    } else {
        opinion(role, Vote::Abstain, 0.3, "The record of similar cases fits both a good and a bad setup.", evidence, counter)
    }
}
