//! The folder that holds a trader's data, and the lock that lets one process use it at a time.
use serde::{Deserialize, Serialize};
use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use traddy_domain::{ApiError, ApiResult};

#[derive(Debug, Clone)]
pub struct DataDir(PathBuf);

/// Held for as long as this process owns the data. The system lets go of it even after a crash.
#[derive(Debug)]
pub struct Lock {
    _file: File,
}

/// Where a running server can be reached.
#[derive(Debug, Serialize, Deserialize)]
pub struct Running {
    pub pid: u32,
    pub port: u16,
}

pub fn cannot_write(path: &Path, e: &io::Error) -> ApiError {
    let why = match e.kind() {
        io::ErrorKind::PermissionDenied => "you do not have permission".to_string(),
        io::ErrorKind::ReadOnlyFilesystem => "the disk is read-only".to_string(),
        io::ErrorKind::StorageFull => "the disk is full".to_string(),
        io::ErrorKind::NotADirectory => "part of the path is a file, not a folder".to_string(),
        _ => e.to_string(),
    };
    ApiError::new("storage", format!("Traddy cannot write to {}: {why}.", path.display()))
        .hint("Check the folder, or choose another one with --data.")
}

impl DataDir {
    /// `--data`, then `TRADDY_DATA`, then the usual place for application data on this system.
    pub fn choose(flag: Option<PathBuf>) -> ApiResult<DataDir> {
        let set = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let usual = || {
            if cfg!(windows) {
                set("APPDATA")
            } else if cfg!(target_os = "macos") {
                set("HOME").map(|h| h.join("Library/Application Support"))
            } else {
                // The specification says to ignore a relative path here.
                set("XDG_DATA_HOME").filter(|p| p.is_absolute()).or_else(|| set("HOME").map(|h| h.join(".local/share")))
            }
        };
        let dir = flag.or_else(|| set("TRADDY_DATA")).or_else(|| usual().map(|d| d.join("traddy"))).ok_or_else(|| {
            ApiError::new("storage", "Traddy does not know where to keep its data.").hint("Name a folder with --data.")
        })?;
        std::path::absolute(&dir).map(DataDir).map_err(|e| cannot_write(&dir, &e))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn db(&self) -> PathBuf {
        self.0.join("traddy.db")
    }
    fn running_file(&self) -> PathBuf {
        self.0.join("server.json")
    }

    /// Creates the folder when needed and takes the lock, waiting a moment for a short command to finish.
    pub fn lock(&self, wait: Duration) -> ApiResult<Lock> {
        if !self.0.is_dir() {
            let mut b = std::fs::DirBuilder::new();
            b.recursive(true);
            #[cfg(unix)]
            std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
            b.create(&self.0).map_err(|e| cannot_write(&self.0, &e))?;
        }
        let path = self.0.join("traddy.lock");
        let mut o = OpenOptions::new();
        o.create(true).append(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let file = o.open(&path).map_err(|e| cannot_write(&path, &e))?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Lock { _file: file }),
                Err(TryLockError::WouldBlock) if start.elapsed() < wait => std::thread::sleep(Duration::from_millis(50)),
                Err(TryLockError::WouldBlock) => {
                    let who = self.running().map_or(String::new(), |r| format!(" It is process {} on port {}.", r.pid, r.port));
                    return Err(ApiError::new("in_use", format!("Another Traddy is already using {}.{who}", self.0.display()))
                        .hint("Use that one, or close it first. A different folder can be chosen with --data."));
                }
                Err(TryLockError::Error(e)) => return Err(cannot_write(&path, &e)),
            }
        }
    }

    pub fn running(&self) -> Option<Running> {
        serde_json::from_str(&std::fs::read_to_string(self.running_file()).ok()?).ok()
    }
    pub fn announce(&self, r: &Running) -> ApiResult<()> {
        let path = self.running_file();
        std::fs::write(&path, serde_json::to_string(r).unwrap_or_default()).map_err(|e| cannot_write(&path, &e))
    }
    pub fn retire(&self) {
        let _ = std::fs::remove_file(self.running_file());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::TempDir;

    #[test]
    fn one_owner_at_a_time_and_plain_words_for_the_second() {
        let t = TempDir::new("lock");
        let d = DataDir::choose(Some(t.path().join("new/folder"))).unwrap();
        let first = d.lock(Duration::ZERO).unwrap();
        d.announce(&Running { pid: 7, port: 4870 }).unwrap();
        let e = d.lock(Duration::from_millis(60)).unwrap_err();
        assert_eq!(e.code, "in_use");
        assert!(e.message.contains("already using") && e.message.contains("process 7"), "{e}");
        drop(first);
        // Not at once: a program another test is starting shares the lock for an instant.
        d.lock(Duration::from_secs(2)).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(d.path()).unwrap().permissions().mode() & 0o777, 0o700);
        }
    }

    #[test]
    fn a_folder_that_cannot_exist_gives_words() {
        let t = TempDir::new("nofolder");
        std::fs::write(t.path().join("file"), "x").unwrap();
        let e = DataDir::choose(Some(t.path().join("file/data"))).unwrap().lock(Duration::ZERO).unwrap_err();
        assert!(e.message.contains("cannot write") && e.hint.is_some(), "{e}");
    }
}
