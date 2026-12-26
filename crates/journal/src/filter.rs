//! Which trades a view shows.
use std::collections::BTreeSet;
use traddy_domain::*;

/// Filter value (and bucket key) for "nothing recorded", so a breakdown row without a setup can be clicked too.
pub const NONE_KEY: &str = "none";

/// An empty list restricts nothing, the same as no list.
fn one_of<T: PartialEq>(wanted: &Option<Vec<T>>, has: &T) -> bool {
    wanted.as_ref().is_none_or(|w| w.is_empty() || w.contains(has))
}

fn any_of(wanted: &Option<Vec<String>>, has: &[String]) -> bool {
    wanted.as_ref().is_none_or(|w| {
        w.is_empty() || w.iter().any(|x| has.contains(x) || (x == NONE_KEY && has.is_empty()))
    })
}

pub fn outcome_of(net_micros: i64) -> Outcome {
    match net_micros.signum() {
        1 => Outcome::Win,
        -1 => Outcome::Loss,
        _ => Outcome::Flat,
    }
}

/// True when the trade passes every restriction. Dates look at the exit, because that is the day the result
/// counts for; `from` is included and `to` is not, so neighbouring periods never share a trade. `text` needs
/// every word somewhere in the note, tags, mistakes, setup, plan or instrument.
pub fn matches(trade: &Trade, filter: &TradeFilter) -> bool {
    let setup: Vec<String> = trade.setup.iter().cloned().collect();
    let playbook: Vec<String> = trade.playbook_id.iter().cloned().collect();
    one_of(&filter.instruments, &trade.instrument_id)
        && one_of(&filter.sources, &trade.source)
        && one_of(&filter.market_sessions, &trade.market_session)
        && any_of(&filter.setups, &setup)
        && any_of(&filter.playbooks, &playbook)
        && any_of(&filter.tags, &trade.tags)
        && any_of(&filter.mistakes, &trade.mistakes)
        && filter.account_id.as_ref().is_none_or(|a| a.is_empty() || trade.account_id.as_ref() == Some(a))
        && filter.session_id.as_ref().is_none_or(|s| s.is_empty() || trade.session_id.as_ref() == Some(s))
        && filter.direction.is_none_or(|d| d == trade.direction)
        && filter.outcome.is_none_or(|o| o == outcome_of(trade.net_micros))
        && filter.from.is_none_or(|t| trade.exit_at >= t)
        && filter.to.is_none_or(|t| trade.exit_at < t)
        && filter.unreviewed.is_none_or(|u| u == trade.reviewed_at.is_none())
        && filter.text.as_ref().is_none_or(|t| has_words(trade, t))
}

fn has_words(trade: &Trade, text: &str) -> bool {
    if text.trim().is_empty() {
        return true;
    }
    let mut hay = vec![trade.note.as_str(), trade.instrument_id.as_str()];
    hay.extend(trade.setup.as_deref());
    hay.extend(trade.plan.as_ref().map(|p| p.reason.as_str()));
    hay.extend(trade.tags.iter().chain(&trade.mistakes).map(String::as_str));
    let hay = hay.join("\n").to_lowercase();
    text.to_lowercase().split_whitespace().all(|w| hay.contains(w))
}

