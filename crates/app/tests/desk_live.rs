//! The live file, live sessions and incoming alerts.
#[path = "desk_kit/mod.rs"]
mod kit;
use kit::*;
use serde_json::{Value, json};

/// Tuesday 1 December 2026, 10:00 UTC.
const T0: Ms = 1_796_119_200_000;

fn row(n: i64, price: f64) -> String {
    let t = T0 + n * MINUTE;
    format!("{},{:.2},{:.2},{:.2},{:.2},10\n", iso_minute(t), price, price + 0.5, price - 0.5, price + 0.1)
}

fn price(n: i64) -> f64 {
    2_000.0 + (n % 7) as f64 * 0.3
}

/// History up to T0 and the feed switched on.
fn live() -> (T, FeedStatusView) {
    let mut t = open(Default::default(), Host1::default(), T0 + 2 * SECOND);
    t.limits();
    t.approve_all();
    t.file.0.lock().unwrap().text = "time,open,high,low,close,volume\n".to_string() + &(-600..0).map(|n| row(n, price(n + 700))).collect::<String>();
    let f = t.ok("feed.configure", json!({ "enabled": true, "path": "/data/gold.csv", "instrument_id": "XAUUSD", "zone": "utc" }));
    (t, serde_json::from_value(f).unwrap())
}

impl T {
    fn add(&mut self, text: &str) {
        self.file.0.lock().unwrap().text.push_str(text);
    }
    /// Moves real time to `n` minutes after T0 plus `s` seconds and looks at the file.
    fn at(&mut self, n: i64, s: i64) -> FeedStatusView {
        self.ctx.now = T0 + n * MINUTE + s * SECOND;
        self.app.tick(&self.ctx).unwrap();
        self.feed()
    }
    fn feed(&mut self) -> FeedStatusView {
        serde_json::from_value(self.ok("feed.status", json!({}))).unwrap()
    }
    fn bars(&mut self, id: &str) -> BarsCol {
        serde_json::from_value(self.ok("data.bars", json!({ "dataset_id": id, "tf": "M1", "limit": 5_000 }))).unwrap()
    }
}

#[test]
fn a_live_session_follows_the_file() {
    let (mut t, f) = live();
    assert_eq!((f.status, f.bars_read, f.last_bar), (FeedStatus::Fresh, 600, Some(T0 - MINUTE)), "{}", f.message);
    let d = f.dataset_id.unwrap();
    let v = t.view("session.create", json!({ "kind": "live", "dataset_id": d }));
    let id = v.meta.id.clone();
    assert_eq!(v.meta.clock, T0);
    assert_eq!(v.meta.provenance, Provenance::LiveFile);
    assert_eq!(t.feed().session_id.as_deref(), Some(id.as_str()));
    assert!(t.buy(&id, 0.1, "a").accepted);
    // The bar is written while it is still open, then corrected, then over.
    t.add(&row(0, 2_001.0));
    t.at(0, 30);
    assert_eq!(t.get(&id).meta.clock, T0, "a bar that is still open is not used");
    t.add(&row(0, 2_002.0));
    t.at(1, 3);
    let v = t.get(&id);
    assert_eq!((v.meta.clock, v.fills.len()), (T0 + MINUTE, 1));
    assert_eq!(v.market.price, Some(2_002.1), "the corrected version counts");
    for (m, p) in [("session.step", json!({ "id": id, "bars": 1 })), ("session.seek", json!({ "id": id, "to": T0 }))] {
        assert!(t.no(m, p).message.contains("live session"));
    }
    // The file stops growing.
    let f = t.at(10, 0);
    assert_eq!(f.status, FeedStatus::Stale);
    assert!(f.message.contains("no new order"), "{}", f.message);
    let o = t.buy(&id, 0.1, "b");
    assert!(!o.accepted, "an old price must not be traded on");
    assert!(!t.get(&id).blockers.is_empty());
    t.ok("session.flatten", json!({ "id": id }));
    for n in 1..=10 {
        t.add(&row(n, 2_001.0));
    }
    t.at(11, 3);
    let v = t.get(&id);
    assert_eq!((v.meta.clock, v.positions.len()), (T0 + 11 * MINUTE, 0));
    t.prove(&id);
    // The process stops and starts again: nothing is lost, also not what was read since the last save.
    t.add(&row(11, 2_001.0));
    t.at(12, 3);
    let v = t.get(&id);
    let mut t = t.restart();
    assert_eq!(t.get(&id).meta.state_hash, v.meta.state_hash);
    assert_eq!(t.bars(&d).t.last().copied(), Some(T0 + 11 * MINUTE));
    t.prove(&id);
}

