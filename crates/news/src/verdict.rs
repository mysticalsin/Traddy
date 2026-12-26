//! Compares a stated belief with what was measured. The bar for "agrees" is deliberately high.
use crate::title;
use traddy_domain::*;
use traddy_stats::{mean_ci, share_ci};

/// Fewer events than this never settle a belief, however clear they look.
pub const MIN_EVENTS: usize = 12;

/// `used` holds each measured event's surprise and its 60-minute move. One fixed window is judged, because
/// picking the best of several would find an effect in noise.
pub fn judge(belief: &NewsHypothesis, event: &str, used: &[(Surprise, Option<f64>)], synthetic: bool) -> NewsHypothesis {
    let mut out = belief.clone();
    let place = if synthetic { "On synthetic prices, which say nothing about a real market: " } else { "" };
    if belief.if_better.is_none() && belief.if_worse.is_none() {
        out.verdict = HypothesisVerdict::NotTested;
        out.evidence = Some("The note names the event without saying which way price should go, so there is nothing to test.".into());
        return out;
    }
    let signed: Vec<f64> = used
        .iter()
        .filter_map(|(surprise, moved)| {
            let expected = match surprise {
                Surprise::Better => belief.if_better?,
                Surprise::Worse => belief.if_worse?,
                _ => return None,
            };
            Some(if expected == PriceMove::Up { (*moved)? } else { -(*moved)? })
        })
        .collect();
    let n = signed.len();
    if n < MIN_EVENTS {
        let why = if title::higher_is_better(event).is_none() {
            " Whether a high number is good news is not settled for this event, so better and worse are not assigned. Import a calendar with a green and red column to test this one."
        } else {
            ""
        };
        out.verdict = HypothesisVerdict::TooFewEvents;
        out.evidence = Some(format!("{place}{n} usable releases; at least {MIN_EVENTS} are needed.{why}"));
        return out;
    }
    let hits = signed.iter().filter(|x| **x > 0.0).count() as u32;
    let (Some(mean), Some(share)) = (mean_ci(&signed, 1, 12), share_ci(hits, n as u32)) else {
        out.verdict = HypothesisVerdict::NoClearEffect;
        out.evidence = Some(format!("{place}the moves could not be averaged."));
        return out;
    };
    out.verdict = if mean.low > 0.0 {
        HypothesisVerdict::Agrees
    } else if mean.high < 0.0 {
        HypothesisVerdict::Disagrees
    } else {
        HypothesisVerdict::NoClearEffect
    };
    out.evidence = Some(format!(
        "{place}after {n} releases price moved the stated way within 60 minutes {:.0}% of the time (95% interval {:.0}% to {:.0}%), \
         by {:.2} average 15-minute ranges on average (95% interval {:.2} to {:.2}).",
        share.value, share.low, share.high, mean.value, mean.low, mean.high
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn belief(better: Option<PriceMove>, worse: Option<PriceMove>) -> NewsHypothesis {
        NewsHypothesis {
            id: "b".into(),
            instrument_id: "US30".into(),
            event: "PMI".into(),
            if_better: better,
            if_worse: worse,
            weight: 0,
            namespace: "Example".into(),
            original: "x".into(),
            verdict: HypothesisVerdict::NotTested,
            evidence: None,
        }
    }

    /// Better goes up by about one, worse goes down by about one.
    fn sample(n: usize) -> Vec<(Surprise, Option<f64>)> {
        (0..n)
            .map(|i| if i % 2 == 0 { (Surprise::Better, Some(1.0 + i as f64 / 100.0)) } else { (Surprise::Worse, Some(-1.0 - i as f64 / 100.0)) })
            .collect()
    }

    #[test]
    fn eleven_events_are_too_few_and_twelve_are_enough() {
        let up = belief(Some(PriceMove::Up), Some(PriceMove::Down));
        let v = |b: &NewsHypothesis, s: &[(Surprise, Option<f64>)]| judge(b, "PMI", s, false).verdict;
        assert_eq!(v(&up, &sample(11)), HypothesisVerdict::TooFewEvents);
        assert_eq!(v(&up, &sample(12)), HypothesisVerdict::Agrees);
        let down = belief(Some(PriceMove::Down), Some(PriceMove::Up));
        assert_eq!(v(&down, &sample(12)), HypothesisVerdict::Disagrees);
        let mut noise = sample(12);
        for (i, x) in noise.iter_mut().enumerate() {
            x.1 = Some(if i % 4 < 2 { 1.0 } else { -1.0 });
        }
        assert_eq!(v(&up, &noise), HypothesisVerdict::NoClearEffect);
        // Only the side the belief speaks about counts, and unknown surprises never do.
        assert_eq!(v(&belief(Some(PriceMove::Up), None), &sample(20)), HypothesisVerdict::TooFewEvents);
        let unknown: Vec<_> = sample(40).into_iter().map(|(_, m)| (Surprise::Unknown, m)).collect();
        assert_eq!(v(&up, &unknown), HypothesisVerdict::TooFewEvents);
        assert_eq!(v(&belief(None, None), &sample(40)), HypothesisVerdict::NotTested);
    }

    #[test]
    fn synthetic_evidence_says_so() {
        let b = belief(Some(PriceMove::Up), Some(PriceMove::Down));
        assert!(judge(&b, "PMI", &sample(12), true).evidence.unwrap().starts_with("On synthetic prices"));
        assert!(judge(&b, "CPI", &[], false).evidence.unwrap().contains("not settled"));
    }
}
