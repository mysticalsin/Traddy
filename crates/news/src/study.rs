//! What price did after an event, compared with the same clock time on quiet days.
use crate::measure::{Anchor, Market, Reading};
use crate::{ledger, surprise, title, verdict};
use std::collections::{BTreeSet, HashSet};
use traddy_domain::*;
use traddy_market::Dataset;
use traddy_stats::mean_ci;

/// `ImpactWindow::minutes` of the window that runs to the end of the session (17:00 New York).
pub const SESSION_END: u32 = 0;
const WINDOWS: [u32; 8] = [1, 5, 15, 30, 60, 120, 240, SESSION_END];
const LONGEST: Ms = 240 * MINUTE;

fn read(a: &Anchor, minutes: u32) -> Option<Reading> {
    if minutes == SESSION_END { a.to_session_end() } else { a.after(minutes) }
}

fn mean(xs: &[f64]) -> Option<f64> {
    (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / xs.len() as f64)
}

/// Better or worse, from the title where that is plain and otherwise from the colour the calendar's own provider gave.
fn side_of(e: &NewsEvent) -> Surprise {
    match (e.surprise, e.provider_color.as_deref()) {
        (Surprise::Unknown, Some("green")) if e.actual.is_some() => Surprise::Better,
        (Surprise::Unknown, Some("red")) if e.actual.is_some() => Surprise::Worse,
        (s, _) => s,
    }
}

