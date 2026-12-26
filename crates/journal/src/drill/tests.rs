use super::*;
use std::sync::OnceLock;
use traddy_market::registry::built_in;

fn gold() -> Instrument {
    built_in().into_iter().find(|i| i.id == "XAUUSD").unwrap()
}

/// Sixty synthetic trading days, built once because every test reads the same ones.
fn data() -> &'static Dataset {
    static DATA: OnceLock<Dataset> = OnceLock::new();
    DATA.get_or_init(|| {
        let p = GenerateParams { instrument_id: "XAUUSD".into(), seed: 5, days: 60, start: Some(utc(2026, 2, 2, 0, 0)), name: None };
        Dataset::generate(&p, &gold(), "secret-dataset", 1).unwrap()
    })
}

fn params(kind: &str, count: u32, seed: u64) -> DrillStartParams {
    DrillStartParams { kind: kind.into(), dataset_id: None, count, seed: Some(seed) }
}

fn start(kind: &str, count: u32, seed: u64) -> ApiResult<DrillState> {
    start_drill(&params(kind, count, seed), data(), &gold(), &SignalConfig::draft(), "d1", 77)
}

fn bars(d: &DrillState, item: &str, tf: Tf) -> DrillBars {
    drill_bars(d, item, tf, data(), &gold(), &SignalConfig::draft()).unwrap()
}

fn calendar() -> NewsIndex {
    let d = data();
    let at = |day: i64| d.meta.from + day * DAY + 13 * HOUR + 30 * MINUTE;
    let events = (10..70).filter(|x| session_at(at(*x)) != SessionName::Closed).map(|x| NewsRef {
        event_id: format!("evt-{x}"),
        at: at(x),
        title: "US Payrolls".into(),
        impact: Impact::High,
        currency: "USD".into(),
    });
    NewsIndex::new(events.collect(), Some((d.meta.from, d.meta.to)))
}

#[test]
fn waiting_is_right_between_40_and_65_percent_of_the_time() {
    let config = SignalConfig::draft();
    let scenes = find(data(), &gold(), &config, &NewsIndex::default());
    let ahead = horizon_bars(&config, data().meta.base_tf);
    let (_, wanted) = topic("mixed").unwrap();
    for seed in 0..60 {
        for count in [4, 5, 7, 10, 20, 50] {
            let d = choose(scenes.clone(), wanted, count, ahead, &mut Rng::new(seed)).unwrap();
            let waits = d.iter().filter(|s| s.reveal.right_answer == DrillAnswer::Wait).count();
            let share = waits as f64 / d.len() as f64;
            assert!((0.40..=0.65).contains(&share), "{waits} of {}", d.len());
            assert!(d.len() >= 4 && d.len() <= count);
            assert!(count > 10 || d.len() == count, "sixty days hold {count} decisions");
            for (i, a) in d.iter().enumerate() {
                assert!(d[..i].iter().all(|b| a.bar.abs_diff(b.bar) > ahead), "one reveal must not answer another item");
            }
        }
    }
}

/// The answer must be what the engine says when it has seen nothing past the decision.
#[test]
fn right_answers_are_the_definitions_at_that_moment_without_looking_ahead() {
    let mut kinds = std::collections::BTreeSet::new();
    for seed in 0..2 {
        let d = start("mixed", 12, seed).unwrap();
        for (bar, r) in &d.hidden {
            let mut e = SignalEngine::new(&gold(), data().meta.base_tf, SignalConfig::draft());
            for b in &data().bars[..=*bar as usize] {
                e.on_bar(b);
            }
            assert_eq!(e.clock(), r.at);
            assert_eq!(e.wave().state, r.wave_state);
            let want = match (e.wave().state, e.wave().direction) {
                (WaveState::WaveConfirmed, Some(Direction::Long)) => DrillAnswer::Long,
                (WaveState::WaveConfirmed, Some(Direction::Short)) => DrillAnswer::Short,
                _ => DrillAnswer::Wait,
            };
            assert_eq!(r.right_answer, want, "{r:?}");
            assert!(r.outcome_atr.is_finite() && r.why.contains("not approved"));
            assert!(r.right_answer != DrillAnswer::Wait || r.reached_target.is_none());
            kinds.insert(r.why.split('.').next().unwrap().to_string());
        }
    }
    assert!(kinds.len() >= 3, "a mix of situations: {kinds:?}");
}

