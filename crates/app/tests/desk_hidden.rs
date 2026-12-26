//! No answer knows more than its clock, and a blind session does not say what it is.
#[path = "desk_kit/mod.rs"]
mod kit;
use kit::*;
use serde_json::{Value, json};

fn answers(t: &mut T, id: &str, datasets: &[String], tfs: &[String]) -> Vec<(String, Value)> {
    let mut out = vec![("session.get".to_string(), t.ok("session.get", json!({ "id": id })))];
    for tf in tfs {
        for d in datasets {
            out.push((format!("bars {tf} {d}"), t.ok("session.bars", json!({ "id": id, "tf": tf, "dataset_id": d }))));
        }
        out.push((format!("overlays {tf}"), t.ok("session.overlays", json!({ "id": id, "tf": tf, "from": 0 }))));
    }
    out
}

fn frames() -> Vec<String> {
    ["M1", "M5", "M15", "M30", "H1", "H4", "D1"].map(String::from).to_vec()
}

#[test]
fn no_answer_contains_anything_after_the_clock() {
    let (mut t, d) = ready(60);
    let silver = t.generate("XAGUSD", 8, 60);
    let s = t.session(&d, json!({ "auto_paper": true, "companions": [silver] }));
    let id = s.meta.id.clone();
    let tfs = frames();
    // Released today but scheduled for later is the one thing a trader may see ahead: the calendar.
    let ahead = ["expires_at", "meta/end_at", "created_at", "news", "next", "ends_at", "until", "zones"];
    for bars in [1, 7, 333, 2_001, 1_444, 9_999] {
        let v = t.step(&id, bars);
        let clock = v.meta.clock;
        for (what, a) in answers(&mut t, &id, &[d.clone(), silver.clone()], &tfs) {
            let mut found = Vec::new();
            instants(&a, "", &mut found);
            assert!(found.len() > 5 || what.starts_with("overlays"), "{what}: {}", found.len());
            for (path, at) in found {
                if at > clock && !ahead.iter().any(|x| path.contains(x)) {
                    panic!("{what} at {} shows {} in {path}", iso_minute(clock), iso_minute(at));
                }
            }
        }
    }
}

#[test]
fn bars_stop_at_the_clock_and_the_last_one_is_forming() {
    let (mut t, d) = ready(45);
    let id = t.session(&d, json!({})).meta.id;
    let v = t.step(&id, 1_234);
    let clock = v.meta.clock;
    let minute: BarsCol = serde_json::from_value(t.ok("session.bars", json!({ "id": id, "tf": "M1", "limit": 5_000 }))).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(minute.t.last().copied(), Some(clock - MINUTE));
    let quarter: BarsCol = serde_json::from_value(t.ok("session.bars", json!({ "id": id, "tf": "M15", "limit": 100 }))).unwrap();
    let last = quarter.t.len() - 1;
    let from = quarter.t[last];
    let part: Vec<usize> = (0..minute.t.len()).filter(|i| minute.t[*i] >= from).collect();
    assert!(!part.is_empty() && part.len() <= 15);
    assert_eq!(quarter.h[last], part.iter().map(|i| minute.h[*i]).fold(f64::MIN, f64::max), "a forming bar holds only what has happened");
    assert_eq!(quarter.c[last], *minute.c.last().unwrap());
    assert_eq!(quarter.last_is_forming, part.len() < 15 && from + 15 * MINUTE > clock);
}

/// Words that would tell which market this is.
fn check_words(what: &str, a: &Value, words: &[String]) {
    let text = a.to_string().to_lowercase();
    for w in words {
        let w = w.to_lowercase();
        if let Some(at) = text.match_indices(&w).map(|m| m.0).find(|at| {
            let edge = |c: Option<char>| c.is_none_or(|c| !c.is_alphanumeric());
            edge(text[..*at].chars().next_back()) && edge(text[at + w.len()..].chars().next())
        }) {
            panic!("{what} says \"{w}\": ...{}...", &text[at.saturating_sub(80)..(at + 60).min(text.len())]);
        }
    }
}

