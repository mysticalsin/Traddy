//! The journal, screenshots, playbooks, replays of trades and blind drills.
#[path = "memory_kit/mod.rs"]
mod kit;
use kit::*;
use serde_json::{Value, json};
use traddy_domain::*;

const STATEMENT: &str = "open time,close time,symbol,side,quantity,open price,close price,profit,commission\n2026-06-01 13:00,2026-06-01 14:00,XAUUSD,buy,1,2000,2010,1000,-7\n2026-06-02 13:00,2026-06-02 14:00,XAUUSD,sell,1,2000,2005,-500,-7\n2026-06-03 13:00,2026-06-03 14:00,XAUUSD,sell,1,two thousand,2005,-500,-7\n";

fn statement(account: Option<&str>) -> Value {
    json!({ "content": STATEMENT, "file_name": "history-55512345.csv", "account_id": account, "zone": "utc", "offset_min": null })
}

#[test]
fn every_filter_narrows_list_and_report_alike() {
    let mut set = trades(20);
    set[0].tags = vec!["fomo".into()];
    set[1].source = TradeSource::Reported;
    set[2].instrument_id = "US30".into();
    set[3].direction = Direction::Short;
    set[4].setup = None;
    set[5].mistakes = vec!["early".into()];
    set[6].note = "Waited for the close".into();
    set[7].session_id = Some("s".into());
    set[8].reviewed_at = Some(NOW);
    set[9].account_id = Some("a".into());
    let mut t = start(with_trades(&set));
    let cases = [
        (json!({}), 20),
        (json!({ "tags": ["fomo"] }), 1),
        (json!({ "sources": ["reported"] }), 1),
        (json!({ "instruments": ["US30"] }), 1),
        (json!({ "direction": "short" }), 1),
        (json!({ "setups": ["none"] }), 1),
        (json!({ "mistakes": ["early"] }), 1),
        (json!({ "text": "close waited" }), 1),
        (json!({ "session_id": "s" }), 1),
        (json!({ "account_id": "a" }), 1),
        (json!({ "unreviewed": true }), 19),
        (json!({ "outcome": "win" }), 10),
        (json!({ "from": set[10].exit_at }), 10),
        (json!({ "to": set[10].exit_at }), 10),
        (json!({ "outcome": "loss", "from": set[10].exit_at }), 5),
    ];
    for (f, n) in cases {
        let list = t.ok("journal.list", f.clone());
        assert_eq!((list["trades"].as_array().unwrap().len(), list["total"].as_u64()), (n, Some(20)), "{f}");
        assert_eq!(t.ok("journal.report", f.clone())["stats"]["n"].as_u64(), Some(n as u64), "{f}");
    }
    let r = t.ok("journal.report", json!({}));
    assert_eq!(r["sources"].as_array().unwrap().len(), 2, "simulated and reported results stay apart");
    let first = t.ok("journal.list", json!({}))["trades"][0]["id"].clone();
    assert_eq!(first, "trade-000020", "newest first");
}

#[test]
fn opinions_can_change_and_facts_cannot() {
    let set = trades(2);
    let mut t = start(with_trades(&set));
    let id = &set[0].id;
    let patch = |p: Value| json!({ "id": id, "patch": p });
    let got = t.ok("journal.update", patch(json!({ "tags": [" fomo ", "FOMO", "", "late  entry"], "note": "ok", "rating": 4, "reviewed": true, "plan": { "entry": 2000.0, "stop": 1999.0, "target": null, "qty": 1.0, "reason": "wave" } })));
    assert_eq!((&got["tags"], &got["rating"], &got["reviewed_at"]), (&json!(["fomo", "late entry"]), &json!(4), &json!(NOW)));
    for facts in [json!({ "net_micros": 9 }), json!({ "exit_price": 1.0, "r": 5.0 }), json!({})] {
        assert!(t.no("journal.update", patch(facts)).contains("never change"));
    }
    // A fact smuggled in beside a note changes nothing.
    t.ok("journal.update", patch(json!({ "note": "new", "net_micros": 9, "entry_at": 1 })));
    let now: Trade = serde_json::from_value(t.ok("journal.get", json!({ "id": id }))).unwrap();
    assert_eq!((now.net_micros, now.entry_at, now.exit_price, now.r), (set[0].net_micros, set[0].entry_at, set[0].exit_price, set[0].r));
    assert_eq!(now.note, "new");
    assert!(t.no("journal.update", patch(json!({ "rating": 6 }))).contains("1 to 5"));
    assert_eq!(t.ok("journal.update", patch(json!({ "rating": 0 })))["rating"], Value::Null);
    assert!(t.no("journal.update", patch(json!({ "playbook_id": "nope" }))).starts_with("not_found"));
    assert!(t.no("journal.update", patch(json!({ "account_id": "nope" }))).starts_with("not_found"));
    assert!(t.no("journal.update", json!({ "id": "x", "patch": { "note": "" } })).starts_with("not_found"));
    t.as_tool(|t| {
        assert!(t.no("journal.update", patch(json!({ "note": "tool" }))).contains("needs a person"));
        assert!(t.no("journal.delete", json!({ "ids": [id] })).contains("needs a person"));
        t.ok("journal.get", json!({ "id": id }));
    });
}

