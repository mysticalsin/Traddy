mod data_support;
use data_support::*;
use serde_json::{Value, json};
use traddy_domain::*;

fn csv(start: Ms, n: i64) -> String {
    let mut s = String::from("time,open,high,low,close,volume\n");
    for i in 0..n {
        let p = 2000.0 + ((i * 37) % 50) as f64 * 0.1;
        s.push_str(&format!("{},{:.2},{:.2},{:.2},{:.2},{}\n", (start + i * MINUTE) / 1000, p, p + 0.5, p - 0.5, p + 0.2, 100 + i % 7));
    }
    s
}

fn import(name: &str, content: &str) -> Value {
    json!({ "name": name, "instrument_id": "XAUUSD", "content": content, "file_name": "gold.csv", "zone": "utc", "offset_min": null, "license_note": null })
}

#[test]
fn importing_the_same_bars_twice_is_refused_and_leaves_nothing() {
    let mut t = new();
    let text = csv(utc(2026, 6, 15, 0, 0), 600);
    let p = t.ok("data.preview", json!({ "content": text, "file_name": "gold.csv" }));
    assert_eq!(p["rows_seen"], 400, "a preview reads the first 400 lines");
    assert_eq!(t.ok("data.list", json!({})), json!([]));
    let d = t.ok("data.import", import("June", &text));
    assert_eq!(d["meta"]["bars"], 600);
    assert_eq!(d["meta"]["provenance"], "imported");
    assert!(t.last_log().summary.contains("600 bars of XAUUSD"));
    let e = t.no("data.import", import("June again", &text));
    assert!(e.message.contains("\"June\""), "{}", e.message);
    t.no("data.import", import("", ""));
    t.no("data.import", json!({ "name": "x", "instrument_id": "NOPE", "content": text, "file_name": "a.csv", "zone": "utc" }));
    assert_eq!(t.ok("data.list", json!({})).as_array().unwrap().len(), 1);

    let id = d["meta"]["id"].clone();
    let m = t.ok("data.edit", json!({ "id": id, "name": " Gold in June ", "license_note": "My own export" }));
    assert_eq!(m["name"], "Gold in June");
    assert_eq!(t.ok("data.list", json!({}))[0]["license_note"], "My own export");
    t.no("data.edit", json!({ "id": id, "name": "  ", "license_note": null }));
    t.no("data.edit", json!({ "id": "nope", "name": "x", "license_note": null }));
    assert_eq!(t.ok("data.quality", json!({ "id": id }))["bars"], 600);
    // The new name survives a restart, wherever it is read from.
    let mut u = open(t.copy(|_| {}));
    assert_eq!(u.ok("data.edit", json!({ "id": id, "name": null, "license_note": null }))["name"], "Gold in June");
}

#[test]
fn bars_page_in_both_directions_without_gaps_or_repeats() {
    let mut t = new();
    let d = t.generate("XAUUSD", 12);
    for tf in ["M1", "M15", "H4", "D1"] {
        let page = |t: &mut T, after: Value, before: Value, limit: u32| {
            let b = t.ok("data.bars", json!({ "dataset_id": d.id, "tf": tf, "after": after, "before": before, "limit": limit }));
            let times: Vec<Ms> = serde_json::from_value(b["t"].clone()).unwrap();
            for c in ["o", "h", "l", "c", "v"] {
                assert_eq!(b[c].as_array().unwrap().len(), times.len());
            }
            (times, b["has_more"] == json!(true))
        };
        let (all, more) = page(&mut t, Value::Null, Value::Null, 20_000);
        assert!(!more);
        assert!(all.windows(2).all(|w| w[0] < w[1]));
        let size = (all.len() as u32 / 5).max(2);
        // Back from the newest.
        let (mut back, mut more) = page(&mut t, Value::Null, Value::Null, size);
        assert_eq!(back.last(), all.last());
        while more {
            let (mut older, m) = page(&mut t, Value::Null, json!(back[0]), size);
            assert!(!older.is_empty());
            older.append(&mut back);
            (back, more) = (older, m);
        }
        assert_eq!(back, all, "{tf} backwards");
        // Forward from the oldest. `after` includes its own bar, so a chart can refresh the one still forming.
        let mut on = vec![all[0]];
        for _ in 0..all.len() {
            let last = *on.last().unwrap();
            let (next, _) = page(&mut t, json!(last), Value::Null, size);
            let fresh: Vec<Ms> = next.into_iter().filter(|x| *x > last).collect();
            if fresh.is_empty() {
                break;
            }
            on.extend(fresh);
        }
        assert_eq!(on, all, "{tf} forwards");
    }
    let b = t.ok("data.bars", json!({ "dataset_id": d.id, "tf": "M1", "after": null, "before": null, "limit": null }));
    assert_eq!(b["t"].as_array().unwrap().len(), 1_500);
    let b = t.ok("data.bars", json!({ "dataset_id": d.id, "tf": "M1", "after": null, "before": null, "limit": 4_000_000_000u32 }));
    assert!(b["t"].as_array().unwrap().len() <= 20_000);
}