#[test]
fn nothing_leaks_before_the_answer() {
    let d = start("mixed", 10, 3).unwrap();
    let news = calendar();
    for (i, item) in d.view.items.iter().enumerate() {
        for tf in [Tf::M5, Tf::M15, Tf::H1] {
            let b = drill_bars_with_news(&d, &item.id, tf, data(), &gold(), &SignalConfig::draft(), &news).unwrap();
            let view = serde_json::to_string(&(&d.view, item, &b)).unwrap();
            for word in ["XAU", "gold", "secret-dataset", "US Payrolls", "evt-", "USD", "right_answer", "outcome_atr", "WAVE_CONFIRMED"] {
                assert!(!view.contains(word), "{word} leaked in {tf:?}");
            }
            assert_eq!(b.hidden_after, None);
            assert!(b.overlays.waves.is_empty(), "a drawn wave is the answer");
            // Every number that can be a time lies outside the real data.
            let (from, to) = (data().meta.from - 14 * DAY, data().meta.to + 14 * DAY);
            let times = serde_json::to_string(&b).unwrap();
            for number in times.split(|c: char| !c.is_ascii_digit()).filter(|s| s.len() >= 12).filter_map(|s| s.parse::<i64>().ok()) {
                assert!(!(from..=to).contains(&number), "real time {number} leaked");
            }
            // The chart ends exactly at the decision, on the same weekday and session.
            let (bar, reveal) = &d.hidden[i];
            let by = shift(d.seed, i as u32, reveal.at);
            assert!(b.bars.t.iter().all(|t| *t < reveal.at + by));
            assert_eq!(b.overlays.as_of, reveal.at + by);
            assert!(b.overlays.swings.iter().all(|s| s.confirmed_at <= reveal.at + by));
            let last = *b.bars.c.last().unwrap();
            assert!((last - 10_000.0).abs() < 1e-3, "{last}");
            let real = data().bars[*bar as usize];
            assert!(b.bars.t.len() > 50 && b.bars.v.len() == b.bars.t.len());
            if tf == data().meta.base_tf {
                assert_eq!(*b.bars.t.last().unwrap(), real.t + by);
                let k = 10_000.0 / gold().to_price(real.c);
                assert!((b.bars.h.last().unwrap() - gold().to_price(real.h) * k).abs() < 1e-3, "shape is kept");
            }
        }
    }
}

#[test]
fn after_the_answer_the_future_opens_for_that_item_only() {
    let mut d = start("mixed", 6, 9).unwrap();
    let before = bars(&d, "item-1", Tf::M5);
    let right = d.hidden[0].1.right_answer;
    answer_drill(&mut d, "item-1", right, 4_000, 100).unwrap();
    let after = bars(&d, "item-1", Tf::M5);
    let cut = after.hidden_after.unwrap();
    assert_eq!(after.bars.instrument_id, "XAUUSD");
    assert_eq!(cut, before.overlays.as_of, "the chart must not jump");
    assert!(after.bars.t.iter().filter(|t| **t >= cut).count() >= 24);
    assert_eq!(before.bars.t.last(), after.bars.t.iter().rfind(|t| **t < cut));
    let r = d.view.items[0].reveal.clone().unwrap();
    assert_eq!((r.instrument_id.as_str(), r.points), ("XAUUSD", 1.0));
    assert!(d.view.items[1..].iter().all(|i| i.reveal.is_none()));
    assert_eq!(bars(&d, "item-2", Tf::M5).hidden_after, None);
    assert_eq!(bars(&d, "item-2", Tf::M5).bars.instrument_id, "");
}

