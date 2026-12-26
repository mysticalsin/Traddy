//! Traddy on your own computer. One program: the local server, a command line, and tools for agents.
mod assets;
mod client;
mod data_dir;
mod doctor;
mod host;
mod http;
mod limit;
mod mcp;
mod programs;
mod run;
mod schema;
mod services;
mod store;
#[cfg(test)]
mod testkit;
mod tools;

use assets::Assets;
use data_dir::DataDir;
use host::Host;
use limit::Limiter;
use serde_json::{Value, json};
use std::io::{IsTerminal, Read, Write};
use std::process::{Command, ExitCode, Stdio};
use std::sync::Arc;
use std::time::Duration;
use traddy_domain::{ApiError, ApiResult, BenchResult, StageLatency};

const HELP: &str = "\
Traddy, a paper-trading research workstation. It never sends a real order.

Usage: traddy [command] [options]

Commands
  serve                  Start Traddy and keep it running (this is the default)
  call <method> [json]   Run one method and print the answer, for example:
                           traddy call system.status
                           traddy call data.quality '{\"id\":\"...\"}'
                         Use - instead of the json to read it from standard input
  mcp                    Offer ten tools to an agent over standard input and output
  doctor                 Check this installation and say what is wrong
  bench                  Measure the engine's speed on this computer

Options
  --data DIR    Where the data is kept. Also set by TRADDY_DATA
  --port N      Port of the local server. 4870 when left out
  --open        Open Traddy in the browser
  --help        Show this text
  --version     Show the version

Traddy listens on this computer only. Close it with Ctrl-C.
";

struct Args {
    words: Vec<String>,
    data: Option<std::path::PathBuf>,
    port: u16,
    open: bool,
}

fn read_args(mut given: impl Iterator<Item = std::ffi::OsString>) -> ApiResult<Args> {
    let wrong = |m: String| ApiError::invalid(m).hint("See traddy --help.");
    let mut a = Args { words: Vec::new(), data: None, port: 4870, open: false };
    while let Some(raw) = given.next() {
        let word = raw.to_string_lossy().into_owned();
        let (name, inline) = match word.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n.to_string(), Some(v.to_string())),
            _ => (word.clone(), None),
        };
        let mut value = || inline.clone().map(Into::into).or_else(|| given.next()).ok_or_else(|| wrong(format!("{name} needs a value.")));
        match name.as_str() {
            "--data" => a.data = Some(value()?.into()),
            "--port" => {
                let v = value()?;
                a.port = v.to_str().and_then(|v| v.parse().ok()).ok_or_else(|| wrong("--port needs a number from 0 to 65535.".into()))?;
            }
            "--open" => a.open = true,
            "-h" | "--help" | "help" => a.words = vec!["help".into()],
            "-V" | "--version" | "version" => a.words = vec!["version".into()],
            _ if word.starts_with('-') && word != "-" => return Err(wrong(format!("There is no option {word}."))),
            _ => a.words.push(word),
        }
        if matches!(a.words.first().map(String::as_str), Some("help" | "version")) {
            break;
        }
    }
    Ok(a)
}

fn main() -> ExitCode {
    // One line for whoever reads the terminal. The answer to the request already says what happened.
    std::panic::set_hook(Box::new(|info| {
        let what = info.payload().downcast_ref::<&str>().map(ToString::to_string).or_else(|| info.payload().downcast_ref::<String>().cloned());
        let place = info.location().map_or(String::new(), |l| format!(" at {}:{}", l.file(), l.line()));
        host::log(&format!("a part of the engine failed{place}: {}", what.unwrap_or_default()));
    }));
    match read_args(std::env::args_os().skip(1)).and_then(start) {
        Ok(code) => code,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "{e}");
            ExitCode::FAILURE
        }
    }
}

fn start(a: Args) -> ApiResult<ExitCode> {
    let words: Vec<&str> = a.words.iter().map(String::as_str).collect();
    let dir = || DataDir::choose(a.data.clone());
    match words.as_slice() {
        [] | ["serve"] => serve(&dir()?, a.port, a.open)?,
        ["mcp"] => {
            // The agent closing its side is the normal end.
            let _ = mcp::serve(dir()?, std::io::stdin().lock(), std::io::stdout().lock());
        }
        ["call", method] => call(&dir()?, method, "{}")?,
        ["call", method, "-"] => {
            let mut params = String::new();
            std::io::stdin().read_to_string(&mut params).map_err(|e| ApiError::invalid(format!("Standard input could not be read: {e}.")))?;
            call(&dir()?, method, &params)?;
        }
        ["call", method, params] => call(&dir()?, method, params)?,
        ["doctor"] => return doctor::run(&dir()?, a.port),
        ["bench"] => bench()?,
        ["help"] => say(HELP),
        ["version"] => say(&format!("traddy {}\n", env!("CARGO_PKG_VERSION"))),
        _ => return Err(ApiError::invalid(format!("Traddy does not understand \"{}\".", words.join(" "))).hint("See traddy --help.")),
    }
    Ok(ExitCode::SUCCESS)
}

/// Prints without failing when the reader, such as `head`, has already left.
fn say(text: &str) {
    let _ = std::io::stdout().write_all(text.as_bytes());
}

