use super::*;
use crate::registry::built_in;

fn make(id: &str, seed: u64, days: u32, start: Option<Ms>) -> Generated {
    let i = built_in().into_iter().find(|i| i.id == id).unwrap();
    let p = GenerateParams { instrument_id: id.into(), seed, days, start, name: None };
    generate(&p, &i).unwrap()
}

/// Correlation of 15-minute close-to-close moves over the bars both have.
fn correlation(a: &[Bar], b: &[Bar]) -> f64 {
    let (a, b) = (resample::resample(a, Tf::M1, Tf::M15), resample::resample(b, Tf::M1, Tf::M15));
    let bt: std::collections::HashMap<Ms, i64> = b.iter().map(|x| (x.t, x.c)).collect();
    let pairs: Vec<(f64, f64)> =
        a.iter().filter_map(|x| bt.get(&x.t).map(|c| ((x.c as f64).ln(), (*c as f64).ln()))).collect();
    let r: Vec<(f64, f64)> = pairs.windows(2).map(|w| (w[1].0 - w[0].0, w[1].1 - w[0].1)).collect();
    let n = r.len() as f64;
    let (mx, my) = (r.iter().map(|x| x.0).sum::<f64>() / n, r.iter().map(|x| x.1).sum::<f64>() / n);
    let cov: f64 = r.iter().map(|x| (x.0 - mx) * (x.1 - my)).sum();
    let (vx, vy): (f64, f64) = (r.iter().map(|x| (x.0 - mx).powi(2)).sum(), r.iter().map(|x| (x.1 - my).powi(2)).sum());
    cov / (vx * vy).sqrt()
}

#[test]
fn every_open_minute_has_exactly_one_valid_bar() {
    // Two ranges that contain the autumn and spring clock changes.
    for start in [utc(2026, 3, 2, 12, 0), utc(2026, 10, 26, 12, 0)] {
        for i in built_in() {
            let p = GenerateParams { instrument_id: i.id.clone(), seed: 3, days: 15, start: Some(start), name: None };
            let g = generate(&p, &i).unwrap();
            let mut want = calendar::next_open(&i.hours, trading_day_start(start));
            for b in &g.bars {
                assert_eq!(b.t, want, "{} {}", i.id, iso_minute(want));
                assert!(b.is_valid() && b.v > 0 && b.s > 0, "{} {b:?}", i.id);
                want = calendar::next_open(&i.hours, b.t + MINUTE);
            }
            let end = g.bars.last().unwrap().t + MINUTE;
            assert_eq!(iso_date(trading_date(end - MINUTE)), iso_date(trading_date(start + 18 * DAY)), "{}", i.id);
        }
    }
}

#[test]
fn same_seed_same_bars() {
    let (a, b, c) = (make("XAUUSD", 9, 20, None), make("XAUUSD", 9, 20, None), make("XAUUSD", 10, 20, None));
    assert!(a.bars == b.bars && a.truth == b.truth);
    assert_ne!(a.bars, c.bars);
    // Longer data starts with the shorter data, so extending a practice market does not rewrite its past.
    let long = make("XAUUSD", 9, 40, None);
    assert!(long.bars.starts_with(&a.bars));
}

#[test]
fn markets_move_together_the_right_way() {
    for seed in [1, 2, 3, 77] {
        let get = |id| make(id, seed, 60, None).bars;
        let (gold, silver, dow, nas, yen) = (get("XAUUSD"), get("XAGUSD"), get("US30"), get("NAS100"), get("USDJPY"));
        let gs = correlation(&gold, &silver);
        let dn = correlation(&dow, &nas);
        let gy = correlation(&gold, &yen);
        let gd = correlation(&gold, &dow);
        println!("seed {seed}: gold/silver {gs:.2} dow/nasdaq {dn:.2} gold/yen {gy:.2} gold/dow {gd:.2}");
        assert!((0.6..0.97).contains(&gs), "{gs}");
        assert!((0.6..0.97).contains(&dn), "{dn}");
        assert!((-0.7..-0.12).contains(&gy), "{gy}");
        assert!(gd.abs() < 0.3, "{gd}");
        assert!(correlation(&gold, &get("GC")) > 0.97);
        assert!(correlation(&yen, &get("6J")) < -0.95, "6J is the other way round");
    }
}

