//! One running engine: the application plus what the page needs to save it. Knows nothing about pointers, so the
//! same code runs in a native test.
use crate::kept::Kept;
use serde::Deserialize;
use std::sync::{Arc, Mutex};
use traddy_app::{App, Ctx, HostServices, Store, rpc};
use traddy_domain::{Actor, ApiError, ApiResult, AuditEvent, Host, Ms};

/// What the page found in its storage. Documents and audit entries stay JSON text, exactly as the engine wrote them.
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Saved {
    /// `[collection, id, json]`
    pub docs: Vec<(String, String, String)>,
    /// Oldest first.
    pub audit: Vec<String>,
    /// Keys only; the bytes come when a request needs them.
    pub blobs: Vec<String>,
}

/// Empty while changes are being saved, otherwise the sentence that says why not.
type Trouble = Arc<Mutex<Option<String>>>;

struct Page(Trouble);
impl HostServices for Page {
    fn storage(&self) -> (bool, String) {
        match self.0.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            Some(note) => (false, note.clone()),
            None => (true, "Everything is kept in this browser, on this computer.".into()),
        }
    }
}

pub struct Engine {
    kept: Kept,
    trouble: Trouble,
    app: Option<App>,
    /// Why the saved data cannot be used, if it cannot. Nothing is written over it except by `system.erase`.
    damaged: Option<ApiError>,
}

/// The answer to a request, or the blobs the page has to load before it asks again.
pub enum Answer {
    Done(String),
    Needs(Vec<String>),
}

impl Engine {
    /// Loads what was saved. The first call opens the application on it.
    pub fn new(saved: &str) -> Engine {
        let kept = Kept::default();
        let damaged = load(&kept, saved).err().map(|e| e.hint("Erase everything from Preferences, then restore a backup."));
        Engine { kept, trouble: Trouble::default(), app: None, damaged }
    }

    fn app(&mut self, ctx: &Ctx, request: &str) -> ApiResult<&mut App> {
        if self.app.is_none() {
            let opened = match &self.damaged {
                Some(e) => Err(e.clone()),
                None => self.open(ctx),
            };
            let app = match opened {
                Ok(app) => app,
                // Saved data that cannot be opened must not lock the trader out of starting again.
                Err(_) if asks_to_erase(request) => {
                    self.kept.erase()?;
                    self.damaged = None;
                    self.open(ctx)?
                }
                Err(e) => return Err(e),
            };
            self.app = Some(app);
        }
        self.app.as_mut().ok_or_else(|| ApiError::internal("Traddy's engine is not open."))
    }

    fn open(&self, ctx: &Ctx) -> ApiResult<App> {
        App::open(Box::new(self.kept.clone()), Box::new(Page(self.trouble.clone())), ctx)
    }

    /// Answers one request envelope. The person at the page is the only one who can ask.
    pub fn call(&mut self, now: Ms, request: &str) -> Answer {
        let ctx = Ctx { now, host: Host::Browser, actor: Actor::Person };
        let answer = match self.app(&ctx, request) {
            Ok(app) => rpc::respond(app, &ctx, request),
            Err(e) => failure(&e),
        };
        let wanted = self.kept.take_wanted();
        if wanted.is_empty() {
            return Answer::Done(answer);
        }
        // Copies made during the failed attempt may rest on missing data. The application rebuilds itself.
        self.app = None;
        Answer::Needs(wanted)
    }

    /// Changes since the last call as a JSON list, in order. Blobs are named only: read them with `blob`.
    pub fn drain(&self) -> String {
        serde_json::to_string(&self.kept.drain()).unwrap_or_else(|_| "[]".into())
    }
    pub fn blob(&self, key: &str) -> Option<Vec<u8>> {
        self.kept.read_blob(key)
    }
    /// Brings a blob the engine asked for. `None` means that the page does not have it after all.
    pub fn load_blob(&self, key: &str, bytes: Option<Vec<u8>>) {
        self.kept.load_blob(key, bytes);
    }
    /// Tells the engine whether changes are being saved. `None` means yes.
    pub fn set_storage_trouble(&self, note: Option<String>) {
        *self.trouble.lock().unwrap_or_else(|e| e.into_inner()) = note;
    }
}

fn load(kept: &Kept, saved: &str) -> ApiResult<()> {
    let saved: Saved = serde_json::from_str(if saved.trim().is_empty() { "{}" } else { saved })
        .map_err(|e| ApiError::internal(format!("What this browser saved cannot be read: {e}.")))?;
    for (collection, id, json) in &saved.docs {
        kept.preload(collection, id, json);
    }
    for (i, json) in saved.audit.iter().enumerate() {
        let event: AuditEvent = serde_json::from_str(json).map_err(|e| ApiError::internal(format!("Entry {} of the saved audit log cannot be read: {e}.", i + 1)))?;
        kept.preload_audit(event);
    }
    for key in saved.blobs {
        kept.announce_blob(key);
    }
    Ok(())
}

fn asks_to_erase(request: &str) -> bool {
    #[derive(Deserialize)]
    struct Request {
        method: String,
        params: traddy_app::params::EraseParams,
    }
    serde_json::from_str::<Request>(request).is_ok_and(|r| r.method == "system.erase" && r.params.confirm == "ERASE")
}

pub fn failure(e: &ApiError) -> String {
    format!("{{\"ok\":false,\"error\":{}}}", serde_json::to_string(e).unwrap_or_else(|_| "null".into()))
}