#[test]
fn deleting_is_all_or_nothing_and_takes_lessons_and_pictures_along() {
    let set = trades(3);
    let mut t = start(|m| {
        with_trades(&set)(m);
        let item = json!({ "id": "exp-1", "bank": "paper_trades", "text": "A long", "known_at": 5, "created_at": 5, "confidence": 1.0, "source_ref": set[0].id, "tags": [] });
        m.preload("memory", "exp-1", &item.to_string());
    });
    assert_eq!(t.ok("memory.stats", json!({}))["total"], 1);
    assert!(t.no("journal.delete", json!({ "ids": [set[0].id, "nope"] })).starts_with("not_found"));
    assert_eq!(t.ok("journal.list", json!({}))["total"], 3, "a failed request leaves nothing half done");
    t.ok("journal.attach", json!({ "trade_id": set[0].id, "name": "a.png", "mime": "image/png", "base64": png(10) }));
    t.ok("journal.delete", json!({ "ids": [set[0].id, set[0].id, set[1].id] }));
    assert_eq!(t.ok("journal.list", json!({}))["total"], 1);
    assert_eq!(t.ok("memory.stats", json!({}))["total"], 0);
    assert!(t.app.store_mut().blob_keys().unwrap().iter().all(|k| !k.starts_with("attachment/")));
    assert!(t.log()[0].contains("Deleted 2 trades"));
}

#[test]
fn a_statement_is_read_once_and_its_account_number_goes_nowhere() {
    let mut t = start(|_| ());
    assert!(t.no("journal.import", statement(Some("nope"))).starts_with("not_found"));
    let sum = t.ok("journal.import", statement(None));
    assert_eq!((&sum["imported"], sum["errors"].as_array().unwrap().len()), (&json!(2), 1), "{sum}");
    let again = t.ok("journal.import", statement(None));
    assert_eq!((&again["imported"], &again["duplicates"]), (&json!(0), &json!(2)));
    let list = t.ok("journal.list", json!({}));
    assert!(list["trades"].as_array().unwrap().iter().all(|x| x["source"] == "reported" && x["provenance"] == "reported"));
    let everything = format!("{list}{}", t.ok("system.audit", json!({ "limit": 100 })));
    assert!(!everything.contains("55512345"));
    assert!(t.no("journal.import", json!({ "content": "", "file_name": "x", "zone": "utc" })).starts_with("invalid"));
}

fn b64(bytes: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = (c[0] as usize) << 16 | (*c.get(1).unwrap_or(&0) as usize) << 8 | *c.get(2).unwrap_or(&0) as usize;
        for i in 0..4 {
            out.push(if i <= c.len() { A[n >> (18 - 6 * i) & 63] as char } else { '=' });
        }
    }
    out
}

fn png(size: usize) -> String {
    let mut b = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    b.resize(size.max(8), 7);
    b64(&b)
}