pub fn run(
    params: &ImpactParams,
    dataset: &Dataset,
    instrument: &Instrument,
    full: &[NewsEvent],
    beliefs: &[NewsHypothesis],
    wave_times: &[Ms],
) -> ApiResult<ImpactStudy> {
    let tf = dataset.meta.base_tf;
    if tf.minutes() > 15 {
        return Err(ApiError::invalid(format!("Bars of {} are too long to measure a news release.", tf.label()))
            .hint("Import bars of 15 minutes or less. 1-minute bars answer every window."));
    }
    let Some(last) = dataset.bars.last() else {
        return Err(ApiError::invalid("The dataset has no bars.").hint("Choose a dataset with prices around the releases."));
    };
    let clock = params.as_of.unwrap_or(last.t + tf.ms());
    let bars = &dataset.bars[..dataset.known_until(clock)];
    let market = Market { bars, tf: tf.ms(), clock };
    let synthetic = dataset.meta.provenance == Provenance::Synthetic;
    let ccy = ledger::currencies(instrument);

    // Results as they were known at the clock. Surprises are scored again from those alone.
    let mut known: Vec<NewsEvent> = full
        .iter()
        .filter(|e| ledger::relevant(e, &ccy) && params.as_of.is_none_or(|t| e.at <= t))
        .map(|e| params.as_of.map_or_else(|| e.clone(), |t| ledger::as_known(e, t)))
        .collect();
    known.sort_by(|a, b| (a.at, &a.id).cmp(&(b.at, &b.id)));
    surprise::score(&mut known);

    let wanted = title::key(&params.event);
    let exact = known.iter().any(|e| title::key(&e.title) == wanted);
    let found: Vec<&NewsEvent> = known
        .iter()
        .filter(|e| if exact { title::key(&e.title) == wanted } else { title::matches(&params.event, &e.title) })
        .collect();
    if found.is_empty() {
        let text = format!("The calendar has no \"{}\" release that concerns {}.", params.event.trim(), instrument.symbol);
        return Err(ApiError::new("not_found", text).hint("Import a calendar that covers this dataset, or pick a name from the event list."));
    }
    let mut titles: Vec<&str> = found.iter().map(|e| e.title.as_str()).collect();
    titles.sort_unstable();
    titles.dedup_by_key(|t| title::key(t));

    // The schedule is public in advance, so it may be used whole.
    let high: Vec<&NewsEvent> = full.iter().filter(|e| e.impact == Impact::High && ledger::relevant(e, &ccy)).collect();
    let leave_out = params.exclude_overlaps.unwrap_or(true);
    let mut waves: Vec<Ms> = wave_times.iter().copied().filter(|t| *t <= clock).collect();
    waves.sort_unstable();

    let mut samples = Vec::new();
    let mut used: Vec<(&NewsEvent, Anchor)> = Vec::new();
    let (mut seen, mut overlapping, mut together) = (HashSet::new(), 0u32, BTreeSet::new());
    for e in &found {
        // Two titles of one release, or the same release from two sources, are one observation.
        if !seen.insert(e.at) {
            continue;
        }
        let overlap = high.iter().find(|o| (e.at..=e.at + LONGEST).contains(&o.at) && !title::same_report(&o.title, &e.title));
        overlapping += u32::from(overlap.is_some());
        let anchor = if e.provenance == Provenance::Synthetic && !synthetic {
            Err("The calendar entry is synthetic and the prices are real.".to_string())
        } else if let Some(o) = overlap.filter(|_| leave_out) {
            Err(format!("{} came out {} minutes later, so the two effects cannot be told apart.", o.title, (o.at - e.at) / MINUTE))
        } else {
            market.anchor(e.at)
        };
        let from = waves.partition_point(|t| *t <= e.at);
        samples.push(ImpactSample {
            event_id: e.id.clone(),
            at: e.at,
            surprise: side_of(e),
            surprise_z: e.surprise_z,
            move_60: anchor.as_ref().ok().and_then(|a| a.after(60)).map(|r| r.moved),
            wave_after_min: waves.get(from).filter(|t| **t <= e.at + LONGEST).map(|t| ((t - e.at) / MINUTE) as u32),
            excluded: anchor.as_ref().err().cloned(),
        });
        if let Ok(a) = anchor {
            together.extend(high.iter().filter(|o| o.at == e.at && title::key(&o.title) != title::key(&e.title)).map(|o| o.title.as_str()));
            used.push((e, a));
        }
    }

    let quiet = quiet_moments(&market, full, &ccy, &found, &used);
    let matched: Vec<Anchor> = quiet.iter().filter_map(|t| market.anchor(*t).ok()).collect();

    let windows = WINDOWS
        .iter()
        .map(|&minutes| {
            let got: Vec<(Surprise, Reading)> = used.iter().filter_map(|(e, a)| Some((side_of(e), read(a, minutes)?))).collect();
            let base: Vec<f64> = matched.iter().filter_map(|a| read(a, minutes)).map(|r| r.moved).collect();
            let side = |want: Option<Surprise>| -> Vec<f64> {
                got.iter().filter(|(s, _)| want.is_none_or(|w| w == *s)).map(|(_, r)| r.moved).collect()
            };
            // Single releases are weeks apart, so they are resampled one by one.
            let ci = |xs: &[f64]| mean_ci(xs, 1, minutes as u64 + 1);
            let all = side(None);
            let size = |xs: &[f64]| mean(&xs.iter().map(|x| x.abs()).collect::<Vec<_>>());
            ImpactWindow {
                minutes,
                all: ci(&all),
                better: ci(&side(Some(Surprise::Better))),
                worse: ci(&side(Some(Surprise::Worse))),
                matched: ci(&base),
                size_ratio: size(&all).zip(size(&base)).filter(|(_, b)| *b > 0.0).map(|(a, b)| a / b),
                avg_up_excursion: mean(&got.iter().map(|(_, r)| r.up).collect::<Vec<_>>()),
                avg_down_excursion: mean(&got.iter().map(|(_, r)| r.down).collect::<Vec<_>>()),
            }
        })
        .collect();

    let hour: Vec<(Surprise, Option<f64>)> = used.iter().map(|(e, a)| (side_of(e), a.after(60).map(|r| r.moved))).collect();
    let hypotheses = beliefs
        .iter()
        .filter(|b| b.instrument_id.eq_ignore_ascii_case(&instrument.id) && titles.iter().any(|t| title::matches(&b.event, t)))
        .map(|b| verdict::judge(b, titles[0], &hour, synthetic))
        .collect();

    let mut caveats = Vec::new();
    if synthetic {
        caveats.push("The prices are synthetic. This shows how the study works and says nothing about a real market.".into());
    }
    if found.iter().any(|e| e.provenance == Provenance::Synthetic) {
        caveats.push("The calendar values are synthetic: invented numbers on a plausible schedule.".into());
    }
    caveats.push(format!(
        "{} time windows were tested, so one may look special by chance. Beliefs are judged on the 60-minute window only.",
        WINDOWS.len()
    ));
    caveats.push("Moves are measured in average 15-minute ranges. Spread and slippage around the release are not included.".into());
    if used.len() < verdict::MIN_EVENTS {
        caveats.push(format!("Only {} releases could be measured. Treat every number here as an anecdote.", used.len()));
    }
    if !together.is_empty() {
        let list = together.into_iter().collect::<Vec<_>>().join(", ");
        caveats.push(format!("Published at the same moment, so included in the move: {list}."));
    }
    if used.iter().any(|(e, _)| side_of(e) != e.surprise) {
        caveats.push("Whether a high number is good news is not settled for this release, so better and worse follow the colours in your calendar file.".into());
    }
    if titles.len() > 1 {
        caveats.push(format!("\"{}\" matches {} different releases. Pick one for a cleaner answer.", params.event.trim(), titles.len()));
    }
    if overlapping > 0 && !leave_out {
        caveats.push(format!("{overlapping} releases had another high-impact release within four hours and were kept, as you asked."));
    }
    if matched.is_empty() {
        caveats.push("There were no quiet days at the same clock time to compare with.".into());
    }
    if tf != Tf::M1 {
        caveats.push(format!("The bars are {} long, so shorter windows are empty.", tf.label()));
    }
    Ok(ImpactStudy {
        event: if titles.len() == 1 { titles[0].to_string() } else { params.event.trim().to_string() },
        dataset_id: dataset.meta.id.clone(),
        instrument_id: instrument.id.clone(),
        provenance: dataset.meta.provenance,
        events_found: samples.len() as u32,
        events_used: used.len() as u32,
        windows,
        samples,
        hypotheses,
        caveats,
    })
}

