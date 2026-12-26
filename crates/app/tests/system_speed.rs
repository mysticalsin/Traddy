//! Time budgets. They mean something only in an optimised build on a quiet machine:
//! `cargo test --release -p traddy-app --test system_speed -- --ignored --nocapture`
mod data_support;
use data_support::*;
use serde_json::{Value, json};
use traddy_domain::DAY;

/// Milliseconds this thread has spent working. Other programs on a busy machine do not count.
fn worked_ms() -> f64 {
    let ns = std::fs::read_to_string("/proc/thread-self/schedstat").ok().and_then(|s| s.split(' ').next()?.parse::<f64>().ok());
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    ns.map_or_else(|| START.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1e3, |ns| ns / 1e6)
}

static LATE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Best of a few runs. Short ones are taken by the clock, because the counter above moves in steps.
fn best(name: &str, budget_ms: f64, runs: usize, mut f: impl FnMut()) {
    let mut ms = f64::MAX;
    for _ in 0..runs {
        let (clock, worked) = (std::time::Instant::now(), worked_ms());
        f();
        let (clock, worked) = (clock.elapsed().as_secs_f64() * 1e3, worked_ms() - worked);
        ms = ms.min(if worked > 20.0 { worked } else { clock });
    }
    println!("{name}: {ms:.2} ms (budget {budget_ms} ms)");
    if ms > budget_ms {
        LATE.lock().unwrap().push(name.into());
    }
}

#[test]
#[ignore = "needs an optimised build"]
fn answers_arrive_in_time() {
    best("system.load_sample", 3_000.0, 3, || drop(new().ok("system.load_sample", json!({}))));
    let mut t = new();
    t.ok("system.load_sample", json!({}));
    for i in 0..5_000 {
        t.ok("system.kill", json!({ "engage": i % 2 == 0, "reason": "many entries" }));
    }
    let mut fresh: Vec<T> = (0..5).map(|_| open(t.copy(|_| {}))).collect();
    // The first look after a start reads every dataset and builds every engine from nothing.
    best("first market.watch", 150.0, 5, || drop(fresh.pop().unwrap().ok("market.watch", json!({}))));
    t.ok("market.watch", json!({}));
    best("market.watch again", 5.0, 50, || drop(t.ok("market.watch", json!({}))));
    best("system.status", 2.0, 50, || drop(t.ok("system.status", json!({}))));
    best("system.status after a change", 2.0, 50, || {
        let k = t.ok("system.status", json!({}))["kill"]["engaged"].clone();
        t.ok("system.kill", json!({ "engage": k != json!(true), "reason": "toggle" }));
        t.ok("system.status", json!({}));
    });
    let d: Value = t.ok("data.list", json!({}))[0].clone();
    best("data.bars", 20.0, 50, || drop(t.ok("data.bars", json!({ "dataset_id": d["id"], "tf": "M15", "after": null, "before": null, "limit": null }))));
    let mut at = d["to"].as_i64().unwrap() - 40 * DAY;
    best("market.state at a new instant", 60.0, 8, || {
        at += DAY;
        t.ok("market.state", json!({ "dataset_id": d["id"], "at": at }));
    });
    let bench = worked_ms();
    let b = t.ok("system.bench", json!({ "units": 20 }));
    println!("system.bench: {} bars in {:.1} ms", b["bars"], worked_ms() - bench);
    let late = LATE.lock().unwrap();
    assert!(late.is_empty(), "over budget: {late:?}");
}
