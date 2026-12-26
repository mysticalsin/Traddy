//! What a computer can do that a browser cannot: read a live file, find programs, tell the time precisely.
use crate::programs::Programs;
use crate::store::Trouble;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use traddy_app::HostServices;
use traddy_domain::{ApiError, ApiResult, Provider};

const MAX_READ: u64 = 4 << 20;

pub struct Services {
    pub programs: Arc<Programs>,
    /// The port alerts arrive on. Empty when no server is running.
    pub port: Option<u16>,
    pub start: Instant,
    /// Where the data is, in a sentence.
    pub place: String,
    pub trouble: Trouble,
}

impl HostServices for Services {
    fn providers(&mut self) -> Vec<Provider> {
        self.programs.list()
    }
    fn read_feed(&mut self, path: &str, offset: u64) -> ApiResult<(String, u64)> {
        read_feed(Path::new(path), offset)
    }
    fn alert_endpoint(&self, secret: &str) -> Option<String> {
        self.port.map(|p| format!("http://127.0.0.1:{p}/api/alerts/{secret}"))
    }
    fn random_key(&self) -> Option<String> {
        Some(random_key())
    }
    fn micros(&self) -> Option<u64> {
        Some(self.start.elapsed().as_micros() as u64)
    }
    fn storage(&self) -> (bool, String) {
        match &*self.trouble.lock().unwrap_or_else(|e| e.into_inner()) {
            Some(why) => (false, why.clone()),
            None => (true, self.place.clone()),
        }
    }
}

/// The standard library seeds its hash tables from the secure random source of the system, 128 bits for each
/// thread. A thread of its own gets fresh ones, and no further package is needed.
fn random_key() -> String {
    use std::hash::{BuildHasher, RandomState};
    let draw = || (0..4u8).map(|i| format!("{:016x}", RandomState::new().hash_one(i))).collect();
    std::thread::scope(|s| s.spawn(draw).join()).unwrap_or_else(|_| draw())
}

fn read_feed(path: &Path, offset: u64) -> ApiResult<(String, u64)> {
    let not_text = || {
        ApiError::invalid(format!("{} is not a plain text file.", path.display()))
            .hint("Export the prices as CSV. If your platform asks for an encoding, choose UTF-8 or ANSI, not Unicode.")
    };
    if !path.is_absolute() {
        return Err(ApiError::invalid("The live file needs its full path, starting at the top folder."));
    }
    let failed = |e: std::io::Error| {
        let e = match e.kind() {
            std::io::ErrorKind::NotFound => "it is not there".to_string(),
            std::io::ErrorKind::PermissionDenied => "you do not have permission".to_string(),
            _ => e.to_string(),
        };
        ApiError::unavailable(format!("{} cannot be read: {e}.", path.display()))
    };
    // Looked at before opening, because opening a pipe or a device can wait for ever.
    if !std::fs::metadata(path).map_err(failed)?.is_file() {
        return Err(ApiError::invalid(format!("{} is a folder or a device, not a file.", path.display())));
    }
    let mut file = File::open(path).map_err(failed)?;
    let len = file.metadata().map_err(failed)?.len();
    let start = if offset > len { 0 } else { offset };
    file.seek(SeekFrom::Start(start)).map_err(failed)?;
    let mut bytes = Vec::new();
    file.take(MAX_READ).read_to_end(&mut bytes).map_err(failed)?;
    if bytes.contains(&0) {
        return Err(not_text());
    }
    if let Err(e) = std::str::from_utf8(&bytes) {
        // The last character may still be on its way. Anything else is not text.
        if e.error_len().is_some() {
            return Err(not_text());
        }
        bytes.truncate(e.valid_up_to());
    }
    let next = start + bytes.len() as u64;
    // Exactly the bytes from `start` to `next`: a shorter text tells the application that the file began again.
    Ok((String::from_utf8(bytes).map_err(|_| not_text())?, next))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testkit::TempDir;
    use std::io::Write;

    #[test]
    fn every_key_is_new_and_full_length() {
        let keys: std::collections::HashSet<String> = (0..200).map(|_| random_key()).collect();
        assert!(keys.len() == 200 && keys.iter().all(|k| k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit())));
        let parts: std::collections::HashSet<&str> = keys.iter().flat_map(|k| [&k[..16], &k[16..32], &k[32..48], &k[48..]]).collect();
        assert_eq!(parts.len(), 800, "no part repeats");
    }

    #[test]
    fn follows_a_growing_file_and_starts_again_when_it_is_replaced() {
        let d = TempDir::new("feed");
        let p = d.path().join("live.csv");
        std::fs::write(&p, "\u{feff}a,1\n").unwrap();
        let (text, at) = read_feed(&p, 0).unwrap();
        assert_eq!((text.as_str(), at), ("\u{feff}a,1\n", 7));
        assert_eq!(read_feed(&p, at).unwrap(), (String::new(), 7));
        let mut f = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
        f.write_all(b"b,2\nc,\xc3").unwrap(); // half of an é
        let (text, at) = read_feed(&p, at).unwrap();
        assert_eq!((text.as_str(), at), ("b,2\nc,", 13));
        f.write_all(b"\xa9\n").unwrap();
        assert_eq!(read_feed(&p, at).unwrap(), ("é\n".into(), 16));
        std::fs::write(&p, "new\n").unwrap();
        assert_eq!(read_feed(&p, 16).unwrap(), ("new\n".into(), 4));
    }

    #[test]
    fn reads_at_most_4_mb_at_a_time() {
        let d = TempDir::new("bigfeed");
        let p = d.path().join("live.csv");
        std::fs::write(&p, "x".repeat((4 << 20) + 5)).unwrap();
        let (text, at) = read_feed(&p, 0).unwrap();
        assert_eq!((text.len(), at), (4 << 20, 4 << 20));
        assert_eq!(read_feed(&p, at).unwrap().0.len(), 5);
    }

    #[test]
    fn refuses_everything_that_is_not_a_plain_text_file() {
        let d = TempDir::new("badfeed");
        let say = |p: &Path| read_feed(p, 0).unwrap_err().to_string();
        assert!(say(d.path()).contains("not a file"));
        assert!(say(&d.path().join("missing")).contains("not there"));
        assert!(say(Path::new("live.csv")).contains("full path"));
        let p = d.path().join("utf16");
        std::fs::write(&p, "a,1\n".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>()).unwrap();
        assert!(say(&p).contains("UTF-8"));
        std::fs::write(&p, b"abc\xff\xfeabc").unwrap();
        assert!(say(&p).contains("not a plain text"));
        #[cfg(unix)]
        {
            assert!(say(Path::new("/dev/zero")).contains("device"));
            let pipe = d.path().join("pipe");
            assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
            assert!(say(&pipe).contains("not a file"));
        }
    }
}
