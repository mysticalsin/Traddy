//! Counts votes by fixed rules. Agreement is a condition for going on, never proof that the trade is good.
use crate::reviewers::name;
use traddy_domain::*;

const REVIEWERS: usize = 8;
const MIN_SUPPORT: usize = 4;
const MAX_ABSTAIN: usize = 3;

pub fn judge(opinions: &[Opinion]) -> JudgeVerdict {
    // One vote per role, and advice never counts.
    let mut votes: Vec<&Opinion> = Vec::new();
    for o in opinions.iter().filter(|o| !o.advisory) {
        if !votes.iter().any(|v| v.role == o.role) {
            votes.push(o);
        }
    }
    // A repeated role can add a veto but no support.
    let vetoes: Vec<&Opinion> = opinions.iter().filter(|o| !o.advisory && o.vote == Vote::Veto).collect();
    let count = |v: Vote| votes.iter().filter(|o| o.vote == v).count();
    let (support, oppose, abstain) = (count(Vote::Support), count(Vote::Oppose), count(Vote::Abstain));
    let absent = REVIEWERS.saturating_sub(votes.len());
    let mut reasons = Vec::new();
    let outcome = if !vetoes.is_empty() {
        reasons.extend(vetoes.iter().map(|o| format!("{} vetoed: {}", name(o.role), o.headline)));
        JudgeOutcome::Reject
    } else {
        if support < MIN_SUPPORT {
            reasons.push(format!("Only {support} reviewers support it; {MIN_SUPPORT} are needed."));
        }
        if support < 2 * oppose {
            reasons.push(format!("{oppose} oppose and {support} support; support must be at least twice the opposition."));
        }
        // A reviewer who never answered knows no more than one who abstained.
        if abstain + absent > MAX_ABSTAIN {
            reasons.push(format!("{} reviewers could not judge it; at most {MAX_ABSTAIN} may be undecided.", abstain + absent));
        }
        if reasons.is_empty() {
            reasons.push(format!("{support} support, {oppose} oppose, {abstain} abstain and nobody vetoed. Agreement is not proof."));
            JudgeOutcome::Proceed
        } else {
            JudgeOutcome::Wait
        }
    };
    let strongest = |v: Vote| opinions.iter().filter(|o| !o.advisory && o.vote == v).fold(None::<&Opinion>, |best, o| match best {
        Some(b) if b.confidence >= o.confidence => Some(b),
        _ => Some(o),
    });
    let dissent = strongest(Vote::Veto)
        .or_else(|| strongest(Vote::Oppose))
        .map(|o| match o.evidence.first() {
            Some(e) => format!("{}: {} {e}", name(o.role), o.headline),
            None => format!("{}: {}", name(o.role), o.headline),
        })
        // Without an opponent the best doubt is the first counterexample, the skeptic's before anyone else's.
        .or_else(|| {
            let mut v = votes.clone();
            v.sort_by_key(|o| o.role != ReviewerRole::Skeptic);
            v.iter().find_map(|o| o.counterexamples.first().map(|c| format!("{}: {c}", name(o.role))))
        });
    JudgeVerdict { outcome, reasons, supporting: support as u32, opposing: oppose as u32, abstaining: abstain as u32, vetoes: vetoes.len() as u32, dissent }
}
