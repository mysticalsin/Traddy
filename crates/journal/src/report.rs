//! The journal's figures: one filtered set of trades, cut every way the interface shows.
use crate::filter::{NONE_KEY, matches};
use traddy_domain::*;

/// Fixed so the same trades always give the same intervals.
const SEED: u64 = 20_260_101;
const MAX_CURVE_POINTS: usize = 2_000;
/// Below this an average says little; the interval is wide and the report says so.
pub const SMALL_SAMPLE: usize = 30;

pub fn report(trades: &[Trade], filter: &TradeFilter, playbooks: &[Playbook], notes: &[DayNote], starting_balance_micros: i64) -> JournalReport {
    let mut set: Vec<Trade> = trades.iter().filter(|t| matches(t, filter)).cloned().collect();
    set.sort_by(|a, b| (a.exit_at, a.entry_at, &a.id).cmp(&(b.exit_at, b.entry_at, &b.id)));
    let by = |key: &dyn Fn(&Trade) -> Vec<(String, String)>| traddy_stats::buckets(&set, key, SEED);
    // Clock breakdowns read best in clock order.
    let by_clock = |key: &dyn Fn(&Trade) -> Vec<(String, String)>| {
        let mut b = by(key);
        b.sort_by(|a, b| a.key.cmp(&b.key));
        b
    };
    let pair = |k: &str| vec![(k.to_string(), k.to_string())];
    let names = |list: &[String]| list.iter().flat_map(|k| pair(k)).collect::<Vec<_>>();
    JournalReport {
        stats: traddy_stats::perf(&set, &traddy_stats::PerfInput { starting_balance_micros, seed: SEED, ..Default::default() }),
        equity: traddy_stats::thin(&traddy_stats::equity_from_trades(&set, starting_balance_micros), MAX_CURVE_POINTS),
        daily: days(&set, filter, notes),
        by_market_session: by(&|t| {
            let (k, l) = session_words(t.market_session);
            vec![(k.into(), l.into())]
        }),
        by_setup: by(&|t| match &t.setup {
            Some(s) => pair(s),
            None => vec![(NONE_KEY.into(), "No setup recorded".into())],
        }),
        by_instrument: by(&|t| pair(&t.instrument_id)),
        by_weekday: by_clock(&|t| {
            const NAMES: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
            let wd = weekday(Zone::NewYork.to_local(t.entry_at).div_euclid(DAY));
            vec![(wd.to_string(), NAMES[wd as usize % 7].into())]
        }),
        by_hour: by_clock(&|t| {
            let h = Zone::NewYork.to_local(t.entry_at).rem_euclid(DAY) / HOUR;
            vec![(format!("{h:02}"), format!("{h:02}:00"))]
        }),
        by_tag: by(&|t| names(&t.tags)),
        by_mistake: by(&|t| names(&t.mistakes)),
        by_playbook: by(&|t| match &t.playbook_id {
            Some(id) => {
                let name = playbooks.iter().find(|p| &p.id == id).map_or("Deleted playbook", |p| p.name.as_str());
                vec![(id.clone(), name.into())]
            }
            None => vec![(NONE_KEY.into(), "No playbook".into())],
        }),
        r_histogram: traddy_stats::r_histogram(&set),
        excursions: set
            .iter()
            .filter_map(|t| {
                let (mae_r, mfe_r, r) = (t.mae_r?, t.mfe_r?, t.r?);
                (mae_r.is_finite() && mfe_r.is_finite() && r.is_finite())
                    .then(|| ExcursionPoint { trade_id: t.id.clone(), mae_r, mfe_r, r })
            })
            .collect(),
        sources: by(&|t| {
            let (k, l) = source_words(t.source);
            vec![(k.into(), l.into())]
        }),
        warnings: warnings(&set),
    }
}

/// Results per trading date, with the trader's notes. A note on a day without trades still shows, as long as the
/// chosen dates include that day.
fn days(set: &[Trade], filter: &TradeFilter, notes: &[DayNote]) -> Vec<DayPnl> {
    let mut out = traddy_stats::daily(set);
    let first = filter.from.map(|t| iso_date(trading_date(t)));
    let last = filter.to.map(|t| iso_date(trading_date(t.saturating_sub(1))));
    for n in notes.iter().filter(|n| !n.text.trim().is_empty()) {
        if let Some(d) = out.iter_mut().find(|d| d.date == n.date) {
            d.note = Some(n.text.clone());
        } else if first.as_ref().is_none_or(|f| &n.date >= f) && last.as_ref().is_none_or(|l| &n.date <= l) {
            out.push(DayPnl { date: n.date.clone(), net_micros: 0, trades: 0, r: None, note: Some(n.text.clone()) });
        }
    }
    out.sort_by(|a, b| a.date.cmp(&b.date));
    out
}

fn warnings(set: &[Trade]) -> Vec<String> {
    let mut w = Vec::new();
    let n = set.len();
    if n == 0 {
        return w;
    }
    let were = |n: usize| if n == 1 { "was" } else { "were" };
    let reported = set.iter().filter(|t| t.source == TradeSource::Reported).count();
    if reported > 0 && reported < n {
        w.push(format!(
            "This mixes trades reported by a broker statement ({reported}) with simulated ones ({}). Filter by source before drawing conclusions.",
            n - reported
        ));
    }
    let backtest = set.iter().filter(|t| t.source == TradeSource::Backtest).count();
    if backtest > 0 && backtest + reported < n {
        w.push(format!("{backtest} of these trades {} made by a strategy test, not by you.", were(backtest)));
    }
    if n < SMALL_SAMPLE {
        w.push(format!("Only {n} {}. With fewer than {SMALL_SAMPLE}, luck decides most of these figures.", if n == 1 { "trade" } else { "trades" }));
    }
    let no_r = set.iter().filter(|t| t.r.is_none()).count();
    if no_r > 0 {
        w.push(format!("No stop on record for {no_r} of {n} trades. Without one there is no R, so every R figure leaves them out."));
    }
    let synthetic = set.iter().filter(|t| t.provenance == Provenance::Synthetic).count();
    if synthetic > 0 {
        w.push(format!("{synthetic} of {n} trades {} made on synthetic data, which says nothing about a real market.", were(synthetic)));
    }
    w
}