#[test]
fn points_scores_and_one_answer_only() {
    let mut d = start("mixed", 10, 4).unwrap();
    assert!(drill_scores(&[d.clone()]).is_empty());
    let right: Vec<DrillAnswer> = d.hidden.iter().map(|h| h.1.right_answer).collect();
    let trades = right.iter().filter(|r| **r != DrillAnswer::Wait).count();
    let ids: Vec<String> = d.view.items.iter().map(|i| i.id.clone()).collect();
    // Always waiting: full points on waits, 0.4 on trades.
    for id in &ids {
        answer_drill(&mut d, id, DrillAnswer::Wait, -5, 500).unwrap();
    }
    let want = (ids.len() - trades) as f64 + 0.4 * trades as f64;
    assert!((d.view.points - want).abs() < 1e-9);
    assert_eq!((d.view.answered, d.view.finished_at, d.view.items[0].answered_ms), (10, Some(500), Some(0)));
    let e = answer_drill(&mut d, &ids[0], DrillAnswer::Long, 1, 1).unwrap_err();
    assert!(e.message.contains("already"));
    assert!(answer_drill(&mut d, "nope", DrillAnswer::Long, 1, 1).is_err());
    let mut wrong = start("mixed", 4, 4).unwrap();
    let i = wrong.hidden.iter().position(|h| h.1.right_answer == DrillAnswer::Wait).unwrap();
    answer_drill(&mut wrong, &format!("item-{}", i + 1), DrillAnswer::Long, 1, 1).unwrap();
    let s = drill_scores(&[d.clone(), wrong]);
    assert_eq!(s.iter().map(|s| (s.at, s.n)).collect::<Vec<_>>(), [(77, 1), (500, 10)], "oldest first");
    assert_eq!((s[0].score_pct, s[0].waited_right_pct), (0.0, Some(0.0)));
    assert_eq!(s[1].waited_right_pct, Some(100.0));
    assert!((s[1].score_pct - want * 10.0).abs() < 1e-9);
}

#[test]
fn the_seed_decides_everything() {
    let a = start("mixed", 10, 11).unwrap();
    assert_eq!(a, start("mixed", 10, 11).unwrap());
    assert_eq!(bars(&a, "item-3", Tf::M15), bars(&start("mixed", 10, 11).unwrap(), "item-3", Tf::M15));
    assert_ne!(a.hidden, start("mixed", 10, 12).unwrap().hidden);
    let json = serde_json::to_string(&a).unwrap();
    assert_eq!(serde_json::from_str::<DrillState>(&json).unwrap(), a);
}

#[test]
fn news_practice_waits_near_releases() {
    assert_eq!(start("news_windows", 6, 1).unwrap_err().code, "unavailable");
    let news = calendar();
    let d = start_drill_with_news(&params("news_window", 8, 1), data(), &gold(), &SignalConfig::draft(), &news, "d", 1).unwrap();
    let near: Vec<_> = d.hidden.iter().filter(|h| news.context(h.1.at, 15).blackout).collect();
    assert!(near.len() >= 3);
    assert!(near.iter().all(|h| h.1.right_answer == DrillAnswer::Wait && h.1.why.contains("Payrolls")));
}

#[test]
fn every_kind_starts_and_bad_requests_explain_themselves() {
    for kind in ["mixed", "confirmation", "wick_breaks", "corrections", "patience", "premature_entry", "revenge", "unplanned"] {
        if let Err(e) = start(kind, 6, 2) {
            assert_eq!(e.code, "unavailable", "{kind}: {e}");
        }
    }
    let config = SignalConfig::draft();
    for (kind, count) in [("poker", 10), ("mixed", 0), ("mixed", 3), ("mixed", 51), ("mixed", u32::MAX)] {
        let e = start(kind, count, 1).unwrap_err();
        assert!(e.code == "invalid" && e.hint.is_some(), "{e}");
    }
    let mut empty = data().clone();
    empty.bars.truncate(1);
    assert_eq!(start_drill(&params("mixed", 10, 1), &empty, &gold(), &config, "x", 1).unwrap_err().code, "unavailable");
    empty.bars.clear();
    assert!(start_drill(&params("mixed", 10, 1), &empty, &gold(), &config, "x", 1).is_err());
    let d = start("mixed", 6, 2).unwrap();
    assert!(drill_bars(&d, "item-1", Tf::M5, &empty, &gold(), &config).is_err(), "changed data must not panic");
    assert!(drill_bars(&d, "item-99", Tf::M5, data(), &gold(), &config).is_err());
    let other = built_in().into_iter().find(|i| i.id == "US30").unwrap();
    assert!(drill_bars(&d, "item-1", Tf::M5, data(), &other, &config).is_err());
    for tf in Tf::ALL {
        let r = drill_bars(&d, "item-1", tf, data(), &gold(), &config);
        assert_eq!(r.is_ok(), tf >= data().meta.base_tf, "{tf:?}");
    }
}
