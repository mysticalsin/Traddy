//! Everything Traddy keeps, in one SQLite file.
use rusqlite::{Connection, ErrorCode, OptionalExtension, params};
use std::path::Path;
use std::sync::{Arc, Mutex};
use traddy_app::Store;
use traddy_domain::{ApiError, ApiResult, AuditEvent};

/// "TRDY" in the file header, so another program's database is never mistaken for ours.
const APP_ID: i32 = 0x5452_4459;
const SCHEMA: i32 = 1;

const TABLES: &str = "
CREATE TABLE docs(collection TEXT NOT NULL, id TEXT NOT NULL, json TEXT NOT NULL, PRIMARY KEY(collection, id));
CREATE TABLE blobs(key TEXT PRIMARY KEY NOT NULL, bytes BLOB NOT NULL);
CREATE TABLE audit(seq INTEGER PRIMARY KEY, json TEXT NOT NULL);
-- Holds one row only while everything is being erased.
CREATE TABLE audit_unlocked(yes INTEGER);
CREATE TRIGGER audit_never_changes BEFORE UPDATE ON audit
  BEGIN SELECT RAISE(ABORT, 'the audit log is append-only'); END;
CREATE TRIGGER audit_never_shrinks BEFORE DELETE ON audit WHEN NOT EXISTS (SELECT 1 FROM audit_unlocked)
  BEGIN SELECT RAISE(ABORT, 'the audit log is append-only'); END;
";

pub struct SqliteStore {
    db: Connection,
    erased: bool,
    wrote: bool,
    trouble: Trouble,
}

/// Why the last change could not be saved. Empty again as soon as one is.
pub type Trouble = Arc<Mutex<Option<String>>>;

/// Turns a storage failure into something a trader can act on.
fn words(e: rusqlite::Error) -> ApiError {
    let failed = |m: &str, h: &str| ApiError::new("storage", m).hint(h);
    match e.sqlite_error_code() {
        Some(ErrorCode::DiskFull) => failed("The disk is full, so nothing was saved.", "Free some space, then try again."),
        Some(ErrorCode::ReadOnly | ErrorCode::PermissionDenied) => {
            failed("Traddy may not write to its data folder, so nothing was saved.", "Check the folder's permissions, or choose another one with --data.")
        }
        Some(ErrorCode::CannotOpen) => {
            failed("Traddy cannot open its data file.", "Check that the data folder exists and that you may write to it, or choose another one with --data.")
        }
        Some(ErrorCode::NotADatabase) => {
            failed("traddy.db is not a Traddy data file.", "Move it somewhere else and start again, or choose another folder with --data.")
        }
        Some(ErrorCode::DatabaseCorrupt) => damaged(),
        Some(ErrorCode::SystemIoFailure) => failed("The disk reported an error, so nothing was saved.", "Check the disk, then try again."),
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => {
            failed("Another program is using Traddy's data file.", "Close the program that has traddy.db open, then try again.")
        }
        _ => ApiError::new("storage", format!("The data file could not be used: {e}.")),
    }
}

fn damaged() -> ApiError {
    ApiError::new("storage", "The data file is damaged.")
        .hint("Move traddy.db out of the data folder, start again and restore your latest backup from Preferences.")
}

impl SqliteStore {
    /// Opens or creates the file. `check` reads the whole file for damage, which takes a moment when it is large.
    pub fn open(path: &Path, check: bool) -> ApiResult<SqliteStore> {
        private_file(path)?;
        let db = Connection::open(path).map_err(words)?;
        let mut s = SqliteStore { db, erased: false, wrote: false, trouble: Trouble::default() };
        s.prepare(check)?;
        Ok(s)
    }

