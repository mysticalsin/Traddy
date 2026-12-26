mod data_support;
use data_support::*;
use serde_json::{Value, json};
use traddy_domain::*;

fn item(status: &Value, id: &str) -> Value {
    status["readiness"].as_array().unwrap().iter().find(|r| r["id"] == id).unwrap_or_else(|| panic!("no {id}")).clone()
}

#[test]
fn a_new_trader_is_told_what_to_do_in_order() {
    let mut t = new();
    let s = t.ok("system.status", json!({}));
    assert_eq!(s["mode"], "paper");
    assert_eq!(s["ready"], false);
    let ids: Vec<&str> = s["readiness"].as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap()).collect();
    assert_eq!(ids, ["data", "instrument", "limits", "rules", "calendar", "session"]);
    let routes = include_str!("../../../ui/src/routes.ts");
    for r in s["readiness"].as_array().unwrap() {
        assert_eq!(r["done"], false, "{r}");
        assert!(r["detail"].as_str().unwrap().ends_with('.'), "{r}");
        assert!(routes.contains(&format!("id: \"{}\"", r["route"].as_str().unwrap())), "{r}");
        assert!(!r["action"].as_str().unwrap().is_empty());
    }
    assert!(item(&s, "limits")["detail"].as_str().unwrap().contains("Loss in one day"));
    assert!(item(&s, "rules")["detail"].as_str().unwrap().contains("6 of 6"));
    assert_eq!(item(&s, "calendar")["required"], false);
    assert_eq!(item(&s, "instrument")["required"], false);
    assert!(s["storage_note"].as_str().unwrap().ends_with('.'));

    // Each step shows at once, although the answer is cached.
    let d = t.generate("XAUUSD", 5);
    t.ok("settings.set", json!({ "limits": limits() }));
    let gold = t.ok("instruments.list", json!({})).as_array().unwrap().iter().find(|i| i["id"] == "XAUUSD").unwrap().clone();
    t.ok("instruments.save", json!({ "instrument": gold, "confirmed": true }));
    for (n, id) in ["icc.swing", "icc.indication", "icc.correction", "icc.continuation", "icc.invalidation", "icc.expiry"].into_iter().enumerate() {
        let s = t.ok("system.status", json!({}));
        assert!(item(&s, "rules")["detail"].as_str().unwrap().contains(&format!("{} of 6", 6 - n)), "{}", item(&s, "rules"));
        for reviewer in ["A", "B"] {
            t.ok("library.review", json!({ "id": id, "reviewer": reviewer, "verdict": "agree", "note": "Checked against the charts." }));
        }
        t.ok("library.decide", json!({ "id": id, "approve": true, "note": "Good." }));
    }
    t.put_session("s1", &d, d.to, |_| {});
    let s = t.ok("system.status", json!({}));
    for id in ["data", "instrument", "limits", "rules", "session"] {
        assert_eq!(item(&s, id)["done"], true, "{id}");
    }
    assert_eq!(s["ready"], true, "the calendar only helps");
    assert_eq!(s["datasets"], 1);
    assert_eq!(s["audit_events"].as_u64().unwrap() as usize, t.log().len());
}

#[test]
fn the_kill_switch_engages_freely_and_releases_only_with_a_reason() {
    let mut t = new();
    let k = t.ok("system.kill", json!({ "engage": true, "reason": null }));
    assert_eq!(k["engaged"], true);
    assert_eq!(k["since"], NOW);
    assert_eq!(t.last_log().kind, "kill");
    let s = t.ok("system.status", json!({}));
    assert_eq!(s["kill"]["engaged"], true);
    assert!(s["warnings"][0].as_str().unwrap().contains("kill switch"));

    // Nothing may look like an open door while it is engaged.
    let d = t.generate("XAUUSD", 10);
    let m = t.ok("market.state", json!({ "dataset_id": d.id, "at": null }));
    assert_eq!(m["decision"]["word"], "blocked");
    assert!(m["decision"]["reasons"].to_string().contains("kill switch"), "{}", m["decision"]);

    for reason in [json!(null), json!(""), json!("   ")] {
        assert!(t.no("system.kill", json!({ "engage": false, "reason": reason })).message.contains("reason"));
    }
    assert_eq!(t.ok("system.status", json!({}))["kill"]["engaged"], true);
    t.ok("system.kill", json!({ "engage": false, "reason": "Checked the feed." }));
    assert_eq!(t.ok("system.status", json!({}))["kill"]["engaged"], false);
    assert!(t.last_log().summary.contains("Checked the feed."));

    t.ctx.actor = Actor::Tool;
    assert_eq!(t.no("system.kill", json!({ "engage": true, "reason": null })).code, "refused");
}