/// Matching trades, newest first. `total` and the choice lists cover every trade given, so a filter can always be
/// changed to something else.
pub fn list(trades: &[Trade], filter: &TradeFilter) -> TradeList {
    let mut shown: Vec<Trade> = trades.iter().filter(|t| matches(t, filter)).cloned().collect();
    shown.sort_by(|a, b| (b.exit_at, b.entry_at, &b.id).cmp(&(a.exit_at, a.entry_at, &a.id)));
    fn unique<'a>(values: impl Iterator<Item = &'a String>) -> Vec<String> {
        values.collect::<BTreeSet<_>>().into_iter().cloned().collect()
    }
    TradeList {
        trades: shown,
        total: trades.len() as u32,
        instruments: unique(trades.iter().map(|t| &t.instrument_id)),
        setups: unique(trades.iter().filter_map(|t| t.setup.as_ref())),
        tags: unique(trades.iter().flat_map(|t| &t.tags)),
        mistakes: unique(trades.iter().flat_map(|t| &t.mistakes)),
        accounts: unique(trades.iter().filter_map(|t| t.account_id.as_ref())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    fn odd_one() -> Trade {
        Trade {
            source: TradeSource::Replay,
            instrument_id: "US30".into(),
            market_session: SessionName::Asia,
            setup: None,
            tags: vec!["A plus".into()],
            mistakes: vec!["late".into()],
            account_id: Some("a2".into()),
            session_id: Some("s2".into()),
            direction: Direction::Short,
            note: "Waited for the Retest".into(),
            reviewed_at: Some(5),
            ..trade(99, utc(2026, 6, 10, 13, 0), -1.0)
        }
    }

    /// Each field alone must let the odd trade through and stop the ordinary one.
    #[test]
    fn every_field_works_alone_and_together() {
        let (odd, plain) = (odd_one(), trade(1, utc(2026, 6, 3, 13, 0), 2.0));
        let some = |s: &str| Some(vec![s.to_string()]);
        let f = no_filter;
        let singles = [
            TradeFilter { instruments: some("US30"), ..f() },
            TradeFilter { sources: Some(vec![TradeSource::Replay]), ..f() },
            TradeFilter { market_sessions: Some(vec![SessionName::Asia]), ..f() },
            TradeFilter { setups: some(NONE_KEY), ..f() },
            TradeFilter { tags: some("A plus"), ..f() },
            TradeFilter { mistakes: some("late"), ..f() },
            TradeFilter { account_id: Some("a2".into()), ..f() },
            TradeFilter { session_id: Some("s2".into()), ..f() },
            TradeFilter { direction: Some(Direction::Short), ..f() },
            TradeFilter { outcome: Some(Outcome::Loss), ..f() },
            TradeFilter { from: Some(odd.exit_at), ..f() },
            TradeFilter { text: Some("retest WAITED".into()), ..f() },
            TradeFilter { unreviewed: Some(false), ..f() },
        ];
        for s in &singles {
            assert!(matches(&odd, s), "{s:?}");
            assert!(!matches(&plain, s), "{s:?}");
        }
        assert!(!matches(&odd, &TradeFilter { to: Some(odd.exit_at), ..f() }), "the end is not included");
        assert!(matches(&plain, &TradeFilter { to: Some(odd.exit_at), ..f() }));
        let all = TradeFilter {
            instruments: some("US30"),
            sources: Some(vec![TradeSource::Replay, TradeSource::Paper]),
            tags: some("A plus"),
            direction: Some(Direction::Short),
            outcome: Some(Outcome::Loss),
            from: Some(odd.exit_at),
            to: Some(odd.exit_at + 1),
            ..f()
        };
        assert!(matches(&odd, &all));
        assert!(!matches(&odd, &TradeFilter { outcome: Some(Outcome::Win), ..all }), "one failing field is enough");
        let empty = TradeFilter { instruments: Some(vec![]), tags: Some(vec![]), text: Some("  ".into()), ..f() };
        assert!(matches(&plain, &empty), "an empty list restricts nothing");
    }

    #[test]
    fn list_is_newest_first_and_keeps_every_choice() {
        let ts = vec![trade(1, 0, 1.0), odd_one(), trade(2, HOUR, 1.0)];
        let l = list(&ts, &TradeFilter { instruments: Some(vec!["XAUUSD".into()]), ..no_filter() });
        assert_eq!(l.trades.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["t2", "t1"]);
        assert_eq!((l.total, l.instruments.len(), l.accounts.len(), l.setups.len()), (3, 2, 2, 1));
        assert_eq!(list(&[], &no_filter()).total, 0);
    }
}