#[test]
fn an_approval_that_comes_too_late_places_no_order() {
    // A generated market is written to the live file up to the bar that brings a proposal. Then the file falls silent.
    let (mut t, d) = ready(60);
    let id = t.session(&d, json!({})).meta.id;
    let (_, p) = t.until_proposal(&id);
    let bars: BarsCol = serde_json::from_value(t.ok("data.bars", json!({ "dataset_id": d, "tf": "M1", "before": p.created_at, "limit": 20_000 }))).unwrap();
    let rows: Vec<String> = (0..bars.t.len())
        .filter(|i| bars.t[*i] + MINUTE <= p.created_at)
        .map(|i| format!("{},{:.2},{:.2},{:.2},{:.2},{}\n", iso_minute(bars.t[i]), bars.o[i], bars.h[i], bars.l[i], bars.c[i], bars.v[i]))
        .collect();
    let (history, last) = rows.split_at(rows.len() - 1);
    let mut t = open(Default::default(), Host1::default(), p.created_at - 30 * SECOND);
    t.set_limits(json!({ "max_quote_age_ms": 24 * 60 * MINUTE }));
    t.approve_all();
    t.add(&("time,open,high,low,close,volume\n".to_string() + &history.concat()));
    let f: FeedStatusView = serde_json::from_value(t.ok("feed.configure", json!({ "enabled": true, "path": "/data/gold.csv", "instrument_id": "XAUUSD", "zone": "utc" }))).unwrap();
    let id = t.view("session.create", json!({ "kind": "live", "dataset_id": f.dataset_id })).meta.id;
    t.add(&last[0]);
    t.ctx.now = p.created_at + 3 * SECOND;
    t.app.tick(&t.ctx).unwrap();
    let live = t.get(&id).proposals.iter().find(|p| p.status == ProposalStatus::Pending).cloned().expect("the same bar brings a proposal here too");
    t.ctx.now = live.expires_at + SECOND;
    let v = t.view("session.decide", json!({ "id": id, "proposal_id": live.id, "approve": true, "reason": null }));
    assert_eq!(v.proposals.iter().find(|p| p.id == live.id).unwrap().status, ProposalStatus::Expired);
    assert!(v.orders.is_empty() && v.positions.is_empty());
    t.prove(&id);
}