#[test]
fn audit_pages_filters_and_never_loses_an_entry() {
    let mut t = new();
    for i in 0..25 {
        t.ok("system.kill", json!({ "engage": i % 2 == 0, "reason": format!("round {i}") }));
    }
    t.ok("settings.set", json!({ "theme": "light" }));
    let (mut seen, mut before) = (Vec::new(), Value::Null);
    loop {
        let page = t.ok("system.audit", json!({ "kind": "kill", "text": null, "before_seq": before, "limit": 10 }));
        assert_eq!(page["total"], 25);
        assert!(page["kinds"].as_array().unwrap().contains(&json!("system")));
        let events = page["events"].as_array().unwrap().clone();
        if events.is_empty() {
            break;
        }
        before = events.last().unwrap()["seq"].clone();
        seen.extend(events.iter().map(|e| e["seq"].as_u64().unwrap()));
    }
    assert_eq!(seen.len(), 25);
    assert!(seen.windows(2).all(|w| w[0] > w[1]));
    let one = t.ok("system.audit", json!({ "kind": null, "text": "ROUND 17", "before_seq": null, "limit": null }));
    assert_eq!(one["total"], 1);
    assert_eq!(t.ok("system.verify_audit", json!({}))["ok"], true);
}

#[test]
fn tampering_with_one_entry_is_found_wherever_it_is() {
    let mut t = new();
    for i in 0..6 {
        t.ok("system.kill", json!({ "engage": i % 2 == 0, "reason": "drill" }));
    }
    let n = t.log().len();
    for at in 0..n {
        for how in 0..4 {
            let store = t.copy(|log| match how {
                0 => log[at].summary.push('!'),
                1 => log[at].at += 1,
                2 => log[at].actor = Actor::Tool,
                _ => {
                    log.remove(at);
                }
            });
            let mut bad = open(store);
            let s = bad.ok("system.status", json!({}));
            assert_eq!(s["audit_ok"], false, "entry {at}, change {how}");
            assert!(s["warnings"].to_string().contains("audit log is damaged"));
            // Writing more does not heal it.
            bad.ok("system.kill", json!({ "engage": true, "reason": null }));
            let c = bad.ok("system.verify_audit", json!({}));
            assert_eq!(c["ok"], false, "entry {at}, change {how}");
            assert_eq!(bad.ok("system.status", json!({}))["audit_ok"], false);
        }
    }
    let mut good = open(t.copy(|_| {}));
    assert_eq!(good.ok("system.status", json!({}))["audit_ok"], true);
}

