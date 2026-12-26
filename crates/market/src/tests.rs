use super::*;
use crate::registry::built_in;

fn ins(id: &str) -> Instrument {
    built_in().into_iter().find(|i| i.id == id).unwrap()
}
fn sample(id: &str, days: u32) -> Dataset {
    let p = GenerateParams { instrument_id: id.into(), seed: 42, days, start: Some(utc(2026, 3, 2, 12, 0)), name: None };
    Dataset::generate(&p, &ins(id), "d1", 1000).unwrap()
}

#[test]
fn generated_data_is_labelled_complete_and_reproducible() {
    for i in built_in() {
        let d = sample(&i.id, 20);
        assert_eq!((d.meta.provenance, d.meta.labelled, d.meta.seed), (Provenance::Synthetic, true, Some(42)));
        assert!(d.meta.source.contains("Not a real market") && d.meta.name.contains("Synthetic"));
        assert_eq!((d.quality.coverage_pct, d.quality.verdict), (100.0, QualityVerdict::Usable), "{} {:?}", i.id, d.quality.notes);
        assert_eq!(d.meta.to, d.bars.last().unwrap().t + MINUTE);
        assert_eq!(d.meta.content_hash, sample(&i.id, 20).meta.content_hash);
    }
}

#[test]
fn storage_round_trip_is_exact_and_corruption_is_an_error() {
    let mut d = sample("XAUUSD", 5);
    d.bars[7].v = i64::MAX;
    let bytes = d.encode();
    assert_eq!(Dataset::decode(&bytes).unwrap(), d);
    assert!(bytes.len() < d.bars.len() * 14, "{} bytes for {} bars", bytes.len(), d.bars.len());
    let mut rng = Rng::new(3);
    for _ in 0..300 {
        let mut b = bytes.clone();
        let at = rng.below(b.len() as u64) as usize;
        b[at] ^= 1 << rng.below(8);
        assert!(Dataset::decode(&b).is_err_and(|e| e.code == "corrupt"), "flip at {at}");
        assert!(Dataset::decode(&bytes[..at]).is_err());
    }
    // Damage with a freshly computed checksum still must not panic.
    let body = &bytes[..bytes.len() - 64];
    for _ in 0..300 {
        let mut b = body.to_vec();
        for _ in 0..3 {
            let at = 5 + rng.below(b.len() as u64 - 5) as usize;
            b[at] = rng.next_u64() as u8;
        }
        let digest = sha256(&b);
        b.extend_from_slice(digest.as_bytes());
        if let Ok(x) = Dataset::decode(&b) {
            assert!(x.bars.iter().all(Bar::is_valid) && x.bars.windows(2).all(|w| w[0].t < w[1].t));
        }
    }
    assert!(Dataset::decode(&[]).is_err());
    let empty = Dataset { bars: vec![], truth: vec![], meta: DatasetMeta { bars: 0, ..d.meta.clone() }, ..d };
    assert_eq!(Dataset::decode(&empty.encode()).unwrap(), empty);
}

#[test]
fn append_takes_only_newer_valid_bars() {
    let full = sample("XAUUSD", 5);
    let mut d = Dataset { bars: full.bars[..3000].to_vec(), ..full.clone() };
    d.refresh_meta();
    let bad = Bar { h: 1, ..full.bars[3001] };
    let mut rest = full.bars[2990..].to_vec();
    rest.swap(20, 21);
    rest.push(bad);
    assert_eq!(d.append(&rest, &ins("XAUUSD")) as usize, full.bars.len() - 3000);
    assert_eq!((d.bars == full.bars, d.meta.content_hash == full.meta.content_hash), (true, true));
    assert_eq!((d.quality.bars, d.meta.to), (full.quality.bars, full.meta.to));
    let hash = d.meta.content_hash.clone();
    assert_eq!((d.append(&rest, &ins("XAUUSD")), d.append(&[], &ins("XAUUSD"))), (0, 0));
    assert_eq!(d.append(&[Bar { t: Ms::MAX, ..full.bars[0] }], &ins("XAUUSD")), 0, "a time that is no date");
    assert_eq!(d.meta.content_hash, hash);
}

