//! The store used in the browser: everything is in memory, except blobs the page has not handed over yet.
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};
use traddy_app::{Change, MemStore, Store};
use traddy_domain::{ApiError, ApiResult, AuditEvent};

#[derive(Default)]
struct Inner {
    mem: MemStore,
    /// Blobs the page has saved but not loaded into this engine.
    away: BTreeSet<String>,
    away_before: Option<BTreeSet<String>>,
    /// Blobs a request asked for while they were away.
    wanted: BTreeSet<String>,
}

/// Shared between the application, which reads and writes, and the exports, which load and drain.
///
/// Bars are large, so the page opens the engine without them. A request that needs one that is away fails with
/// nothing changed, the page hands the blob over and asks again. The request never notices.
#[derive(Clone, Default)]
pub struct Kept(Arc<Mutex<Inner>>);

impl Kept {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn preload(&self, collection: &str, id: &str, json: &str) {
        self.lock().mem.preload(collection, id, json);
    }
    pub fn preload_audit(&self, event: AuditEvent) {
        self.lock().mem.preload_audit(event);
    }
    /// Announces a blob that `load_blob` can bring later.
    pub fn announce_blob(&self, key: String) {
        self.lock().away.insert(key);
    }
    /// Brings an announced blob. Anything else is ignored: the engine's own copy is always the newer one.
    pub fn load_blob(&self, key: &str, bytes: Option<Vec<u8>>) {
        let mut s = self.lock();
        if s.away.remove(key)
            && let Some(b) = bytes
        {
            s.mem.preload_blob(key, b);
        }
    }
    pub fn read_blob(&self, key: &str) -> Option<Vec<u8>> {
        self.lock().mem.get_blob(key).ok().flatten()
    }
    pub fn drain(&self) -> Vec<Change> {
        self.lock().mem.drain_changes()
    }
    /// Blobs asked for since the last call.
    pub fn take_wanted(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().wanted).into_iter().collect()
    }
}

impl Store for Kept {
    fn get(&self, collection: &str, id: &str) -> ApiResult<Option<String>> {
        self.lock().mem.get(collection, id)
    }
    fn put(&mut self, collection: &str, id: &str, json: &str) -> ApiResult<()> {
        self.lock().mem.put(collection, id, json)
    }
    fn delete(&mut self, collection: &str, id: &str) -> ApiResult<()> {
        self.lock().mem.delete(collection, id)
    }
    fn list(&self, collection: &str) -> ApiResult<Vec<(String, String)>> {
        self.lock().mem.list(collection)
    }
    fn collections(&self) -> ApiResult<Vec<String>> {
        self.lock().mem.collections()
    }
    fn get_blob(&self, key: &str) -> ApiResult<Option<Vec<u8>>> {
        let mut s = self.lock();
        if s.away.contains(key) {
            s.wanted.insert(key.into());
            return Err(ApiError::unavailable("This data is still being read from the browser's storage."));
        }
        s.mem.get_blob(key)
    }
    fn put_blob(&mut self, key: &str, bytes: &[u8]) -> ApiResult<()> {
        let mut s = self.lock();
        s.away.remove(key);
        s.mem.put_blob(key, bytes)
    }
    fn delete_blob(&mut self, key: &str) -> ApiResult<()> {
        let mut s = self.lock();
        if s.away.remove(key) {
            // The memory store records only deletions of blobs it holds.
            s.mem.put_blob(key, &[])?;
        }
        s.mem.delete_blob(key)
    }
    fn blob_keys(&self) -> ApiResult<Vec<String>> {
        let s = self.lock();
        let mut keys: BTreeSet<String> = s.mem.blob_keys()?.into_iter().collect();
        keys.extend(s.away.iter().cloned());
        Ok(keys.into_iter().collect())
    }
    fn append_audit(&mut self, event: &AuditEvent) -> ApiResult<()> {
        self.lock().mem.append_audit(event)
    }
    fn audit(&self) -> ApiResult<Vec<AuditEvent>> {
        self.lock().mem.audit()
    }
    fn begin(&mut self) -> ApiResult<()> {
        let mut s = self.lock();
        s.away_before = Some(s.away.clone());
        s.mem.begin()
    }
    fn commit(&mut self) -> ApiResult<()> {
        let mut s = self.lock();
        if s.wanted.is_empty() {
            s.away_before = None;
            return s.mem.commit();
        }
        // The request went on without a blob it asked for, so what it decided cannot be trusted.
        undo(&mut s)?;
        Err(ApiError::unavailable("This data is still being read from the browser's storage."))
    }
    fn rollback(&mut self) -> ApiResult<()> {
        undo(&mut self.lock())
    }
    fn erase(&mut self) -> ApiResult<()> {
        let mut s = self.lock();
        s.away.clear();
        s.mem.erase()
    }
}

fn undo(s: &mut Inner) -> ApiResult<()> {
    if let Some(a) = s.away_before.take() {
        s.away = a;
    }
    s.mem.rollback()
}