#[test]
fn settings_are_checked_and_every_limit_change_is_logged() {
    let mut t = new();
    let s = t.ok("settings.set", json!({ "limits": limits() }));
    assert_eq!(s["limits"]["updated_at"], NOW);
    let e = t.last_log();
    assert_eq!(e.kind, "risk");
    assert!(e.summary.contains("Loss on one trade changed from not set to 500 USD"), "{}", e.summary);

    let mut l = limits();
    l["max_trade_loss_micros"] = json!(250_000_000i64);
    t.ok("settings.set", json!({ "limits": l }));
    assert_eq!(t.last_log().summary, "Loss on one trade changed from 500 USD to 250 USD.");
    // The same again is not a change.
    let n = t.log().len();
    t.ok("settings.set", json!({ "limits": l }));
    assert_eq!(t.log().len(), n);

    for (field, value) in [
        ("max_trade_loss_micros", json!(-5)),
        ("max_trade_loss_micros", json!(0)),
        ("max_daily_loss_micros", json!(9e18 as i64)),
        ("max_position_qty", json!(0.0)),
        ("max_leverage", json!(-1.0)),
        ("max_leverage", json!(5000.0)),
        ("max_open_positions", json!(0)),
        ("max_trades_per_day", json!(0)),
        ("max_spread_ticks", json!(0)),
        ("max_slippage_ticks", json!(-1)),
        ("max_quote_age_ms", json!(10)),
        ("news_blackout_min", json!(5000)),
        ("allowed_instruments", json!(["NOPE"])),
    ] {
        let mut l = limits();
        l[field] = value;
        // Together with a valid change, to see that nothing is kept.
        t.no("settings.set", json!({ "theme": "light", "limits": l }));
    }
    assert_eq!(t.ok("settings.get", json!({}))["theme"], "dark");
    for bad in [
        json!({ "display_zone": "Europe/Paris; rm" }),
        json!({ "chart_profile": "{not json" }),
        json!({ "reviewer_name": "x".repeat(81) }),
    ] {
        t.no("settings.set", bad);
    }
    let mut config = serde_json::to_value(SessionConfig::default()).unwrap();
    config["risk_pct"] = json!(0.0);
    t.no("settings.set", json!({ "default_config": config }));
    config["risk_pct"] = json!(1.0);
    config["strategy_id"] = json!("missing");
    assert_eq!(t.no("settings.set", json!({ "default_config": config })).code, "not_found");

    // A name is personal: it is stored and never logged.
    t.ok("settings.set", json!({ "reviewer_name": "Zebulon" }));
    assert_eq!(t.ok("settings.get", json!({}))["reviewer_name"], "Zebulon");
    assert!(!serde_json::to_string(&t.log()).unwrap().contains("Zebulon"));

    // Weak limits are allowed and pointed out.
    let mut l = limits();
    l["max_trade_loss_micros"] = json!(50_000_000_000i64);
    t.ok("settings.set", json!({ "limits": l }));
    assert!(t.ok("system.status", json!({}))["warnings"].to_string().contains("50.0% of the starting balance"));
}

#[test]
fn a_backup_restores_into_an_empty_store_with_identical_answers() {
    let mut t = new();
    let d = t.generate("XAUUSD", 25);
    t.ok("settings.set", json!({ "limits": limits(), "reviewer_name": "R" }));
    let spec = t.template();
    t.ok("strategy.save", json!({ "spec": spec }));
    t.ok("system.kill", json!({ "engage": true, "reason": "for the backup" }));
    let questions = [
        ("settings.get", json!({})),
        ("data.list", json!({})),
        ("data.quality", json!({ "id": d.id })),
        ("data.bars", json!({ "dataset_id": d.id, "tf": "M15", "after": null, "before": null, "limit": 300 })),
        ("market.watch", json!({})),
        ("market.state", json!({ "dataset_id": d.id, "at": d.to - 3 * DAY })),
        ("strategy.list", json!({})),
        ("library.cards", json!({})),
        ("instruments.list", json!({})),
    ];
    let before: Vec<Value> = questions.iter().map(|(m, p)| t.ok(m, p.clone())).collect();
    let log = t.log();
    let b = t.ok("system.backup", json!({}));
    let json_text = b["json"].as_str().unwrap().to_string();
    assert!(t.last_log().summary.contains("backup"));

    let mut u = new();
    u.ok("settings.set", json!({ "theme": "light" }));
    let r = u.ok("system.restore", json!({ "json": json_text }));
    assert_eq!(r["items"], b["items"]);
    let after: Vec<Value> = questions.iter().map(|(m, p)| u.ok(m, p.clone())).collect();
    assert_eq!(before, after);
    let new_log = u.log();
    assert_eq!(new_log[..log.len()], log[..]);
    assert_eq!(new_log.len(), log.len() + 1);
    assert!(new_log.last().unwrap().summary.contains("restored"));
    let s = u.ok("system.status", json!({}));
    assert_eq!((s["audit_ok"].clone(), s["kill"]["engaged"].clone(), s["datasets"].clone()), (json!(true), json!(true), json!(1)));
    // Ids go on where they stopped.
    assert_ne!(u.generate("XAGUSD", 5).id, d.id);

    // Damaged, edited, foreign and newer files change nothing.
    let mut v = new();
    for (bad, word) in [
        (json_text.replacen("for the backup", "for the back-up", 1), "checksum"),
        (json_text[..json_text.len() / 2].to_string(), "complete"),
        ("{}".into(), "complete"),
        (json_text.replacen("traddy-backup", "other", 1), "not a Traddy backup"),
        (json_text.replacen("\"format\":1", "\"format\":2", 1), "newer"),
        (json_text.replacen(&format!("\"version\":\"{}\"", env!("CARGO_PKG_VERSION")), "\"version\":\"99.0.0\"", 1), "newer"),
    ] {
        let e = v.no("system.restore", json!({ "json": bad }));
        assert!(e.message.contains(word), "{word}: {}", e.message);
    }
    assert_eq!(v.ok("system.verify_audit", json!({}))["ok"], true);
}