#[test]
fn a_blind_session_leaks_no_name_and_no_date() {
    let (mut t, d) = ready(60);
    let silver = t.generate("XAGUSD", 8, 60);
    let real = t.session(&d, json!({}));
    let i = real.instrument.clone();
    let mut words = vec![d.clone(), silver.clone(), "XAUUSD practice".into(), "XAGUSD practice".into(), i.id, i.symbol, i.name, "XAGUSD".into(), "gold".into(), "silver".into()];
    words.extend(i.aliases.into_iter().filter(|a| a.len() > 2));
    let v = t.view(
        "session.create",
        json!({ "name": "My XAUUSD practice", "kind": "replay", "dataset_id": d, "start_at": null, "end_at": null,
            "config": serde_json::to_value(SessionConfig { blind: true, auto_paper: true, companions: vec![silver], ..Default::default() }).unwrap() }),
    );
    let id = v.meta.id.clone();
    let moved = v.meta.clock - real.meta.clock;
    assert!(moved >= 52 * 7 * DAY && moved % (7 * DAY) == 0, "{moved}");
    assert_eq!((v.meta.end_at, v.meta.bars_total), (None, None));
    let (first, last) = (real.meta.start_at - 60 * DAY, real.meta.end_at.unwrap() + 60 * DAY);
    let tfs = frames();
    for bars in [10, 4_000, 9_000] {
        let stepped = t.ok("session.step", json!({ "id": id, "bars": bars }));
        let mut all = answers(&mut t, &id, &["hidden-1".to_string(), "hidden".to_string()], &tfs);
        all.push(("step".into(), stepped));
        all.push(("list".into(), t.ok("session.list", json!({}))[0].clone()));
        let price = t.get(&id).market.price.unwrap();
        all.push(("order".into(), t.ok("session.order", json!({ "id": id, "order": market("buy", 0.1, price - 5.0, &format!("b{bars}")) }))));
        all.push(("check".into(), t.ok("session.check", json!({ "id": id, "order": market("sell", 900.0, price + 5.0, "c") }))));
        all.push(("error".into(), t.answer("session.cancel", json!({ "id": id, "target_id": "none" }))));
        for (what, a) in all {
            check_words(&what, &a, &words);
            let mut found = Vec::new();
            instants(&a, "", &mut found);
            for (path, at) in found.into_iter().filter(|f| !f.0.ends_with("meta/created_at") && f.0 != "/created_at") {
                assert!(!(first..last).contains(&at), "{what} shows the real date {} in {path}", iso_minute(at));
            }
        }
    }
    // Nor does anything outside the session, until it is finished.
    assert!(!t.get(&id).trades.is_empty());
    for (m, p) in [
        ("journal.list", json!({})),
        ("memory.list", json!({ "bank": "paper_trades" })),
        ("memory.recall", json!({ "query": "paper trade", "banks": ["paper_trades"], "limit": 40 })),
        ("swarm.history", json!({ "limit": 100 })),
        ("system.status", json!({})),
    ] {
        check_words(m, &t.ok(m, p), &words[..words.len().min(4)]);
    }
    assert_eq!((t.stored("trades"), t.remembered()), (0, 0));
    // Shifted times are understood in requests.
    let now = t.get(&id);
    let b: BarsCol = serde_json::from_value(t.ok("session.bars", json!({ "id": id, "tf": "M1", "after": now.meta.clock - 10 * MINUTE }))).unwrap();
    assert!(!b.t.is_empty() && b.t.iter().all(|x| *x >= now.meta.clock - 10 * MINUTE && *x < now.meta.clock));
    let back = t.view("session.seek", json!({ "id": id, "to": now.meta.clock - 600 * MINUTE }));
    assert!(back.meta.clock <= now.meta.clock - 600 * MINUTE && back.meta.clock > now.meta.clock - 5 * DAY);
    for e in t.log().iter().filter(|e| e.subject.starts_with(&id)) {
        check_words("the audit log", &serde_json::to_value(e).unwrap(), &words);
    }
    t.prove(&id);
    let v = t.view("session.finish", json!({ "id": id }));
    assert_eq!((t.stored("trades"), t.remembered()), (v.trades.len(), v.trades.len()));
    // Finishing reveals the market, as answering a drill does.
    assert_eq!((v.meta.dataset_id.as_str(), v.instrument.id.as_str()), (d.as_str(), "XAUUSD"));
    assert!((first..last).contains(&v.meta.clock) && v.meta.end_at == real.meta.end_at);
    t.prove(&id);
}

