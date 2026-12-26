//! Counts changes per collection, so that anything derived from stored data can tell cheaply whether it is
//! still true. It sits around the store, which means no write can be missed.
use crate::Store;
use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};
use traddy_domain::{ApiResult, AuditEvent};

#[derive(Default)]
struct Counts {
    clock: u64,
    /// Last change of everything at once (erase).
    all: u64,
    each: HashMap<String, u64>,
    /// Changed since the transaction began. An empty name stands for an erase.
    touched: BTreeSet<String>,
}

#[derive(Clone, Default)]
pub(crate) struct Revisions(Arc<Mutex<Counts>>);

impl Revisions {
    fn lock(&self) -> MutexGuard<'_, Counts> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// A number that changes whenever the collection does. Blobs count as the collection `blobs`.
    pub fn of(&self, collection: &str) -> u64 {
        let c = self.lock();
        c.each.get(collection).copied().unwrap_or(0).max(c.all)
    }
    /// True when the running transaction wrote something.
    pub fn dirty(&self) -> bool {
        !self.lock().touched.is_empty()
    }
    fn touch(&self, collection: &str) {
        let mut c = self.lock();
        c.clock += 1;
        let now = c.clock;
        if collection.is_empty() {
            c.all = now;
        } else {
            c.each.insert(collection.into(), now);
        }
        c.touched.insert(collection.into());
    }
}

pub(crate) struct Tracked {
    pub inner: Box<dyn Store>,
    pub revisions: Revisions,
}

impl Store for Tracked {
    fn get(&self, collection: &str, id: &str) -> ApiResult<Option<String>> {
        self.inner.get(collection, id)
    }
    fn put(&mut self, collection: &str, id: &str, json: &str) -> ApiResult<()> {
        self.revisions.touch(collection);
        self.inner.put(collection, id, json)
    }
    fn delete(&mut self, collection: &str, id: &str) -> ApiResult<()> {
        self.revisions.touch(collection);
        self.inner.delete(collection, id)
    }
    fn list(&self, collection: &str) -> ApiResult<Vec<(String, String)>> {
        self.inner.list(collection)
    }
    fn count(&self, collection: &str) -> ApiResult<u32> {
        self.inner.count(collection)
    }
    fn collections(&self) -> ApiResult<Vec<String>> {
        self.inner.collections()
    }
    fn get_blob(&self, key: &str) -> ApiResult<Option<Vec<u8>>> {
        self.inner.get_blob(key)
    }
    fn put_blob(&mut self, key: &str, bytes: &[u8]) -> ApiResult<()> {
        self.revisions.touch("blobs");
        self.inner.put_blob(key, bytes)
    }
    fn delete_blob(&mut self, key: &str) -> ApiResult<()> {
        self.revisions.touch("blobs");
        self.inner.delete_blob(key)
    }
    fn blob_keys(&self) -> ApiResult<Vec<String>> {
        self.inner.blob_keys()
    }
    fn append_audit(&mut self, event: &AuditEvent) -> ApiResult<()> {
        self.revisions.touch("audit");
        self.inner.append_audit(event)
    }
    fn audit(&self) -> ApiResult<Vec<AuditEvent>> {
        self.inner.audit()
    }
    fn begin(&mut self) -> ApiResult<()> {
        self.revisions.lock().touched.clear();
        self.inner.begin()
    }
    fn commit(&mut self) -> ApiResult<()> {
        self.inner.commit()
    }
    fn rollback(&mut self) -> ApiResult<()> {
        // Whatever was derived from the changes being taken back is wrong again.
        let touched = std::mem::take(&mut self.revisions.lock().touched);
        for c in &touched {
            self.revisions.touch(c);
        }
        self.inner.rollback()
    }
    fn erase(&mut self) -> ApiResult<()> {
        self.revisions.touch("");
        self.inner.erase()
    }
}
