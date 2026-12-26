//! The application behind one lock, with its data and its clock.
use crate::data_dir::DataDir;
use crate::programs::Programs;
use crate::services::Services;
use crate::store::SqliteStore;
use crate::tools;
use serde_json::Value;
use serde_json::value::RawValue;
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use traddy_app::{App, Ctx, rpc};
use traddy_domain::{Actor, ApiError, ApiResult, Ms};

type Open = Box<dyn Fn(&Ctx) -> ApiResult<App> + Send + Sync>;

pub struct Host {
    inner: Mutex<Inner>,
    open: Open,
    programs: Arc<Programs>,
    asking: AtomicBool,
    /// See [`App::stop`].
    stop: Arc<AtomicBool>,
}

struct Inner {
    /// Empty after a failure inside the application, until the next request opens it again from the store.
    app: Option<App>,
    /// The latest time handed out. A computer clock that is set back must not reorder what was recorded.
    clock: Ms,
    /// No ticks before this, after one went wrong.
    rest_until: Option<Instant>,
    last_tick_error: String,
}

impl Host {
    pub fn new(open: Open, programs: Arc<Programs>) -> ApiResult<Host> {
        let inner = Inner { app: None, clock: 0, rest_until: None, last_tick_error: String::new() };
        let host = Host { inner: Mutex::new(inner), open, programs, asking: AtomicBool::new(false), stop: Arc::default() };
        host.with(Actor::Person, "starting", |_, _| Ok(()))?;
        Ok(host)
    }

    /// The application on a data folder this process has locked. The file is examined once, at the first opening.
    pub fn on(dir: &DataDir, port: Option<u16>, check: bool) -> ApiResult<Host> {
        let path = dir.db();
        let place = format!("Your data is in {}, on this computer only.", dir.path().display());
        let programs = Arc::new(Programs::on_this_computer());
        let (found, start, check) = (programs.clone(), Instant::now(), AtomicBool::new(check));
        let open = move |ctx: &Ctx| {
            let store = SqliteStore::open(&path, check.swap(false, Ordering::Relaxed))?;
            let services = Services { programs: found.clone(), port, start, place: place.clone(), trouble: store.trouble() };
            App::open(Box::new(store), Box::new(services), ctx)
        };
        Host::new(Box::new(open), programs)
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs `f` on the application. A panic inside it becomes an error; the application, whose memory can no
    /// longer be trusted, is dropped and with it everything it had not saved.
    pub fn with<T>(&self, actor: Actor, doing: &str, f: impl FnOnce(&mut App, &Ctx) -> ApiResult<T>) -> ApiResult<T> {
        self.with_inner(&mut self.lock(), actor, doing, f)
    }

    fn with_inner<T>(&self, inner: &mut Inner, actor: Actor, doing: &str, f: impl FnOnce(&mut App, &Ctx) -> ApiResult<T>) -> ApiResult<T> {
        inner.clock = inner.clock.max(now_ms());
        let ctx = Ctx { now: inner.clock, host: traddy_domain::Host::Server, actor };
        let caught = catch_unwind(AssertUnwindSafe(|| {
            if inner.app.is_none() {
                let mut app = (self.open)(&ctx)?;
                app.stop = self.stop.clone();
                inner.app = Some(app);
            }
            match &mut inner.app {
                Some(app) => f(app, &ctx),
                None => Err(ApiError::internal("The application is not open.")),
            }
        }));
        caught.unwrap_or_else(|_| {
            inner.app = None;
            Err(ApiError::internal(format!("Something went wrong inside Traddy ({doing}). Nothing from this request was saved."))
                .hint("You can carry on working. If it happens again, the terminal running Traddy shows the details."))
        })
    }

    /// Answers one request envelope from the person at this computer.
    pub fn reply(&self, body: &str) -> String {
        #[derive(serde::Deserialize)]
        struct Peek<'a> {
            method: String,
            #[serde(borrow, default)]
            params: Option<&'a RawValue>,
        }
        let peek = serde_json::from_str::<Peek>(body).ok();
        let (method, params) = peek.as_ref().map_or(("", "{}"), |p| (p.method.as_str(), p.params.map_or("{}", |p| p.get())));
        let answer = |r: ApiResult<String>| r.unwrap_or_else(|e| envelope(&Err(e)));
        match method {
            "swarm.ask" => envelope(&self.ask(params)),
            "research.reproduce" => envelope(&self.reproduce(params)),
            "system.kill" => {
                // A long step holds the application. It ends at its next bar, so that the switch need not wait for it.
                self.stop.store(serde_json::from_str(params).is_ok_and(|p: traddy_app::params::KillParams| p.engage), Ordering::Relaxed);
                let r = self.with(Actor::Person, method, |app, ctx| Ok(rpc::respond(app, ctx, body)));
                self.stop.store(false, Ordering::Relaxed);
                answer(r)
            }
            "system.bench" => {
                let start = Instant::now();
                let r = self.with(Actor::Person, method, |app, ctx| rpc::call(app, ctx, method, params));
                let ms = start.elapsed().as_secs_f64() * 1e3;
                envelope(&r.and_then(|json| with_elapsed(&json, ms)))
            }
            _ => {
                if matches!(method, "swarm.providers" | "swarm.set_provider") {
                    self.programs.list();
                }
                let doing = if rpc::METHODS.iter().any(|m| m.name == method) { method } else { "reading a request" };
                answer(self.with(Actor::Person, doing, |app, ctx| Ok(rpc::respond(app, ctx, body))))
            }
        }
    }

