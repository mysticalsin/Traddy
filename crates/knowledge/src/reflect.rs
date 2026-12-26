//! Looks for groups of past cases that did unusually well or badly and writes them down as open questions.
use std::collections::BTreeMap;
use traddy_domain::*;

/// Fewer cases than this say nothing worth writing down.
const MIN_CASES: usize = 12;

/// Wilson 95 percent interval for a share, as fractions.
fn wilson(hits: usize, n: usize) -> (f64, f64) {
    let (n, z) = (n as f64, 1.959_964);
    let p = hits as f64 / n;
    let d = 1.0 + z * z / n;
    let mid = (p + z * z / (2.0 * n)) / d;
    let half = z * (p * (1.0 - p) / n + z * z / (4.0 * n * n)).sqrt() / d;
    ((mid - half).max(0.0), (mid + half).min(1.0))
}

fn setup(i: &MemoryItem) -> String {
    if let Some(s) = i.tags.iter().find_map(|t| t.strip_prefix("setup:")).map(str::trim).filter(|s| !s.is_empty()) {
        return s.into();
    }
    // Versions of one rule stay apart: a changed rule is a different setup.
    i.rule.clone().unwrap_or_else(|| "no named setup".into())
}

fn session_word(s: Option<SessionName>) -> &'static str {
    match s {
        Some(SessionName::Asia) => "the Asian session",
        Some(SessionName::London) => "the London session",
        Some(SessionName::NewYork) => "the New York session",
        Some(SessionName::LondonNewYork) => "the London and New York overlap",
        Some(SessionName::OffHours) => "off hours",
        Some(SessionName::Closed) => "closed hours",
        None => "an unrecorded session",
    }
}

fn regime_word(r: Option<VolRegime>) -> &'static str {
    match r {
        Some(VolRegime::Quiet) => "quiet",
        Some(VolRegime::Normal) => "normal",
        Some(VolRegime::Elevated) => "elevated",
        Some(VolRegime::Extreme) => "extreme",
        _ => "unrecorded",
    }
}

