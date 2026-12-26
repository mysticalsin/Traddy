//! Speed of the desk. Run with `cargo test --release -p traddy-app --test desk_speed -- --ignored --nocapture`.
#[path = "desk_kit/mod.rs"]
mod kit;
use kit::*;
use serde_json::json;
use std::time::Instant;

fn time(what: &str, limit_ms: f64, mut f: impl FnMut()) {
    let mut best = f64::MAX;
    for _ in 0..5 {
        let a = Instant::now();
        f();
        best = best.min(a.elapsed().as_secs_f64() * 1e3);
    }
    println!("{what}: {best:.2} ms (target {limit_ms} ms)");
    assert!(best < limit_ms, "{what} took {best:.2} ms");
}

#[test]
#[ignore = "only means something in a release build"]
fn steps_and_looks_are_fast() {
    let (mut t, d) = ready(90);
    let id = t.session(&d, json!({ "auto_paper": true })).meta.id;
    t.step(&id, 20_000);
    time("1,000 bars", 60.0, || _ = t.step(&id, 1_000));
    let ask = json!({ "method": "session.get", "params": { "id": id } }).to_string();
    let size = traddy_app::rpc::respond(&mut t.app, &t.ctx, &ask).len();
    time(&format!("session.get, {} kB", size / 1000), 5.0, || _ = traddy_app::rpc::respond(&mut t.app, &t.ctx, &ask));
    let far = t.get(&id).meta.clock;
    time("back by 300 bars", 1_000.0, || {
        t.view("session.seek", json!({ "id": id, "to": far - 300 * MINUTE }));
        t.view("session.seek", json!({ "id": id, "to": far }));
    });
    time("session.bars", 20.0, || _ = t.ok("session.bars", json!({ "id": id, "tf": "M15" })));
}
