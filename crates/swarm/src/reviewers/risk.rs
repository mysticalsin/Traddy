//! Repeats what the risk engine decided. Anything but a clean pass on every check is a veto.
use super::opinion;
use crate::Case;
use traddy_domain::*;

pub fn review(case: &Case) -> Opinion {
    let role = ReviewerRole::Risk;
    let Some(r) = case.risk else {
        return opinion(role, Vote::Veto, 1.0, "No risk decision was made for this trade.", vec![], vec![]);
    };
    let bad: Vec<String> = r
        .checks
        .iter()
        .filter(|c| c.status != CheckStatus::Pass)
        .map(|c| format!("{}: {}", c.label, if c.status == CheckStatus::Missing { format!("missing. {}", c.message) } else { c.message.clone() }))
        .collect();
    if !bad.is_empty() || !r.allowed || r.checks.is_empty() {
        let headline = if r.checks.is_empty() { "No limit was checked.".into() } else { format!("{} of {} risk checks did not pass.", bad.len(), r.checks.len()) };
        return opinion(role, Vote::Veto, 1.0, headline, if bad.is_empty() { r.reasons.clone() } else { bad }, vec![]);
    }
    let evidence = r.checks.iter().take(12).map(|c| match (c.value, c.limit) {
        (Some(v), Some(l)) => format!("{}: {v} against a limit of {l} {}", c.label, c.unit).trim_end().to_string(),
        _ => format!("{}: {}", c.label, c.message),
    });
    opinion(role, Vote::Support, 0.7, format!("All {} risk checks passed.", r.checks.len()), evidence.collect(), vec!["Passing the limits says how much can be lost, not whether the trade is good. A gap can jump over the stop.".into()])
}