#[test]
fn looks_like_a_market() {
    let anchors = [("XAUUSD", 400_000.0), ("XAGUSD", 50_000.0), ("US30", 450_000.0), ("NAS100", 240_000.0), ("USDJPY", 150_000.0)];
    for (id, anchor) in anchors {
        let bars = make(id, 5, 60, None).bars;
        let far = bars.iter().map(|b| (b.c as f64 / anchor - 1.0).abs()).fold(0.0, f64::max);
        assert!(far < 0.35 && far > 0.01, "{id} strays {far}");
        let mean = |f: &dyn Fn(&&Bar) -> bool, g: &dyn Fn(&Bar) -> f64| {
            let v: Vec<f64> = bars.iter().filter(f).map(g).collect();
            v.iter().sum::<f64>() / v.len() as f64
        };
        let in_session = |s: SessionName| move |b: &&Bar| session_at(b.t) == s;
        let (busy, asia) = (in_session(SessionName::LondonNewYork), in_session(SessionName::Asia));
        assert!(mean(&busy, &|b| b.range() as f64) > 1.5 * mean(&asia, &|b| b.range() as f64), "{id} range");
        assert!(mean(&busy, &|b| b.v as f64) > 1.5 * mean(&asia, &|b| b.v as f64), "{id} volume");
        let quiet = in_session(SessionName::OffHours);
        assert!(mean(&quiet, &|b| b.s as f64) > 1.3 * mean(&busy, &|b| b.s as f64), "{id} spread");
        // Volume follows movement, minute by minute.
        let average = mean(&busy, &|b| b.range() as f64);
        let active = |b: &&Bar| busy(b) && b.range() as f64 > 1.5 * average;
        assert!(mean(&active, &|b| b.v as f64) > 1.2 * mean(&busy, &|b| b.v as f64), "{id} activity");
    }
    let gold = make("XAUUSD", 5, 60, None).bars;
    let daily = resample::resample(&gold, Tf::M1, Tf::D1);
    let range = daily.iter().map(|b| b.range() as f64 / b.c as f64).sum::<f64>() / daily.len() as f64;
    println!("gold daily range {:.2}%", range * 100.0);
    assert!((0.008..0.035).contains(&range), "{range}");
    // Weekends leave gaps between Friday's close and Sunday's open.
    let gaps = gold.windows(2).filter(|w| w[1].t - w[0].t > DAY).map(|w| (w[1].o - w[0].c).abs()).collect::<Vec<_>>();
    assert!(gaps.len() == 11 && gaps.iter().filter(|g| **g > 100).count() >= 6, "{gaps:?}");
}

#[test]
fn news_minutes_are_loud_and_on_new_york_time() {
    let bars = make("XAUUSD", 11, 260, None).bars;
    let average = bars.iter().map(|b| b.range()).sum::<i64>() / bars.len() as i64;
    let minute = |b: &Bar| Zone::NewYork.to_local(b.t).rem_euclid(DAY) / MINUTE;
    let loud: Vec<&Bar> = bars.iter().filter(|b| b.range() > 7 * average && b.s > 60).collect();
    let on_time = loud.iter().filter(|b| matches!(minute(b), 510..=515 | 600..=605)).count();
    assert!(loud.len() >= 20 && on_time == loud.len(), "{on_time} of {}", loud.len());
}

#[test]
fn truth_is_plentiful_ordered_and_visible() {
    for i in built_in() {
        for seed in [1, 2, 3] {
            let g = make(&i.id, seed, 60, None);
            let good = g.truth.iter().filter(|w| w.genuine).count();
            let bad = g.truth.len() - good;
            println!("{} seed {seed}: {good} genuine, {bad} decoys", i.id);
            // A fund open 6.5 hours a day cannot hold as many whole waves.
            let least = if i.kind == InstrumentKind::Etf { 3 } else { 24 };
            assert!(good >= least && bad >= least, "{} {good} {bad}", i.id);
            assert!(g.truth.iter().all(|w| w.start < w.end));
            assert!(g.truth.windows(2).all(|w| w[0].end <= w[1].start), "{} waves overlap", i.id);
            for w in &g.truth {
                // Entering at the origin pays in a genuine wave and loses in a decoy.
                let at = |t: Ms| g.bars[g.bars.partition_point(|b| b.t < t).min(g.bars.len() - 1)].c;
                let gain = (at(w.end) - at(w.start)) * w.direction.sign();
                assert!((gain > 0) == w.genuine, "{} {w:?} {gain}", i.id);
            }
        }
    }
}

#[test]
fn bad_requests_are_refused_in_words() {
    let gold = built_in().remove(0);
    let p = |days, start| GenerateParams { instrument_id: "XAUUSD".into(), seed: 1, days, start, name: None };
    for (days, start) in [(4, None), (261, None), (0, None), (5, Some(Ms::MAX)), (5, Some(-1))] {
        assert!(generate(&p(days, start), &gold).is_err_and(|e| e.hint.is_some()), "{days} {start:?}");
    }
    let odd = Instrument { underlying: "oil".into(), ..gold.clone() };
    assert!(generate(&p(5, None), &odd).is_err());
    assert!(generate(&p(5, None), &Instrument { tick_size: 0.0, ..gold.clone() }).is_err());
    // A start on a Saturday moves to the next trading day, and the extremes still work.
    assert_eq!(weekday(generate(&p(5, Some(utc(2026, 1, 10, 12, 0))), &gold).unwrap().bars[0].t.div_euclid(DAY)), 0);
    assert!(generate(&p(5, Some(0)), &gold).is_ok());
}
