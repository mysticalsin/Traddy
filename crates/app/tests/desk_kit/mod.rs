//! An application in memory for the tests of the paper desk. Everything goes through `rpc::respond`.
#![allow(dead_code)]
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use traddy_app::{App, Ctx, HostServices, MemStore, rpc};
pub use traddy_domain::*;

/// Friday 25 December 2026, noon UTC.
pub const NOW: Ms = 1_798_200_000_000;

/// The file another program writes to.
#[derive(Default)]
pub struct File {
    pub text: String,
    pub missing: bool,
    pub reads: u32,
    /// Bytes handed over at a time. 0 means all of them.
    pub piece: usize,
}

#[derive(Clone, Default)]
pub struct Host1(pub Arc<Mutex<File>>);

impl HostServices for Host1 {
    // As the server does it: an offset past the end starts from the beginning.
    fn read_feed(&mut self, _path: &str, offset: u64) -> ApiResult<(String, u64)> {
        let mut f = self.0.lock().unwrap();
        f.reads += 1;
        if f.missing {
            return Err(ApiError::unavailable("The live file cannot be read: it does not exist."));
        }
        let from = if offset as usize > f.text.len() { 0 } else { offset as usize };
        let to = if f.piece == 0 { f.text.len() } else { f.text.len().min(from + f.piece) };
        Ok((f.text[from..to].to_string(), to as u64))
    }
    fn alert_endpoint(&self, secret: &str) -> Option<String> {
        Some(format!("http://127.0.0.1:1/api/alerts/{secret}"))
    }
    fn random_key(&self) -> Option<String> {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
        Some(format!("{:064x}", N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)))
    }
}

pub struct T {
    pub app: App,
    pub ctx: Ctx,
    pub file: Host1,
}

pub fn open(store: MemStore, file: Host1, now: Ms) -> T {
    let ctx = Ctx { now, host: Host::Server, actor: Actor::Person };
    T { app: App::open(Box::new(store), Box::new(file.clone()), &ctx).expect("the application opens"), ctx, file }
}

pub fn new() -> T {
    open(MemStore::default(), Host1::default(), NOW)
}

/// With one synthetic market, limits and approved cards.
pub fn ready(days: u32) -> (T, String) {
    let mut t = new();
    t.limits();
    t.approve_all();
    let d = t.generate("XAUUSD", 7, days);
    (t, d)
}

pub fn market(side: &str, qty: f64, stop: f64, key: &str) -> Value {
    json!({ "client_key": key, "side": side, "kind": "market", "qty": qty, "price": null, "stop_loss": stop, "take_profit": null,
        "expires_bars": null, "setup": null, "note": null, "proposal_id": null })
}

impl T {
    pub fn answer(&mut self, method: &str, params: Value) -> Value {
        let request = json!({ "method": method, "params": params }).to_string();
        serde_json::from_str(&rpc::respond(&mut self.app, &self.ctx, &request)).unwrap()
    }
    #[track_caller]
    pub fn ok(&mut self, method: &str, params: Value) -> Value {
        let mut a = self.answer(method, params);
        assert_eq!(a["ok"], true, "{method} failed: {}", a["error"]);
        a["result"].take()
    }
    /// The refusal, whose sentence a person can read and whose request left nothing behind.
    #[track_caller]
    pub fn no(&mut self, method: &str, params: Value) -> ApiError {
        let before = self.dump();
        let a = self.answer(method, params);
        assert_eq!(a["ok"], false, "{method} should have been refused");
        assert_eq!(before, self.dump(), "{method} was refused but wrote something");
        let e: ApiError = serde_json::from_value(a["error"].clone()).unwrap();
        assert!(e.message.ends_with('.'), "not a sentence: {}", e.message);
        assert_ne!(e.code, "internal", "{}", e.message);
        e
    }
    /// Everything stored, as text.
    pub fn dump(&mut self) -> String {
        let s = self.app.store_mut();
        let mut out = String::new();
        for c in s.collections().unwrap() {
            for (id, j) in s.list(&c).unwrap() {
                out.push_str(&format!("{c}/{id}={j}\n"));
            }
        }
        for k in s.blob_keys().unwrap() {
            out.push_str(&format!("{k}={}\n", sha256(&s.get_blob(&k).unwrap().unwrap())));
        }
        out.push_str(&serde_json::to_string(&s.audit().unwrap()).unwrap());
        out
    }
    /// The same installation after the process was stopped and started again.
    pub fn restart(self) -> T {
        let T { mut app, ctx, file } = self;
        let s = app.store_mut();
        let mut out = MemStore::default();
        for c in s.collections().unwrap() {
            for (id, j) in s.list(&c).unwrap() {
                out.preload(&c, &id, &j);
            }
        }
        for k in s.blob_keys().unwrap() {
            out.preload_blob(&k, s.get_blob(&k).unwrap().unwrap());
        }
        s.audit().unwrap().into_iter().for_each(|e| out.preload_audit(e));
        open(out, file, ctx.now)
    }
    pub fn log(&mut self) -> Vec<AuditEvent> {
        self.app.store_mut().audit().unwrap()
    }
    pub fn stored(&mut self, collection: &str) -> usize {
        self.app.store_mut().list(collection).unwrap().len()
    }