    /// Runs an experiment a second time. A large one takes a minute, and the kill switch must not wait for it.
    fn reproduce(&self, params: &str) -> ApiResult<Value> {
        const DOING: &str = "research.reproduce";
        let p: traddy_app::params::IdParams =
            serde_json::from_str(params).map_err(|e| ApiError::invalid(format!("The request for \"{DOING}\" is not in the expected form: {e}.")))?;
        let (mut second, now) = self.with(Actor::Person, DOING, |app, ctx| Ok((app.reproduce_start(&p)?, ctx.now)))?;
        catch_unwind(AssertUnwindSafe(|| second.run(now)))
            .unwrap_or_else(|_| Err(ApiError::internal("Something went wrong while the experiment was run again. Nothing was saved.")))?;
        let e = self.with(Actor::Person, DOING, |app, ctx| app.reproduce_finish(ctx, second))?;
        to_value(&e)
    }

    /// Asks a command-line model. It may think for a minute, so the application is not held while it does.
    fn ask(&self, params: &str) -> ApiResult<Value> {
        let p: traddy_app::params::AskParams = serde_json::from_str(params)
            .map_err(|e| ApiError::invalid(format!("The request for \"swarm.ask\" is not in the expected form: {e}.")))?;
        if self.asking.swap(true, Ordering::AcqRel) {
            return Err(ApiError::unavailable("A model is already thinking about a question.").hint("Wait for its answer, then ask again."));
        }
        // Looking for programs takes seconds. Done here, the result is waiting when the application asks for it.
        self.programs.list();
        let result = self.with(Actor::Person, "swarm.ask", |app, ctx| app.advice_request(ctx, &p)).and_then(|prompt| {
            let start = Instant::now();
            let reply = self.programs.ask(&p.provider, &prompt);
            let ms = start.elapsed().as_millis() as Ms;
            self.programs.list();
            self.with(Actor::Person, "swarm.ask", |app, ctx| app.advice_result(ctx, &p, reply, ms))
        });
        self.asking.store(false, Ordering::Release);
        result.and_then(|review| to_value(&review))
    }

    /// Runs one agent tool.
    pub fn tool(&self, name: &str, arguments: &Value) -> ApiResult<Value> {
        self.with(Actor::Tool, name, |app, ctx| tools::run(app, ctx, name, arguments))
    }

    pub fn alert(&self, secret: &str, body: &str) {
        let params = serde_json::json!({ "secret": secret, "body": body }).to_string();
        // Whoever sent it learns nothing; the paper ledger holds what became of it.
        let _ = self.with(Actor::Tool, "forward.ingest", |app, ctx| rpc::call(app, ctx, "forward.ingest", &params));
    }

    pub fn tick(&self) {
        let mut inner = self.lock();
        if inner.rest_until.is_some_and(|t| Instant::now() < t) {
            return;
        }
        let r = self.with_inner(&mut inner, Actor::Person, "the regular update", |app, ctx| app.tick(ctx));
        inner.rest_until = None;
        let said = match r {
            Ok(()) => String::new(),
            Err(e) => {
                if inner.app.is_none() {
                    inner.rest_until = Some(Instant::now() + Duration::from_secs(30));
                }
                e.to_string()
            }
        };
        if !said.is_empty() && said != inner.last_tick_error {
            log(&said);
        }
        inner.last_tick_error = said;
    }

    /// Waits for the request in progress and closes the data file.
    pub fn close(&self) {
        self.lock().app = None;
    }
}

/// `{"ok":true,"result":...}` or `{"ok":false,"error":...}`.
pub fn envelope(r: &ApiResult<Value>) -> String {
    match r {
        Ok(v) => format!("{{\"ok\":true,\"result\":{v}}}"),
        Err(e) => format!("{{\"ok\":false,\"error\":{}}}", serde_json::to_string(e).unwrap_or_default()),
    }
}

