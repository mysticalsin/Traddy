//! One application core for the server and the browser. A host gives it a [`Store`], a [`HostServices`] and the
//! time; everything else happens in here.
use serde::{Serialize, de::DeserializeOwned};
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use traddy_domain::*;
use traddy_market::Dataset;
use traddy_signals::SignalConfig;

mod advice;
mod audit;
mod backup;
mod base64;
mod desk;
mod feed;
pub mod handlers;
mod latency;
mod market;
mod revisions;
pub mod params;
pub mod rpc;
mod seed;
mod settings;
mod status;
pub mod store;

pub use store::{Change, MemStore, Store};

/// Who is calling, from where, and what time it is. The core never reads a clock itself.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub now: Ms,
    pub host: Host,
    pub actor: Actor,
}

/// Things only some hosts can do. The defaults are what a browser can honestly answer.
pub trait HostServices: Send {
    /// Command-line models found on this computer.
    fn providers(&mut self) -> Vec<Provider> {
        Vec::new()
    }
    /// Text added to a live price file since `offset`, and the new offset. An offset past the end means the file
    /// was replaced: start again from 0.
    fn read_feed(&mut self, _path: &str, _offset: u64) -> ApiResult<(String, u64)> {
        Err(ApiError::unavailable("Live files need the Traddy server on your own computer.")
            .hint("In the browser version, import a file or load the sample markets."))
    }
    /// Where TradingView alerts can be posted, with the secret.
    fn alert_endpoint(&self, _secret: &str) -> Option<String> {
        None
    }
    /// 64 characters nobody can guess. `None` where no alert can arrive.
    fn random_key(&self) -> Option<String> {
        None
    }
    /// Microseconds from any fixed point, for measuring stages. `None` when there is no clock.
    fn micros(&self) -> Option<u64> {
        None
    }
    /// Whether changes are really being saved, and a sentence about it. `system.status` shows both.
    fn storage(&self) -> (bool, String) {
        (true, String::new())
    }
}

/// A host without extras.
pub struct NoServices;
impl HostServices for NoServices {}

/// The application. Handlers in `handlers/` are thin; anything with state of its own lives in a module here.
pub struct App {
    pub(crate) store: Box<dyn Store>,
    pub(crate) services: Box<dyn HostServices>,
    pub(crate) cache: Cache,
    /// Paper sessions being used right now. Rebuilt from their action logs when needed, so dropping one is safe.
    pub(crate) desks: desk::Desks,
    /// Experiments in progress. Lost work is simply run again.
    pub(crate) jobs: HashMap<String, traddy_research::Job>,
    pub(crate) latency: latency::Latency,
    /// Changes whenever a collection does: `app.revisions.of("cards")`.
    pub(crate) revisions: revisions::Revisions,
    /// What is known about the audit chain.
    pub(crate) chain: audit::Chain,
    /// Answers derived from stored data, kept for as long as that data stays the same.
    pub(crate) derived: status::Derived,
    /// Set by a host while someone waits to engage the kill switch. A replay that is moving stops at its next bar.
    pub stop: Arc<AtomicBool>,
}

/// Copies of stored things that are expensive to read. Emptied whenever a request fails, so it can never hold
/// something that was not saved.
#[derive(Default)]
pub(crate) struct Cache {
    pub settings: Option<Settings>,
    pub datasets: HashMap<String, Arc<Dataset>>,
    pub signals: Option<SignalConfig>,
    pub news: Option<Arc<Vec<NewsEvent>>>,
    pub memory: Option<traddy_knowledge::memory::Memory>,
    /// Wave confirmation times per dataset content and definitions, for news studies.
    pub wave_times: HashMap<String, Arc<Vec<Ms>>>,
}

impl App {
    /// Opens the store, seeds what must exist (instruments, draft rule cards, firm pages without numbers) and
    /// checks that the audit chain is intact.
    pub fn open(store: Box<dyn Store>, services: Box<dyn HostServices>, ctx: &Ctx) -> ApiResult<App> {
        let revisions = revisions::Revisions::default();
        let mut app = App {
            store: Box::new(revisions::Tracked { inner: store, revisions: revisions.clone() }),
            services,
            cache: Cache::default(),
            desks: desk::Desks::default(),
            jobs: HashMap::new(),
            latency: latency::Latency::default(),
            revisions,
            chain: audit::Chain::default(),
            derived: status::Derived::default(),
            stop: Arc::default(),
        };
        app.transaction(ctx, |app| {
            audit::load(app)?;
            seed::seed(app, ctx)
        })?;
        Ok(app)
    }