#[test]
fn a_restore_that_fails_halfway_leaves_everything_as_it_was() {
    let mut t = new();
    t.generate("XAUUSD", 5);
    // A correct checksum over a damaged blob: the failure comes after the old data was already erased.
    let content = "{\"documents\":{\"notes\":{\"a\":1}},\"blobs\":{\"bars/x\":\"***\"},\"audit\":[]}";
    let file = format!("{{\"kind\":\"traddy-backup\",\"format\":1,\"version\":\"0.0.1\",\"created_at\":0,\"sha256\":\"{}\",\"content\":{content}}}", sha256(content.as_bytes()));
    assert!(t.no("system.restore", json!({ "json": file })).message.contains("bars/x"));
    let s = t.ok("system.status", json!({}));
    assert_eq!((s["datasets"].clone(), s["audit_ok"].clone()), (json!(1), json!(true)));
    t.ok("system.kill", json!({ "engage": true, "reason": null }));
    assert_eq!(t.ok("system.verify_audit", json!({}))["ok"], true);
}

#[test]
fn erase_needs_the_word_and_starts_over() {
    let mut t = new();
    t.generate("XAUUSD", 5);
    t.ok("settings.set", json!({ "limits": limits() }));
    for word in ["", "erase", "ERASE ", "yes"] {
        t.no("system.erase", json!({ "confirm": word }));
    }
    t.ok("system.erase", json!({ "confirm": "ERASE" }));
    let s = t.ok("system.status", json!({}));
    assert_eq!((s["datasets"].clone(), s["audit_ok"].clone(), s["audit_events"].clone()), (json!(0), json!(true), json!(2)));
    assert_eq!(t.ok("settings.get", json!({}))["limits"]["max_leverage"], Value::Null);
    assert!(!t.ok("instruments.list", json!({})).as_array().unwrap().is_empty());
    assert_eq!(t.ok("data.list", json!({})), json!([]));
    assert_eq!(t.ok("market.watch", json!({})), json!([]));
    assert_eq!(t.ok("system.verify_audit", json!({}))["ok"], true);
}

#[test]
fn bench_counts_its_work_and_latency_reports_what_was_measured() {
    let mut t = with_clock();
    let b = t.ok("system.bench", json!({ "units": 2 }));
    assert_eq!((b["bars"].clone(), b["units"].clone()), (json!(20_000), json!(2)));
    assert!(b["elapsed_ms"].as_f64().unwrap() > 0.0);
    assert!(!b["note"].as_str().unwrap().contains(" 0 simulated fills"), "{b}");
    t.no("system.bench", json!({ "units": 0 }));
    t.no("system.bench", json!({ "units": 1_000_000 }));
    assert_eq!(new().ok("system.bench", json!({ "units": 1 }))["elapsed_ms"], Value::Null);
    let d = t.generate("XAUUSD", 5);
    t.ok("market.state", json!({ "dataset_id": d.id, "at": null }));
    let stages = t.ok("system.latency", json!({}));
    for want in ["storage", "features", "evidence"] {
        assert!(stages.as_array().unwrap().iter().any(|s| s["stage"] == want && s["samples"].as_u64() > Some(0)), "{want}: {stages}");
    }
}

