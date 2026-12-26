//! Where things are kept. The server uses SQLite, the browser uses IndexedDB behind an in-memory copy.
use std::collections::BTreeMap;
use std::sync::Arc;
use traddy_domain::{ApiResult, AuditEvent};

/// Named collections of JSON documents, binary blobs and an append-only audit log.
///
/// Collections in use: `settings`, `instruments`, `datasets` (metadata), `sessions`, `strategies`,
/// `strategy_versions`, `experiments`, `news`, `beliefs`, `trades`, `playbooks`, `day_notes`, `drills`,
/// `policies`, `accounts`, `sources`, `documents`, `cards`, `memory`, `reviews`, `evaluations`, `providers`,
/// `forward`, `review_facts`, `tool_calls` (answers to repeated agent submissions), `state`. Blobs in use: `bars/<dataset>`, `attachment/<id>`.
pub trait Store: Send {
    fn get(&self, collection: &str, id: &str) -> ApiResult<Option<String>>;
    fn put(&mut self, collection: &str, id: &str, json: &str) -> ApiResult<()>;
    fn delete(&mut self, collection: &str, id: &str) -> ApiResult<()>;
    /// All documents of a collection in id order.
    fn list(&self, collection: &str) -> ApiResult<Vec<(String, String)>>;
    /// Number of documents in a collection. Stores that can count without reading should.
    fn count(&self, collection: &str) -> ApiResult<u32> {
        Ok(self.list(collection)?.len() as u32)
    }
    fn collections(&self) -> ApiResult<Vec<String>>;
    fn get_blob(&self, key: &str) -> ApiResult<Option<Vec<u8>>>;
    fn put_blob(&mut self, key: &str, bytes: &[u8]) -> ApiResult<()>;
    fn delete_blob(&mut self, key: &str) -> ApiResult<()>;
    fn blob_keys(&self) -> ApiResult<Vec<String>>;
    /// Adds to the audit log. Entries are never changed or removed except by `erase`.
    fn append_audit(&mut self, event: &AuditEvent) -> ApiResult<()>;
    /// Whole log, oldest first.
    fn audit(&self) -> ApiResult<Vec<AuditEvent>>;
    /// Everything between `begin` and `commit` is saved together or not at all.
    fn begin(&mut self) -> ApiResult<()>;
    fn commit(&mut self) -> ApiResult<()>;
    fn rollback(&mut self) -> ApiResult<()>;
    fn erase(&mut self) -> ApiResult<()>;
}

/// A change to pass on to slower storage.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Change {
    Put { collection: String, id: String, json: String },
    Delete { collection: String, id: String },
    PutBlob { key: String },
    DeleteBlob { key: String },
    Audit { json: String },
    Erase,
}

#[derive(Debug, Default)]
struct Data {
    docs: BTreeMap<String, BTreeMap<String, String>>,
    blobs: BTreeMap<String, Arc<Vec<u8>>>,
    audit: Vec<AuditEvent>,
}

/// How to take one change back.
#[derive(Debug)]
enum Undo {
    Doc(String, String, Option<String>),
    Blob(String, Option<Arc<Vec<u8>>>),
    Audit(usize),
    All(Box<Data>),
}

/// Keeps everything in memory and records changes so a host can save them elsewhere.
#[derive(Debug, Default)]
pub struct MemStore {
    data: Data,
    changes: Vec<Change>,
    undo: Option<(Vec<Undo>, usize)>,
}

impl MemStore {
    /// Changes since the last call, in order. Call between requests, never inside one.
    pub fn drain_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }
    /// Loads without recording changes, for start-up.
    pub fn preload(&mut self, collection: &str, id: &str, json: &str) {
        self.data.docs.entry(collection.into()).or_default().insert(id.into(), json.into());
    }
    pub fn preload_blob(&mut self, key: &str, bytes: Vec<u8>) {
        self.data.blobs.insert(key.into(), Arc::new(bytes));
    }
    pub fn preload_audit(&mut self, event: AuditEvent) {
        self.data.audit.push(event);
    }
    fn remember(&mut self, u: Undo) {
        if let Some((list, _)) = &mut self.undo {
            list.push(u);
        }
    }
}