#[test]
fn the_feed_survives_what_files_do() {
    let (mut t, f) = live();
    let d = f.dataset_id.unwrap();
    // Half a line, finished later.
    let r = row(0, 2_001.0);
    t.add(&r[..20]);
    t.at(1, 3);
    assert_eq!(t.bars(&d).t.len(), 600);
    t.add(&r[20..]);
    // Out of order, repeated, and one from another instrument.
    t.add(&(row(2, 2_002.0) + &row(1, 2_001.5) + &row(1, 2_001.5) + &row(3, 38_000.0)));
    let f = t.at(4, 3);
    let b = t.bars(&d);
    assert_eq!(b.t.len(), 603);
    assert!(b.t.windows(2).all(|w| w[0] < w[1]));
    assert!(b.h.iter().all(|h| *h < 3_000.0));
    assert!(f.message.contains("another instrument"), "{}", f.message);
    // A change after the bar was used is told, not applied.
    t.add(&row(1, 2_009.0));
    let f = t.at(4, 10);
    assert!(f.message.contains("changed after"), "{}", f.message);
    assert_eq!(t.bars(&d).c[601], 2_001.6);
    // The other program starts the file again.
    t.file.0.lock().unwrap().text = "time,open,high,low,close,volume\n".to_string() + &row(1, 2_001.5) + &row(2, 2_002.0) + &row(4, 2_003.0);
    let f = t.at(5, 3);
    assert!(f.message.contains("started again"), "{}", f.message);
    assert_eq!(t.bars(&d).t.last().copied(), Some(T0 + 4 * MINUTE));
    assert_eq!(t.bars(&d).t.len(), 604);
    // It disappears for a moment.
    t.file.0.lock().unwrap().missing = true;
    let f = t.at(5, 10);
    assert_eq!(f.status, FeedStatus::Stale);
    assert!(f.message.contains("does not exist"), "{}", f.message);
    t.file.0.lock().unwrap().missing = false;
    t.add(&row(5, 2_003.0));
    assert_eq!(t.at(6, 3).status, FeedStatus::Fresh);
    // A damaged row does not stop it.
    t.add("rubbish,,,\n");
    t.add(&row(6, 2_003.0));
    let f = t.at(7, 3);
    assert_eq!(f.last_bar, Some(T0 + 6 * MINUTE), "{}", f.message);
    assert!(f.message.contains("could not be read"), "{}", f.message);
    let n = t.bars(&d).t.len();
    // Off and on again carries on where it was.
    t.ok("feed.configure", json!({ "enabled": false, "path": "", "instrument_id": "XAUUSD", "zone": "utc" }));
    assert!(!t.feed().enabled);
    assert_eq!(t.bars(&d).t.len(), n);
    t.add(&row(7, 2_003.0));
    t.ctx.now += 2 * MINUTE;
    let f: FeedStatusView = serde_json::from_value(t.ok("feed.configure", json!({ "enabled": true, "path": "/data/gold.csv", "instrument_id": "XAUUSD", "zone": "utc" }))).unwrap();
    assert_eq!(f.dataset_id.as_deref(), Some(d.as_str()));
    assert_eq!(t.bars(&d).t.len(), n + 1);
}

#[test]
fn a_file_that_is_written_anew_each_time_is_followed() {
    // Many platforms do not append: they write their last 600 bars again and again, so the file keeps its length.
    // The market rose by a third in that time, which does not make its old prices another instrument's.
    let settled = |n: i64| if n < 0 { 2_000.0 + n as f64 } else { 2_004.0 };
    let file = |last: i64, now: f64| -> String {
        "time,open,high,low,close,volume\n".to_string() + &(last - 599..=last).map(|n| row(n, if n == last { now } else { settled(n) })).collect::<String>()
    };
    let mut t = open(Default::default(), Host1::default(), T0 + 2 * SECOND);
    t.limits();
    let text = file(-1, settled(-1));
    let size = text.len();
    t.file.0.lock().unwrap().text = text;
    let f = t.ok("feed.configure", json!({ "enabled": true, "path": "/data/gold.csv", "instrument_id": "XAUUSD", "zone": "utc" }));
    let d = f["dataset_id"].as_str().unwrap().to_string();
    assert_eq!(f["bars_read"], 600, "{f}");
    for n in 0..3 {
        // The bar that is still open changes where it stands.
        for (second, now) in [(10, 2_001.0), (40, settled(n))] {
            let text = file(n, now);
            assert_eq!(text.len(), size);
            t.file.0.lock().unwrap().text = text;
            t.at(n, second);
        }
    }
    let f = t.at(3, 3);
    let b = t.bars(&d);
    assert_eq!((f.last_bar, b.t.len()), (Some(T0 + 2 * MINUTE), 603));
    assert_eq!(b.c[600..], [2_004.1; 3], "the last version of each bar counts");
    assert_eq!(f.message, "The live file is up to date.");
    // A file that reaches further back adds nothing before the first bar, and is not taken for a changed past.
    t.file.0.lock().unwrap().text = "time,open,high,low,close,volume\n".to_string() + &(-700..=2).map(|n| row(n, settled(n))).collect::<String>();
    let f = t.at(3, 20);
    assert_eq!(t.bars(&d).t.len(), 603);
    assert!(f.message.contains("bars from before the first one used here") && !f.message.contains("changed after"), "{}", f.message);
}