/// Only cases whose result was known at `as_of` count. The id of a hypothesis is a hash of its group and evidence,
/// so the same evidence can never be written down twice. A group speaks again only after another full sample,
/// otherwise every new trade would restate the same idea.
pub fn reflect(items: &[MemoryItem], as_of: Ms, now: Ms) -> Vec<MemoryItem> {
    type Key = (String, Option<SessionName>, Option<VolRegime>, Option<Direction>);
    let mut groups: BTreeMap<Key, BTreeMap<&str, (&MemoryItem, f64)>> = BTreeMap::new();
    let (mut all, mut all_wins) = (0usize, 0usize);
    let mut counted = std::collections::BTreeSet::new();
    let source = [Bank::WaveExamples, Bank::Counterexamples, Bank::PaperTrades, Bank::RejectedSetups];
    let mut sorted: Vec<&MemoryItem> = items.iter().filter(|i| source.contains(&i.bank) && i.known_at <= as_of).collect();
    sorted.sort_by(|a, b| a.id.cmp(&b.id));
    for i in sorted {
        let (Some(r), Some(at)) = (i.outcome_r, i.outcome_known_at) else { continue };
        // One trade remembered in two banks is still one case.
        let case = i.source_ref.as_deref().unwrap_or(&i.id);
        if at > as_of || !r.is_finite() || !counted.insert(case) {
            continue;
        }
        all += 1;
        all_wins += usize::from(r > 0.0);
        groups.entry((setup(i), i.market_session, i.regime, i.direction)).or_default().insert(case, (i, r));
    }
    let looked_at = groups.values().filter(|g| g.len() >= MIN_CASES).count();
    let mut out = Vec::new();
    for ((setup, session, regime, direction), cases) in &groups {
        let n = cases.len();
        if n < MIN_CASES {
            continue;
        }
        let group = &hash_json(&(setup, session, regime, direction))[..16];
        let evidence: Vec<(&str, String)> = cases.iter().map(|(id, c)| (*id, format!("{:.6}", c.1))).collect();
        let id = format!("hyp-{}", &hash_json(&(group, &evidence))[..24]);
        let group_tag = format!("group:{group}");
        let earlier = items
            .iter()
            .filter(|i| i.bank == Bank::Hypotheses && i.tags.contains(&group_tag))
            .filter_map(|i| i.tags.iter().find_map(|t| t.strip_prefix("cases:")?.parse::<usize>().ok()))
            .max();
        if items.iter().any(|i| i.id == id) || earlier.is_some_and(|e| n < e + MIN_CASES) {
            continue;
        }
        let wins = cases.values().filter(|c| c.1 > 0.0).count();
        let mean = cases.values().map(|c| c.1).sum::<f64>() / n as f64;
        let (low, high) = wilson(wins, n);
        let base = all_wins as f64 / all as f64;
        let finding = if low > base {
            "won more often than the average case"
        } else if high < base {
            "won less often than the average case"
        } else {
            "did not clearly differ from the average case"
        };
        let side = match direction {
            Some(Direction::Long) => "long ",
            Some(Direction::Short) => "short ",
            None => "",
        };
        let text = format!(
            "Open question, not a rule: {side}cases of \"{setup}\" in {} with {} volatility {finding}. {wins} of {n} ended in profit ({:.0}%, 95% interval {:.0}% to {:.0}%), {mean:+.2} R on average; all {all} known cases: {:.0}%. {looked_at} groups were compared, so some will stand out by chance. It needs a test on data nobody has looked at.",
            session_word(*session),
            regime_word(*regime),
            100.0 * wins as f64 / n as f64,
            100.0 * low,
            100.0 * high,
            100.0 * base,
        );
        let first = cases.values().next().map(|c| c.0);
        let same_market = first.and_then(|f| f.instrument_id.clone()).filter(|m| cases.values().all(|c| c.0.instrument_id.as_ref() == Some(m)));
        out.push(MemoryItem {
            id,
            bank: Bank::Hypotheses,
            text,
            // It rests on results up to `as_of`, so no earlier decision may see it.
            known_at: as_of,
            created_at: now,
            instrument_id: same_market,
            tf: None,
            market_session: *session,
            regime: *regime,
            direction: *direction,
            rule: first.and_then(|f| f.rule.clone()).filter(|r| r == setup),
            source_ref: None,
            // How narrow the interval is, not how likely the idea is to be true.
            confidence: ((1.0 - (high - low)) * 100.0).round() / 100.0,
            outcome_r: None,
            outcome_known_at: None,
            tags: vec!["hypothesis".into(), group_tag, format!("cases:{n}")],
            status: Some("open".into()),
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::{Memory, tests::item};

    fn cases(n: usize, wins: usize) -> Vec<MemoryItem> {
        (0..n)
            .map(|k| {
                let mut i = item(&format!("t{k:03}"), "wave", 100);
                (i.outcome_r, i.outcome_known_at) = (Some(if k < wins { 1.5 } else { -1.0 }), Some(200 + k as i64));
                i
            })
            .collect()
    }

    #[test]
    fn twelve_known_cases_are_needed() {
        assert!(Memory::new(cases(11, 9)).reflect(1_000, 1_000).is_empty());
        let m = Memory::new(cases(12, 9));
        let h = m.reflect(1_000, 2_000);
        assert_eq!(h.len(), 1);
        assert!(h[0].text.contains("9 of 12") && h[0].text.contains("47% to 91%"), "{}", h[0].text);
        assert_eq!((h[0].status.as_deref(), h[0].bank, h[0].known_at), (Some("open"), Bank::Hypotheses, 1_000));
        // The twelfth result arrives at 211. One instant earlier there are only eleven.
        assert!(m.reflect(210, 2_000).is_empty());
        assert_eq!(m.reflect(211, 2_000).len(), 1);
    }

    #[test]
    fn the_same_evidence_is_written_once() {
        let mut m = Memory::new(cases(15, 5));
        let a = m.reflect(1_000, 1);
        assert_eq!(a[0].id, m.reflect(5_000, 9)[0].id);
        m.retain(a[0].clone());
        assert!(m.reflect(5_000, 9).is_empty());
        for i in cases(26, 5) {
            m.retain(i);
        }
        assert!(m.reflect(5_000, 9).is_empty(), "eleven more cases are not a new sample");
        for i in cases(27, 5) {
            m.retain(i);
        }
        assert_eq!(m.reflect(5_000, 9).len(), 1);
    }

    #[test]
    fn groups_split_by_context_and_one_trade_counts_once() {
        let mut c = cases(24, 12);
        for i in c.iter_mut().skip(12) {
            i.direction = Some(Direction::Short);
        }
        assert_eq!(Memory::new(c.clone()).reflect(1_000, 1).len(), 2);
        for i in &mut c {
            i.source_ref = Some("one-trade".into());
        }
        assert!(Memory::new(c).reflect(1_000, 1).is_empty());
        assert!(Memory::default().reflect(0, 0).is_empty());
    }

    #[test]
    fn rules_and_ideas_are_never_evidence() {
        for bank in [Bank::ApprovedRules, Bank::Hypotheses, Bank::CourseEvidence] {
            let mut c = cases(20, 10);
            c.iter_mut().for_each(|i| i.bank = bank);
            assert!(Memory::new(c).reflect(1_000, 1).is_empty());
        }
    }
}