impl Store for MemStore {
    fn get(&self, c: &str, id: &str) -> ApiResult<Option<String>> {
        Ok(self.data.docs.get(c).and_then(|m| m.get(id)).cloned())
    }
    fn put(&mut self, c: &str, id: &str, json: &str) -> ApiResult<()> {
        let old = self.data.docs.entry(c.into()).or_default().insert(id.into(), json.into());
        self.remember(Undo::Doc(c.into(), id.into(), old));
        self.changes.push(Change::Put { collection: c.into(), id: id.into(), json: json.into() });
        Ok(())
    }
    fn delete(&mut self, c: &str, id: &str) -> ApiResult<()> {
        if let Some(old) = self.data.docs.get_mut(c).and_then(|m| m.remove(id)) {
            self.remember(Undo::Doc(c.into(), id.into(), Some(old)));
            self.changes.push(Change::Delete { collection: c.into(), id: id.into() });
        }
        Ok(())
    }
    fn list(&self, c: &str) -> ApiResult<Vec<(String, String)>> {
        Ok(self.data.docs.get(c).map(|m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default())
    }
    fn count(&self, c: &str) -> ApiResult<u32> {
        Ok(self.data.docs.get(c).map_or(0, |m| m.len() as u32))
    }
    fn collections(&self) -> ApiResult<Vec<String>> {
        Ok(self.data.docs.iter().filter(|(_, m)| !m.is_empty()).map(|(k, _)| k.clone()).collect())
    }
    fn get_blob(&self, key: &str) -> ApiResult<Option<Vec<u8>>> {
        Ok(self.data.blobs.get(key).map(|b| b.as_ref().clone()))
    }
    fn put_blob(&mut self, key: &str, bytes: &[u8]) -> ApiResult<()> {
        let old = self.data.blobs.insert(key.into(), Arc::new(bytes.to_vec()));
        self.remember(Undo::Blob(key.into(), old));
        self.changes.push(Change::PutBlob { key: key.into() });
        Ok(())
    }
    fn delete_blob(&mut self, key: &str) -> ApiResult<()> {
        if let Some(old) = self.data.blobs.remove(key) {
            self.remember(Undo::Blob(key.into(), Some(old)));
            self.changes.push(Change::DeleteBlob { key: key.into() });
        }
        Ok(())
    }
    fn blob_keys(&self) -> ApiResult<Vec<String>> {
        Ok(self.data.blobs.keys().cloned().collect())
    }
    fn append_audit(&mut self, event: &AuditEvent) -> ApiResult<()> {
        self.remember(Undo::Audit(self.data.audit.len()));
        self.data.audit.push(event.clone());
        self.changes.push(Change::Audit { json: serde_json::to_string(event).unwrap_or_default() });
        Ok(())
    }
    fn audit(&self) -> ApiResult<Vec<AuditEvent>> {
        Ok(self.data.audit.clone())
    }
    fn begin(&mut self) -> ApiResult<()> {
        self.undo = Some((Vec::new(), self.changes.len()));
        Ok(())
    }
    fn commit(&mut self) -> ApiResult<()> {
        self.undo = None;
        Ok(())
    }
    fn rollback(&mut self) -> ApiResult<()> {
        let Some((list, mark)) = self.undo.take() else { return Ok(()) };
        self.changes.truncate(mark);
        for u in list.into_iter().rev() {
            match u {
                Undo::Doc(c, id, Some(old)) => {
                    self.data.docs.entry(c).or_default().insert(id, old);
                }
                Undo::Doc(c, id, None) => {
                    self.data.docs.entry(c).or_default().remove(&id);
                }
                Undo::Blob(k, Some(old)) => {
                    self.data.blobs.insert(k, old);
                }
                Undo::Blob(k, None) => {
                    self.data.blobs.remove(&k);
                }
                Undo::Audit(len) => self.data.audit.truncate(len),
                Undo::All(d) => self.data = *d,
            }
        }
        Ok(())
    }
    fn erase(&mut self) -> ApiResult<()> {
        let old = std::mem::take(&mut self.data);
        self.remember(Undo::All(Box::new(old)));
        self.changes.push(Change::Erase);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rollback_restores_everything_and_forgets_the_changes() {
        let mut s = MemStore::default();
        s.put("a", "1", "one").unwrap();
        s.put_blob("b", &[1, 2]).unwrap();
        s.drain_changes();
        s.begin().unwrap();
        s.put("a", "1", "two").unwrap();
        s.put("a", "2", "new").unwrap();
        s.delete("a", "1").unwrap();
        s.put_blob("b", &[9]).unwrap();
        s.erase().unwrap();
        s.put("c", "x", "after erase").unwrap();
        s.rollback().unwrap();
        assert_eq!(s.get("a", "1").unwrap().as_deref(), Some("one"));
        assert_eq!(s.list("a").unwrap().len(), 1);
        assert_eq!(s.get("c", "x").unwrap(), None);
        assert_eq!(s.get_blob("b").unwrap(), Some(vec![1, 2]));
        assert!(s.drain_changes().is_empty());
    }
}
