//! Command-line models on this computer: finding them, and asking one a question.
use crate::run::{Failure, run};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use traddy_domain::{Provider, ProviderStatus};

const VERSION_LIMIT: Duration = Duration::from_secs(3);
const ANSWER_LIMIT: Duration = Duration::from_secs(90);
const MAX_ANSWER: usize = 64 * 1024;
/// How long a search is trusted. Finding programs starts each of them once.
const FRESH: Duration = Duration::from_secs(60);

struct Known {
    id: &'static str,
    name: &'static str,
    local: bool,
    /// Switches that make it answer once, from standard input, without tools, plug-ins or saved settings.
    args: &'static [&'static str],
}

const KNOWN: [Known; 4] = [
    Known {
        id: "claude",
        name: "Claude Code",
        local: false,
        args: &[
            "-p", "--output-format", "text", "--tools", "", "--strict-mcp-config", "--disable-slash-commands",
            "--setting-sources", "", "--no-session-persistence",
        ],
    },
    Known {
        id: "codex",
        name: "Codex",
        local: false,
        args: &[
            "exec", "--sandbox", "read-only", "--skip-git-repo-check", "--color", "never",
            "-c", "features.shell_tool=false", "-c", "web_search=\"disabled\"", "-",
        ],
    },
    // It has no switch that removes every tool. Asked this way it refuses all that would need a person's consent,
    // and it starts in an empty folder.
    Known { id: "gemini", name: "Gemini", local: false, args: &["--output-format", "text", "--approval-mode", "default", "--extensions", "none"] },
    Known { id: "ollama", name: "Ollama", local: true, args: &["run"] },
];

pub struct Programs {
    dirs: Vec<PathBuf>,
    found: Mutex<Option<(Instant, Vec<Provider>)>>,
}

impl Programs {
    /// Everything on PATH, then the places installers use that a program started from a desktop does not see.
    pub fn on_this_computer() -> Programs {
        let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        if let Some(home) = home() {
            dirs.extend([".local/bin", ".claude/local", ".npm-global/bin", ".bun/bin", ".volta/bin", ".cargo/bin", "bin"].map(|d| home.join(d)));
            if let Ok(versions) = std::fs::read_dir(home.join(".nvm/versions/node")) {
                dirs.extend(versions.flatten().map(|v| v.path().join("bin")));
            }
            if cfg!(windows) {
                dirs.extend(["AppData/Roaming/npm", "AppData/Local/Programs/Ollama"].map(|d| home.join(d)));
            }
        }
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/snap/bin", "/Applications/Ollama.app/Contents/Resources"].map(PathBuf::from));
        Programs::in_dirs(dirs)
    }

    pub fn in_dirs(dirs: Vec<PathBuf>) -> Programs {
        let mut seen = std::collections::HashSet::new();
        // A relative entry would run whatever happens to lie in the current folder.
        Programs { dirs: dirs.into_iter().filter(|d| d.is_absolute() && seen.insert(d.clone())).collect(), found: Mutex::new(None) }
    }