#[test]
fn only_real_pictures_are_kept() {
    let set = trades(2);
    let mut t = start(with_trades(&set));
    let id = set[0].id.clone();
    let attach = |name: &str, mime: &str, data: String| json!({ "trade_id": id, "name": name, "mime": mime, "base64": data });
    for (what, bytes) in [("html", b"<html><script>alert(1)</script>".to_vec()), ("svg", b"<svg onload=alert(1)>".to_vec()), ("short", vec![0x89, b'P']), ("empty", vec![]), ("riff", b"RIFF1234WAVE".to_vec())] {
        assert!(t.no("journal.attach", attach("x.png", "image/png", b64(&bytes))).contains("not a PNG"), "{what}");
    }
    assert!(t.no("journal.attach", attach("x.png", "image/png", "%%%%".into())).contains("damaged"));
    assert!(t.no("journal.attach", attach("x.png", "image/png", png(5 * 1024 * 1024 + 1))).contains("5 MB"));
    let got = t.ok("journal.attach", attach("..\\..//etc/<b>My chart\u{202e}</b>.html", "text/html", png(5 * 1024 * 1024)));
    let shot = &got["screenshots"][0];
    assert_eq!((&shot["mime"], &shot["bytes"]), (&json!("image/png"), &json!(5 * 1024 * 1024)));
    let name = shot["name"].as_str().unwrap();
    assert!(name.ends_with(".png") && !name.contains(['/', '\\', '<', '>', '\u{202e}']), "{name}");
    let ask = json!({ "trade_id": id, "attachment_id": shot["id"] });
    let back = t.ok("journal.attachment", ask.clone());
    assert_eq!(back["base64"], png(5 * 1024 * 1024), "the same bytes come back");
    // A picture is only reachable through its own trade.
    assert!(t.no("journal.attachment", json!({ "trade_id": set[1].id, "attachment_id": shot["id"] })).starts_with("not_found"));
    for bytes in [vec![0xff, 0xd8, 0xff, 0xe0], b"GIF89a..".to_vec(), b"RIFF1234WEBPVP8 ".to_vec()] {
        t.ok("journal.attach", attach("x", "", b64(&bytes)));
    }
    for _ in 4..10 {
        t.ok("journal.attach", attach("x", "", png(8)));
    }
    assert!(t.no("journal.attach", attach("x", "", png(8))).contains("already has 10"));
    assert_eq!(t.ok("journal.detach", ask.clone())["screenshots"].as_array().unwrap().len(), 9);
    assert!(t.no("journal.attachment", ask).starts_with("not_found"));
}

#[test]
fn playbook_results_come_from_the_trades() {
    let mut t = start(with_trades(&trades(4)));
    let new = json!({ "id": "", "name": " Wave ", "setup": "continuation", "rules": ["Wait for the close", " "], "notes": "", "updated_at": 0 });
    let book = t.ok("journal.save_playbook", new.clone());
    assert_eq!((&book["name"], &book["rules"], &book["updated_at"]), (&json!("Wave"), &json!(["Wait for the close"]), &json!(NOW)));
    assert!(t.no("journal.save_playbook", new).contains("already called"));
    let list = t.ok("journal.playbooks", json!({}));
    assert!(list[0].get("trades").is_none() && list.as_array().unwrap().len() == 1);
    let of = |t: &mut T| {
        let r = t.ok("journal.report", json!({}));
        r["by_playbook"].as_array().unwrap().iter().find(|b| b["key"] == book["id"]).map(|b| (b["label"].clone(), b["n"].clone(), b["net_micros"].clone()))
    };
    assert_eq!(of(&mut t), None);
    t.ok("journal.update", json!({ "id": "trade-000001", "patch": { "playbook_id": book["id"] } }));
    t.ok("journal.update", json!({ "id": "trade-000002", "patch": { "playbook_id": book["id"] } }));
    assert_eq!(of(&mut t), Some((json!("Wave"), json!(2), json!(100_000_000))));
    t.ok("journal.delete_playbook", json!({ "id": book["id"] }));
    assert_eq!(of(&mut t).unwrap().0, "Deleted playbook");
}

#[test]
fn day_notes_show_in_the_report_and_an_empty_one_goes_away() {
    let mut t = start(with_trades(&trades(4)));
    for bad in ["2026-02-30", "2026-6-1", "yesterday", "", "2026-06-01x", "\u{ff12}026-06-01"] {
        assert!(t.no("journal.day_note", json!({ "date": bad, "text": "x" })).contains("not a date"), "{bad}");
    }
    let note = |t: &mut T| t.ok("journal.report", json!({}))["daily"].as_array().unwrap().iter().find(|d| d["date"] == "2026-06-01").unwrap()["note"].clone();
    t.ok("journal.day_note", json!({ "date": "2026-06-01", "text": "Slept badly." }));
    assert_eq!(note(&mut t), "Slept badly.");
    t.ok("journal.day_note", json!({ "date": "2026-06-01", "text": " " }));
    assert_eq!(note(&mut t), Value::Null);
}

#[test]
fn the_coach_reads_the_filtered_trades() {
    let mut set = trades(40);
    for x in set.iter_mut().take(12) {
        x.wave_state = Some(WaveState::IndicationCandidate);
    }
    let mut t = start(with_trades(&set));
    let c = t.ok("coach.report", json!({}));
    assert_eq!((c["trades"].as_u64(), c["generated_at"].as_i64()), (Some(40), Some(NOW)));
    assert!(!c["findings"].as_array().unwrap().is_empty(), "{c}");
    assert_eq!(t.ok("coach.report", json!({ "direction": "short" }))["trades"], 0);
}