fn session_words(s: SessionName) -> (&'static str, &'static str) {
    match s {
        SessionName::Asia => ("asia", "Asia"),
        SessionName::London => ("london", "London"),
        SessionName::NewYork => ("new_york", "New York"),
        SessionName::LondonNewYork => ("london_new_york", "London and New York overlap"),
        SessionName::OffHours => ("off_hours", "Outside the main sessions"),
        SessionName::Closed => ("closed", "Market closed"),
    }
}

fn source_words(s: TradeSource) -> (&'static str, &'static str) {
    match s {
        TradeSource::Paper => ("paper", "Paper (simulated)"),
        TradeSource::Replay => ("replay", "Replay (simulated)"),
        TradeSource::Backtest => ("backtest", "Strategy test (simulated)"),
        TradeSource::Reported => ("reported", "Broker statement (reported)"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::*;

    fn note(date: &str) -> DayNote {
        DayNote { date: date.into(), text: format!("note {date}"), updated_at: 0 }
    }

    #[test]
    fn breakdowns_use_new_york_clocks_and_names() {
        // 13:30 UTC is 08:30 in New York on Friday 6 March and 09:30 on Monday 9 March, after the clocks change.
        let mut ts = vec![trade(1, utc(2026, 3, 6, 13, 30), 2.0), trade(2, utc(2026, 3, 9, 13, 30), -1.0)];
        ts[0].playbook_id = Some("p1".into());
        ts[0].tags = vec!["a".into(), "a".into()];
        ts[1].setup = None;
        let book = Playbook { id: "p1".into(), name: "Morning".into(), setup: String::new(), rules: vec![], notes: String::new(), updated_at: 0 };
        let r = report(&ts, &no_filter(), &[book], &[], 10_000_000_000);
        let labels = |b: &[Bucket]| b.iter().map(|b| format!("{}:{}", b.label, b.n)).collect::<Vec<_>>();
        assert_eq!(labels(&r.by_hour), ["08:00:1", "09:00:1"]);
        assert_eq!(labels(&r.by_weekday), ["Monday:1", "Friday:1"]);
        assert_eq!(labels(&r.by_tag), ["a:1"]);
        assert!(labels(&r.by_playbook).contains(&"Morning:1".to_string()));
        assert!(r.by_setup.iter().any(|b| b.key == NONE_KEY));
        assert_eq!((r.excursions.len(), r.stats.n, r.equity.len()), (2, 2, 3));
        assert_eq!(r.equity[2].equity_micros, 10_100_000_000);
    }

    #[test]
    fn day_notes_join_results_and_respect_the_dates() {
        let ts = [trade(1, utc(2026, 6, 3, 13, 0), 2.0)];
        let notes = [note("2026-06-03"), note("2026-06-04"), note("2026-07-01")];
        let filter = TradeFilter { from: Some(utc(2026, 6, 3, 0, 0)), to: Some(utc(2026, 6, 5, 0, 0)), ..no_filter() };
        let d = report(&ts, &filter, &[], &notes, 0).daily;
        assert_eq!(d.iter().map(|d| (d.date.as_str(), d.trades, d.note.is_some())).collect::<Vec<_>>(), [("2026-06-03", 1, true), ("2026-06-04", 0, true)]);
        assert_eq!(report(&ts, &no_filter(), &[], &notes, 0).daily.len(), 3);
    }

    #[test]
    fn warnings_name_every_reason_for_doubt() {
        let mut ts = clean(40);
        assert!(report(&ts, &no_filter(), &[], &[], 0).warnings.is_empty());
        ts.truncate(10);
        ts[0].source = TradeSource::Reported;
        ts[1].provenance = Provenance::Synthetic;
        ts[2].r = None;
        let r = report(&ts, &no_filter(), &[], &[], 0);
        let w = r.warnings.join("\n");
        for part in ["reported by a broker statement (1) with simulated ones (9)", "Only 10 trades", "No stop on record for 1 of 10 trades", "1 of 10 trades was made on synthetic"] {
            assert!(w.contains(part), "{part} missing in {w}");
        }
        assert_eq!(r.sources.iter().map(|b| b.n).sum::<u32>(), 10);
        assert_eq!(r.sources.len(), 2);
    }

    #[test]
    fn nothing_and_nonsense_do_not_break_it() {
        let r = report(&[], &no_filter(), &[], &[], 0);
        assert_eq!((r.stats.n, r.daily.len(), r.warnings.len()), (0, 0, 0));
        let mut t = trade(1, i64::MAX / 4, f64::NAN);
        t.net_micros = i64::MIN + 1;
        t.r = Some(f64::NAN);
        t.exit_at = 0;
        let r = report(&[t.clone(), t], &no_filter(), &[], &[], i64::MAX);
        assert!(r.excursions.is_empty());
    }
}