    /// What is installed. Slow the first time, because every program is started to see whether it answers.
    pub fn list(&self) -> Vec<Provider> {
        let mut found = self.found.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, list)) = &*found
            && at.elapsed() < FRESH
        {
            return list.clone();
        }
        let list: Vec<Provider> = std::thread::scope(|s| {
            let work: Vec<_> = KNOWN.iter().map(|k| s.spawn(|| self.look(k))).collect();
            work.into_iter().filter_map(|w| w.join().ok()).collect()
        });
        *found = Some((Instant::now(), list.clone()));
        list
    }

    fn look(&self, k: &Known) -> Provider {
        let mut p = Provider {
            id: k.id.into(),
            name: k.name.into(),
            status: ProviderStatus::NotFound,
            path: None,
            version: None,
            local: k.local,
            enabled: false,
            calls: 0,
            failures: 0,
            p50_ms: None,
            p95_ms: None,
            note: format!("{} was not found on this computer.", k.name),
        };
        let Some(path) = self.find(k.id) else { return p };
        p.path = Some(path.display().to_string());
        let mut cmd = self.command(&path);
        cmd.arg("--version");
        let answer = run(cmd, "", VERSION_LIMIT, 4096);
        p.version = answer.as_deref().ok().and_then(version_in);
        (p.status, p.note) = match (&answer, &p.version) {
            (_, Some(_)) if k.local => (ProviderStatus::Ready, "Runs on this computer, unless its own settings send it elsewhere.".into()),
            (_, Some(_)) => (ProviderStatus::Ready, "Found and answering. Questions go to its maker's service through your own account.".into()),
            (Err(Failure::TimedOut), _) => (ProviderStatus::Broken, "It did not answer within 3 seconds.".into()),
            (Err(f), _) => (ProviderStatus::Broken, format!("{} Run {} in a terminal to see why.", self.sentence(k, f), k.id)),
            (Ok(_), None) => (ProviderStatus::Broken, format!("It did not say which version it is. Run {} --version in a terminal to see why.", k.id)),
        };
        p
    }

    fn find(&self, id: &str) -> Option<PathBuf> {
        let names: &[&str] = if cfg!(windows) { &[".exe", ".cmd"] } else { &[""] };
        self.dirs.iter().flat_map(|d| names.iter().map(move |ext| d.join(format!("{id}{ext}")))).find(|p| runnable(p))
    }

    /// Sends `prompt` to one program and returns its answer, or why there is none, in a sentence.
    pub fn ask(&self, id: &str, prompt: &str) -> Result<String, String> {
        self.ask_within(id, prompt, ANSWER_LIMIT)
    }

    fn ask_within(&self, id: &str, prompt: &str, limit: Duration) -> Result<String, String> {
        let k = KNOWN.iter().find(|k| k.id == id).ok_or_else(|| format!("Traddy does not know a model called \"{id}\"."))?;
        let path = self.find(k.id).ok_or_else(|| format!("{} was not found on this computer.", k.name))?;
        let room = EmptyRoom::new().map_err(|e| format!("An empty folder to run {} in could not be made: {e}.", k.name))?;
        let mut cmd = self.command(&path);
        cmd.current_dir(&room.0).args(k.args);
        if k.id == "ollama" {
            cmd.arg(self.first_local_model(&path)?);
        }
        let out = run(cmd, prompt, limit, MAX_ANSWER).map_err(|f| self.sentence(k, &f))?;
        let text = plain(&out);
        if text.is_empty() { Err(format!("{} gave an empty answer.", k.name)) } else { Ok(text) }
    }

    fn first_local_model(&self, path: &Path) -> Result<String, String> {
        let mut cmd = self.command(path);
        cmd.arg("list");
        let out = run(cmd, "", Duration::from_secs(10), MAX_ANSWER).map_err(|_| "Ollama is installed but not running. Start it, then try again.")?;
        plain(&out)
            .lines()
            .skip(1)
            .find_map(|l| l.split_whitespace().next().filter(|m| !m.starts_with('-')).map(str::to_string))
            .ok_or_else(|| "Ollama has no model yet. Download one with \"ollama pull\" and its name, then try again.".into())
    }

    fn sentence(&self, k: &Known, f: &Failure) -> String {
        match f {
            Failure::NotStarted(e) => format!("{} could not be started: {e}.", k.name),
            Failure::TimedOut => format!("{} did not answer in time and was stopped.", k.name),
            Failure::TooLong => format!("{} wrote far more than an answer needs and was stopped.", k.name),
            Failure::Closing => "Traddy was closed before the answer came.".into(),
            // What the program printed may hold account details, so it is not repeated here.
            Failure::Exit(Some(c)) => format!("{} stopped with error {c}. It may need you to sign in: run {} once in a terminal.", k.name, k.id),
            Failure::Exit(None) => format!("{} was stopped before it answered.", k.name),
        }
    }

    /// A command that sees only what it needs to start and to find its own sign-in: no keys or other settings
    /// from the trader's shell.
    fn command(&self, path: &Path) -> Command {
        let mut c = Command::new(path);
        c.env_clear();
        for name in [
            "HOME", "USER", "LOGNAME", "LANG", "TMPDIR", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR",
            "CLAUDE_CONFIG_DIR", "CODEX_HOME", "OLLAMA_HOST", "OLLAMA_MODELS",
            "HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "https_proxy", "http_proxy", "no_proxy", "NODE_EXTRA_CA_CERTS", "SSL_CERT_FILE",
            // Windows programs do not start without these.
            "SYSTEMROOT", "COMSPEC", "PATHEXT", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP",
        ] {
            if let Some(v) = std::env::var_os(name) {
                c.env(name, v);
            }
        }
        // Many of these are scripts that look for their interpreter on PATH.
        let path_list: OsString = std::env::join_paths(&self.dirs).unwrap_or_default();
        c.env("PATH", path_list).env("TERM", "dumb").env("NO_COLOR", "1");
        c
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).filter(|h| !h.is_empty()).map(PathBuf::from)
}

fn runnable(p: &Path) -> bool {
    let Ok(m) = std::fs::metadata(p) else { return false };
    #[cfg(unix)]
    let allowed = std::os::unix::fs::PermissionsExt::mode(&m.permissions()) & 0o111 != 0;
    #[cfg(not(unix))]
    let allowed = true;
    m.is_file() && allowed
}

/// The line that holds something like `1.2`, shortened.
fn version_in(out: &[u8]) -> Option<String> {
    let text = plain(out);
    let numbered = |l: &&str| {
        l.split(|c: char| !c.is_ascii_digit() && c != '.').any(|w| w.split('.').filter(|n| !n.is_empty()).count() >= 2)
    };
    text.lines().find(numbered).map(|l| l.trim().chars().take(60).collect())
}

/// Readable text only: no colour codes, no control characters.
fn plain(out: &[u8]) -> String {
    let text = String::from_utf8_lossy(out);
    let mut clean = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.next_if_eq(&'[').is_some() {
                while chars.next().is_some_and(|c| !('@'..='~').contains(&c)) {}
            }
        } else if c == '\n' || c == '\t' || !c.is_control() {
            clean.push(c);
        }
    }
    clean.trim().to_string()
}