    /// Runs `f` so that all its writes are saved together or not at all.
    pub(crate) fn transaction<T>(&mut self, _ctx: &Ctx, f: impl FnOnce(&mut App) -> ApiResult<T>) -> ApiResult<T> {
        self.store.begin()?;
        self.desks.begin();
        let chain = self.chain.clone();
        let result = f(self);
        let saved = result.and_then(|v| match self.revisions.dirty() {
            true => self.measure("storage", |app| app.store.commit()).map(|()| v),
            false => self.store.commit().map(|()| v),
        });
        match saved {
            Ok(v) => Ok(v),
            Err(e) => {
                // A request that wrote nothing cannot have left anything unsaved in the cache.
                if self.revisions.dirty() {
                    self.cache = Cache::default();
                }
                self.chain = chain;
                self.desks.forget_unsaved();
                self.store.rollback()?;
                Err(e)
            }
        }
    }

    /// Called about once a second by the server: reads the live file and moves live sessions along.
    pub fn tick(&mut self, ctx: &Ctx) -> ApiResult<()> {
        desk::tick(self, ctx)
    }

    /// One call from an agent tool. `f` uses the handlers and returns its answer with a sentence for the audit log;
    /// its writes and the log entry are saved together. A call that fails leaves only an entry saying so.
    pub fn tool_call<T>(&mut self, ctx: &Ctx, tool: &str, f: impl FnOnce(&mut App) -> ApiResult<(T, String)>) -> ApiResult<T> {
        let done = self.transaction(ctx, |app| {
            let (answer, summary) = f(app)?;
            app.audit(ctx, "model", tool, summary, None)?;
            Ok(answer)
        });
        if let Err(e) = &done {
            let summary = format!("An agent called {tool} and was turned down ({}).", e.code);
            self.transaction(ctx, |app| app.audit(ctx, "model", tool, summary, None))?;
        }
        done
    }

    /// The store, for hosts that save it elsewhere.
    pub fn store_mut(&mut self) -> &mut dyn Store {
        self.store.as_mut()
    }

    pub fn services_mut(&mut self) -> &mut dyn HostServices {
        self.services.as_mut()
    }

    // ---- documents -------------------------------------------------------------------------------------------

    pub(crate) fn load<T: DeserializeOwned>(&self, collection: &str, id: &str) -> ApiResult<Option<T>> {
        self.store.get(collection, id)?.map(|j| parse_stored(collection, id, &j)).transpose()
    }
    /// Like `load`, but a missing document is an error naming what was looked for.
    pub(crate) fn need<T: DeserializeOwned>(&self, collection: &str, what: &str, id: &str) -> ApiResult<T> {
        self.load(collection, id)?.ok_or_else(|| ApiError::not_found(what, id))
    }
    pub(crate) fn save<T: Serialize>(&mut self, collection: &str, id: &str, value: &T) -> ApiResult<()> {
        let json = serde_json::to_string(value).map_err(|e| ApiError::internal(format!("Could not store {collection}: {e}.")))?;
        self.store.put(collection, id, &json)
    }
    pub(crate) fn all<T: DeserializeOwned>(&self, collection: &str) -> ApiResult<Vec<T>> {
        self.store.list(collection)?.iter().map(|(id, j)| parse_stored(collection, id, j)).collect()
    }
    pub(crate) fn remove(&mut self, collection: &str, id: &str) -> ApiResult<()> {
        self.store.delete(collection, id)
    }

    /// A new id such as `trade-000042`. Counters are stored, so ids are never reused and never random.
    pub(crate) fn new_id(&mut self, prefix: &str) -> ApiResult<String> {
        let key = format!("counter-{prefix}");
        let n: u64 = self.load("state", &key)?.unwrap_or(0) + 1;
        self.save("state", &key, &n)?;
        Ok(format!("{prefix}-{n:06}"))
    }

    // ---- shared state ------------------------------------------------------------------------------------------

    /// Records something in the tamper-evident log. Every decision, order, approval, limit change and import
    /// belongs here. Never put personal data, secrets or file contents in it.
    pub(crate) fn audit(&mut self, ctx: &Ctx, kind: &str, subject: &str, summary: impl Into<String>, data: Option<String>) -> ApiResult<()> {
        audit::append(self, ctx, kind, subject, summary.into(), data)
    }

    pub(crate) fn settings(&mut self) -> ApiResult<Settings> {
        if self.cache.settings.is_none() {
            self.cache.settings = Some(self.load("settings", "main")?.unwrap_or_default());
        }
        Ok(self.cache.settings.clone().unwrap_or_default())
    }