#[test]
fn import_describes_what_it_kept() {
    let gold = ins("XAUUSD");
    let text: String = sample("XAUUSD", 5)
        .bars
        .iter()
        .map(|b| format!("{},{:.2},{:.2},{:.2},{:.2},{}\n", b.t / 1000, gold.to_price(b.o), gold.to_price(b.h), gold.to_price(b.l), gold.to_price(b.c), b.v))
        .collect();
    let p = ImportBarsParams {
        name: " ".into(),
        instrument_id: "XAUUSD".into(),
        content: text.clone(),
        file_name: "gold.csv".into(),
        zone: Zone::Utc,
        offset_min: None,
        license_note: None,
    };
    let d = Dataset::import(&p, &gold, "i1", 5).unwrap();
    assert_eq!((d.meta.name.as_str(), d.meta.provenance, d.quality.verdict), ("gold.csv", Provenance::Imported, QualityVerdict::Usable));
    assert_eq!((d.meta.source_sha256.clone(), d.meta.bars), (Some(sha256(text.as_bytes())), 6900));
    assert!(d.quality.notes.iter().any(|n| n.contains("no spread")) && d.truth.is_empty() && !d.meta.labelled);
    // Gold prices in the Dow are accepted, because the trader chose it, and flagged.
    let dow = Dataset::import(&ImportBarsParams { instrument_id: "US30".into(), ..p.clone() }, &ins("US30"), "i2", 5).unwrap();
    assert!(dow.quality.notes[0].contains("unusual") && dow.meta.verdict == QualityVerdict::Degraded);
    assert!(Dataset::import(&p, &ins("GC"), "i3", 5).is_err(), "instrument and request disagree");
}

/// What a chart must show, worked out the slow way from the bars that have closed.
fn slow(d: &Dataset, tf: Tf, clock: Ms) -> Vec<Bar> {
    let mut out: Vec<Bar> = Vec::new();
    for b in d.bars.iter().filter(|b| b.t + MINUTE <= clock) {
        let t = tf.open_of(b.t);
        match out.last_mut() {
            Some(l) if l.t == t => {
                *l = Bar { h: l.h.max(b.h), l: l.l.min(b.l), c: b.c, v: l.v + b.v, s: b.s, ..*l };
            }
            _ => out.push(Bar { t, ..*b }),
        }
    }
    out
}

#[test]
fn columns_never_show_the_future() {
    let gold = ins("XAUUSD");
    let mut d = sample("XAUUSD", 10);
    d.bars.drain(4000..4100);
    let get = |clock, tf, after, before, limit| {
        columns(&d.bars, Tf::M1, tf, clock, &gold, Provenance::Synthetic, after, before, limit).unwrap()
    };
    let mut rng = Rng::new(6);
    let (from, to) = (d.meta.from, d.meta.to);
    for _ in 0..60 {
        // Clocks between minutes, inside gaps and over the weekend with the clock change.
        let clock = from + rng.below((to - from + DAY) as u64) as Ms;
        for tf in Tf::ALL {
            let want = slow(&d, tf, clock);
            let got = get(clock, tf, None, None, usize::MAX);
            assert_eq!(got.t, want.iter().map(|b| b.t).collect::<Vec<_>>(), "{tf:?}");
            assert_eq!(got.c, want.iter().map(|b| gold.to_price(b.c)).collect::<Vec<_>>());
            assert_eq!(got.h, want.iter().map(|b| gold.to_price(b.h)).collect::<Vec<_>>());
            assert_eq!(got.v, want.iter().map(|b| b.v as f64).collect::<Vec<_>>());
            assert!(!got.has_more);
            let forming = want.last().is_some_and(|b| resample::period_end(tf, b.t) > clock);
            assert_eq!(got.last_is_forming, forming, "{tf:?}");
            // Changing the future changes nothing.
            let mut other = d.bars.clone();
            other.iter_mut().filter(|b| b.t + MINUTE > clock).for_each(|b| b.h += 999);
            let same = columns(&other, Tf::M1, tf, clock, &gold, Provenance::Synthetic, None, None, usize::MAX).unwrap();
            assert_eq!(same, got);
        }
    }
}

