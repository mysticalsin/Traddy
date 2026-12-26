//! How long the heaviest single requests take. Run with
//! `cargo test --release -p traddy-app --test swarm_speed -- --ignored --nocapture`.
#[path = "memory_kit/mod.rs"]
mod kit;
use kit::*;
use serde_json::json;
use std::time::{Duration, Instant};

#[test]
#[ignore = "measures time, so it only makes sense in a release build"]
fn evaluation_and_study_answer_within_seconds() {
    for days in [90, 260] {
        let mut t = start(|_| ());
        let d = t.ok("data.generate", json!({ "instrument_id": "XAUUSD", "seed": 7, "days": days, "start": null, "name": "Speed" }));
        let (id, from, to) = (d["meta"]["id"].clone(), d["meta"]["from"].as_i64().unwrap(), d["meta"]["to"].as_i64().unwrap());
        let mut csv = String::from("date,time,currency,event,impact,actual,forecast,previous\n");
        for w in 0..(to - from) / (7 * traddy_domain::DAY) {
            let at = traddy_domain::iso_minute(from + w * 7 * traddy_domain::DAY + 13 * traddy_domain::HOUR);
            csv += &format!("{},{},USD,CPI m/m,high,0.{}%,0.3%,0.3%\n", &at[..10], &at[11..16], w % 6);
        }
        t.ok("news.import", json!({ "content": csv, "file_name": "c.csv", "source": "Speed", "zone": "utc" }));
        let clock = Instant::now();
        let e = t.ok("swarm.evaluate", json!({ "dataset_id": id }));
        let evaluate = clock.elapsed();
        let clock = Instant::now();
        let s = t.ok("news.study", json!({ "event": "CPI m/m", "dataset_id": id }));
        let study = clock.elapsed();
        println!("{days} days, {} bars: evaluate {evaluate:?} for {} cases, study {study:?} for {} releases, notes {}", d["meta"]["bars"], e["cases"], s["events_used"], e["notes"]);
        assert!(evaluate < Duration::from_secs(5) && study < Duration::from_secs(5));
    }
}

#[test]
#[ignore = "reads a file of 420,000 bars, so it only makes sense in a release build"]
fn a_very_long_dataset_is_cut_and_says_so() {
    let mut csv = String::from("time,open,high,low,close,volume\n");
    let (mut at, mut p, mut n) = (traddy_domain::utc(2025, 1, 6, 0, 0), 200_000i64, 0u64);
    for i in 0..420_000u64 {
        n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(i | 1);
        let next = (p + (n >> 40) as i64 % 41 - 20).max(100_000);
        let price = |x: i64| format!("{}.{:02}", x / 100, x % 100);
        csv += &format!("{},{},{},{},{},10\n", traddy_domain::iso_minute(at), price(p), price(p.max(next) + 3), price(p.min(next) - 3), price(next));
        p = next;
        at += traddy_domain::MINUTE;
        if (at / traddy_domain::DAY + 4) % 7 == 6 {
            at += 2 * traddy_domain::DAY;
        }
    }
    let mut t = start(|_| ());
    let d = t.ok("data.import", json!({ "content": csv, "name": "Long", "instrument_id": "XAUUSD", "file_name": "long.csv", "zone": "utc", "offset_min": null, "license_note": null }));
    let clock = Instant::now();
    let e = t.ok("swarm.evaluate", json!({ "dataset_id": d["meta"]["id"] }));
    println!("{} bars: evaluate {:?} for {} cases", d["meta"]["bars"], clock.elapsed(), e["cases"]);
    assert!(e["notes"][0].as_str().unwrap().starts_with("Only the newest 400000 bars were used"), "{}", e["notes"]);
    assert!(clock.elapsed() < Duration::from_secs(8));
}