    /// The kill switch as stored in `state/kill`. Only `system.kill` writes it. While it is engaged nothing that
    /// opens risk may pass.
    pub(crate) fn kill_switch(&self) -> ApiResult<KillSwitch> {
        Ok(self.load("state", "kill")?.unwrap_or(KillSwitch { engaged: false, since: None, reason: None, by: None }))
    }
    /// The session shown in the top bar, kept in `state/active_session`.
    pub(crate) fn active_session_id(&self) -> ApiResult<Option<String>> {
        self.load("state", "active_session")
    }
    /// Every paper session. The collection `sessions` holds one `SessionMeta` per id with the current clock; the
    /// action logs live elsewhere.
    pub(crate) fn session_metas(&self) -> ApiResult<Vec<SessionMeta>> {
        self.all("sessions")
    }

    pub(crate) fn instruments(&self) -> ApiResult<Vec<Instrument>> {
        self.all("instruments")
    }
    pub(crate) fn instrument(&self, id: &str) -> ApiResult<Instrument> {
        self.need("instruments", "instrument", id)
    }

    pub(crate) fn dataset(&mut self, id: &str) -> ApiResult<Arc<Dataset>> {
        // The live file's dataset is ahead of what is saved.
        if let Some(d) = feed::held(self, id)? {
            return Ok(d);
        }
        if let Some(d) = self.cache.datasets.get(id) {
            return Ok(d.clone());
        }
        let bytes = self.store.get_blob(&format!("bars/{id}"))?.ok_or_else(|| ApiError::not_found("dataset", id))?;
        let d = Arc::new(Dataset::decode(&bytes)?);
        self.cache.datasets.insert(id.to_string(), d.clone());
        Ok(d)
    }
    pub(crate) fn put_dataset(&mut self, dataset: Dataset) -> ApiResult<Arc<Dataset>> {
        let id = dataset.meta.id.clone();
        self.store.put_blob(&format!("bars/{id}"), &dataset.encode())?;
        self.save("datasets", &id, &dataset.meta)?;
        let d = Arc::new(dataset);
        self.cache.datasets.insert(id, d.clone());
        feed::replaced(self, &d);
        Ok(d)
    }

    /// Engine parameters and approvals, read from the rule cards.
    pub(crate) fn signal_config(&mut self) -> ApiResult<SignalConfig> {
        if self.cache.signals.is_none() {
            let mut c = SignalConfig::from_cards(&self.all::<RuleCard>("cards")?);
            if let Some(m) = self.settings()?.limits.news_blackout_min {
                c.news_blackout_min = m;
            }
            self.cache.signals = Some(c);
        }
        Ok(self.cache.signals.clone().unwrap_or_else(SignalConfig::draft))
    }

    /// The whole calendar, oldest first.
    pub(crate) fn news(&mut self) -> ApiResult<Arc<Vec<NewsEvent>>> {
        if self.cache.news.is_none() {
            let mut all: Vec<NewsEvent> = self.all("news")?;
            all.sort_by(|a, b| a.at.cmp(&b.at).then_with(|| a.id.cmp(&b.id)));
            self.cache.news = Some(Arc::new(all));
        }
        Ok(self.cache.news.clone().unwrap_or_default())
    }
    pub(crate) fn news_index(&mut self, instrument: &Instrument) -> ApiResult<NewsIndex> {
        Ok(traddy_news::index(&self.news()?, instrument))
    }

    pub(crate) fn memory(&mut self) -> ApiResult<&mut traddy_knowledge::memory::Memory> {
        if self.cache.memory.is_none() {
            self.cache.memory = Some(traddy_knowledge::memory::Memory::new(self.all("memory")?));
        }
        self.cache.memory.as_mut().ok_or_else(|| ApiError::internal("Memory is not loaded."))
    }
    /// Stores a memory item and makes it searchable at once.
    pub(crate) fn remember(&mut self, item: MemoryItem) -> ApiResult<()> {
        self.save("memory", &item.id.clone(), &item)?;
        self.memory()?.retain(item);
        Ok(())
    }

    /// Runs `f` and records how long it took under `stage`, when the host has a clock.
    pub(crate) fn measure<T>(&mut self, stage: &'static str, f: impl FnOnce(&mut App) -> T) -> T {
        let start = self.services.micros();
        let out = f(self);
        if let (Some(a), Some(b)) = (start, self.services.micros()) {
            self.latency.record(stage, b.saturating_sub(a) as f64);
        }
        out
    }
}

fn parse_stored<T: DeserializeOwned>(collection: &str, id: &str, json: &str) -> ApiResult<T> {
    serde_json::from_str(json).map_err(|e| {
        ApiError::internal(format!("The stored {collection} entry \"{id}\" cannot be read: {e}."))
            .hint("Restore a backup, or erase and start again from Preferences.")
    })
}