#[test]
fn a_long_history_in_pieces_keeps_every_bar() {
    let mut t = open(Default::default(), Host1::default(), T0 + 2 * SECOND);
    t.limits();
    // From 1,400 to 2,000: the end is far from the first price, but every step is small.
    *t.file.0.lock().unwrap() = File { text: (-600..0).map(|n| row(n, 2_000.0 + n as f64)).collect(), piece: 4_000, ..Default::default() };
    let f = t.ok("feed.configure", json!({ "enabled": true, "path": "/data/gold.csv", "instrument_id": "XAUUSD", "zone": "utc" }));
    assert_eq!(f["bars_read"], 600, "{f}");
    assert_eq!(f["message"], "The live file is up to date.");
}

#[test]
fn a_file_that_starts_empty_and_a_wrong_one() {
    let mut t = open(Default::default(), Host1::default(), T0);
    t.limits();
    t.file.0.lock().unwrap().missing = true;
    let on = json!({ "enabled": true, "path": "/data/gold.csv", "instrument_id": "XAUUSD", "zone": "utc" });
    assert!(t.no("feed.configure", on.clone()).message.contains("does not exist"));
    t.file.0.lock().unwrap().missing = false;
    let f: FeedStatusView = serde_json::from_value(t.ok("feed.configure", on.clone())).unwrap();
    assert_eq!((f.enabled, f.dataset_id), (true, None));
    // One row at a time, without a header.
    for n in 0..5 {
        t.add(&row(n, 2_000.0));
        t.at(n + 1, 3);
    }
    let f = t.feed();
    assert_eq!((f.bars_read, f.last_bar), (5, Some(T0 + 4 * MINUTE)), "{}", f.message);
    // Dow prices in a file said to be gold.
    let mut t = open(Default::default(), Host1::default(), T0 + 10 * MINUTE);
    t.file.0.lock().unwrap().text = (0..5).map(|n| row(n, 45_000.0)).collect();
    assert!(t.no("feed.configure", on).message.contains("do not look like"));
}

#[test]
fn a_browser_has_no_live_file() {
    let mut t = new();
    t.ctx.host = Host::Browser;
    let f = t.feed();
    assert!(!f.available && !f.enabled && f.message.contains("your own computer"));
}

fn alert(spec: &Value, event: &str, bar_time: Ms) -> Value {
    json!({ "event_id": event, "strategy_id": spec["id"], "strategy_hash": spec["hash"], "instrument": "XAUUSD", "direction": "long",
        "bar_time": bar_time, "price": 2_000.0, "stop": 1_990.0, "target": 2_020.0 })
}

