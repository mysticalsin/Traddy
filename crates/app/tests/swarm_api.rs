//! Reviews, scorecards and advice from command-line models.
#[path = "memory_kit/mod.rs"]
mod kit;
use kit::*;
use serde_json::{Value, json};
use traddy_app::HostServices;
use traddy_app::params::AskParams;
use traddy_domain::*;

struct Models;
impl HostServices for Models {
    fn providers(&mut self) -> Vec<Provider> {
        let p = |id: &str, status| Provider {
            id: id.into(),
            name: id.to_uppercase(),
            status,
            path: None,
            version: None,
            local: false,
            // A host cannot switch a model on.
            enabled: true,
            calls: 99,
            failures: 0,
            p50_ms: None,
            p95_ms: None,
            note: "Not installed.".into(),
        };
        vec![p("alpha", ProviderStatus::Ready), p("beta", ProviderStatus::NotFound)]
    }
}

fn with_session(services: Box<dyn HostServices>, blind: bool) -> (T, String) {
    let mut t = start_with(services, |_| ());
    let id = t.ok("system.load_sample", json!({}))["datasets"][0]["id"].clone();
    let mut config = t.ok("settings.get", json!({}))["default_config"].clone();
    config["blind"] = json!(blind);
    let s = t.ok("session.create", json!({ "kind": "replay", "dataset_id": id, "config": config }));
    let sid = s["meta"]["id"].as_str().unwrap().to_string();
    (t, sid)
}

#[test]
fn a_review_is_stored_with_its_eight_opinions() {
    let (mut t, sid) = with_session(Box::new(Models), false);
    let clock = t.ok("session.get", json!({ "id": sid }))["meta"]["clock"].clone();
    // Belongs to the future of this session, so the reviewers must not see it.
    let late = clock.as_i64().unwrap() + 1;
    t.ok("memory.retain", json!({ "bank": "counterexamples", "text": "long wave failed", "known_at": late }));
    let r = t.ok("swarm.review", json!({ "session_id": sid }));
    assert_eq!((r["opinions"].as_array().unwrap().len(), &r["at"], &r["session_id"]), (8, &clock, &json!(sid)));
    assert_eq!(r["commitments_ok"], true);
    assert_ne!(r["verdict"]["outcome"], "proceed", "without limits and approved rules nothing proceeds");
    let kept = t.app.store_mut().get("review_facts", r["id"].as_str().unwrap()).unwrap().unwrap();
    assert!(!kept.contains("long wave failed"), "facts end at the session's clock");
    assert_eq!(t.ok("swarm.review", json!({ "session_id": sid })), r, "the same moment is judged once");
    assert_eq!(t.ok("swarm.history", json!({})), json!([r]));
    t.ok("session.step", json!({ "id": sid, "bars": 30 }));
    let next = t.ok("swarm.review", json!({ "session_id": sid }));
    assert_ne!(next["id"], r["id"]);
    t.ctx.now += MINUTE;
    assert_eq!(t.ok("swarm.history", json!({ "limit": 1 }))[0]["id"], next["id"], "newest first");
    assert!(t.no("swarm.review", json!({ "session_id": "nope" })).starts_with("not_found"));
    t.as_tool(|t| t.ok("swarm.review", json!({ "session_id": sid })));
}

#[test]
fn a_blind_session_stays_blind_in_its_review() {
    let (mut t, sid) = with_session(Box::new(Models), true);
    let r = t.ok("swarm.review", json!({ "session_id": sid }));
    let stored: Value = serde_json::from_str(&t.app.store_mut().get("sessions", &sid).unwrap().unwrap()).unwrap();
    let instrument = stored["instrument_id"].as_str().unwrap();
    assert!(!r.to_string().contains(instrument), "{instrument} leaked: {r}");
}

