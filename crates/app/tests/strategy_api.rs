mod data_support;
use data_support::*;
use serde_json::{Value, json};
use traddy_domain::*;

fn save(t: &mut T, s: &StrategySpec) -> StrategySpec {
    serde_json::from_value(t.ok("strategy.save", json!({ "spec": s }))["spec"].clone()).unwrap()
}

fn latest(t: &mut T, id: &str) -> Option<Value> {
    let mut all: Vec<Value> = serde_json::from_value(t.ok("strategy.list", json!({}))).unwrap();
    all.retain(|s| s["id"] == id);
    assert!(all.len() < 2, "listed twice");
    all.pop()
}

#[test]
fn versions_follow_behaviour_and_never_change_what_is_fixed() {
    let mut t = new();
    let mut s = t.template();
    s.id = "breakout".into();
    // What a client claims about versions and status does not count.
    (s.version, s.status) = (9, StrategyStatus::Champion);
    let v1 = save(&mut t, &s);
    assert_eq!((v1.id.as_str(), v1.version, v1.status), ("breakout", 1, StrategyStatus::Draft));
    assert_eq!(t.last_log().kind, "strategy");

    // A draft is edited in place.
    s.risk_pct = 0.3;
    let edited = save(&mut t, &s);
    assert_eq!(edited.version, 1);
    assert_ne!(edited.hash, v1.hash);
    assert_eq!(t.ok("strategy.versions", json!({ "id": "breakout" })).as_array().unwrap().len(), 1);

    let frozen = t.ok("strategy.set_status", json!({ "id": "breakout", "status": "frozen", "note": "ready" }));
    assert_eq!(frozen["status"], "frozen");
    assert!(t.last_log().summary.contains("from draft to frozen"));
    // Only words changed: same version, still frozen.
    s.notes = "Looks good on Mondays.".into();
    let noted = save(&mut t, &s);
    assert_eq!((noted.version, noted.status, noted.notes.as_str()), (1, StrategyStatus::Frozen, "Looks good on Mondays."));
    // Saving the same thing again writes nothing.
    let before = t.dump();
    save(&mut t, &s);
    assert_eq!(before, t.dump());
    // Other behaviour: a new version that names its parent, and the frozen one stays as it was.
    s.risk_pct = 0.4;
    let v2 = save(&mut t, &s);
    assert_eq!((v2.version, v2.status, v2.parent.as_deref()), (2, StrategyStatus::Draft, Some("breakout@1")));
    let all: Vec<StrategySpec> = serde_json::from_value(t.ok("strategy.versions", json!({ "id": "breakout" }))).unwrap();
    assert_eq!(all.iter().map(|v| v.version).collect::<Vec<_>>(), [2, 1]);
    assert_eq!(all[1], noted);
    assert_eq!(latest(&mut t, "breakout").unwrap()["version"], 2);

    assert!(t.no("strategy.set_status", json!({ "id": "breakout@1", "status": "draft", "note": null })).message.contains("draft"));
    assert_eq!(t.no("strategy.set_status", json!({ "id": "breakout", "status": "champion", "note": null })).code, "refused");
    assert_eq!(t.ok("strategy.set_status", json!({ "id": "breakout@1", "status": "retired", "note": null }))["status"], "retired");
    assert_eq!(latest(&mut t, "breakout").unwrap()["status"], "draft", "retiring an old version leaves the latest alone");

    t.ok("strategy.delete", json!({ "id": "breakout" }));
    assert_eq!(latest(&mut t, "breakout"), None);
    assert_eq!(t.no("strategy.versions", json!({ "id": "breakout" })).code, "not_found");
    assert_eq!(t.no("strategy.delete", json!({ "id": "breakout" })).code, "not_found");
}