#[test]
fn a_dataset_in_use_cannot_be_deleted_and_says_who_uses_it() {
    let mut t = new();
    let (a, b, c, free) = (t.generate("XAUUSD", 10), t.generate("XAGUSD", 5), t.generate("US30", 5), t.generate("NAS100", 5));
    t.put_session("s1", &a, a.to, |m| m.config.companions = vec![b.id.clone()]);
    t.app.store_mut().put("drills", "d1", &json!({ "title": "Mixed", "items": [{ "dataset_id": c.id }] }).to_string()).unwrap();
    for (d, who) in [(&a, "Practice s1"), (&b, "Practice s1"), (&c, "Mixed")] {
        let e = t.no("data.delete", json!({ "id": d.id }));
        assert!(e.message.contains(who), "{}", e.message);
    }
    t.ok("data.delete", json!({ "id": free.id }));
    assert_eq!(t.no("data.quality", json!({ "id": free.id })).code, "not_found");
    assert_eq!(t.no("data.delete", json!({ "id": free.id })).code, "not_found");
    assert_eq!(t.ok("data.list", json!({})).as_array().unwrap().len(), 3);
    assert_eq!(t.ok("system.status", json!({}))["datasets"], 3);
}

#[test]
fn instruments_are_validated_confirmed_and_rescaled_only_when_that_is_exact() {
    let mut t = new();
    let gold = |t: &mut T| t.ok("instruments.list", json!({})).as_array().unwrap().iter().find(|i| i["id"] == "XAUUSD").unwrap().clone();
    assert_eq!(t.ok("instruments.resolve", json!({ "query": "gold" }))["status"], "ambiguous");
    assert_eq!(t.ok("instruments.resolve", json!({ "query": "XAUUSD" }))["status"], "ok");
    let base = gold(&mut t);
    for (field, value) in [
        ("tick_size", json!(0.0)),
        ("tick_size", json!(-0.01)),
        ("tick_size", json!(0.001)), // does not fit two decimals
        ("qty_step", json!(0.0)),
        ("min_qty", json!(100.0)),
        ("tick_value_micros", json!(0)),
        ("commission_micros", json!(-1)),
        ("typical_spread_ticks", json!(-1)),
        ("quote_ccy", json!("usd")),
        ("id", json!("")),
        ("id", json!("a/b")),
    ] {
        let mut i = base.clone();
        i[field] = value;
        t.no("instruments.save", json!({ "instrument": i, "confirmed": true }));
    }
    // A forged date is not a confirmation.
    let mut i = base.clone();
    i["verified_at"] = json!(1);
    assert_eq!(t.ok("instruments.save", json!({ "instrument": i, "confirmed": false }))["verified_at"], Value::Null);
    assert_eq!(t.ok("instruments.save", json!({ "instrument": base, "confirmed": true }))["verified_at"], NOW);
    i["typical_spread_ticks"] = json!(30);
    let saved = t.ok("instruments.save", json!({ "instrument": i, "confirmed": false }));
    assert_eq!(saved["verified_at"], Value::Null, "changed numbers are unchecked numbers");
    assert!(t.last_log().summary.contains("usual spread from 25 ticks to 30 ticks"), "{}", t.last_log().summary);

    let d = t.generate("XAUUSD", 5);
    let ask = json!({ "dataset_id": d.id, "tf": "M5", "after": null, "before": null, "limit": 500 });
    let before = t.ok("data.bars", ask.clone());
    let mut fine = i.clone();
    (fine["tick_size"], fine["price_decimals"]) = (json!(0.001), json!(3));
    t.ok("instruments.save", json!({ "instrument": fine, "confirmed": false }));
    let after = t.ok("data.bars", ask.clone());
    assert_eq!((&before["t"], &before["c"], &before["h"]), (&after["t"], &after["c"], &after["h"]), "prices stay what they were");
    t.ok("market.state", json!({ "dataset_id": d.id, "at": null }));
    // Coarser would round prices, and a session relies on them as they are.
    assert!(t.no("instruments.save", json!({ "instrument": i, "confirmed": false })).message.contains("exactly"));
    t.put_session("s1", &d, d.to, |_| {});
    (fine["tick_size"], fine["price_decimals"]) = (json!(0.0001), json!(4));
    assert!(t.no("instruments.save", json!({ "instrument": fine, "confirmed": false })).message.contains("Practice s1"));
}