    /// Trades remembered. Approving a card is remembered too, which does not count here.
    pub fn remembered(&mut self) -> usize {
        self.app.store_mut().list("memory").unwrap().iter().filter(|(_, j)| j.contains("\"paper_trades\"")).count()
    }

    pub fn limits(&mut self) {
        self.set_limits(json!({}));
    }
    /// Wide limits, with some of them replaced.
    pub fn set_limits(&mut self, change: Value) {
        let mut l = json!({ "max_position_qty": 50.0, "max_trade_loss_micros": 5_000_000_000i64, "max_daily_loss_micros": 50_000_000_000i64,
            "max_drawdown_micros": 90_000_000_000i64, "max_leverage": 50.0, "max_open_positions": 5, "max_trades_per_day": 50, "max_spread_ticks": 200,
            "max_slippage_ticks": 50, "max_quote_age_ms": 180_000, "news_blackout_min": 0, "allowed_instruments": ["XAUUSD"], "updated_at": null });
        for (k, v) in change.as_object().unwrap() {
            l[k] = v.clone();
        }
        self.ok("settings.set", json!({ "limits": l }));
    }
    pub fn approve_all(&mut self) {
        let cards = self.ok("library.cards", json!({}));
        for c in cards.as_array().unwrap() {
            self.ok("library.decide", json!({ "id": c["id"], "approve": true, "note": "Checked for this test." }));
        }
    }
    pub fn generate(&mut self, instrument: &str, seed: u64, days: u32) -> String {
        let r = self.ok("data.generate", json!({ "instrument_id": instrument, "seed": seed, "days": days, "start": null, "name": format!("{instrument} practice") }));
        r["meta"]["id"].as_str().unwrap().to_string()
    }
    pub fn session(&mut self, dataset: &str, config: Value) -> SessionView {
        let mut c = serde_json::to_value(SessionConfig::default()).unwrap();
        for (k, v) in config.as_object().unwrap() {
            c[k] = v.clone();
        }
        self.view("session.create", json!({ "name": null, "kind": "replay", "dataset_id": dataset, "start_at": null, "end_at": null, "config": c }))
    }
    #[track_caller]
    pub fn view(&mut self, method: &str, params: Value) -> SessionView {
        serde_json::from_value(self.ok(method, params)).unwrap()
    }
    pub fn step(&mut self, id: &str, bars: u32) -> SessionView {
        self.view("session.step", json!({ "id": id, "bars": bars }))
    }
    pub fn get(&mut self, id: &str) -> SessionView {
        self.view("session.get", json!({ "id": id }))
    }
    pub fn buy(&mut self, id: &str, qty: f64, key: &str) -> OrderOutcome {
        let v = self.get(id);
        let stop = v.market.price.unwrap() - 400.0 * v.instrument.tick_size;
        serde_json::from_value(self.ok("session.order", json!({ "id": id, "order": market("buy", qty, stop, key) }))).unwrap()
    }
    #[track_caller]
    pub fn prove(&mut self, id: &str) -> ReplayProof {
        let p: ReplayProof = serde_json::from_value(self.ok("session.prove", json!({ "id": id }))).unwrap();
        assert!(p.equal, "a second run gave another state: {} and {}", p.live_hash, p.replayed_hash);
        p
    }
    /// Steps until a proposal waits for a decision.
    pub fn until_proposal(&mut self, id: &str) -> (SessionView, Proposal) {
        for _ in 0..60 {
            let v = self.view("session.step", json!({ "id": id, "bars": 5_000, "stop_on": "proposal" }));
            if let Some(p) = v.proposals.iter().find(|p| p.status == ProposalStatus::Pending).cloned() {
                return (v, p);
            }
            assert!(v.meta.bars_done < v.meta.bars_total.unwrap(), "no proposal in the whole dataset");
        }
        panic!("no proposal");
    }
}

/// Every number in the answer that is an instant, and every date written in words.
pub fn instants(v: &Value, path: &str, out: &mut Vec<(String, Ms)>) {
    match v {
        Value::Number(n) => {
            if let Some(t) = n.as_i64().filter(|t| (1_000_000_000_000..4_000_000_000_000).contains(t)) {
                out.push((path.into(), t));
            }
        }
        Value::Array(a) => a.iter().for_each(|x| instants(x, path, out)),
        Value::Object(o) => o.iter().for_each(|(k, x)| instants(x, &format!("{path}/{k}"), out)),
        Value::String(s) => {
            for (i, _) in s.match_indices("20") {
                let n = |r: std::ops::Range<usize>| s.get(i + r.start..i + r.end).and_then(|x| x.parse::<u32>().ok());
                if let (Some(y), Some(m), Some(d), Some("-"), Some("-")) = (n(0..4), n(5..7), n(8..10), s.get(i + 4..i + 5), s.get(i + 7..i + 8)) {
                    // A trading day carries the date it ends on, and begins at 17:00 in New York.
                    out.push((format!("{path} \"{s}\""), utc(y as i32, m, d, 0, 0) - 3 * HOUR));
                }
            }
        }
        _ => {}
    }
}
