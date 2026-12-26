mod data_support;
use data_support::*;
use serde_json::{Value, json};
use traddy_domain::*;

fn config(t: &mut T, dataset: &str) -> Value {
    let mut strategy = t.template();
    strategy.id = "tested".into();
    json!({
        "name": "First look", "hypothesis": "Continuations pay after costs.", "strategy": strategy, "dataset_id": dataset,
        "starting_balance_micros": 100_000_000_000i64, "costs": BrokerConfig::default(), "split": SplitConfig::default(),
        "walk_forward": null, "sweep": [], "ablation": false, "cost_stress": true, "baselines": true,
        "monte_carlo": { "runs": 100, "block": 5 }, "seed": 7
    })
}

fn tested(t: &mut T) -> Option<Value> {
    t.ok("strategy.list", json!({})).as_array().unwrap().iter().find(|s| s["id"] == "tested").cloned()
}

fn finish(t: &mut T, id: &Value) -> Value {
    for _ in 0..500 {
        let e = t.ok("research.advance", json!({ "id": id, "units": 4 }));
        if !["queued", "running"].contains(&e["status"].as_str().unwrap()) {
            return e;
        }
    }
    panic!("it never finished");
}

#[test]
fn an_experiment_is_registered_first_finishes_and_repeats_after_the_world_changed() {
    let mut t = new();
    let d = t.generate("XAUUSD", 45);
    let c = config(&mut t, &d.id);
    let e = t.ok("research.create", c.clone());
    let id = e["id"].clone();
    // Registered before any work, with the strategy frozen.
    let list = t.ok("research.list", json!({}));
    assert_eq!((list[0]["id"].clone(), list[0]["holdout_sealed"].clone()), (id.clone(), json!(true)));
    assert_eq!(e["dataset_hash"], d.content_hash.as_str());
    assert_eq!(e["prior_trials"], 0);
    let s = tested(&mut t).unwrap();
    assert_eq!((s["status"].clone(), s["hash"].clone()), (json!("frozen"), e["strategy_hash"].clone()));
    assert!(t.log().iter().any(|a| a.kind == "experiment" && a.summary.contains("registered")));

    // The application restarts in the middle: the job is gone and starts again by itself.
    let half = t.ok("research.advance", json!({ "id": id, "units": 1 }));
    assert_eq!(half["status"], "running");
    assert_eq!(half["progress"]["done"], 1);
    let mut u = open(t.copy(|_| {}));
    let done = finish(&mut u, &id);
    assert_eq!(done["status"], "done", "{}", done["error"]);
    let here = finish(&mut t, &id);
    assert_eq!(here["result_hash"], done["result_hash"], "with and without the restart");
    assert_eq!(t.ok("research.get", json!({ "id": id })), here);
    assert_eq!(t.ok("research.advance", json!({ "id": id, "units": 1 })), here, "asking again changes nothing");

    // Rules, contract numbers, limits and the calendar move on. The experiment repeats on what it was given.
    let mut gold = t.ok("instruments.list", json!({})).as_array().unwrap().iter().find(|i| i["id"] == "XAUUSD").unwrap().clone();
    gold["typical_spread_ticks"] = json!(60);
    t.ok("instruments.save", json!({ "instrument": gold, "confirmed": false }));
    t.ok("system.load_sample", json!({}));
    let r = t.ok("research.reproduce", json!({ "id": id }));
    assert_eq!(r["reproduction"]["equal"], true, "{}", r["reproduction"]);

    let m = t.ok("research.manifest", json!({ "id": id }));
    let doc: Value = serde_json::from_str(m["content"].as_str().unwrap()).unwrap();
    assert_eq!(doc["hashes"]["dataset"], d.content_hash.as_str());
    assert_eq!(doc["hashes"]["result"], done["result_hash"]);
    assert_eq!(doc["hashes"]["calendar"].as_str().unwrap().len(), 64);
    assert_eq!(m["mime"], "application/json");

    // The data and the strategy can no longer be removed.
    assert!(t.no("data.delete", json!({ "id": d.id })).message.contains("First look"));
    assert!(t.no("strategy.delete", json!({ "id": "tested" })).message.contains("First look"));
    // And changed behaviour is a new version.
    let mut spec: StrategySpec = serde_json::from_value(c["strategy"].clone()).unwrap();
    spec.risk_pct += 0.1;
    assert_eq!(t.ok("strategy.save", json!({ "spec": spec }))["spec"]["version"], 2);

    // Its descendants inherit the tries.
    let mut second = c.clone();
    second["strategy"] = json!(spec);
    second["name"] = json!("Second look");
    assert_eq!(t.ok("research.create", second.clone())["prior_trials"], 1);
    let mut copy = spec.clone();
    (copy.id, copy.parent) = ("copy".into(), Some("tested@2".into()));
    copy.risk_pct += 0.1;
    second["strategy"] = json!(copy);
    second["sweep"] = json!([]);
    assert_eq!(t.ok("research.create", second.clone())["prior_trials"], 1, "work not started does not count");
    // Other data does not count either.
    let silver = t.generate("XAGUSD", 45);
    second["dataset_id"] = json!(silver.id);
    assert_eq!(t.ok("research.create", second)["prior_trials"], 0);
}