    fn prepare(&mut self, check: bool) -> ApiResult<()> {
        let db = &self.db;
        db.busy_timeout(std::time::Duration::from_secs(5)).map_err(words)?;
        // checkpoint_fullfsync matters on macOS, where an ordinary sync may stop at the drive's own memory.
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL; PRAGMA checkpoint_fullfsync=ON;
             PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-32000;",
        )
        .map_err(words)?;
        db.set_prepared_statement_cache_capacity(32);
        let number = |name: &str| db.pragma_query_value(None, name, |r| r.get::<_, i32>(0)).map_err(words);
        let version = number("user_version")?;
        let tables: i64 = db.query_row("SELECT count(*) FROM sqlite_schema", [], |r| r.get(0)).map_err(words)?;
        if version == 0 && tables == 0 {
            db.execute_batch(&format!("BEGIN IMMEDIATE; {TABLES} PRAGMA application_id={APP_ID}; PRAGMA user_version={SCHEMA}; COMMIT;")).map_err(words)?;
        } else if number("application_id")? != APP_ID {
            return Err(ApiError::new("storage", "traddy.db belongs to another program.").hint("Choose another folder with --data."));
        } else if version != SCHEMA {
            return Err(ApiError::new("storage", format!("The data file was written by a newer Traddy (format {version}, this one reads {SCHEMA})."))
                .hint("Update Traddy, or choose another folder with --data."));
        }
        if check {
            let first: String = db.query_row("PRAGMA quick_check(1)", [], |r| r.get(0)).map_err(words)?;
            if first != "ok" {
                return Err(damaged());
            }
        }
        Ok(())
    }

    pub fn trouble(&self) -> Trouble {
        self.trouble.clone()
    }

    fn run(&mut self, sql: &str, p: impl rusqlite::Params) -> ApiResult<()> {
        self.db.prepare_cached(sql).and_then(|mut s| s.execute(p)).map(drop).map_err(|e| self.failed(e))?;
        self.wrote = true;
        Ok(())
    }

    /// Remembers failures of the disk, so the interface can go on warning that nothing is being saved.
    fn failed(&self, e: rusqlite::Error) -> ApiError {
        use ErrorCode::{CannotOpen, DatabaseCorrupt, DiskFull, PermissionDenied, ReadOnly, SystemIoFailure};
        let disk = matches!(e.sqlite_error_code(), Some(CannotOpen | DatabaseCorrupt | DiskFull | PermissionDenied | ReadOnly | SystemIoFailure));
        let said = words(e);
        if disk {
            self.note(Some(said.to_string()));
        }
        said
    }

    fn note(&self, trouble: Option<String>) {
        *self.trouble.lock().unwrap_or_else(|e| e.into_inner()) = trouble;
    }
}

/// Creates the file for this user only, before SQLite does, and closes an existing one to others. SQLite gives
/// its side files the same rights.
fn private_file(path: &Path) -> ApiResult<()> {
    let mut o = std::fs::OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let file = o.open(path).map_err(|e| crate::data_dir::cannot_write(path, &e))?;
    #[cfg(unix)]
    if let Ok(m) = file.metadata() {
        use std::os::unix::fs::PermissionsExt;
        if m.permissions().mode() & 0o077 != 0 {
            file.set_permissions(std::fs::Permissions::from_mode(0o600)).map_err(|e| crate::data_dir::cannot_write(path, &e))?;
        }
    }
    drop(file);
    Ok(())
}