/// A new empty folder that is removed again.
struct EmptyRoom(PathBuf);

impl EmptyRoom {
    fn new() -> std::io::Result<EmptyRoom> {
        static N: AtomicU32 = AtomicU32::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        let dir = std::env::temp_dir().join(format!("traddy-ask-{}-{}-{nanos}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        // Not recursive: a folder somebody else put there first is an error.
        b.create(&dir)?;
        Ok(EmptyRoom(dir))
    }
}

impl Drop for EmptyRoom {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::testkit::{TempDir, script};

    fn with(dir: &TempDir) -> Programs {
        Programs::in_dirs(vec![dir.path().to_path_buf(), "/usr/bin".into(), "/bin".into()])
    }

    #[test]
    fn missing_slow_broken_and_garbage_programs_are_told_apart() {
        let d = TempDir::new("programs");
        script(d.path(), "claude", "echo '\u{1b}[1m9.8.7 (stand-in)\u{1b}[0m'");
        script(d.path(), "codex", "sleep 60");
        script(d.path(), "gemini", "head -c 300 /dev/urandom | tr -d '0-9.'; echo");
        let t = Instant::now();
        let list = with(&d).list();
        assert!(t.elapsed() < Duration::from_secs(5), "one slow program must not add up with others");
        let get = |id: &str| list.iter().find(|p| p.id == id).unwrap();
        assert_eq!((get("claude").status, get("claude").version.as_deref()), (ProviderStatus::Ready, Some("9.8.7 (stand-in)")));
        assert_eq!(get("codex").status, ProviderStatus::Broken);
        assert!(get("codex").note.contains("3 seconds"));
        assert_eq!((get("gemini").status, &get("gemini").version), (ProviderStatus::Broken, &None));
        assert_eq!((get("ollama").status, &get("ollama").path), (ProviderStatus::NotFound, &None));
        assert!(list.iter().all(|p| !p.enabled));
    }

    #[test]
    fn a_file_that_cannot_run_and_a_flood_are_not_ready() {
        let d = TempDir::new("programs2");
        std::fs::write(d.path().join("claude"), "#!/bin/sh\necho 1.2.3").unwrap();
        script(d.path(), "codex", "yes 1.2.3");
        script(d.path(), "gemini", "echo 1.2.3; exit 1");
        let list = with(&d).list();
        assert_eq!(list.iter().map(|p| p.status).collect::<Vec<_>>(), [ProviderStatus::NotFound, ProviderStatus::Broken, ProviderStatus::Broken, ProviderStatus::NotFound]);
    }

    #[test]
    fn asking_uses_an_empty_folder_a_bare_environment_and_no_tools() {
        let d = TempDir::new("ask");
        script(d.path(), "claude", "cat; echo; ls -A | wc -l; pwd; env | cut -d= -f1 | sort | tr '\\n' ' '; echo; for a; do echo \"[$a]\"; done");
        let out = with(&d).ask("claude", "the question").unwrap();
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!((lines[0], lines[1].trim()), ("the question", "0"), "{out}");
        assert!(!Path::new(lines[2]).exists(), "the folder is removed afterwards");
        assert!(!lines[3].contains("CARGO") && lines[3].contains("PATH"), "{}", lines[3]);
        assert!(out.contains("[--tools]\n[]\n"), "{out}");
    }

    #[test]
    fn every_way_to_fail_is_a_sentence_without_the_programs_own_words() {
        let d = TempDir::new("askfail");
        script(d.path(), "claude", "echo 'someone@example.com is signed out' >&2; exit 1");
        script(d.path(), "codex", "sleep 60 & sleep 60");
        script(d.path(), "gemini", "yes long");
        let p = with(&d);
        let e = p.ask("claude", "q").unwrap_err();
        assert!(e.contains("sign in") && !e.contains('@'), "{e}");
        assert!(p.ask_within("codex", "q", Duration::from_millis(300)).unwrap_err().contains("in time"));
        assert!(p.ask("gemini", "q").unwrap_err().contains("far more"));
        assert!(p.ask("ollama", "q").unwrap_err().contains("not found"));
        assert!(p.ask("sh", "q").unwrap_err().contains("does not know"));
        script(d.path(), "gemini", "printf '  \\033[0m \\n'");
        assert!(p.ask("gemini", "q").unwrap_err().contains("empty"));
    }

    #[test]
    fn a_local_model_is_picked_from_what_is_installed() {
        let d = TempDir::new("local");
        script(d.path(), "ollama", "if [ \"$1\" = list ]; then echo 'NAME ID SIZE'; echo 'small:latest abc 1GB'; else echo \"$@\"; cat; fi");
        assert_eq!(with(&d).ask("ollama", "hi").unwrap(), "run small:latest\nhi");
        script(d.path(), "ollama", "echo 'NAME ID SIZE'");
        assert!(with(&d).ask("ollama", "hi").unwrap_err().contains("no model yet"));
    }
}