fn sample(t: &mut T) -> Vec<Value> {
    t.ok("system.load_sample", json!({}))["datasets"].as_array().unwrap().clone()
}

/// Everything about a hidden market that must not appear before the answer.
fn assert_blind(json: &Value, data: &Value, truth: &DatasetMeta) {
    let text = json.to_string();
    for secret in [truth.instrument_id.as_str(), truth.id.as_str(), truth.name.as_str(), "right_answer", "outcome_atr", "\"why\":\"", "hidden\":[", "dataset_id"] {
        assert!(!text.contains(secret), "{secret} leaked in {}", &text[..text.len().min(400)]);
    }
    let _ = data;
}

#[test]
fn a_drill_gives_nothing_away_before_the_answer() {
    let mut t = start(|_| ());
    let data = sample(&mut t);
    let meta: DatasetMeta = serde_json::from_value(data[0].clone()).unwrap();
    let start = t.ok("coach.start", json!({ "kind": "mixed", "dataset_id": meta.id, "count": 6, "seed": 11 }));
    assert_blind(&start, &data[0], &meta);
    let id = start["id"].clone();
    let items = start["items"].as_array().unwrap().clone();
    assert!(items.len() >= 4);
    assert_blind(&t.ok("coach.drills", json!({})), &data[0], &meta);
    let log = t.log().join("\n");
    assert!(log.contains("blind practice set") && !log.lines().next().unwrap().contains(&meta.instrument_id));

    let ask = |item: &Value, tf: &str| json!({ "drill_id": id, "item_id": item["id"], "tf": tf });
    for item in &items {
        for tf in ["M5", "M15", "H1"] {
            let b = t.ok("coach.bars", ask(item, tf));
            assert_blind(&b, &data[0], &meta);
            assert_eq!(b["hidden_after"], Value::Null, "whether something follows is not told");
            assert!(b["overlays"]["waves"].as_array().unwrap().is_empty(), "a drawn wave is the answer");
            let shown = b["bars"]["t"].as_array().unwrap();
            // Neither the first nor the last time is inside the real data.
            for at in [shown.first(), shown.last()].into_iter().flatten().filter_map(Value::as_i64) {
                assert!(at > meta.to || at < meta.from, "a real date leaked");
            }
        }
    }

    let first = &items[0];
    let answered = t.ok("coach.answer", json!({ "drill_id": id, "item_id": first["id"], "answer": "wait", "elapsed_ms": 4000 }));
    let open = &answered["items"].as_array().unwrap()[1..];
    assert!(open.iter().all(|i| i["reveal"].is_null() && i["answer"].is_null()), "one answer opens one question");
    let reveal = &answered["items"][0]["reveal"];
    assert_eq!(reveal["instrument_id"], meta.instrument_id.as_str());
    assert!((meta.from..=meta.to).contains(&reveal["at"].as_i64().unwrap()));
    assert!(t.no("coach.answer", json!({ "drill_id": id, "item_id": first["id"], "answer": "long", "elapsed_ms": 1 })).contains("already answered"));
    let after = t.ok("coach.bars", ask(first, "M5"));
    assert!(after["hidden_after"].is_i64(), "now the future is shown and marked");
    assert_blind(&t.ok("coach.bars", ask(&items[1], "M5")), &data[0], &meta);

    for i in &items[1..] {
        t.ok("coach.answer", json!({ "drill_id": id, "item_id": i["id"], "answer": "wait", "elapsed_ms": 1 }));
    }
    let scores = t.ok("coach.scores", json!({}));
    assert_eq!((scores[0]["drill_id"].clone(), scores[0]["n"].as_u64()), (id.clone(), Some(items.len() as u64)));
    assert!(t.log()[0].starts_with("Finished a blind practice set"));

    // Without the data the error does not name it either.
    t.app.store_mut().delete_blob(&format!("bars/{}", meta.id)).unwrap();
    let mut fresh = start_again(t);
    let refused = fresh.no("coach.bars", ask(first, "M5"));
    assert!(refused.starts_with("unavailable") && !refused.contains(&meta.id), "{refused}");
}

