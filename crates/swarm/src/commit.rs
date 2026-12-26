//! Fixes each vote before any other is shown, so nobody can adjust an opinion to fit the group.
use traddy_domain::*;

/// Hash of role, vote, confidence and evidence. Confidence is written with four decimals, so a review still
/// verifies after it was stored as text and read back.
pub fn commitment(o: &Opinion) -> String {
    hash_json(&(o.role, o.vote, format!("{:.4}", o.confidence), &o.evidence))
}

/// True when every opinion still matches the hash made when it was given.
pub fn commitments_match(opinions: &[Opinion]) -> bool {
    opinions.iter().all(|o| o.commitment == commitment(o))
}

pub(crate) fn seal(mut o: Opinion) -> Opinion {
    o.confidence = if o.confidence.is_finite() { (o.confidence.clamp(0.0, 1.0) * 100.0).round() / 100.0 } else { 0.0 };
    o.commitment = commitment(&o);
    o
}
