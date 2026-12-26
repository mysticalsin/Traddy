//! Memory: who may write what, and what can be recalled at which moment.
#[path = "memory_kit/mod.rs"]
mod kit;
use kit::*;
use serde_json::{Value, json};
use traddy_domain::*;

fn note(bank: &str, text: &str) -> Value {
    json!({ "bank": bank, "text": text })
}

#[test]
fn tools_write_ideas_and_people_write_all_but_experience() {
    let mut t = start(|_| ());
    t.as_tool(|t| {
        for bank in ["wave_examples", "counterexamples", "model_errors", "hypotheses"] {
            let i = t.ok("memory.retain", note(bank, "Gold paused before noon"));
            assert!(i["tags"].to_string().contains("written by a tool") && i["confidence"].as_f64() < Some(0.5));
        }
        for bank in ["approved_rules", "course_evidence", "rejected_setups", "paper_trades"] {
            assert!(t.no("memory.retain", note(bank, "x")).starts_with("refused"), "{bank}");
        }
        let mut back = note("hypotheses", "Gold will rise");
        back["known_at"] = json!(NOW - DAY);
        assert!(t.no("memory.retain", back).contains("date a note back"));
        for (m, p) in [("memory.decide", json!({ "id": "x", "approve": true, "note": "y" })), ("memory.delete", json!({ "bank": "hypotheses" })), ("memory.reflect", json!({})), ("memory.rebuild", json!({}))] {
            assert!(t.no(m, p).contains("needs a person"), "{m}");
        }
    });
    for bank in ["approved_rules", "course_evidence", "rejected_setups"] {
        t.ok("memory.retain", note(bank, "By hand"));
    }
    assert!(t.no("memory.retain", note("paper_trades", "I won")).contains("trades only"));
    assert!(t.no("memory.retain", note("hypotheses", "  ")).starts_with("invalid"));
    let mut future = note("hypotheses", "x");
    future["known_at"] = json!(NOW + 1);
    assert!(t.no("memory.retain", future).contains("future"));
    let mut wrong = note("hypotheses", "x");
    wrong["instrument_id"] = json!("MOON");
    assert!(t.no("memory.retain", wrong).starts_with("not_found"));
}

#[test]
fn a_key_in_a_tools_note_is_not_stored() {
    let mut t = start(|_| ());
    let key = format!("sk-{}", "Zq7Xw9Rt2Lm5Vb8Nc3Hd6Kf1Pj4");
    let words = format!("The feed answered with {key} before noon");
    let p = json!({ "bank": "model_errors", "text": words, "tags": [key], "source_ref": key });
    let i = t.as_tool(|t| t.ok("memory.retain", p.clone()));
    assert!(!i.to_string().contains(&key), "{i}");
    let text = i["text"].as_str().unwrap();
    assert!(text.starts_with("The feed answered with ") && text.ends_with(" before noon"), "{text}");
    assert_eq!(t.ok("memory.retain", p)["text"], words.as_str(), "what the trader types stays as typed");
}

#[test]
fn recall_never_returns_what_was_not_known_yet() {
    let mut t = start(|_| ());
    for (days, text) in [(30, "Deep correction on gold in London"), (1, "Deep correction on gold in New York")] {
        let mut n = note("wave_examples", text);
        n["known_at"] = json!(NOW - days * DAY);
        t.ok("memory.retain", n);
    }
    let ask = |as_of: Ms| json!({ "query": "deep correction gold", "as_of": as_of });
    let now = t.ok("memory.recall", ask(NOW + 100 * DAY));
    assert_eq!((now["hits"].as_array().unwrap().len(), now["as_of"].as_i64()), (2, Some(NOW)), "nobody looks past the present");
    let past = t.ok("memory.recall", ask(NOW - 10 * DAY));
    assert_eq!((past["hits"].as_array().unwrap().len(), past["withheld_future"].as_u64()), (1, Some(1)));
    assert!(past["hits"][0]["item"]["text"].as_str().unwrap().contains("London"));
    let before = t.audit_count();
    assert_eq!(t.ok("memory.recall", ask(NOW)), t.ok("memory.recall", ask(NOW)), "reading changes nothing");
    assert_eq!(t.audit_count(), before);
    let rows = t.ok("memory.list", json!({ "limit": 1 }));
    assert!(rows[0]["text"].as_str().unwrap().contains("New York"), "newest first");
}