#[test]
fn the_sample_is_loaded_once() {
    let mut t = new();
    let s = t.ok("system.load_sample", json!({}));
    let sets: Vec<DatasetMeta> = serde_json::from_value(s["datasets"].clone()).unwrap();
    let ids: Vec<&str> = sets.iter().map(|d| d.instrument_id.as_str()).collect();
    assert_eq!(ids, ["XAUUSD", "XAGUSD", "US30", "NAS100", "USDJPY"]);
    for d in &sets {
        assert_eq!(d.provenance, Provenance::Synthetic);
        assert!(d.to < NOW, "nothing lies in the future");
        assert_eq!(weekday((d.to - 5 * HOUR).div_euclid(DAY)), 5, "ends on a Friday: {}", iso_minute(d.to));
        assert!(d.verdict != QualityVerdict::Rejected);
    }
    assert!(s["events"].as_u64().unwrap() > 20);
    let before = t.dump();
    let again = t.ok("system.load_sample", json!({}));
    assert_eq!(again["datasets"], s["datasets"]);
    assert_eq!(again["events"], s["events"]);
    assert_eq!(before, t.dump(), "the second time changes nothing");
    // One that was deleted comes back alone, the same as it was.
    t.ok("data.delete", json!({ "id": sets[2].id }));
    let third = t.ok("system.load_sample", json!({}));
    assert_eq!(third["datasets"][2]["content_hash"], sets[2].content_hash.as_str());
    assert_eq!(t.ok("data.list", json!({})).as_array().unwrap().len(), 5);

    let rows = t.ok("market.watch", json!({}));
    assert_eq!(rows.as_array().unwrap().len(), 5);
    for r in rows.as_array().unwrap() {
        assert_eq!(r["spark"].as_array().unwrap().len(), 48);
        assert_eq!(r["provenance"], "synthetic");
    }
    // Generated metals move together, and the picture says so.
    let m = t.ok("market.state", json!({ "dataset_id": sets[0].id, "at": null }));
    let silver = m["correlations"].as_array().unwrap().iter().find(|c| c["instrument_id"] == "XAGUSD").unwrap().clone();
    assert!(silver["value"].as_f64().unwrap() > 0.3, "{silver}");
    assert_eq!(m["news"]["calendar_covers"], true);
}

#[test]
fn an_active_replay_is_the_present_for_its_markets() {
    let mut t = new();
    let (gold, silver, dow) = (t.generate("XAUUSD", 25), t.generate("XAGUSD", 25), t.generate("US30", 25));
    let clock = trading_day_start(gold.from + 28 * DAY) + 15 * HOUR + 7 * MINUTE;
    assert!(clock < gold.to);
    // The answers of somebody who only has the data up to the clock.
    let mut early = new();
    for d in [&gold, &silver] {
        let bars = t.ok("data.bars", json!({ "dataset_id": d.id, "tf": "M1", "after": null, "before": clock, "limit": 1 }));
        assert_eq!(bars["t"][0], clock - MINUTE);
    }
    let past: Vec<Value> = [&gold, &silver].iter().map(|d| t.ok("market.state", json!({ "dataset_id": d.id, "at": clock }))).collect();

    t.put_session("s1", &gold, clock, |m| m.config.companions = vec![silver.id.clone()]);
    let rows = t.ok("market.watch", json!({}));
    for r in rows.as_array().unwrap() {
        let known = if r["dataset_id"] == dow.id.as_str() { dow.to } else { clock };
        assert_eq!(r["at"], known, "{r}");
    }
    for (d, then) in [&gold, &silver].iter().zip(&past) {
        for at in [Value::Null, json!(clock), json!(clock + 5 * DAY)] {
            let now = t.ok("market.state", json!({ "dataset_id": d.id, "at": at }));
            assert_eq!(now["event_time"], clock);
            assert_eq!(now["price"], then["price"]);
            assert_eq!(now["wave"], then["wave"]);
            assert_eq!(now["levels"], then["levels"]);
        }
        let o = t.ok("market.overlays", json!({ "dataset_id": d.id, "tf": "M15", "from": d.from, "at": clock + DAY }));
        assert_eq!(o["as_of"], clock);
        assert!(o["swings"].as_array().unwrap().iter().all(|s| s["confirmed_at"].as_i64().unwrap() <= clock));
        let b = t.ok("data.bars", json!({ "dataset_id": d.id, "tf": "M15", "after": null, "before": null, "limit": 10 }));
        assert_eq!(*b["t"].as_array().unwrap().last().unwrap(), Tf::M15.open_of(clock - MINUTE));
        assert_eq!(b["last_is_forming"], true);
    }
    // A second replay further back moves the present back; a finished one no longer matters.
    t.put_session("s2", &gold, clock - DAY, |_| {});
    assert_eq!(t.ok("market.state", json!({ "dataset_id": gold.id, "at": null }))["event_time"].as_i64().map(|x| x <= clock - DAY), Some(true));
    t.put_session("s2", &gold, clock - DAY, |m| m.status = SessionStatus::Finished);
    assert_eq!(t.ok("market.state", json!({ "dataset_id": gold.id, "at": null }))["event_time"], clock);
    // Trouble with its orders does not end a replay.
    t.put_session("s1", &gold, clock, |m| m.status = SessionStatus::Halted);
    assert_eq!(t.ok("market.state", json!({ "dataset_id": gold.id, "at": null }))["event_time"], clock);
    // Blind: no market is shown, because the hidden one would stand out by being absent or by where it stops.
    t.put_session("s1", &gold, clock, |m| m.config.blind = true);
    let mut said = std::collections::BTreeSet::new();
    said.insert(t.no("market.watch", json!({})).message);
    for d in [&gold, &silver, &dow] {
        said.insert(t.no("market.state", json!({ "dataset_id": d.id, "at": null })).message);
        said.insert(t.no("market.overlays", json!({ "dataset_id": d.id, "tf": "M15", "from": 0, "at": d.from + DAY })).message);
        said.insert(t.no("data.bars", json!({ "dataset_id": d.id, "tf": "M15", "after": null, "before": null, "limit": 10 })).message);
    }
    assert_eq!(said.len(), 1, "every market gets the same answer: {said:?}");
    let gone: std::collections::BTreeSet<String> = [&gold, &silver, &dow].iter().map(|d| t.no("data.delete", json!({ "id": d.id })).message).collect();
    assert_eq!(gone.len(), 1, "{gone:?}");
    t.put_session("s1", &gold, clock, |m| (m.config.blind, m.status) = (true, SessionStatus::Finished));
    assert_eq!(t.ok("market.watch", json!({})).as_array().unwrap().len(), 3);
    drop(early.ok("market.watch", json!({})));
}

