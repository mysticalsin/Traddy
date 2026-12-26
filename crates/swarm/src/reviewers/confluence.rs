//! Counts independent groups of evidence. Two signals from one group are one voice.
use super::opinion;
use crate::Case;
use std::collections::BTreeMap;
use traddy_domain::*;

pub fn review(case: &Case) -> Opinion {
    let role = ReviewerRole::Confluence;
    let m = &case.market.evidence;
    let Some(d) = case.direction else {
        return opinion(role, Vote::Abstain, 0.0, "There is no direction to weigh evidence for.", vec![], vec![]);
    };
    if m.direction != Some(d) {
        return opinion(role, Vote::Abstain, 0.0, "The evidence on record was not weighed for this direction.", vec![], m.contrary.clone());
    }
    // One row per group. When a group speaks twice, its least favourable answer stands.
    let mut groups: BTreeMap<EvidenceGroup, &EvidenceItem> = BTreeMap::new();
    let rank = |v: EvidenceVerdict| match v {
        EvidenceVerdict::Opposes => 3,
        EvidenceVerdict::Missing => 2,
        EvidenceVerdict::Neutral => 1,
        EvidenceVerdict::Supports => 0,
    };
    for i in m.items.iter().filter(|i| i.observed_at <= case.at) {
        let e = groups.entry(i.group).or_insert(i);
        if rank(i.verdict) > rank(e.verdict) || (i.verdict == e.verdict && i.strength > e.strength) {
            *e = i;
        }
    }
    let of = |v: EvidenceVerdict| -> Vec<&EvidenceItem> { groups.values().filter(|i| i.verdict == v).copied().collect() };
    let line = |i: &&EvidenceItem| format!("{} ({:.2})", i.summary, i.strength);
    let (yes, no, missing) = (of(EvidenceVerdict::Supports), of(EvidenceVerdict::Opposes), of(EvidenceVerdict::Missing));
    let evidence: Vec<String> = yes.iter().map(line).collect();
    let mut counter: Vec<String> = no.iter().map(line).chain(missing.iter().map(|i| format!("Missing: {}", i.summary))).collect();
    counter.extend(m.vetoes.iter().cloned());
    let blocking = no.iter().chain(&missing).filter(|i| i.mandatory).count();
    let tally = format!("{} independent groups support it, {} oppose it and {} have no data.", yes.len(), no.len(), missing.len());
    if blocking > 0 || !m.vetoes.is_empty() {
        return opinion(role, Vote::Oppose, 0.8, format!("A required group is missing or against it. {tally}"), evidence, counter);
    }
    if no.len() >= yes.len().max(1) {
        return opinion(role, Vote::Oppose, 0.6, tally, evidence, counter);
    }
    if yes.len() >= 3 && yes.len() >= 2 * no.len() {
        // The average keeps one loud group from standing in for several.
        let strength = yes.iter().map(|i| i.strength.clamp(0.0, 1.0)).sum::<f64>() / yes.len() as f64;
        let confidence = (yes.len() as f64 / 6.0 * 0.6 + strength * 0.3).min(0.9);
        return opinion(role, Vote::Support, confidence, tally, evidence, counter);
    }
    opinion(role, Vote::Abstain, 0.3, format!("The groups do not settle it. {tally}"), evidence, counter)
}
