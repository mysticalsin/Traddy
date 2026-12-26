//! What the API tests share: an application in memory that is only ever spoken to through `rpc::respond`.
#![allow(dead_code)]
use serde_json::{Value, json};
use traddy_app::{App, Ctx, HostServices, MemStore, NoServices, rpc};
use traddy_domain::*;

/// 25 December 2026, noon UTC.
pub const NOW: Ms = 1_798_200_000_000;

pub struct T {
    pub app: App,
    pub ctx: Ctx,
}

pub fn ctx() -> Ctx {
    Ctx { now: NOW, host: Host::Server, actor: Actor::Person }
}

pub fn start(fill: impl FnOnce(&mut MemStore)) -> T {
    start_with(Box::new(NoServices), fill)
}

pub fn start_with(services: Box<dyn HostServices>, fill: impl FnOnce(&mut MemStore)) -> T {
    let mut store = MemStore::default();
    fill(&mut store);
    T { app: App::open(Box::new(store), services, &ctx()).expect("a new application opens"), ctx: ctx() }
}

pub fn put<S: serde::Serialize>(store: &mut MemStore, collection: &str, id: &str, value: &S) {
    store.preload(collection, id, &serde_json::to_string(value).unwrap());
}

impl T {
    fn send(&mut self, method: &str, params: Value) -> Value {
        let answer = rpc::respond(&mut self.app, &self.ctx, &json!({ "method": method, "params": params }).to_string());
        serde_json::from_str(&answer).unwrap()
    }
    pub fn ok(&mut self, method: &str, params: Value) -> Value {
        let a = self.send(method, params);
        assert_eq!(a["ok"], true, "{method}: {}", a["error"]);
        a["result"].clone()
    }
    /// Expects a refusal and returns its code, message and hint in one line.
    pub fn no(&mut self, method: &str, params: Value) -> String {
        let a = self.send(method, params);
        assert_eq!(a["ok"], false, "{method} should have been refused: {}", a["result"]);
        let e = &a["error"];
        let message = e["message"].as_str().unwrap();
        assert!(message.ends_with(['.', '?', '"']) || e["code"] == "invalid", "not a sentence: {message}");
        format!("{}: {message} {}", e["code"].as_str().unwrap(), e["hint"].as_str().unwrap_or_default())
    }
    pub fn as_tool<R>(&mut self, f: impl FnOnce(&mut T) -> R) -> R {
        self.ctx.actor = Actor::Tool;
        let out = f(self);
        self.ctx.actor = Actor::Person;
        out
    }
    /// Summaries of the newest log entries, newest first.
    pub fn log(&mut self) -> Vec<String> {
        let page = self.ok("system.audit", json!({ "limit": 50 }));
        page["events"].as_array().unwrap().iter().map(|e| e["summary"].as_str().unwrap().to_string()).collect()
    }
    pub fn audit_count(&mut self) -> u64 {
        self.ok("system.audit", json!({ "limit": 1 }))["total"].as_u64().unwrap()
    }
}

/// A finished long on gold that made `r` times a risk of 100 dollars.
pub fn trade(id: &str, entry_at: Ms, r: f64) -> Trade {
    let net = (r * 100.0 * 1e6) as i64;
    Trade {
        id: id.into(),
        source: TradeSource::Paper,
        provenance: Provenance::Imported,
        session_id: None,
        account_id: None,
        dataset_id: None,
        instrument_id: "XAUUSD".into(),
        direction: Direction::Long,
        qty: 1.0,
        entry_at,
        entry_price: 2000.0,
        exit_at: entry_at + HOUR,
        exit_price: 2000.0 + r,
        stop_loss: Some(1999.0),
        take_profit: Some(2002.0),
        exit_reason: if r > 0.0 { ExitReason::Target } else { ExitReason::Stop },
        gross_micros: net,
        commission_micros: 0,
        net_micros: net,
        risk_micros: Some(100_000_000),
        r: Some(r),
        mae_r: Some(0.5),
        mfe_r: Some(r.max(0.2)),
        market_session: session_at(entry_at),
        regime: VolRegime::Normal,
        setup: Some("continuation".into()),
        wave_state: Some(WaveState::WaveConfirmed),
        evidence_score: None,
        news_minutes: Some(240),
        proposal_id: None,
        plan: None,
        tags: vec![],
        mistakes: vec![],
        note: String::new(),
        rating: None,
        playbook_id: None,
        screenshots: vec![],
        reviewed_at: None,
    }
}

/// Two trades on each weekday from 1 June 2026, winning 2 R every other time.
pub fn trades(n: u32) -> Vec<Trade> {
    let monday = utc(2026, 6, 1, 13, 0);
    (0..n)
        .map(|i| {
            let day = (i / 2) as i64;
            let at = monday + (day / 5 * 7 + day % 5) * DAY + (i % 2) as i64 * 4 * HOUR;
            trade(&format!("trade-{:06}", i + 1), at, if i % 2 == 0 { 2.0 } else { -1.0 })
        })
        .collect()
}

pub fn with_trades(list: &[Trade]) -> impl FnOnce(&mut MemStore) + '_ {
    move |s| list.iter().for_each(|t| put(s, "trades", &t.id, t))
}

/// A replay that is running with its clock at `clock`.
pub fn replay(dataset_id: &str, instrument_id: &str, clock: Ms) -> SessionMeta {
    SessionMeta {
        id: "session-000001".into(),
        name: "Practice".into(),
        kind: SessionKind::Replay,
        dataset_id: dataset_id.into(),
        instrument_id: instrument_id.into(),
        provenance: Provenance::Synthetic,
        created_at: NOW,
        clock,
        start_at: clock,
        end_at: None,
        bars_done: 0,
        bars_total: None,
        status: SessionStatus::Active,
        config: SessionConfig::default(),
        state_hash: String::new(),
    }
}