#[test]
fn a_holdout_opens_once_with_a_reason_and_everyone_remembers() {
    let mut t = new();
    let d = t.generate("XAUUSD", 45);
    let c = config(&mut t, &d.id);
    let id = t.ok("research.create", c.clone())["id"].clone();
    t.no("research.open_holdout", json!({ "id": id, "reason": "too early" }));
    finish(&mut t, &id);
    t.no("research.open_holdout", json!({ "id": id, "reason": "  " }));
    let e = t.ok("research.open_holdout", json!({ "id": id, "reason": "All else is settled." }));
    assert_eq!((e["holdout"]["sealed"].clone(), e["holdout"]["times_opened"].clone()), (json!(false), json!(1)));
    assert!(!e["holdout"]["result"].is_null());
    assert!(t.last_log().summary.contains("All else is settled."));
    t.no("research.open_holdout", json!({ "id": id, "reason": "again" }));
    let mut other = c;
    other["name"] = json!("Another");
    let o = t.ok("research.create", other);
    assert_eq!(o["holdout"]["times_opened"], 1, "the same days were already looked at");
    // On the server other requests are answered while an experiment runs again. One that changes it wins.
    let p = traddy_app::params::IdParams { id: o["id"].as_str().unwrap().into() };
    finish(&mut t, &o["id"]);
    let mut second = t.app.reproduce_start(&p).unwrap();
    second.run(5).unwrap();
    t.ok("research.open_holdout", json!({ "id": o["id"], "reason": "In the middle of it." }));
    let ctx = t.ctx.clone();
    let log = t.log().len();
    assert!(t.app.reproduce_finish(&ctx, second).unwrap_err().message.contains("changed while"));
    assert_eq!((t.log().len(), t.ok("research.get", json!({ "id": o["id"] }))["reproduction"].clone()), (log, Value::Null));
    // An opened holdout is part of what is repeated.
    assert_eq!(t.ok("research.reproduce", json!({ "id": id }))["reproduction"]["equal"], true);
}

#[test]
fn promotion_needs_every_check_and_a_reason() {
    let mut t = new();
    let d = t.generate("XAUUSD", 45);
    let c = config(&mut t, &d.id);
    let id = t.ok("research.create", c)["id"].clone();
    assert!(t.no("research.promote", json!({ "id": id, "reason": "I like it" })).message.contains("not"));
    finish(&mut t, &id);
    let e = t.no("research.promote", json!({ "id": id, "reason": "I like it" }));
    assert!(e.message.contains("Real market data"), "{}", e.message);
    assert_eq!(e.code, "refused");
    t.no("research.promote", json!({ "id": id, "reason": "" }));
    assert_eq!(tested(&mut t).unwrap()["status"], "frozen");
    // A stored gate that was tampered with does not help: the checks are worked out again.
    let raw = t.app.store_mut().get("experiments", id.as_str().unwrap()).unwrap().unwrap().replace("\"not_eligible\"", "\"eligible\"").replace("\"pass\":false", "\"pass\":true");
    t.app.store_mut().put("experiments", id.as_str().unwrap(), &raw).unwrap();
    t.no("research.promote", json!({ "id": id, "reason": "I like it" }));
}

#[test]
fn bad_plans_leave_nothing_and_broken_runs_stay_on_record() {
    let mut t = new();
    let d = t.generate("XAUUSD", 45);
    let good = config(&mut t, &d.id);
    for (field, value) in [
        ("name", json!(" ")),
        ("hypothesis", json!("")),
        ("dataset_id", json!("nope")),
        ("starting_balance_micros", json!(-1)),
        ("split", json!({ "train_pct": 90.0, "validation_pct": 40.0, "holdout_pct": 20.0, "embargo_bars": 10 })),
        ("sweep", json!([{ "path": "no.such.number", "label": "x", "values": [1.0] }])),
    ] {
        let mut c = good.clone();
        c[field] = value;
        t.no("research.create", c);
    }
    assert_eq!(tested(&mut t), None, "no strategy was frozen for a plan that failed");

    let a = t.ok("research.create", good.clone())["id"].clone();
    t.no("research.advance", json!({ "id": a, "units": 0 }));
    let gone = t.ok("research.cancel", json!({ "id": a }));
    assert_eq!(gone["status"], "canceled");
    t.no("research.cancel", json!({ "id": a }));
    assert_eq!(t.ok("research.advance", json!({ "id": a, "units": 5 }))["status"], "canceled");
    assert_eq!(t.ok("research.list", json!({})).as_array().unwrap().len(), 1);

    // The data changes underneath a planned experiment.
    let b = t.ok("research.create", good)["id"].clone();
    let raw = t.app.store_mut().get("experiments", b.as_str().unwrap()).unwrap().unwrap().replace(&d.content_hash, &"0".repeat(64));
    t.app.store_mut().put("experiments", b.as_str().unwrap(), &raw).unwrap();
    let f = t.ok("research.advance", json!({ "id": b, "units": 1 }));
    assert_eq!(f["status"], "failed");
    assert!(f["error"].as_str().unwrap().contains("dataset has changed"), "{f}");
    assert_eq!(t.ok("research.get", json!({ "id": b }))["status"], "failed");
    assert!(t.last_log().summary.contains("failed"));
    assert_eq!(t.no("research.get", json!({ "id": "nope" })).code, "not_found");
}