#[test]
fn alerts_are_written_down_with_their_status_and_never_trade() {
    let (mut t, _) = live();
    let r = t.ok("forward.report", json!({}));
    let endpoint = r["endpoint"].as_str().unwrap().to_string();
    let secret = endpoint.rsplit('/').next().unwrap().to_string();
    assert_eq!(secret.len(), 64);
    let spec = t.ok("strategy.list", json!({}))[0].clone();
    let tf: Tf = serde_json::from_value(spec["base_tf"].clone()).unwrap();
    let bar = t.ctx.now - tf.ms() - 3 * SECOND;
    let send = |t: &mut T, body: String| t.ok("forward.ingest", json!({ "secret": secret, "body": body }));
    let a = send(&mut t, alert(&spec, "e1", bar).to_string());
    assert_eq!((&a["status"], &a["latency_ms"]), (&json!("accepted"), &json!(3_000)), "{a}");
    let fill = a["hypothetical_fill"].as_f64().unwrap();
    assert!(fill > 2_000.0 && fill < 2_002.0, "half the spread against the trade: {fill}");
    let mut short = alert(&spec, "e2", bar);
    (short["direction"], short["stop"], short["target"]) = ("short".into(), 2_010.0.into(), 1_980.0.into());
    assert!(send(&mut t, short.to_string())["hypothetical_fill"].as_f64().unwrap() < 2_000.0);
    assert_eq!(send(&mut t, alert(&spec, "e1", bar).to_string())["status"], "duplicate");
    let old = bar - (2 * tf.ms()).max(10 * MINUTE);
    let s = send(&mut t, alert(&spec, "e3", old).to_string());
    assert_eq!((&s["status"], &s["hypothetical_fill"]), (&json!("stale"), &Value::Null));
    let mut wrong = alert(&spec, "e4", bar);
    wrong["strategy_hash"] = "0000".into();
    assert_eq!(send(&mut t, wrong.to_string())["status"], "rejected");
    let mut other = alert(&spec, "e5", bar);
    other["instrument"] = "NOTHING".into();
    assert_eq!(send(&mut t, other.to_string())["status"], "rejected");
    for bad in ["", "{", "[]", "{\"event_id\": 5}", "null"] {
        let m = send(&mut t, bad.to_string());
        assert_eq!(m["status"], "malformed", "{bad}");
        assert!(m["reason"].as_str().unwrap().ends_with('.'));
    }
    assert!(t.no("forward.ingest", json!({ "secret": "guess", "body": "{}" })).message.contains("secret"));
    let r = t.ok("forward.report", json!({}));
    let n = |k: &str| r[k].as_u64().unwrap();
    assert_eq!((n("accepted"), n("duplicate"), n("stale"), n("malformed"), n("rejected")), (2, 1, 1, 5, 2));
    assert_eq!(r["latency_p50_ms"], json!(3_000.0));
    assert_eq!(r["alerts"].as_array().unwrap().len(), 11);
    assert_eq!((t.stored("sessions"), t.stored("trades")), (0, 0));
    // The old secret stops working at once, and no log shows either.
    let new = t.ok("forward.rotate_secret", json!({}))["endpoint"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    assert_ne!(new, secret);
    t.no("forward.ingest", json!({ "secret": secret, "body": "{}" }));
    let log = serde_json::to_string(&t.log()).unwrap();
    assert!(!log.contains(&secret) && !log.contains(&new));
}

#[test]
fn the_alert_secret_leads_nowhere_and_stays_out_of_backups() {
    let secret = |t: &mut T| t.ok("forward.report", json!({}))["endpoint"].as_str().unwrap().rsplit('/').next().unwrap().to_string();
    let (mut a, mut b) = (new(), new());
    let (own, other) = (secret(&mut a), secret(&mut b));
    assert_ne!(own, other, "the same time and the same log must not give the same secret");

    let backup = a.ok("system.backup", json!({}))["json"].as_str().unwrap().to_string();
    assert!(!backup.contains(&own));
    // Restoring keeps this computer's address, so alerts already set up go on arriving.
    a.ok("system.restore", json!({ "json": backup }));
    assert_eq!(secret(&mut a), own);
    // Not even a file that brings a secret along can replace it.
    let content = &backup[backup.find("\"content\":").unwrap() + 10..backup.len() - 1];
    let planted = content.replacen("\"state\":{", "\"state\":{\"forward_secret\":\"planted\",", 1);
    assert_ne!(planted, content);
    let file = format!("{{\"kind\":\"traddy-backup\",\"format\":1,\"version\":\"0.1.0\",\"created_at\":0,\"sha256\":\"{}\",\"content\":{planted}}}", sha256(planted.as_bytes()));
    b.ok("system.restore", json!({ "json": file }));
    assert_eq!(secret(&mut b), other);
    let mut fresh = new();
    fresh.ok("system.restore", json!({ "json": file }));
    assert_ne!(secret(&mut fresh), "planted");
}