#[test]
fn columns_windows_and_paging() {
    let gold = ins("XAUUSD");
    let d = sample("XAUUSD", 5);
    let get = |tf, after, before, limit| {
        columns(&d.bars, Tf::M1, tf, d.meta.to, &gold, Provenance::Synthetic, after, before, limit).unwrap()
    };
    let all = get(Tf::M15, None, None, usize::MAX);
    // Paging backwards in steps of 100 rebuilds the whole chart.
    let (mut pages, mut before, mut more) = (Vec::new(), None, true);
    while more {
        let p = get(Tf::M15, None, before, 100);
        assert!(p.t.len() == 100 || !p.has_more);
        (before, more) = (Some(p.t[0]), p.has_more);
        pages.splice(0..0, p.t);
    }
    assert_eq!(pages, all.t);
    // `after` is inclusive and never cuts a bar in half.
    let n = all.t.len();
    let tail = get(Tf::M15, Some(all.t[n - 3]), None, 500);
    assert_eq!((&tail.t[..], &tail.o[..], tail.has_more), (&all.t[n - 3..], &all.o[n - 3..], true));
    assert_eq!(get(Tf::M15, Some(all.t[n - 3] + 1), None, 500).t.len(), 2);
    let none = get(Tf::M15, Some(d.meta.to + DAY), None, 500);
    assert!(none.t.is_empty() && !none.last_is_forming);
    assert!(get(Tf::H1, None, None, 0).t.is_empty());
    assert!(columns(&[], Tf::M1, Tf::H1, 0, &gold, Provenance::Synthetic, None, None, 5).unwrap().t.is_empty());
    for clock in [Ms::MIN, Ms::MAX] {
        let _ = columns(&d.bars, Tf::M1, Tf::D1, clock, &gold, Provenance::Synthetic, Some(Ms::MIN), Some(Ms::MAX), 5).unwrap();
    }
    assert!(columns(&d.bars, Tf::M5, Tf::M1, d.meta.to, &gold, Provenance::Synthetic, None, None, 5).is_err_and(|e| e.hint.is_some()));
}

/// Speed targets. Run with `cargo test -p traddy-market --release -- --ignored --nocapture`.
#[test]
#[ignore = "timing, meaningful in release builds only"]
fn speed() {
    use std::time::Duration;
    let start = std::time::Instant::now();
    // Time this thread really ran, where Linux tells us, so a busy machine does not count against the code.
    let now = || {
        let on_cpu = std::fs::read_to_string("/proc/thread-self/schedstat").ok();
        let nanos = on_cpu.and_then(|s| s.split(' ').next()?.parse().ok());
        nanos.map_or_else(|| start.elapsed(), Duration::from_nanos)
    };
    let gold = ins("XAUUSD");
    fn best<T>(now: impl Fn() -> Duration, mut f: impl FnMut() -> T) -> (T, Duration) {
        let mut runs = (0..5).map(|_| {
            let t = now();
            let x = f();
            (x, now() - t)
        });
        let first = runs.next().unwrap();
        runs.fold(first, |a, b| if b.1 < a.1 { b } else { a })
    }
    let (d, made) = best(now, || sample("XAUUSD", 60));
    let n = 500_000;
    let text: String = (0..n)
        .map(|i| format!("{},{},4000.10,4001.25,3999.80,4000.55,120\r\n", "2024.01.02", iso_minute(utc(2024, 1, 2, 0, 0) + i * MINUTE).split_once(' ').unwrap().1))
        .collect::<String>();
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    for (i, l) in lines.iter_mut().enumerate() {
        l.replace_range(..10, &iso_date(civil_from_days(19_724 + i as i64 / 1440)).replace('-', "."));
    }
    let text = lines.join("\r\n");
    let (p, read) = best(now, || import::parse(&text, &gold, Zone::BrokerNyClose, None).unwrap());
    let (c, chart) =
        best(now, || columns(&d.bars, Tf::M1, Tf::M15, d.meta.to, &gold, Provenance::Synthetic, None, None, 500).unwrap());
    let (back, stored) = best(now, || Dataset::decode(&d.encode()).unwrap());
    assert_eq!((back.bars.len(), c.t.len()), (d.bars.len(), 500));
    println!("generate 60 days {made:?}; import {n} rows {read:?} = {:.0} rows/s; 500 chart bars {chart:?}; encode and decode {stored:?}", n as f64 / read.as_secs_f64());
    assert!(p.bars.len() as f64 / read.as_secs_f64() > 500_000.0 && made.as_millis() < 700);
}
