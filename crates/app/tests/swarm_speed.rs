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
    for days in [90, 365] {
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
