//! Runs another program with a time limit, an output limit and nothing left behind.
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// Set when the server is closing, so a waiting model does not hold it up.
pub static CLOSING: AtomicBool = AtomicBool::new(false);

#[derive(Debug, PartialEq)]
pub enum Failure {
    NotStarted(String),
    TimedOut,
    TooLong,
    Closing,
    /// It ended with an error, or was stopped by something else (no code).
    Exit(Option<i32>),
}

/// Runs `cmd` with `input` on standard input and returns what it wrote to standard output.
pub fn run(mut cmd: Command, input: &str, limit: Duration, max_out: usize) -> Result<Vec<u8>, Failure> {
    // Its own process group, so its children can be stopped with it.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let end = Instant::now() + limit;
    let mut child = cmd.spawn().map_err(|e| Failure::NotStarted(e.to_string()))?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = input.to_string();
        // A program that never reads must not block us, and one that stops reading early is not an error.
        std::thread::spawn(move || stdin.write_all(input.as_bytes()));
    }
    let too_long = Arc::new(AtomicBool::new(false));
    let out = child.stdout.take().map(|p| collect(p, max_out, Some(too_long.clone())));
    let err = child.stderr.take().map(|p| collect(p, 0, None));

    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) => {}
            Err(e) => {
                stop(&mut child);
                return Err(Failure::NotStarted(e.to_string()));
            }
        }
        let failed = if too_long.load(Ordering::Relaxed) {
            Some(Failure::TooLong)
        } else if CLOSING.load(Ordering::Relaxed) {
            Some(Failure::Closing)
        } else {
            (Instant::now() >= end).then_some(Failure::TimedOut)
        };
        if let Some(f) = failed {
            stop(&mut child);
            return Err(f);
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // A child left running in the background would keep the pipes open for ever.
    let text = out.map(|rx| match rx.recv_timeout(Duration::from_millis(500)) {
        Err(RecvTimeoutError::Timeout) => {
            stop(&mut child);
            rx.recv_timeout(Duration::from_millis(500)).unwrap_or_default()
        }
        r => r.unwrap_or_default(),
    });
    drop(err);
    // It may have left something running that does not hold the pipes.
    stop(&mut child);
    if too_long.load(Ordering::Relaxed) {
        return Err(Failure::TooLong);
    }
    if status.success() { Ok(text.unwrap_or_default()) } else { Err(Failure::Exit(status.code())) }
}

/// Reads everything, keeps the first `max` bytes and raises `too_long` when there was more.
fn collect(mut pipe: impl Read + Send + 'static, max: usize, too_long: Option<Arc<AtomicBool>>) -> Receiver<Vec<u8>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buf = [0; 8192];
        while let Ok(n) = pipe.read(&mut buf) {
            if n == 0 {
                break;
            }
            let room = (max - kept.len()).min(n);
            kept.extend_from_slice(&buf[..room]);
            if room < n && let Some(flag) = &too_long {
                flag.store(true, Ordering::Relaxed);
            }
        }
        let _ = tx.send(kept);
    });
    rx
}

/// Kills the program and everything it started.
fn stop(child: &mut Child) {
    let id = child.id();
    #[cfg(unix)]
    let _ = Command::new("/bin/sh").args(["-c", &format!("kill -KILL -{id}")]).stderr(Stdio::null()).status();
    #[cfg(windows)]
    let _ = Command::new("taskkill").args(["/T", "/F", "/PID", &id.to_string()]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str, input: &str, ms: u64, max: usize) -> Result<Vec<u8>, Failure> {
        let mut c = Command::new("/bin/sh");
        c.args(["-c", script]);
        run(c, input, Duration::from_millis(ms), max)
    }

    #[test]
    fn answers_come_back_and_errors_do_not() {
        assert_eq!(sh("cat", "hello", 2000, 100), Ok(b"hello".to_vec()));
        assert_eq!(sh("true", &"x".repeat(1 << 20), 2000, 100), Ok(vec![]), "a program that ignores its input");
        assert_eq!(sh("echo secret-detail >&2; exit 3", "", 2000, 100), Err(Failure::Exit(Some(3))));
        assert!(matches!(run(Command::new("/no/such/program"), "", Duration::from_secs(1), 9), Err(Failure::NotStarted(_))));
    }

    #[test]
    fn a_flood_is_cut_off() {
        let t = Instant::now();
        assert_eq!(sh("yes", "", 5000, 1000), Err(Failure::TooLong));
        assert_eq!(sh("head -c 1001 /dev/zero", "", 5000, 1000), Err(Failure::TooLong));
        assert_eq!(sh("yes >&2 & sleep 0.1; echo fine; kill $!", "", 5000, 1000), Ok(b"fine\n".to_vec()));
        assert!(t.elapsed() < Duration::from_secs(4));
    }

    fn running(command: &str) -> usize {
        std::thread::sleep(Duration::from_millis(100));
        let ps = Command::new("ps").args(["-eo", "stat,args"]).output().unwrap();
        String::from_utf8_lossy(&ps.stdout).lines().filter(|l| l.contains(command) && !l.contains("sh -c") && !l.starts_with('Z')).count()
    }

    #[test]
    fn nothing_stays_behind_after_a_normal_end() {
        let sleep = format!("sleep {}", 300_000 + std::process::id());
        assert_eq!(sh(&format!("{sleep} >/dev/null 2>&1 </dev/null & echo done"), "", 5000, 1000), Ok(b"done\n".to_vec()));
        assert_eq!(running(&sleep), 0);
    }

    #[test]
    fn a_slow_program_is_stopped_together_with_its_children() {
        let mark = format!("{}", 100_000 + std::process::id());
        let t = Instant::now();
        assert_eq!(sh(&format!("sleep {mark} & sleep {mark}; echo late"), "", 300, 1000), Err(Failure::TimedOut));
        assert!(t.elapsed() < Duration::from_secs(2));
        assert_eq!(running(&format!("sleep {mark}")), 0);
    }

    #[test]
    fn a_child_left_behind_does_not_hold_the_answer() {
        let t = Instant::now();
        assert_eq!(sh("sleep 30 & echo done", "", 5000, 1000), Ok(b"done\n".to_vec()));
        assert!(t.elapsed() < Duration::from_secs(3));
    }
}