/// Five-minute bars from Monday 7 September 2026, weekends left out. The market takes another way after `same`.
fn prices(bars: usize, same: usize, other: u64) -> String {
    let (mut r, mut p, mut t) = (Rng::new(5), 2_000.0, utc(2026, 9, 7, 0, 0));
    let mut out = "time,open,high,low,close,volume\n".to_string();
    for n in 0..bars {
        if n == same {
            r = Rng::new(other);
        }
        while matches!((t.div_euclid(DAY) + 3).rem_euclid(7), 5 | 6) || t.rem_euclid(DAY) / HOUR == 21 {
            t += 5 * MINUTE;
        }
        // Calm stretches and strong runs, so that waves form.
        let run = ((n / 40) % 5 == 0) as u8 as f64 * if (n / 200) % 2 == 0 { 1.2 } else { -1.2 };
        let c = p + run + r.normal() * 0.8;
        let (h, l) = (f64::max(p, c) + r.f64(), f64::min(p, c) - r.f64());
        out += &format!("{},{p:.2},{h:.2},{l:.2},{c:.2},100\n", iso_minute(t));
        p = c;
        t += 5 * MINUTE;
    }
    out
}

#[test]
fn another_future_changes_nothing_before_it() {
    let run = |future: u64| {
        let (mut t, _) = ready(5);
        // Both are equally long, because the default start depends on the length.
        let file = prices(8_000, 6_000, future);
        let r = t.ok("data.import", json!({ "content": file, "file_name": "a.csv", "instrument_id": "XAUUSD", "zone": "utc", "offset_min": null, "name": "Mine", "license_note": null }));
        let s = t.session(r["meta"]["id"].as_str().unwrap(), json!({ "auto_paper": true }));
        let v = t.view("session.seek", json!({ "id": s.meta.id, "to": utc(2026, 9, 25, 0, 0) }));
        assert!(v.meta.bars_done > 500 && !v.proposals.is_empty(), "{} bars and {} proposals show little", v.meta.bars_done, v.proposals.len());
        (serde_json::to_value(&v).unwrap(), t.step(&s.meta.id, 3_000).meta.state_hash)
    };
    let (a, b) = (run(6), run(7));
    assert_eq!(a.0, b.0);
    assert_ne!(a.1, b.1, "the futures should differ");
}

/// A shift that never changes is no secret: whoever has seen one blind session end could read the date of the next.
#[test]
fn blind_sessions_do_not_share_one_hidden_date() {
    let (mut t, d) = ready(45);
    let mut moves = std::collections::BTreeSet::new();
    for _ in 0..8 {
        let hidden = t.session(&d, json!({ "blind": true })).meta;
        let real = t.view("session.finish", json!({ "id": hidden.id })).meta.start_at;
        let by = hidden.start_at - real;
        assert!(by >= 364 * DAY && by % (7 * DAY) == 0, "moved by {by} ms");
        assert_eq!(Zone::NewYork.offset(hidden.start_at), Zone::NewYork.offset(real));
        moves.insert(by);
    }
    assert!(moves.len() >= 4, "eight sessions were moved by only {} different spans", moves.len());
}