#[test]
fn a_refusal_does_not_repeat_a_megabyte() {
    let mut t = new();
    for (id, end) in [("x".repeat(1 << 20), "xxx\"."), ("é".repeat(100_000), "ééé\".")] {
        let e = t.no("session.get", json!({ "id": id }));
        assert!(e.message.starts_with("There is no session with the id \"") && e.message.ends_with(end), "{}", e.message);
        assert_eq!(e.message.chars().count(), 605);
    }
    assert_eq!(t.no("session.get", json!({ "id": "s-1" })).message, "There is no session with the id \"s-1\".");
}

#[test]
fn unknown_methods_and_broken_requests_get_an_answer() {
    let mut t = new();
    assert_eq!(t.no("system.nothing", json!({})).code, "unknown_method");
    assert_eq!(t.no("system.kill", json!({ "engage": "yes" })).code, "invalid");
    let a = traddy_app::rpc::respond(&mut t.app, &t.ctx, "{{{");
    assert!(a.contains("\"ok\":false"));
}

#[test]
fn a_running_session_shows_in_the_status_and_survives_a_backup() {
    let mut t = new();
    t.ok("settings.set", json!({ "limits": limits() }));
    for c in t.ok("library.cards", json!({})).as_array().unwrap() {
        t.ok("library.decide", json!({ "id": c["id"], "approve": true, "note": "Checked." }));
    }
    let d = t.generate("XAUUSD", 60);
    let config = SessionConfig::default();
    let s = t.ok("session.create", json!({ "name": "Kept", "kind": "replay", "dataset_id": d.id, "start_at": null, "end_at": null, "config": config }));
    let id = s["meta"]["id"].clone();
    let mut now = Value::Null;
    for _ in 0..40 {
        now = t.ok("session.step", json!({ "id": id, "bars": 5_000, "stop_on": "proposal" }));
        if now["proposals"].to_string().contains("\"pending\"") {
            break;
        }
    }
    let status = t.ok("system.status", json!({}));
    assert_eq!(status["active_session"]["id"], id);
    assert_eq!(status["active_session"]["clock"], now["meta"]["clock"]);
    assert_eq!(status["pending_proposals"], 1, "{}", now["meta"]);
    assert_eq!(status["ready"], true);

    let file = t.ok("system.backup", json!({}))["json"].clone();
    let mut u = new();
    u.ok("system.restore", json!({ "json": file }));
    assert_eq!(u.ok("session.get", json!({ "id": id }))["meta"], now["meta"]);
    assert_eq!(u.ok("session.prove", json!({ "id": id }))["equal"], true);
    assert_eq!(u.ok("system.status", json!({}))["pending_proposals"], 1);
    // The kill switch takes the waiting proposal away before anybody can approve it.
    let p = now["proposals"].as_array().unwrap().iter().find(|p| p["status"] == "pending").unwrap()["id"].clone();
    u.ok("system.kill", json!({ "engage": true, "reason": null }));
    u.answer("session.decide", json!({ "id": id, "proposal_id": p, "approve": true, "reason": null }));
    let after = u.ok("session.step", json!({ "id": id, "bars": 500, "stop_on": null }));
    assert_eq!((after["positions"].clone(), after["fills"].clone()), (json!([]), json!([])));
}

#[test]
fn a_restored_file_never_releases_the_kill_switch() {
    let mut t = new();
    let file = t.ok("system.backup", json!({}))["json"].clone();
    t.ok("system.kill", json!({ "engage": true, "reason": "Stop now." }));
    let r = t.ok("system.restore", json!({ "json": file }));
    assert!(r["notes"].to_string().contains("stays on"), "{}", r["notes"]);
    let kill = t.ok("system.status", json!({}))["kill"].clone();
    assert_eq!((&kill["engaged"], &kill["reason"]), (&json!(true), &json!("Stop now.")));
}
