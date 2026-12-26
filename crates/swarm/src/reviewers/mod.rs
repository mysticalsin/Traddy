//! The eight reviewers. Each file holds one, reads only the case and knows nothing of the others.
use crate::Case;
use traddy_domain::*;

mod confluence;
mod fundamental;
mod risk;
mod sides;
mod skeptic;
mod statistician;
mod wave;

pub type Reviewer = fn(&Case) -> Opinion;
pub const ALL: [Reviewer; 8] = [sides::bull, sides::bear, wave::review, fundamental::review, confluence::review, statistician::review, skeptic::review, risk::review];

pub fn name(role: ReviewerRole) -> &'static str {
    match role {
        ReviewerRole::Bull => "Bull",
        ReviewerRole::Bear => "Bear",
        ReviewerRole::Wave => "Wave",
        ReviewerRole::Fundamental => "Fundamental",
        ReviewerRole::Confluence => "Confluence",
        ReviewerRole::Statistician => "Statistician",
        ReviewerRole::Skeptic => "Skeptic",
        ReviewerRole::Risk => "Risk",
    }
}

fn opinion(role: ReviewerRole, vote: Vote, confidence: f64, headline: impl Into<String>, evidence: Vec<String>, counterexamples: Vec<String>) -> Opinion {
    Opinion { role, vote, confidence, headline: headline.into(), evidence, counterexamples, commitment: String::new(), provider: "rules".into(), advisory: false }
}

fn side(d: Direction) -> &'static str {
    match d {
        Direction::Long => "long",
        Direction::Short => "short",
    }
}

/// Entry, stop and target as distances, when they are all there and on the right sides.
#[derive(Clone, Copy)]
struct Plan {
    entry: f64,
    risk: f64,
    /// Reward divided by risk.
    reward_r: Option<f64>,
}

fn plan(case: &Case) -> Option<Plan> {
    let (d, entry, stop) = (case.direction?.sign() as f64, case.entry?, case.stop?);
    let risk = (entry - stop) * d;
    if !(risk.is_finite() && risk > 0.0) {
        return None;
    }
    let reward_r = case.target.map(|t| (t - entry) * d / risk).filter(|r| r.is_finite() && *r > 0.0);
    Some(Plan { entry, risk, reward_r })
}

fn structure<'a>(case: &'a Case, tf: Tf) -> Option<&'a TfStructure> {
    case.market.structure.iter().find(|s| s.tf == tf)
}

/// The usual noise around the entry: 15-minute average range, or the general one when that is absent.
fn noise(case: &Case) -> Option<f64> {
    structure(case, Tf::M15).and_then(|s| s.atr).or(case.market.volatility.atr).filter(|a| a.is_finite() && *a > 0.0)
}