#[test]
fn a_strategy_that_cannot_run_is_not_saved() {
    let mut t = new();
    let mut s = t.template();
    s.risk_pct = -1.0;
    assert!(t.no("strategy.save", json!({ "spec": s })).message.contains("not saved"));
    assert!(!t.ok("strategy.validate", json!({ "spec": s })).as_array().unwrap().is_empty());
    let mut s = t.template();
    s.name = "  ".into();
    t.no("strategy.save", json!({ "spec": s }));
    // A strange id is replaced by a clean one.
    let mut s = t.template();
    s.id = "../../x@1".into();
    assert_eq!(save(&mut t, &s).id, "strategy-000001");
    // One a running session uses stays.
    let d = t.generate("XAUUSD", 5);
    t.put_session("s1", &d, d.to, |m| m.config.strategy_id = Some("strategy-000001".into()));
    assert!(t.no("strategy.delete", json!({ "id": "strategy-000001" })).message.contains("Practice s1"));
}

#[test]
fn every_template_validates_reads_well_and_exports() {
    let mut t = new();
    let all: Vec<StrategySpec> = serde_json::from_value(t.ok("strategy.templates", json!({}))).unwrap();
    assert!(all.len() >= 3);
    for s in &all {
        let issues = t.ok("strategy.validate", json!({ "spec": s }));
        assert!(!issues.to_string().contains("\"error\""), "{}: {issues}", s.name);
        let labels = t.ok("strategy.describe", json!({ "spec": s }));
        assert!(labels.as_array().unwrap().iter().all(|l| !l["label"].as_str().unwrap().is_empty()));
        assert_eq!(labels[0]["rule_id"], s.entry_when.id.as_str());
        assert!(!t.ok("strategy.numbers", json!({ "spec": s })).as_array().unwrap().is_empty());
        let pine = t.ok("strategy.pine", json!({ "spec": s, "instrument_id": "XAUUSD" }));
        assert!(pine["indicator"].as_str().unwrap().contains("//@version=6"), "{}", s.name);
        let mut other = s.clone();
        other.risk_pct += 0.1;
        assert_eq!(t.ok("strategy.diff", json!({ "before": s, "after": s })), json!([]));
        assert_eq!(t.ok("strategy.diff", json!({ "before": s, "after": other })).as_array().unwrap().len(), 1);
    }
    t.no("strategy.pine", json!({ "spec": all[0], "instrument_id": "NOPE" }));
    let f = t.ok("strategy.from_text", json!({ "text": "Buy when the 15 minute close breaks above the last swing high, stop 1.5 ATR, target 2R" }));
    assert!(f["spec"]["hash"].as_str().unwrap().len() == 64);
    t.no("strategy.from_text", json!({ "text": "  " }));
    t.no("strategy.from_text", json!({ "text": "x".repeat(30_000) }));
}

#[test]
fn signals_trace_and_quick_agree_about_the_same_data() {
    let mut t = new();
    let d = t.generate("XAUUSD", 40);
    let all: Vec<StrategySpec> = serde_json::from_value(t.ok("strategy.templates", json!({}))).unwrap();
    let mut some = 0;
    for s in &all {
        let run = json!({ "spec": s, "dataset_id": d.id, "costs": null });
        let signals: Vec<StrategySignal> = serde_json::from_value(t.ok("strategy.signals", run.clone())).unwrap();
        assert!(signals.len() <= 5_000);
        assert!(signals.windows(2).all(|w| w[0].at <= w[1].at));
        some += signals.len();
        let quick = t.ok("strategy.quick", run);
        assert!(quick["bars"].as_u64().unwrap() > 0, "{quick}");
        if let Some(x) = signals.last() {
            // At the signal's instant the trace says that the entry rules held.
            let traces: Vec<TraceReport> = serde_json::from_value(t.ok("strategy.trace", json!({ "spec": s, "dataset_id": d.id, "at": x.at }))).unwrap();
            let side = traces.iter().find(|r| r.direction == x.direction).unwrap();
            assert!(side.fired, "{} at {}: {side:?}", s.name, iso_minute(x.at));
            assert_eq!(side.at, x.at);
        }
    }
    assert!(some > 0, "no template found anything in 40 days");
    let before = t.dump();
    t.no("strategy.trace", json!({ "spec": all[0], "dataset_id": d.id, "at": d.from - DAY }));
    t.no("strategy.signals", json!({ "spec": all[0], "dataset_id": "nope", "costs": null }));
    assert_eq!(before, t.dump());
    let _: Value = t.ok("strategy.list", json!({}));
}