fn experience(n: usize) -> impl FnOnce(&mut traddy_app::MemStore) {
    move |m| {
        for i in 0..n {
            let at = NOW - (100 - i as i64) * DAY;
            let item = json!({ "id": format!("exp-{i:03}"), "bank": "paper_trades", "text": "Long on gold", "known_at": at, "created_at": at, "instrument_id": "XAUUSD",
                "market_session": "london", "regime": "normal", "direction": "long", "source_ref": format!("trade-{i}"), "confidence": 1.0, "outcome_r": if i % 3 == 0 { -1.0 } else { 2.0 }, "outcome_known_at": at, "tags": ["setup:continuation"] });
            m.preload("memory", &format!("exp-{i:03}"), &item.to_string());
        }
    }
}

#[test]
fn results_become_questions_and_a_person_settles_them() {
    let mut t = start(experience(24));
    let new = t.ok("memory.reflect", json!({}));
    let h = &new[0];
    assert_eq!((&h["bank"], &h["status"]), (&json!("hypotheses"), &json!("open")), "{new}");
    assert_eq!(t.ok("memory.reflect", json!({})), json!([]), "the same evidence is written down once");
    assert_eq!(t.ok("memory.stats", json!({}))["open_hypotheses"], 1);
    assert!(t.no("memory.decide", json!({ "id": h["id"], "approve": true, "note": "" })).contains("reason"));
    let d = t.ok("memory.decide", json!({ "id": h["id"], "approve": true, "note": "Held up on new data." }));
    assert_eq!(d["status"], "approved");
    assert_eq!(d["bank"], "hypotheses", "an approved idea is still not a rule");
    assert!(t.log()[0].contains("only a rule card"));
    assert!(t.no("memory.decide", json!({ "id": h["id"], "approve": true, "note": "again" })).contains("already approved"));
    assert!(t.no("memory.decide", json!({ "id": "exp-001", "approve": true, "note": "x" })).contains("Only a hypothesis"));
}

#[test]
fn forgetting_exporting_and_rebuilding() {
    let mut t = start(experience(5));
    t.ok("memory.retain", note("hypotheses", "One"));
    let two = t.ok("memory.retain", note("hypotheses", "Two"));
    let file = t.ok("memory.export", json!({}));
    let lines: Vec<MemoryItem> = file["content"].as_str().unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!((lines.len(), &file["name"]), (7, &json!("traddy-memory.jsonl")));
    for bad in [json!({}), json!({ "id": two["id"], "bank": "hypotheses" })] {
        assert!(t.no("memory.delete", bad).starts_with("invalid"));
    }
    assert!(t.no("memory.delete", json!({ "id": "nope" })).starts_with("not_found"));
    assert_eq!(t.ok("memory.delete", json!({ "id": two["id"] }))["total"], 6);
    assert_eq!(t.ok("memory.delete", json!({ "bank": "paper_trades" }))["total"], 1);
    assert_eq!(t.ok("memory.rebuild", json!({}))["total"], 1);
    assert_eq!(t.ok("memory.recall", json!({ "query": "gold" }))["hits"], json!([]));
}

#[test]
fn the_graph_joins_what_is_stored() {
    let mut t = start(experience(3));
    t.ok("library.save_source", json!({ "id": "", "namespace": "Ann", "title": "Waves", "kind": "course", "status": "missing", "document_ids": [], "note": "", "updated_at": 0 }));
    t.ok("news.import_beliefs", json!({ "text": "## US30\n- CPI m/m: green bearish, red bullish", "namespace": "Ann" }));
    let g = t.ok("memory.graph", json!({ "limit": 500 }));
    let kinds: std::collections::BTreeSet<String> = g["nodes"].as_array().unwrap().iter().map(|n| n["kind"].as_str().unwrap().to_string()).collect();
    for k in ["instructor", "source", "rule", "strategy", "instrument", "trade", "hypothesis"] {
        assert!(kinds.contains(k), "{k} is missing from {kinds:?}");
    }
    assert!(g["nodes"].as_array().unwrap().iter().any(|n| n["kind"] == "source" && n["missing"] == true), "a known gap is drawn");
    assert!(!g["links"].as_array().unwrap().is_empty());
    let near = t.ok("memory.graph", json!({ "focus": "author:Ann" }));
    assert!(near["nodes"].as_array().unwrap().len() < g["nodes"].as_array().unwrap().len());
    assert_eq!(t.ok("memory.graph", json!({ "limit": 2 }))["truncated"], true);
}
