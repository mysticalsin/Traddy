//! An application in memory for the tests of the system, data, strategy and research methods. Everything goes
//! through `rpc::respond`, which is what users reach.
#![allow(dead_code)]
use serde_json::{Value, json};
use traddy_app::{App, Ctx, HostServices, MemStore, NoServices, Store, rpc};
use traddy_domain::*;

/// Friday 25 December 2026, noon UTC.
pub const NOW: Ms = 1_798_200_000_000;

pub struct T {
    pub app: App,
    pub ctx: Ctx,
}

/// A clock that moves one microsecond per look, so that timings exist and are repeatable.
pub struct Ticking(std::sync::atomic::AtomicU64);
impl HostServices for Ticking {
    fn micros(&self) -> Option<u64> {
        Some(self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

pub fn ctx() -> Ctx {
    Ctx { now: NOW, host: Host::Server, actor: Actor::Person }
}

pub fn open(store: MemStore) -> T {
    T { app: App::open(Box::new(store), Box::new(NoServices), &ctx()).expect("the application opens"), ctx: ctx() }
}

pub fn new() -> T {
    open(MemStore::default())
}

pub fn with_clock() -> T {
    T { app: App::open(Box::new(MemStore::default()), Box::new(Ticking(1.into())), &ctx()).unwrap(), ctx: ctx() }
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
        assert!(e.message.ends_with(['.', ')']) || e.message.ends_with('?'), "not a sentence: {}", e.message);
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
    /// A copy of the store that can be tampered with before opening it.
    pub fn copy(&mut self, mut change: impl FnMut(&mut Vec<AuditEvent>)) -> MemStore {
        let s = self.app.store_mut();
        let mut out = MemStore::default();
        for c in s.collections().unwrap() {
            for (id, j) in s.list(&c).unwrap() {
                out.preload(&c, &id, &j);
            }
        }
        for k in s.blob_keys().unwrap() {
            out.preload_blob(&k, s.get_blob(&k).unwrap().unwrap());
        }
        let mut log = s.audit().unwrap();
        change(&mut log);
        log.into_iter().for_each(|e| out.preload_audit(e));
        out
    }
    pub fn log(&mut self) -> Vec<AuditEvent> {
        self.app.store_mut().audit().unwrap()
    }
    pub fn last_log(&mut self) -> AuditEvent {
        self.log().pop().unwrap()
    }
    pub fn generate(&mut self, instrument: &str, days: u32) -> DatasetMeta {
        let r = self.ok("data.generate", json!({ "instrument_id": instrument, "seed": 7, "days": days, "start": null, "name": format!("{instrument} {days}") }));
        serde_json::from_value(r["meta"].clone()).unwrap()
    }
    /// Puts a session into the store the way the desk keeps it.
    pub fn put_session(&mut self, id: &str, dataset: &DatasetMeta, clock: Ms, change: impl FnOnce(&mut SessionMeta)) {
        let mut m = SessionMeta {
            id: id.into(),
            name: format!("Practice {id}"),
            kind: SessionKind::Replay,
            dataset_id: dataset.id.clone(),
            instrument_id: dataset.instrument_id.clone(),
            provenance: dataset.provenance,
            created_at: NOW,
            clock,
            start_at: dataset.from,
            end_at: Some(dataset.to),
            bars_done: 0,
            bars_total: Some(dataset.bars),
            status: SessionStatus::Active,
            config: SessionConfig::default(),
            state_hash: String::new(),
        };
        change(&mut m);
        self.app.store_mut().put("sessions", id, &serde_json::to_string(&m).unwrap()).unwrap();
    }
    pub fn template(&mut self) -> StrategySpec {
        let all: Vec<StrategySpec> = serde_json::from_value(self.ok("strategy.templates", json!({}))).unwrap();
        all.into_iter().next().expect("a template")
    }
}

/// Limits a careful trader might set on a balance of 100,000.
pub fn limits() -> Value {
    json!({
        "max_position_qty": 5.0, "max_trade_loss_micros": 500_000_000i64, "max_daily_loss_micros": 2_000_000_000i64,
        "max_drawdown_micros": 6_000_000_000i64, "max_leverage": 10.0, "max_open_positions": 2, "max_trades_per_day": 5,
        "max_spread_ticks": 60, "max_slippage_ticks": 10, "max_quote_age_ms": 120_000, "news_blackout_min": 15,
        "allowed_instruments": ["XAUUSD"], "updated_at": null
    })
}