#[test]
fn a_model_is_off_until_switched_on_and_never_changes_the_verdict() {
    let (mut t, sid) = with_session(Box::new(Models), false);
    let r = t.ok("swarm.review", json!({ "session_id": sid }));
    let list = t.ok("swarm.providers", json!({}));
    assert_eq!((&list[0]["enabled"], &list[0]["status"], &list[0]["calls"]), (&json!(false), &json!("disabled"), &json!(0)));
    let ask = |provider: &str| AskParams { provider: provider.into(), review_id: r["id"].as_str().unwrap().into() };
    let c = t.ctx.clone();
    assert!(t.app.advice_request(&c, &ask("alpha")).unwrap_err().message.contains("switched off"));
    assert_eq!(t.app.advice_request(&c, &ask("gamma")).unwrap_err().code, "not_found");
    assert!(t.no("swarm.set_provider", json!({ "id": "beta", "enabled": true })).contains("not ready"));
    let on = t.ok("swarm.set_provider", json!({ "id": "alpha", "enabled": true }));
    assert_eq!((&on["enabled"], &on["status"]), (&json!(true), &json!("ready")));
    assert!(t.log()[0].contains("leave this computer"));
    let unknown = AskParams { provider: "alpha".into(), review_id: "nope".into() };
    assert_eq!(t.app.advice_request(&c, &unknown).unwrap_err().code, "not_found");
    let mut tool = c.clone();
    tool.actor = Actor::Tool;
    assert_eq!(t.app.advice_request(&tool, &ask("alpha")).unwrap_err().code, "refused");
    assert_eq!(t.app.advice_result(&tool, &ask("alpha"), Ok("x".into()), 1).unwrap_err().code, "refused");

    // The session may move on while the trader reads; the question is still about the reviewed moment.
    t.ok("session.step", json!({ "id": sid, "bars": 5 }));
    let prompt = t.app.advice_request(&c, &ask("alpha")).unwrap();
    assert!(prompt.contains(&iso_minute(r["at"].as_i64().unwrap())));
    assert!(!prompt.contains("balance") && !prompt.contains(&sid));
    let good = r#"{"vote":"support","confidence":0.9,"headline":"Looks fine","evidence":["price is 1"],"counterexamples":[]}"#;
    let got = t.app.advice_result(&c, &ask("alpha"), Ok(good.into()), 1500).unwrap();
    assert_eq!(serde_json::to_value(&got.verdict).unwrap(), r["verdict"], "advice never changes the verdict");
    let last = got.opinions.last().unwrap();
    assert!(last.advisory && last.provider == "alpha" && last.vote == Vote::Support && got.opinions.len() == 9);

    let bad = t.app.advice_result(&c, &ask("alpha"), Ok("Sure! Buy now.".into()), 10).unwrap();
    assert!(bad.opinions[9].vote == Vote::Abstain && bad.opinions[9].evidence[0].contains("JSON"));
    let dead = t.app.advice_result(&c, &ask("alpha"), Err("It did not answer within a minute.".into()), 60_000).unwrap();
    assert_eq!((dead.opinions.len(), dead.opinions[10].evidence[0].as_str()), (11, "It did not answer within a minute."));
    let p = &t.ok("swarm.providers", json!({}))[0];
    assert_eq!((&p["calls"], &p["failures"], &p["p50_ms"]), (&json!(3), &json!(2), &json!(1500.0)));
    assert_eq!(t.ok("swarm.history", json!({})).as_array().unwrap().iter().find(|x| x["id"] == r["id"]).unwrap()["opinions"].as_array().unwrap().len(), 11);
    let log = t.ok("system.audit", json!({ "limit": 100 })).to_string();
    assert!(log.contains("prompt_sha256") && !log.contains("critical reviewer") && !log.contains("Buy now"), "the log says that it was asked, not what");
    assert_eq!(t.ok("system.verify_audit", json!({}))["ok"], true);
}

#[test]
fn asking_in_the_core_names_the_server() {
    let mut t = start(|_| ());
    assert!(t.no("swarm.ask", json!({ "provider": "alpha", "review_id": "x" })).contains("Traddy server"));
    assert_eq!(t.ok("swarm.providers", json!({})), json!([]));
    assert!(t.no("swarm.set_provider", json!({ "id": "alpha", "enabled": true })).starts_with("not_found"));
    t.as_tool(|t| {
        assert!(t.no("swarm.ask", json!({ "provider": "alpha", "review_id": "x" })).contains("needs a person"));
        assert!(t.no("swarm.set_provider", json!({ "id": "alpha", "enabled": true })).contains("needs a person"));
    });
}

#[test]
fn the_reviewers_are_scored_on_held_back_data() {
    let mut t = start(|_| ());
    let id = t.ok("system.load_sample", json!({}))["datasets"][0]["id"].clone();
    let clock = std::time::Instant::now();
    let e = t.ok("swarm.evaluate", json!({ "dataset_id": id, "holdout_pct": 40.0 }));
    println!("evaluate took {:?} for {} cases", clock.elapsed(), e["cases"]);
    assert_eq!(e["provenance"], "synthetic");
    assert_eq!(e["cases"].as_u64().unwrap(), ["proceeded", "waited", "rejected"].iter().map(|k| e[*k].as_u64().unwrap()).sum::<u64>());
    assert!(e["cases"].as_u64() > Some(0) && e["notes"].to_string().contains("synthetic"));
    assert_eq!(t.ok("swarm.evaluations", json!({})), json!([e]));
    assert!(t.no("swarm.evaluate", json!({ "dataset_id": id, "holdout_pct": 1.0 })).starts_with("invalid"));
    assert!(t.no("swarm.evaluate", json!({ "dataset_id": "x" })).starts_with("not_found"));
}