/// Two installations that differ only in which market their blind session hides. Whatever can be asked outside the
/// session has to give the same answer in both, or somebody could find out by asking.
#[test]
fn nothing_outside_a_blind_session_tells_which_market_it_hides() {
    let look = |hides: usize| {
        let (mut t, gold) = ready(45);
        let sets = [gold, t.generate("XAGUSD", 8, 45), t.generate("US30", 9, 45)];
        t.set_limits(json!({ "allowed_instruments": ["XAUUSD", "XAGUSD", "US30"] }));
        let plain = t.session(&sets[0], json!({ "auto_paper": true })).meta.id;
        t.step(&plain, 2_000);
        let blind = t.session(&sets[hides], json!({ "auto_paper": true, "blind": true })).meta.id;
        t.step(&blind, 4_000);
        let mut out: Vec<(String, Value)> = Vec::new();
        let mut ask = |t: &mut T, m: &str, p: Value| {
            let a = t.answer(m, p.clone());
            out.push((format!("{m} {p}"), a));
        };
        for (m, p) in [
            ("data.list", json!({})), ("instruments.list", json!({})), ("market.watch", json!({})), ("journal.list", json!({})), ("journal.report", json!({})),
            ("coach.report", json!({})), ("memory.list", json!({})), ("memory.stats", json!({})), ("memory.export", json!({})), ("memory.graph", json!({})),
            ("memory.recall", json!({ "query": "paper trade", "limit": 40 })), ("news.calendar", json!({})), ("news.names", json!({})), ("system.audit", json!({ "limit": 200 })),
            ("research.list", json!({})), ("strategy.list", json!({})), ("session.get", json!({ "id": plain })),
        ] {
            ask(&mut t, m, p);
        }
        for d in &sets {
            for m in ["data.quality", "data.delete"] {
                ask(&mut t, m, json!({ "id": d }));
            }
            ask(&mut t, "market.state", json!({ "dataset_id": d }));
            ask(&mut t, "market.overlays", json!({ "dataset_id": d, "tf": "H1", "from": 0 }));
            ask(&mut t, "data.bars", json!({ "dataset_id": d, "tf": "H1" }));
            ask(&mut t, "session.bars", json!({ "id": blind, "dataset_id": d, "tf": "H1" }));
        }
        // The file somebody might open. What it hides comes back when it is restored.
        let file = t.ok("system.backup", json!({}))["json"].as_str().unwrap().to_string();
        let content: Value = serde_json::from_str(&file).unwrap();
        let about = &content["content"]["documents"];
        for c in ["sessions", "session_logs", "session_inputs", "reviews", "review_facts"] {
            check_words(c, &about[c], &["XAUUSD".into(), "XAGUSD".into(), "US30".into(), sets[hides].clone()]);
        }
        let before = t.get(&blind);
        t.ok("system.restore", json!({ "json": file }));
        assert_eq!(serde_json::to_value(t.get(&blind)).unwrap(), serde_json::to_value(before).unwrap());
        t.prove(&blind);
        // Finishing it shows everything at once, and the same after a restart.
        let done = t.view("session.finish", json!({ "id": blind }));
        assert_eq!((done.meta.dataset_id.as_str(), done.market.correlations.len()), (sets[hides].as_str(), 2));
        assert_eq!(t.restart().get(&blind).market, done.market);
        out
    };
    let (silver, dow) = (look(1), look(2));
    assert_eq!(silver.len(), dow.len());
    for ((asked, a), (_, b)) in silver.iter().zip(&dow) {
        // How the trading went is the trader's to know, and it differs because the markets do.
        let plain = |v: &Value| v.to_string().replace(|c: char| c.is_ascii_digit(), "");
        if asked.starts_with("system.audit") {
            assert_eq!(a["result"]["events"].as_array().unwrap().len(), b["result"]["events"].as_array().unwrap().len(), "{asked}");
            for (x, y) in a["result"]["events"].as_array().unwrap().iter().zip(b["result"]["events"].as_array().unwrap()) {
                assert_eq!(plain(&x["summary"]), plain(&y["summary"]));
            }
        } else {
            assert_eq!(a, b, "{asked} tells the two apart");
        }
    }
}
