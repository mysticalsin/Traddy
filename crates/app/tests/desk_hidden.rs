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
    check_words("the finished session", &serde_json::to_value(&v).unwrap(), &words);
    t.prove(&id);
}