pub fn to_value(v: &impl serde::Serialize) -> ApiResult<Value> {
    serde_json::to_value(v).map_err(|e| ApiError::internal(format!("The answer could not be written: {e}.")))
}

fn with_elapsed(json: &str, ms: f64) -> ApiResult<Value> {
    let mut v: Value = serde_json::from_str(json).map_err(|e| ApiError::internal(format!("The answer could not be read: {e}.")))?;
    v["elapsed_ms"] = ms.into();
    Ok(v)
}

pub fn now_ms() -> Ms {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as Ms)
}

/// Writes a remark for whoever watches the terminal. The terminal may be gone, which must not stop anything.
pub fn log(message: &str) {
    let _ = writeln!(std::io::stderr(), "traddy: {message}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::TempDir;
    use traddy_app::{MemStore, NoServices};

    fn host() -> Host {
        Host::new(Box::new(|ctx| App::open(Box::<MemStore>::default(), Box::new(NoServices), ctx)), Arc::new(Programs::in_dirs(vec![]))).unwrap()
    }

    #[test]
    fn a_panic_becomes_an_answer_and_unsaved_work_is_gone() {
        let dir = TempDir::new("panic");
        let data = DataDir::choose(Some(dir.path().into())).unwrap();
        let h = Host::on(&data, None, true).unwrap();
        let e = h
            .with::<()>(Actor::Person, "a test", |app, _| {
                app.store_mut().begin()?;
                app.store_mut().put("settings", "half", "1")?;
                todo!()
            })
            .unwrap_err();
        assert_eq!(e.code, "internal");
        assert!(e.message.contains("Nothing from this request was saved"));
        h.with(Actor::Person, "a test", |app, _| {
            assert_eq!(app.store_mut().get("settings", "half")?, None);
            app.store_mut().put("settings", "whole", "1")
        })
        .unwrap();
        // Also from another thread that dies while holding the lock.
        std::thread::scope(|s| {
            let _ = s.spawn(|| {
                let _held = h.inner.lock();
                panic!("while holding the lock");
            }).join();
        });
        h.with(Actor::Person, "a test", |app, _| app.store_mut().get("settings", "whole")).unwrap().unwrap();
    }

    #[test]
    fn odd_requests_get_error_envelopes() {
        let h = host();
        for body in ["", "nonsense", "[]", "{\"method\":5}", "{\"method\":\"no.such\"}", "{\"method\":\"swarm.ask\"}", "{\"method\":\"journal.get\",\"params\":{\"id\":5}}"] {
            let v: Value = serde_json::from_str(&h.reply(body)).unwrap();
            assert_eq!(v["ok"], false, "{body}");
            assert!(v["error"]["message"].as_str().unwrap().ends_with('.'), "{v}");
        }
    }

    #[test]
    fn the_kill_switch_does_not_wait_for_a_long_step() {
        let h = host();
        let ask = |method: &str, params: Value| -> Value {
            let v: Value = serde_json::from_str(&h.reply(&serde_json::json!({ "method": method, "params": params }).to_string())).unwrap();
            assert_eq!(v["ok"], true, "{method} {v}");
            v["result"].clone()
        };
        let d = ask("data.generate", serde_json::json!({ "name": "Gold", "instrument_id": "XAUUSD", "seed": 5, "days": 20 }));
        let s = ask("session.create", serde_json::json!({ "kind": "replay", "dataset_id": d["meta"]["id"] }));
        // What happens to a step that is running while somebody waits with the switch.
        h.stop.store(true, Ordering::Relaxed);
        let moved = |v: &Value| v["meta"]["bars_done"].as_u64().unwrap() - s["meta"]["bars_done"].as_u64().unwrap();
        let v = ask("session.step", serde_json::json!({ "id": s["meta"]["id"], "bars": 500 }));
        assert_eq!(moved(&v), 1);
        assert!(v["paused_on"].as_str().unwrap().contains("kill switch"), "{v}");
        assert_eq!(ask("system.kill", serde_json::json!({ "engage": true }))["engaged"], true);
        // Once it is engaged, a replay moves on as usual.
        assert_eq!(moved(&ask("session.step", serde_json::json!({ "id": s["meta"]["id"], "bars": 500 }))), 501);
    }

    #[test]
    fn the_clock_never_runs_backwards() {
        let h = host();
        h.lock().clock = i64::MAX - 5;
        h.with(Actor::Person, "a test", |_, ctx| {
            assert_eq!(ctx.now, i64::MAX - 5);
            Ok(())
        })
        .unwrap();
    }
}