/// The same stored data in a new application, so nothing is answered from memory.
fn start_again(mut t: T) -> T {
    let mut copy = Vec::new();
    for c in t.app.store_mut().collections().unwrap() {
        for (id, json) in t.app.store_mut().list(&c).unwrap() {
            copy.push((c.clone(), id, json));
        }
    }
    let audit = t.app.store_mut().audit().unwrap();
    start(|m| {
        copy.iter().for_each(|(c, id, j)| m.preload(c, id, j));
        audit.into_iter().for_each(|a| m.preload_audit(a));
    })
}

#[test]
fn drills_refuse_what_they_cannot_do() {
    let mut t = start(|_| ());
    assert!(t.no("coach.start", json!({ "kind": "mixed", "count": 10 })).contains("no price data"));
    sample(&mut t);
    assert!(t.no("coach.start", json!({ "kind": "juggling", "count": 10 })).starts_with("invalid"));
    assert!(t.no("coach.start", json!({ "kind": "mixed", "count": 500 })).starts_with("invalid"));
    assert!(t.no("coach.bars", json!({ "drill_id": "x", "item_id": "y", "tf": "M5" })).starts_with("not_found"));
    let d = t.ok("coach.start", json!({ "kind": "mixed", "count": 4, "seed": 3 }));
    assert_eq!(d["provenance"], "synthetic");
    assert!(t.no("coach.bars", json!({ "drill_id": d["id"], "item_id": "item-99", "tf": "M5" })).starts_with("not_found"));
}

#[test]
fn a_trade_opens_two_hours_before_its_entry() {
    let mut first = start(|_| ());
    let meta: DatasetMeta = serde_json::from_value(sample(&mut first)[0].clone()).unwrap();
    let at = Tf::H1.open_of(meta.from + (meta.to - meta.from) / 2);
    let entry = (0..200).map(|h| at + h * HOUR).find(|x| session_at(*x) == SessionName::LondonNewYork).unwrap();
    let mut own = trade("own", entry, 1.0);
    own.instrument_id = meta.instrument_id.clone();
    own.dataset_id = Some(meta.id.clone());
    own.provenance = Provenance::Synthetic;
    let mut reported = trade("reported", entry, 1.0);
    reported.instrument_id = meta.instrument_id.clone();
    reported.provenance = Provenance::Reported;
    reported.source = TradeSource::Reported;
    let mut t = start(with_trades(&[own, reported]));
    assert!(t.no("journal.replay", json!({ "id": "own" })).contains("No stored prices"));
    sample(&mut t);
    let view = t.ok("journal.replay", json!({ "id": "own" }));
    assert_eq!((&view["meta"]["dataset_id"], &view["meta"]["kind"]), (&json!(meta.id), &json!("replay")));
    let clock = view["meta"]["clock"].as_i64().unwrap();
    assert!((entry - 2 * HOUR - 30 * MINUTE..=entry - HOUR).contains(&clock), "{} against {}", iso_minute(clock), iso_minute(entry));
    // A real trade is never replayed on invented prices.
    assert!(t.no("journal.replay", json!({ "id": "reported" })).contains("Import bars"));
    t.as_tool(|t| assert!(t.no("journal.replay", json!({ "id": "own" })).contains("needs a person")));
}

#[test]
fn trades_of_a_running_blind_session_stay_out_of_sight() {
    let mut set = trades(3);
    set[0].session_id = Some("session-000001".into());
    let mut s = replay("d", "XAUUSD", set[0].exit_at);
    s.config.blind = true;
    let note = json!({ "id": "m", "bank": "paper_trades", "text": "Paper trade: long gold", "known_at": 5, "created_at": 5, "confidence": 1.0, "source_ref": set[0].id, "tags": [] });
    let open = |s: &SessionMeta| {
        start(|m| {
            with_trades(&set)(m);
            put(m, "sessions", &s.id, s);
            m.preload("memory", "m", &note.to_string());
        })
    };
    let mut t = open(&s);
    assert_eq!(t.ok("journal.list", json!({}))["total"], 2);
    assert_eq!(t.ok("journal.report", json!({}))["stats"]["n"], 2);
    let no = t.no("journal.get", json!({ "id": set[0].id }));
    assert!(no.contains("blind session") && !no.contains("XAU"));
    assert_eq!((t.ok("memory.list", json!({})), t.ok("memory.recall", json!({ "query": "gold" }))["hits"].clone()), (json!([]), json!([])));
    s.status = SessionStatus::Finished;
    let mut t = open(&s);
    assert_eq!(t.ok("journal.list", json!({}))["total"], 3);
    assert_eq!(t.ok("memory.list", json!({})).as_array().unwrap().len(), 1);
}