/// Two recordings of one market hold the same future, so a replay on one covers the other as well.
#[test]
fn a_second_recording_of_a_replayed_market_stops_at_the_same_clock() {
    let mut t = new();
    let start = utc(2026, 6, 15, 0, 0);
    let read = |t: &mut T, name: &str, n: i64| -> DatasetMeta { serde_json::from_value(t.ok("data.import", import(name, &csv(start, n)))["meta"].clone()).unwrap() };
    let (mine, other) = (read(&mut t, "Mine", 600), read(&mut t, "Another source", 610));
    let clock = start + 300 * MINUTE;
    t.put_session("s1", &mine, clock, |_| {});
    for d in [&mine, &other] {
        assert_eq!(t.ok("market.state", json!({ "dataset_id": d.id, "at": null }))["event_time"], clock);
        let b = t.ok("data.bars", json!({ "dataset_id": d.id, "tf": "M1", "after": null, "before": null, "limit": 10 }));
        assert_eq!(*b["t"].as_array().unwrap().last().unwrap(), clock - MINUTE);
    }
    // Generated prices of the same instrument tell nothing about the recorded ones.
    let made = t.generate("XAUUSD", 12);
    assert_eq!(t.ok("market.state", json!({ "dataset_id": made.id, "at": null }))["event_time"], made.to);
}

#[test]
fn the_same_question_gets_the_same_answer_whatever_was_asked_before() {
    let mut t = new();
    let d = t.generate("XAUUSD", 40);
    let ask = |t: &mut T, at: Ms| t.ok("market.state", json!({ "dataset_id": d.id, "at": at }));
    let end = d.to;
    let moments: Vec<Ms> = (0..12).map(|i| end - i * 7 * HOUR).collect();
    let forward: Vec<Value> = moments.iter().rev().map(|m| ask(&mut t, *m)).collect();
    let mut fresh = open(t.copy(|_| {}));
    let backward: Vec<Value> = moments.iter().map(|m| ask(&mut fresh, *m)).collect();
    assert_eq!(forward.into_iter().rev().collect::<Vec<_>>(), backward);
    assert!(t.no("market.state", json!({ "dataset_id": d.id, "at": d.from - DAY })).message.contains("before"));
}

#[test]
fn an_error_after_a_write_leaves_no_trace_in_cached_answers() {
    let mut t = new();
    let d = t.generate("XAUUSD", 5);
    let before = (t.ok("data.list", json!({})), t.ok("system.status", json!({})));
    // The id counter is written before the generator refuses the number of days.
    t.no("data.generate", json!({ "instrument_id": "XAUUSD", "seed": 1, "days": 4000, "start": null, "name": null }));
    t.no("data.generate", json!({ "instrument_id": "EURUSD", "seed": 1, "days": 5, "start": null, "name": null }));
    assert_eq!(before, (t.ok("data.list", json!({})), t.ok("system.status", json!({}))));
    let next = t.generate("XAGUSD", 5);
    assert_eq!((d.id.as_str(), next.id.as_str()), ("data-000001", "data-000002"));
}