impl Store for SqliteStore {
    fn get(&self, c: &str, id: &str) -> ApiResult<Option<String>> {
        let mut s = self.db.prepare_cached("SELECT json FROM docs WHERE collection=?1 AND id=?2").map_err(words)?;
        s.query_row([c, id], |r| r.get(0)).optional().map_err(words)
    }
    fn put(&mut self, c: &str, id: &str, json: &str) -> ApiResult<()> {
        self.run("INSERT INTO docs VALUES(?1,?2,?3) ON CONFLICT DO UPDATE SET json=excluded.json", [c, id, json])
    }
    fn delete(&mut self, c: &str, id: &str) -> ApiResult<()> {
        self.run("DELETE FROM docs WHERE collection=?1 AND id=?2", [c, id])
    }
    fn list(&self, c: &str) -> ApiResult<Vec<(String, String)>> {
        let mut s = self.db.prepare_cached("SELECT id, json FROM docs WHERE collection=?1 ORDER BY id").map_err(words)?;
        let rows = s.query_map([c], |r| Ok((r.get(0)?, r.get(1)?))).map_err(words)?;
        rows.collect::<Result<_, _>>().map_err(words)
    }
    fn count(&self, c: &str) -> ApiResult<u32> {
        let mut s = self.db.prepare_cached("SELECT count(*) FROM docs WHERE collection=?1").map_err(words)?;
        s.query_row([c], |r| r.get(0)).map_err(words)
    }
    fn collections(&self) -> ApiResult<Vec<String>> {
        let mut s = self.db.prepare_cached("SELECT DISTINCT collection FROM docs ORDER BY collection").map_err(words)?;
        let rows = s.query_map([], |r| r.get(0)).map_err(words)?;
        rows.collect::<Result<_, _>>().map_err(words)
    }
    fn get_blob(&self, key: &str) -> ApiResult<Option<Vec<u8>>> {
        let mut s = self.db.prepare_cached("SELECT bytes FROM blobs WHERE key=?1").map_err(words)?;
        s.query_row([key], |r| r.get(0)).optional().map_err(words)
    }
    fn put_blob(&mut self, key: &str, bytes: &[u8]) -> ApiResult<()> {
        self.run("INSERT INTO blobs VALUES(?1,?2) ON CONFLICT DO UPDATE SET bytes=excluded.bytes", params![key, bytes])
    }
    fn delete_blob(&mut self, key: &str) -> ApiResult<()> {
        self.run("DELETE FROM blobs WHERE key=?1", [key])
    }
    fn blob_keys(&self) -> ApiResult<Vec<String>> {
        let mut s = self.db.prepare_cached("SELECT key FROM blobs ORDER BY key").map_err(words)?;
        let rows = s.query_map([], |r| r.get(0)).map_err(words)?;
        rows.collect::<Result<_, _>>().map_err(words)
    }
    fn append_audit(&mut self, event: &AuditEvent) -> ApiResult<()> {
        let json = serde_json::to_string(event).map_err(|e| ApiError::internal(format!("The audit entry could not be written: {e}.")))?;
        self.run("INSERT INTO audit VALUES(?1,?2)", params![event.seq, json])
    }
    fn audit(&self) -> ApiResult<Vec<AuditEvent>> {
        let mut s = self.db.prepare_cached("SELECT json FROM audit ORDER BY seq").map_err(words)?;
        let mut rows = s.query([]).map_err(words)?;
        let mut all = Vec::new();
        while let Some(r) = rows.next().map_err(words)? {
            let json = r.get_ref(0).map_err(words)?.as_str().map_err(|_| damaged())?;
            all.push(serde_json::from_str(json).map_err(|_| damaged())?);
        }
        Ok(all)
    }
    fn begin(&mut self) -> ApiResult<()> {
        self.rollback()?;
        self.db.execute_batch("BEGIN").map_err(words)
    }
    fn commit(&mut self) -> ApiResult<()> {
        if let Err(e) = self.db.execute_batch("COMMIT") {
            // A full disk leaves the changes waiting. Dropping them keeps what is on disk and in memory the same.
            let said = self.failed(e);
            self.rollback()?;
            return Err(said);
        }
        if std::mem::take(&mut self.wrote) {
            self.note(None);
        }
        if std::mem::take(&mut self.erased) {
            // Erased means gone: rewrite the file without the old pages. Failing here loses nothing.
            let _ = self.db.execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);");
        }
        Ok(())
    }
    fn rollback(&mut self) -> ApiResult<()> {
        (self.erased, self.wrote) = (false, false);
        // After some errors SQLite has already rolled back by itself.
        if self.db.is_autocommit() { Ok(()) } else { self.db.execute_batch("ROLLBACK").map_err(words) }
    }
    fn erase(&mut self) -> ApiResult<()> {
        self.db
            .execute_batch(
                "SAVEPOINT erase; INSERT INTO audit_unlocked VALUES(1);
                 DELETE FROM docs; DELETE FROM blobs; DELETE FROM audit; DELETE FROM audit_unlocked; RELEASE erase;",
            )
            .map_err(|e| self.failed(e))?;
        (self.erased, self.wrote) = (true, true);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::TempDir;
    use traddy_app::MemStore;
    use traddy_domain::Actor;

    fn event(seq: u32) -> AuditEvent {
        AuditEvent {
            seq,
            at: 1,
            actor: Actor::Person,
            kind: "system".into(),
            subject: "t".into(),
            summary: format!("Entry {seq}."),
            data: None,
            prev_hash: String::new(),
            hash: String::new(),
        }
    }

    /// What every store must do. Run against both, so the server and the browser cannot differ.
    fn contract(s: &mut dyn Store) {
        assert_eq!(s.get("a", "1").unwrap(), None);
        s.delete("a", "1").unwrap();
        s.put("a", "é", "2").unwrap();
        s.put("a", "Z", "1").unwrap();
        s.put("a", "z", "old").unwrap();
        s.put("a", "z", "new").unwrap();
        s.put("b", "z", "\u{0}\"other\"").unwrap();
        assert_eq!(s.list("a").unwrap(), [("Z", "1"), ("z", "new"), ("é", "2")].map(|(a, b)| (a.to_string(), b.to_string())));
        assert_eq!((s.count("a").unwrap(), s.count("nothing").unwrap()), (3, 0));
        assert_eq!(s.get("b", "z").unwrap().as_deref(), Some("\u{0}\"other\""));
        assert_eq!(s.collections().unwrap(), ["a", "b"]);
        s.delete("b", "z").unwrap();
        assert_eq!(s.collections().unwrap(), ["a"]);
        assert!(s.list("nothing").unwrap().is_empty());

        assert_eq!(s.get_blob("k").unwrap(), None);
        s.put_blob("k2", &[]).unwrap();
        s.put_blob("k", &[0, 255, 7]).unwrap();
        assert_eq!(s.get_blob("k").unwrap(), Some(vec![0, 255, 7]));
        assert_eq!(s.get_blob("k2").unwrap(), Some(vec![]));
        assert_eq!(s.blob_keys().unwrap(), ["k", "k2"]);
        s.delete_blob("k2").unwrap();
        s.append_audit(&event(1)).unwrap();
        s.append_audit(&event(2)).unwrap();
        assert_eq!(s.audit().unwrap(), [event(1), event(2)]);

        // Everything between begin and rollback disappears, and is visible until then.
        s.begin().unwrap();
        s.put("a", "z", "changed").unwrap();
        s.put("c", "x", "added").unwrap();
        s.delete("a", "Z").unwrap();
        s.put_blob("k", &[1]).unwrap();
        s.append_audit(&event(3)).unwrap();
        assert_eq!(s.get("a", "z").unwrap().as_deref(), Some("changed"));
        s.erase().unwrap();
        assert!(s.audit().unwrap().is_empty() && s.collections().unwrap().is_empty() && s.blob_keys().unwrap().is_empty());
        s.put("d", "x", "after erase").unwrap();
        s.append_audit(&event(1)).unwrap();
        s.rollback().unwrap();
        assert_eq!(s.get("a", "z").unwrap().as_deref(), Some("new"));
        assert_eq!(s.get("a", "Z").unwrap().as_deref(), Some("1"));
        assert_eq!(s.collections().unwrap(), ["a"]);
        assert_eq!(s.get_blob("k").unwrap(), Some(vec![0, 255, 7]));
        assert_eq!(s.audit().unwrap().len(), 2);

        s.rollback().unwrap(); // Nothing to roll back is fine.

        s.begin().unwrap();
        s.put("a", "z", "kept").unwrap();
        s.append_audit(&event(3)).unwrap();
        s.commit().unwrap();
        s.rollback().unwrap();
        assert_eq!(s.get("a", "z").unwrap().as_deref(), Some("kept"));
        assert_eq!(s.audit().unwrap().len(), 3);

        s.begin().unwrap();
        s.erase().unwrap();
        s.append_audit(&event(1)).unwrap();
        s.commit().unwrap();
        assert_eq!(s.audit().unwrap(), [event(1)]);
        assert!(s.collections().unwrap().is_empty());
    }

    #[test]
    fn both_stores_keep_the_contract() {
        contract(&mut MemStore::default());
        let dir = TempDir::new("contract");
        let path = dir.path().join("traddy.db");
        contract(&mut SqliteStore::open(&path, true).unwrap());
        let again = SqliteStore::open(&path, true).unwrap();
        assert_eq!(again.audit().unwrap(), [event(1)]);
        #[cfg(unix)]
        for name in ["traddy.db", "traddy.db-wal", "traddy.db-shm"] {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.path().join(name)).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "{name} can be read by others");
        }
    }

    #[test]
    fn erased_text_is_gone_from_the_file() {
        let dir = TempDir::new("erase");
        let path = dir.path().join("traddy.db");
        let mut s = SqliteStore::open(&path, true).unwrap();
        s.put("a", "1", &"very private words ".repeat(500)).unwrap();
        s.begin().unwrap();
        s.erase().unwrap();
        s.commit().unwrap();
        for name in ["traddy.db", "traddy.db-wal"] {
            let bytes = std::fs::read(dir.path().join(name)).unwrap();
            assert!(!bytes.windows(12).any(|w| w == b"very private"), "{name}");
        }
    }

    #[test]
    fn the_audit_table_refuses_changes_even_from_plain_sql() {
        let dir = TempDir::new("audit");
        let mut s = SqliteStore::open(&dir.path().join("traddy.db"), true).unwrap();
        s.append_audit(&event(1)).unwrap();
        for sql in ["UPDATE audit SET json='x'", "DELETE FROM audit", "DELETE FROM audit WHERE seq=1"] {
            let e = s.db.execute_batch(sql).unwrap_err().to_string();
            assert!(e.contains("append-only"), "{sql}: {e}");
        }
        assert!(s.append_audit(&event(1)).is_err(), "a number is never used twice");
        assert_eq!(s.audit().unwrap().len(), 1);
    }

    #[test]
    fn a_full_disk_gives_words_and_loses_nothing() {
        let dir = TempDir::new("full");
        let mut s = SqliteStore::open(&dir.path().join("traddy.db"), true).unwrap();
        s.put("a", "1", "before").unwrap();
        let pages: i64 = s.db.query_row("PRAGMA page_count", [], |r| r.get(0)).unwrap();
        s.db.execute_batch(&format!("PRAGMA max_page_count={}", pages + 4)).unwrap();
        s.begin().unwrap();
        s.put("a", "1", "after").unwrap();
        let e = s.put_blob("big", &vec![1; 1 << 20]).unwrap_err();
        assert_eq!(e.message, "The disk is full, so nothing was saved.");
        s.rollback().unwrap();
        assert_eq!(s.get("a", "1").unwrap().as_deref(), Some("before"));
        // The warning stays until something is saved again.
        s.begin().unwrap();
        s.commit().unwrap();
        assert!(s.trouble().lock().unwrap().as_ref().unwrap().contains("disk is full"));
        s.begin().unwrap();
        s.put("a", "1", "small").unwrap();
        s.commit().unwrap();
        assert_eq!(*s.trouble().lock().unwrap(), None);
    }

    #[test]
    fn read_only_and_foreign_files_give_words() {
        let dir = TempDir::new("readonly");
        let path = dir.path().join("traddy.db");
        let mut s = SqliteStore::open(&path, true).unwrap();
        s.db.execute_batch("PRAGMA query_only=ON").unwrap();
        assert!(s.put("a", "1", "x").unwrap_err().message.contains("may not write"));
        drop(s);

        std::fs::write(&path, "not a database, just some text that is long enough to be read as a header by SQLite. ".repeat(20)).unwrap();
        assert!(SqliteStore::open(&path, true).err().unwrap().message.contains("not a Traddy data file"));

        let other = dir.path().join("other.db");
        Connection::open(&other).unwrap().execute_batch("CREATE TABLE t(x)").unwrap();
        assert!(SqliteStore::open(&other, true).err().unwrap().message.contains("another program"));

        let newer = dir.path().join("newer.db");
        SqliteStore::open(&newer, true).unwrap().db.execute_batch("PRAGMA user_version=9").unwrap();
        assert!(SqliteStore::open(&newer, true).err().unwrap().message.contains("newer Traddy"));

        let e = SqliteStore::open(&other.join("traddy.db"), true).err().unwrap();
        assert!(e.message.contains("cannot write"), "{e}");
    }

    #[test]
    fn a_damaged_file_is_noticed_at_start() {
        let dir = TempDir::new("damaged");
        let path = dir.path().join("traddy.db");
        let mut s = SqliteStore::open(&path, true).unwrap();
        for i in 0..200 {
            s.put("a", &i.to_string(), &"x".repeat(900)).unwrap();
        }
        drop(s);
        let mut bytes = std::fs::read(&path).unwrap();
        for b in bytes.iter_mut().skip(3 * 4096).take(8 * 4096) {
            *b = 0x5a;
        }
        std::fs::write(&path, bytes).unwrap();
        assert!(SqliteStore::open(&path, true).err().unwrap().message.contains("damaged"));
    }

    /// Not a test of its own: the next test runs it in a second process and kills it.
    #[test]
    #[ignore = "helper for survives_kill_9_in_the_middle_of_writes"]
    fn writer_that_never_stops() {
        let Some(dir) = std::env::var_os("TRADDY_TEST_WRITER") else { return };
        let mut s = SqliteStore::open(&Path::new(&dir).join("traddy.db"), true).unwrap();
        for n in s.audit().unwrap().len() as u32 + 1..=u32::MAX {
            s.begin().unwrap();
            s.append_audit(&event(n)).unwrap();
            s.put("n", "left", &n.to_string()).unwrap();
            s.put_blob("pad", &vec![n as u8; 200_000]).unwrap();
            s.put("n", "right", &n.to_string()).unwrap();
            s.commit().unwrap();
        }
    }

    #[test]
    fn survives_kill_9_in_the_middle_of_writes() {
        let dir = TempDir::new("kill9");
        let mut last = 0;
        for round in 0..5u64 {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--ignored", "--exact", "store::tests::writer_that_never_stops"])
                .env("TRADDY_TEST_WRITER", dir.path())
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            std::thread::sleep(std::time::Duration::from_millis(350 + round * 37));
            child.kill().unwrap();
            child.wait().unwrap();
            let s = SqliteStore::open(&dir.path().join("traddy.db"), true).unwrap();
            let n = s.audit().unwrap().len();
            assert!(n > last, "round {round} wrote nothing");
            last = n;
            for side in ["left", "right"] {
                assert_eq!(s.get("n", side).unwrap(), Some(n.to_string()), "half a transaction was kept");
            }
            assert_eq!(s.get_blob("pad").unwrap(), Some(vec![n as u8; 200_000]));
        }
    }
}