/// The releases' New York clock times on weekdays the calendar covers and shows no high-impact event on.
fn quiet_moments(market: &Market, full: &[NewsEvent], ccy: &[String], found: &[&NewsEvent], used: &[(&NewsEvent, Anchor)]) -> Vec<Ms> {
    let day = |t: Ms| Zone::NewYork.to_local(t).div_euclid(DAY);
    let busy: BTreeSet<i64> = full
        .iter()
        .filter(|e| e.impact == Impact::High && ledger::relevant(e, ccy))
        .map(|e| day(e.at))
        .chain(found.iter().map(|e| day(e.at)))
        .collect();
    let (Some(a), Some(b)) = (market.bars.first(), market.bars.last()) else { return vec![] };
    // Outside the calendar nobody knows whether a day was quiet.
    let covered = full.iter().map(|e| day(e.at));
    let (Some(from), Some(to)) = (covered.clone().min(), covered.max()) else { return vec![] };
    let times: BTreeSet<Ms> = used.iter().map(|(e, _)| Zone::NewYork.to_local(e.at).rem_euclid(DAY)).collect();
    (day(a.t).max(from)..=day(b.t).min(to))
        .filter(|d| (1..=5).contains(&weekday(*d)) && !busy.contains(d))
        .flat_map(|d| times.iter().map(move |tod| Zone::NewYork.from_local(d * DAY + tod)))
        .filter(|t| *t <= market.clock)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::tests::{event, instrument};

    const TITLE: &str = "ISM Manufacturing PMI";

    /// Minute bars for `weeks` weeks from Monday 2 February 2026, Monday to Friday, wobbling around a level.
    /// Every release moves price by +40 ticks (better) or -40 (worse) within its first minute, for good.
    fn dataset(weeks: i64, releases: &[NewsEvent], provenance: Provenance) -> Dataset {
        let first = days_from_civil(Date { y: 2026, m: 2, d: 2 });
        let (mut bars, mut level) = (Vec::new(), 10_000i64);
        for d in first..first + weeks * 7 {
            if !(1..=5).contains(&weekday(d)) {
                continue;
            }
            let open = Zone::NewYork.from_local(d * DAY);
            for i in 0..17 * 60 {
                let t = open + i * MINUTE;
                let was = level;
                if let Some(e) = releases.iter().find(|e| e.at == t) {
                    level += if e.actual > e.forecast { 40 } else { -40 };
                }
                bars.push(Bar { t, o: was, h: was.max(level) + 5, l: was.min(level) - 5, c: level, v: 1, s: 0 });
            }
        }
        let (from, to) = (bars[0].t, bars[bars.len() - 1].t + MINUTE);
        Dataset {
            meta: DatasetMeta {
                id: "d".into(), name: "d".into(), instrument_id: "US30".into(), base_tf: Tf::M1, provenance, source: "test".into(),
                source_sha256: None, content_hash: String::new(), bars: bars.len() as u32, from, to, created_at: 0, zone: Zone::Utc,
                license_note: String::new(), verdict: QualityVerdict::Usable, seed: None, labelled: false,
            },
            quality: QualityReport {
                dataset_id: "d".into(), bars: 0, expected_bars: 0, coverage_pct: 100.0, gaps: vec![], unexpected_missing: 0,
                duplicates_dropped: 0, out_of_order_fixed: 0, invalid_dropped: 0, spikes: vec![], has_volume: true, has_spread: false,
                verdict: QualityVerdict::Usable, notes: vec![],
            },
            bars,
            truth: vec![],
        }
    }

    /// One release every Tuesday at 10:00 New York, across the March clock change, alternating better and worse.
    fn releases(n: i64) -> Vec<NewsEvent> {
        let tuesday = days_from_civil(Date { y: 2026, m: 2, d: 3 });
        (0..n)
            .map(|i| {
                let at = Zone::NewYork.from_local((tuesday + 7 * i) * DAY + 10 * HOUR);
                event(TITLE, at, Some(if i % 2 == 0 { 51.0 } else { 49.0 }), Some(50.0))
            })
            .collect()
    }

    fn ask(as_of: Option<Ms>) -> ImpactParams {
        ImpactParams { event: "ism manufacturing pmi".into(), dataset_id: "d".into(), exclude_overlaps: None, as_of }
    }

    fn belief(up: PriceMove, down: PriceMove) -> NewsHypothesis {
        let (mut b, _) = crate::parse_beliefs("## US30\nISM Manufacturing PMI", "Example");
        (b[0].if_better, b[0].if_worse) = (Some(up), Some(down));
        b.remove(0)
    }

    fn us30() -> Instrument {
        instrument("US30", "us30", "USD")
    }

    #[test]
    fn a_colour_settles_what_the_title_leaves_open() {
        let mut l = releases(13);
        l.iter_mut().for_each(|e| e.title = "CPI m/m".into());
        let d = dataset(13, &l, Provenance::Imported);
        let mut b = belief(PriceMove::Up, PriceMove::Down);
        b.event = "CPI m/m".into();
        let ask = ImpactParams { event: "CPI m/m".into(), ..ask(None) };
        let go = |l: &[NewsEvent]| run(&ask, &d, &us30(), l, std::slice::from_ref(&b), &[]).unwrap();
        let plain = go(&l);
        assert_eq!(plain.hypotheses[0].verdict, HypothesisVerdict::TooFewEvents);
        assert!(!plain.caveats.iter().any(|c| c.contains("colours")));
        l.iter_mut().for_each(|e| e.provider_color = Some(if e.actual > e.forecast { "green" } else { "red" }.into()));
        let told = go(&l);
        assert_eq!(told.hypotheses[0].verdict, HypothesisVerdict::Agrees);
        assert!(told.caveats.iter().any(|c| c.contains("colours")));
    }

    #[test]
    fn a_planted_effect_is_found_and_the_belief_is_judged() {
        let l = releases(13);
        let d = dataset(13, &l, Provenance::Imported);
        let beliefs = [belief(PriceMove::Up, PriceMove::Down), belief(PriceMove::Down, PriceMove::Up)];
        let waves = [l[0].at, l[0].at + 90 * MINUTE, l[1].at + 241 * MINUTE];
        let s = run(&ask(None), &d, &us30(), &l, &beliefs, &waves).unwrap();
        assert_eq!((s.events_found, s.events_used, s.windows.len()), (13, 13, 8));
        for w in &s.windows {
            let (b, x) = (w.better.as_ref().unwrap(), w.worse.as_ref().unwrap());
            assert!((b.value - 4.0).abs() < 1e-9 && (x.value + 4.0).abs() < 1e-9, "{} {}", w.minutes, b.value);
            assert_eq!((b.n, x.n), (7, 6));
            assert_eq!(w.matched.as_ref().unwrap().value, 0.0);
            // 13 weeks have 65 weekdays; 13 are release days and the calendar covers Tuesday 1 to Tuesday 13.
            assert_eq!(w.matched.as_ref().unwrap().n, 48);
        }
        let verdicts: Vec<_> = s.hypotheses.iter().map(|h| h.verdict).collect();
        assert_eq!(verdicts, [HypothesisVerdict::Agrees, HypothesisVerdict::Disagrees]);
        // A wave confirmed at the release itself came from before it; one after four hours is too late.
        assert_eq!((s.samples[0].wave_after_min, s.samples[1].wave_after_min), (Some(90), None));
        assert!(s.caveats.iter().any(|c| c.contains("8 time windows")) && !s.caveats.iter().any(|c| c.contains("synthetic")));
        let s = run(&ask(None), &dataset(13, &l, Provenance::Synthetic), &us30(), &l, &beliefs, &[]).unwrap();
        assert!(s.caveats[0].contains("synthetic") && s.hypotheses[0].evidence.as_ref().unwrap().contains("synthetic"));
    }

    #[test]
    fn nothing_after_the_clock_changes_the_answer() {
        let l = releases(10);
        let d = dataset(10, &l, Provenance::Imported);
        let clock = l[5].at + 30 * MINUTE;
        let a = run(&ask(Some(clock)), &d, &us30(), &l, &[], &[clock + MINUTE]).unwrap();
        // Rewrite everything that comes later: prices, results, a revision learned later.
        let (mut l2, mut d2) = (l.clone(), d.clone());
        for e in &mut l2 {
            if e.at > clock {
                e.actual = Some(999.0);
            }
            e.revisions.push(NewsRevision { at: clock + 1, field: "actual".into(), before: e.actual, after: Some(-999.0) });
        }
        for b in d2.bars.iter_mut().filter(|b| b.t + MINUTE > clock) {
            (b.o, b.h, b.l, b.c) = (1, 99_999, 1, 5);
        }
        assert_eq!(a, run(&ask(Some(clock)), &d2, &us30(), &l2, &[], &[]).unwrap());
        assert_eq!((a.events_found, a.samples[5].move_60, a.samples[5].wave_after_min), (6, None, None));
        assert!(a.windows[3].all.as_ref().unwrap().n == 6 && a.windows[4].all.as_ref().unwrap().n == 5);
    }

    #[test]
    fn overlaps_are_listed_and_left_out_but_one_report_is_not_its_own_overlap() {
        let mut l = releases(4);
        let d = dataset(4, &l, Provenance::Imported);
        l.push(event("FOMC Statement", l[0].at + 240 * MINUTE, None, None));
        l.push(event("Retail Sales m/m", l[1].at + 241 * MINUTE, None, None));
        l.push(event("ISM Manufacturing Prices", l[2].at, None, None));
        let mut euro = event("Euro Rate", l[3].at, None, None);
        euro.currency = "EUR".into();
        l.push(euro);
        let s = run(&ask(None), &d, &us30(), &l, &[], &[]).unwrap();
        assert_eq!((s.events_found, s.events_used), (4, 3));
        assert!(s.samples[0].excluded.as_ref().unwrap().contains("FOMC Statement"));
        assert!(s.caveats.iter().any(|c| c.contains("ISM Manufacturing Prices")));
        let mut p = ask(None);
        p.exclude_overlaps = Some(false);
        let s = run(&p, &d, &us30(), &l, &[], &[]).unwrap();
        assert!(s.events_used == 4 && s.caveats.iter().any(|c| c.contains("as you asked")));
    }

    #[test]
    fn odd_input_gets_a_sentence_or_an_empty_answer() {
        let l = releases(2);
        let d = dataset(1, &l, Provenance::Imported);
        let s = run(&ask(None), &d, &us30(), &l, &[belief(PriceMove::Up, PriceMove::Down)], &[]).unwrap();
        assert_eq!((s.events_found, s.events_used), (2, 1));
        assert_eq!(s.hypotheses[0].verdict, HypothesisVerdict::TooFewEvents);
        assert!(s.samples[1].excluded.is_some());

        let mut p = ask(None);
        p.event = "Moon Phase".into();
        assert_eq!(run(&p, &d, &us30(), &l, &[], &[]).unwrap_err().code, "not_found");
        p.event = String::new();
        assert!(run(&p, &d, &us30(), &l, &[], &[]).is_err());
        assert!(run(&ask(None), &d, &us30(), &[], &[], &[]).is_err());
        let mut e = d.clone();
        e.bars.clear();
        assert!(run(&ask(None), &e, &us30(), &l, &[], &[]).is_err());
        let mut one = d.clone();
        one.bars.truncate(1);
        assert_eq!(run(&ask(None), &one, &us30(), &l, &[], &[]).unwrap().events_used, 0);
        let mut long = d.clone();
        long.meta.base_tf = Tf::H1;
        assert!(run(&ask(None), &long, &us30(), &l, &[], &[]).unwrap_err().hint.is_some());

        // Invented results must not be measured against real prices.
        let mut fake = l.clone();
        fake.iter_mut().for_each(|e| e.provenance = Provenance::Synthetic);
        let s = run(&ask(None), &d, &us30(), &fake, &[], &[]).unwrap();
        assert!(s.events_used == 0 && s.samples[0].excluded.as_ref().unwrap().contains("synthetic"));
    }
    /// The generator's own market with the matching calendar, in every instrument.
    #[test]
    fn generated_markets_and_calendars_fit_together() {
        for i in traddy_market::registry::built_in().iter().filter(|i| ["US30", "XAUUSD", "USDJPY"].contains(&i.id.as_str())) {
            let g = GenerateParams { instrument_id: i.id.clone(), seed: 5, days: 30, start: Some(utc(2026, 3, 2, 0, 0)), name: None };
            let d = Dataset::generate(&g, i, "d", 0).unwrap();
            let l = crate::synthetic(d.meta.from, d.meta.to, 5);
            let mut p = ask(None);
            p.event = "Initial Jobless Claims".into();
            let s = run(&p, &d, i, &l, &[], &[]).unwrap();
            assert!(s.events_used >= 4 && s.windows.iter().all(|w| w.all.is_some() && w.matched.is_some()), "{} {s:?}", i.id);
            assert!(s.caveats[0].contains("synthetic") && s.provenance == Provenance::Synthetic);
        }
    }
}