/// No generated market can pass the checks, so this test writes the numbers of a strategy that did into a finished
/// record. What is tested is the decision that follows: who may promote, once what holds.
#[test]
fn a_strategy_that_passed_everything_is_promoted_once_by_a_person() {
    let mut t = new();
    let d = t.generate("XAUUSD", 45);
    let mut c = config(&mut t, &d.id);
    c["walk_forward"] = json!({ "folds": 2, "train_ratio": 2.0, "anchored": false });
    let id = t.ok("research.create", c)["id"].clone();
    finish(&mut t, &id);
    t.ok("research.open_holdout", json!({ "id": id, "reason": "Settled." }));
    let mut e: Experiment = serde_json::from_value(t.ok("research.get", json!({ "id": id }))).unwrap();
    let good = |s: &mut PerfStats| {
        (s.n, s.net_micros) = (200, 1_000_000_000);
        s.expectancy_r = Some(Estimate { value: 0.5, low: 0.3, high: 0.7, n: 200, method: "test".into() });
    };
    (e.provenance, e.data_verdict) = (Provenance::Imported, Some(QualityVerdict::Usable));
    let r = e.report.as_mut().unwrap();
    r.walk_forward.iter_mut().for_each(|s| good(&mut s.stats));
    r.cost_stress.iter_mut().for_each(|v| good(&mut v.stats));
    r.baselines.iter_mut().for_each(|v| v.delta_r = Some(Estimate { value: -0.5, low: -0.7, high: -0.3, n: 200, method: "test".into() }));
    good(r.walk_forward_total.as_mut().unwrap());
    good(e.holdout.result.as_mut().unwrap());
    let hash = e.result_hash.clone().unwrap();
    e.reproduction = Some(Reproduction { at: NOW, equal: true, first_hash: hash.clone(), second_hash: hash });
    t.app.store_mut().put("experiments", &e.id, &serde_json::to_string(&e).unwrap()).unwrap();

    // Only forward trades are missing: 30 of a live session with this very strategy, opened afterwards.
    let refused = t.no("research.promote", json!({ "id": id, "reason": "It held up." }));
    assert_eq!(refused.message.matches(';').count(), 0, "{}", refused.message);
    assert!(refused.message.contains("30 forward paper trades"), "{}", refused.message);
    t.put_session("live", &d, d.to, |m| (m.kind, m.config.strategy_id) = (SessionKind::Live, Some("tested".into())));
    t.put_session("replay", &d, d.to, |m| m.config.strategy_id = Some("tested".into()));
    let quick = t.ok("strategy.quick", json!({ "spec": e.config.strategy, "dataset_id": d.id, "costs": null }));
    let one = quick["trades"].as_array().unwrap().first().expect("a trade to copy").clone();
    let put = |t: &mut T, session: &str, n: i64, entry: Ms| {
        let mut x = one.clone();
        (x["id"], x["source"], x["session_id"]) = (json!(format!("{session}-{n}")), json!("paper"), json!(session));
        (x["entry_at"], x["exit_at"]) = (json!(entry), json!(entry + HOUR));
        t.app.store_mut().put("trades", &format!("{session}-{n}"), &x.to_string()).unwrap();
    };
    (0..60).for_each(|n| put(&mut t, "replay", n, NOW + n * HOUR));
    (0..60).for_each(|n| put(&mut t, "live", n, NOW - (n + 1) * HOUR));
    t.no("research.promote", json!({ "id": id, "reason": "Replays and earlier trades do not count." }));
    (100..130).for_each(|n| put(&mut t, "live", n, NOW + n * HOUR));
    assert_eq!(t.ok("research.get", json!({ "id": id }))["gate"]["status"], "eligible");
    t.no("research.promote", json!({ "id": id, "reason": "" }));
    t.ctx.actor = Actor::Tool;
    t.no("research.promote", json!({ "id": id, "reason": "A tool says so." }));
    t.ctx.actor = Actor::Person;
    let p = t.ok("research.promote", json!({ "id": id, "reason": "It held up." }));
    assert_eq!((p["gate"]["status"].clone(), p["gate"]["approved_by"].clone(), p["gate"]["note"].clone()), (json!("promoted"), json!("person"), json!("It held up.")));
    assert_eq!(tested(&mut t).unwrap()["status"], "champion");
    assert!(t.last_log().summary.contains("It held up."));
    t.no("research.promote", json!({ "id": id, "reason": "again" }));
    let get = t.ok("research.list", json!({}));
    assert_eq!(get[0]["gate"], "promoted");
}