fn serve(dir: &DataDir, port: u16, open: bool) -> ApiResult<()> {
    let _lock = match dir.lock(Duration::from_secs(5)) {
        Ok(l) => l,
        Err(e) => {
            let Some(port) = client::find(dir) else { return Err(e) };
            let url = format!("http://127.0.0.1:{port}");
            say(&format!("Traddy is already running at {url}\n"));
            if open {
                open_browser(&url);
            }
            return Ok(());
        }
    };
    let listener = http::listen(port)?;
    let port = listener.local_addr().map_or(port, |a| a.port());
    let host = Arc::new(Host::on(dir, Some(port), true)?);
    let assets = Assets::choose();
    let url = format!("http://127.0.0.1:{port}");
    say(&format!("Traddy is running at {url}\nYour data is in {}\nClose it with Ctrl-C.\n", dir.path().display()));
    if !assets.present() {
        host::log("the interface is not built into this program. The page explains how to build it.");
    }
    if open {
        open_browser(&url);
    }
    let web = http::Web { host, assets, port, alerts: Limiter::per_minute(60), tools: Limiter::per_minute(120) };
    http::serve(listener, web, dir)
}

fn open_browser(url: &str) {
    let mut c = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(windows) {
        let mut c = Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        Command::new("xdg-open")
    };
    if c.arg(url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_err() {
        say(&format!("Open {url} in your browser.\n"));
    }
}

fn call(dir: &DataDir, method: &str, params: &str) -> ApiResult<()> {
    let params: Value = if params.trim().is_empty() { json!({}) } else {
        serde_json::from_str(params).map_err(|e| ApiError::invalid(format!("The parameters are not valid JSON: {e}.")).hint("Put them in single quotes, for example '{\"id\":\"...\"}'."))?
    };
    let request = json!({ "method": method, "params": params }).to_string();
    let answer = match client::find(dir) {
        Some(port) => client::post(port, "/api/rpc", &request)?,
        None => {
            let _lock = dir.lock(Duration::from_secs(5))?;
            let host = Host::on(dir, None, false)?;
            let answer = host.reply(&request);
            host.close();
            answer
        }
    };
    let result = client::open(&answer)?;
    let text = if std::io::stdout().is_terminal() { serde_json::to_string_pretty(&result).unwrap_or_default() } else { result.to_string() };
    say(&format!("{text}\n"));
    Ok(())
}

/// Runs on a store in memory, so the trader's data is neither needed nor touched.
fn bench() -> ApiResult<()> {
    let programs = Arc::new(programs::Programs::in_dirs(Vec::new()));
    let start = std::time::Instant::now();
    let services = programs.clone();
    let host = Host::new(
        Box::new(move |ctx| {
            let services = services::Services { programs: services.clone(), port: None, start, place: String::new(), trouble: store::Trouble::default() };
            traddy_app::App::open(Box::<traddy_app::MemStore>::default(), Box::new(services), ctx)
        }),
        programs,
    )?;
    let ask = |method: &str, params: Value| client::open(&host.reply(&json!({ "method": method, "params": params }).to_string()));
    let mut best: Option<BenchResult> = None;
    for _ in 0..3 {
        let r: BenchResult = serde_json::from_value(ask("system.bench", json!({ "units": 4 }))?).map_err(|e| ApiError::internal(format!("The result could not be read: {e}.")))?;
        if best.as_ref().is_none_or(|b| r.elapsed_ms < b.elapsed_ms) {
            best = Some(r);
        }
    }
    let Some(b) = best else { return Ok(()) };
    let ms = b.elapsed_ms.unwrap_or(0.0);
    say(&format!("{}\n{}\n\nFastest of 3 runs: {} bars in {ms:.1} ms, {:.0} bars per second.\n", b.label, b.note, b.bars, f64::from(b.bars) / (ms / 1e3).max(1e-9)));
    let stages: Vec<StageLatency> = serde_json::from_value(ask("system.latency", json!({}))?).unwrap_or_default();
    if !stages.is_empty() {
        say("\nMicroseconds per step      half under   95% under   99% under\n");
        for s in stages {
            say(&format!("{:<24}{:>13.1}{:>12.1}{:>12.1}\n", s.stage, s.p50_us, s.p95_us, s.p99_us));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(words: &[&str]) -> ApiResult<Args> {
        read_args(words.iter().map(|w| (*w).into()))
    }

    #[test]
    fn arguments_are_understood_in_any_order_and_mistakes_named() {
        let a = read(&["--port", "0", "serve", "--data=/x y", "--open"]).unwrap();
        assert_eq!((a.words.as_slice(), a.port, a.open, a.data), (&["serve".to_string()][..], 0, true, Some("/x y".into())));
        assert_eq!(read(&[]).unwrap().port, 4870);
        assert_eq!(read(&["call", "data.list", "--help", "--nonsense"]).unwrap().words, ["help"]);
        for (words, part) in [(&["--port"][..], "needs a value"), (&["--port", "70000"], "number"), (&["--prot", "1"], "--prot")] {
            assert!(read(words).err().unwrap().to_string().contains(part));
        }
        assert!(start(read(&["dance"]).unwrap()).unwrap_err().message.contains("dance"));
    }
}
