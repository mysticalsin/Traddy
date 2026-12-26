//! What the local server lets in, and what it does when things go wrong.
#![cfg(unix)]
mod common;
use common::*;
use serde_json::{Value, json};

#[test]
fn only_its_own_pages_get_an_answer() {
    let d = TempDir::new();
    let s = Server::start(&d.0);
    let own = format!("127.0.0.1:{}", s.port);
    let body = b"{\"method\":\"data.list\"}";
    let good: [(&str, &str); 3] = [("host", &own), ("x-traddy", "1"), ("content-type", "application/json")];
    let try_with = |change: &str, value: &str| {
        let mut h: Vec<(&str, &str)> = good.iter().copied().filter(|(k, _)| *k != change).collect();
        if !value.is_empty() {
            h.push((change, value));
        }
        let (status, head, body) = s.send("POST", "/api/rpc", &h, body);
        assert!(!head.contains("access-control"), "no website is ever given permission");
        assert!(head.contains("content-security-policy") && head.contains("nosniff") && head.contains("cache-control: no-store"), "{head}");
        if status != 200 {
            assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["ok"], false, "{body}");
        }
        status
    };
    let port = s.port;
    assert_eq!(try_with("none", ""), 200);
    assert_eq!(try_with("content-type", "Application/JSON; charset=utf-8"), 200);
    for host in [format!("localhost:{port}"), format!("[::1]:{port}"), format!("LOCALHOST:{port}")] {
        assert_eq!(try_with("host", &host), 200, "{host}");
    }
    for host in ["evil.example".into(), format!("evil.example:{port}"), "127.0.0.1".into(), "127.0.0.1:1".into(), format!("127.0.0.1.evil.example:{port}"), format!("localhost:{port}@evil.example")] {
        assert_eq!(try_with("host", &host), 403, "{host}");
    }
    for origin in [format!("http://127.0.0.1:{port}"), format!("http://localhost:{port}"), "http://localhost:5173".into()] {
        assert_eq!(try_with("origin", &origin), 200, "{origin}");
    }
    for origin in ["https://evil.example", "null", "http://localhost.evil.example", "https://127.0.0.1", "file://"] {
        assert_eq!(try_with("origin", origin), 403, "{origin}");
    }
    assert_eq!(try_with("x-traddy", ""), 403);
    assert_eq!(try_with("x-traddy", "0"), 403);
    for kind in ["", "text/plain", "application/x-www-form-urlencoded", "multipart/form-data; boundary=application/json"] {
        assert_eq!(try_with("content-type", kind), 415, "{kind}");
    }
    // What a browser asks before sending our header from another site gets no permission.
    let ask = [("host", own.as_str()), ("origin", "http://localhost:3000"), ("access-control-request-method", "POST"), ("access-control-request-headers", "x-traddy")];
    let (status, head, _) = s.send("OPTIONS", "/api/rpc", &ask, b"");
    assert!(status >= 400 && !head.contains("access-control-allow"), "{head}");
    // A tunnel that passes on our own name still says that it is one.
    for name in ["x-forwarded-for", "x-forwarded-host", "forwarded"] {
        assert_eq!(try_with(name, "203.0.113.7"), 403, "{name}");
    }
    // Reading pages is protected against rebinding too.
    for path in ["/", "/api/health"] {
        assert_eq!(s.send("GET", path, &[("host", "evil.example")], b"").0, 403);
    }
    assert_eq!(s.send("POST", "/api/tool", &[("host", &own)], b"{}").0, 403);
}

#[test]
fn listens_on_this_computer_only() {
    let d = TempDir::new();
    let s = Server::start(&d.0);
    let hex = format!(":{:04X}", s.port);
    let table = std::fs::read_to_string("/proc/net/tcp").unwrap_or_default();
    let mine: Vec<&str> = table.lines().filter_map(|l| l.split_whitespace().nth(1)).filter(|a| a.ends_with(&hex)).collect();
    assert!(mine.iter().all(|a| a.starts_with("0100007F")), "{mine:?}");
    assert!(std::net::TcpStream::connect(("127.0.0.2", s.port)).is_err());
}

#[test]
fn health_pages_and_sizes() {
    let d = TempDir::new();
    let ui = d.0.join("ui");
    std::fs::create_dir_all(ui.join("assets")).unwrap();
    std::fs::write(ui.join("index.html"), "<title>page</title>").unwrap();
    std::fs::write(ui.join("assets/a-1.wasm"), "wasm").unwrap();
    let mut c = traddy(&d.0);
    c.env("TRADDY_UI_DIR", &ui);
    let s = Server::with(c);
    let (status, _, body) = s.get("/api/health");
    let program = std::path::Path::new(env!("CARGO_BIN_EXE_traddy")).canonicalize().unwrap();
    assert_eq!(
        (status, serde_json::from_str::<Value>(&body).unwrap()),
        (200, json!({ "name": "traddy", "version": env!("CARGO_PKG_VERSION"), "program": program.to_str().unwrap() }))
    );
    let (status, head, body) = s.get("/?x=1");
    assert_eq!((status, body.as_str()), (200, "<title>page</title>"));
    assert!(head.contains("cache-control: no-store") && head.contains("'wasm-unsafe-eval'") && head.contains("worker-src 'self'"), "{head}");
    assert!(!head.contains("'unsafe-eval'") && !head.contains("script-src 'self' 'unsafe-inline'"));
    let (_, head, _) = s.get("/assets/a-1.wasm");
    assert!(head.contains("immutable") && head.contains("content-type: application/wasm"), "{head}");
    assert_eq!(s.get("/../traddy.db").0, 404);
    assert_eq!(s.get("/%2e%2e/traddy.db").0, 404);
    for (path, code) in [("/api/nothing", 404), ("/api/rpc", 405), ("/nothing", 404), ("/api/alerts/x", 405)] {
        let (status, head, _) = s.get(path);
        assert!(status == code && head.contains("cache-control: no-store"), "{path}: {head}");
    }

    let own = format!("127.0.0.1:{}", s.port);
    let big = [("host", own.as_str()), ("x-traddy", "1"), ("content-type", "application/json")];
    let mut body = b"{\"method\":\"data.preview\",\"params\":{\"file_name\":\"a.csv\",\"content\":\"".to_vec();
    body.resize((320 << 20) + 1, b'x');
    assert_eq!(s.send("POST", "/api/rpc", &big, &body).0, 413);
    // As large as a backup with twenty screenshots of 5 MB.
    let almost = json!({ "method": "no.such", "params": { "x": "y".repeat(140 << 20) } }).to_string();
    assert_eq!(s.send("POST", "/api/rpc", &big, almost.as_bytes()).0, 200);
    assert_eq!(s.send("POST", "/api/rpc", &big, b"\xff\xfe").0, 400);
}

#[test]
fn without_an_interface_the_page_says_how_to_build_it() {
    let d = TempDir::new();
    let mut c = traddy(&d.0);
    c.env("TRADDY_UI_DIR", d.0.join("nothing"));
    let s = Server::with(c);
    let (status, _, body) = s.get("/");
    assert!(status == 503 && body.contains("scripts/start.sh"), "{body}");
}

#[test]
fn alerts_never_say_whether_the_secret_was_right_and_are_limited() {
    let d = TempDir::new();
    let s = Server::start(&d.0);
    let secret = s.ok("forward.rotate_secret", json!({}))["endpoint"].as_str().unwrap().to_string();
    assert!(secret.starts_with(&format!("http://127.0.0.1:{}/api/alerts/", s.port)), "{secret}");
    let path = secret.split_once("/api/").map(|(_, p)| format!("/api/{p}")).unwrap();
    // A tunnel passes on its own host name and no extra header.
    let outside = [("host", "tunnel.example"), ("content-type", "text/plain")];
    let right = s.send("POST", &path, &outside, b"not even json");
    let wrong = s.send("POST", "/api/alerts/wrong", &outside, b"not even json");
    assert_eq!((right.0, &right.2), (202, &wrong.2));
    assert_eq!(wrong.0, 202);
    assert_eq!(s.send("POST", &path, &outside, &[b'x'; (32 << 10) + 1]).0, 413);
    let mut from_page = outside.to_vec();
    from_page.push(("origin", "https://evil.example"));
    assert_eq!(s.send("POST", &path, &from_page, b"x").0, 403);
    // The tunnel opens nothing else.
    assert_eq!(s.send("POST", "/api/rpc", &[("host", "tunnel.example"), ("x-traddy", "1"), ("content-type", "application/json")], b"{}").0, 403);
    std::thread::sleep(std::time::Duration::from_millis(500));
    let report = s.ok("forward.report", json!({}));
    assert_eq!(report["malformed"], 1, "{report}");
    let codes: Vec<u16> = (0..60).map(|_| s.send("POST", "/api/alerts/wrong", &outside, b"{}").0).collect();
    assert_eq!((codes.iter().filter(|c| **c == 202).count(), codes.last()), (58, Some(&429)));
}

#[test]
fn an_alert_that_never_ends_is_hung_up_on() {
    use std::io::{Read, Write};
    let d = TempDir::new();
    let s = Server::start(&d.0);
    let mut c = std::net::TcpStream::connect(("127.0.0.1", s.port)).unwrap();
    c.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
    // Through the tunnel, with a proxy's header: the path for alerts stays open.
    write!(c, "POST /api/alerts/wrong HTTP/1.1\r\nhost: tunnel.example\r\nx-forwarded-for: 203.0.113.7\r\ncontent-length: 100\r\n\r\n{{").unwrap();
    let mut answer = String::new();
    let end = c.read_to_string(&mut answer);
    assert!(end.is_ok() && answer.starts_with("HTTP/1.1 408"), "{end:?} {answer}");
}

#[test]
fn stops_cleanly_and_keeps_everything() {
    for signal in ["TERM", "INT", "HUP"] {
        let d = TempDir::new();
        let mut s = Server::start(&d.0);
        s.ok("news.calendar", json!({}));
        let before = s.ok("system.verify_audit", json!({}));
        assert!(d.0.join("server.json").exists());
        // A connection left open must not hold it up.
        let _idle = std::net::TcpStream::connect(("127.0.0.1", s.port)).unwrap();
        let t = std::time::Instant::now();
        assert!(s.signal(signal).success());
        assert!(t.elapsed() < std::time::Duration::from_secs(7), "{:?}", t.elapsed());
        assert!(!d.0.join("server.json").exists());
        assert!(!d.0.join("traddy.db-wal").exists(), "the data file is closed properly");
        let after = run(&d.0, &["call", "system.verify_audit"]);
        assert_eq!(serde_json::from_slice::<Value>(&after.stdout).unwrap(), before);
    }
}

#[test]
fn a_second_start_finds_the_first_and_commands_go_through_it() {
    let d = TempDir::new();
    let mut s = Server::start(&d.0);
    let second = run(&d.0, &["serve", "--port", "0"]);
    assert!(second.status.success());
    assert_eq!(String::from_utf8(second.stdout).unwrap(), format!("Traddy is already running at http://127.0.0.1:{}\n", s.port));
    let list = run(&d.0, &["call", "instruments.list"]);
    assert_eq!(serde_json::from_slice::<Value>(&list.stdout).unwrap(), s.ok("instruments.list", json!({})));
    // Killed without a chance to tidy up: the note it left behind fools nobody.
    s.signal("KILL");
    assert!(d.0.join("server.json").exists());
    assert_eq!(run(&d.0, &["call", "instruments.list"]).stdout, list.stdout);
    let _again = Server::start(&d.0);
}

#[test]
fn the_command_line_explains_itself() {
    let d = TempDir::new();
    let text = |o: std::process::Output| (o.status.success(), String::from_utf8(o.stdout).unwrap(), String::from_utf8(o.stderr).unwrap());
    let (ok, out, _) = text(run(&d.0, &["--help"]));
    assert!(ok && out.contains("traddy call system.status") && out.lines().all(|l| l.len() <= 90));
    let (ok, out, err) = text(run(&d.0, &["call", "journal.get", "{\"id\":\"none\"}"]));
    assert!(!ok && out.is_empty() && err.contains("none"), "{err}");
    let (ok, _, err) = text(run(&d.0, &["call", "journal.get", "{id:1}"]));
    assert!(!ok && err.contains("not valid JSON") && err.contains("single quotes"), "{err}");
    let (_, out, _) = text(run(&d.0, &["doctor", "--port", "0"]));
    assert!(out.contains("Claude Code is not installed") && out.contains("can be read and written"), "{out}");
    let blocked = d.0.join("file");
    std::fs::write(&blocked, "").unwrap();
    let (ok, _, err) = text(run(&blocked.join("x"), &["serve", "--port", "0"]));
    assert!(!ok && err.contains("Traddy cannot write to") && !err.contains("panicked"), "{err}");
}

#[test]
fn the_live_file_is_followed_every_second_without_being_asked() {
    use std::io::Write;
    let d = TempDir::new();
    let s = Server::start(&d.0);
    let file = d.0.join("prices.csv");
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64;
    // A Wednesday in the past, so the market was open.
    let start = (now / 604_800 - 1) * 604_800 + 6 * 86_400 + 10 * 3_600;
    let bar = |i: i64| format!("{},2500.1,2500.6,2499.8,2500.4,10\n", start + i * 60);
    std::fs::write(&file, format!("\u{feff}time,open,high,low,close,volume\n{}", (0..300).map(bar).collect::<String>())).unwrap();
    s.ok("feed.configure", json!({ "enabled": true, "path": file, "instrument_id": "XAUUSD", "zone": "utc" }));
    std::thread::sleep(std::time::Duration::from_millis(3500));
    let before = s.ok("feed.status", json!({}));
    assert!(before["bars_read"].as_u64().unwrap() >= 298, "{before}");
    let mut f = std::fs::OpenOptions::new().append(true).open(&file).unwrap();
    f.write_all((300..310).map(bar).collect::<String>().as_bytes()).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(3500));
    let after = s.ok("feed.status", json!({}));
    assert_eq!(after["bars_read"].as_u64().unwrap(), before["bars_read"].as_u64().unwrap() + 10, "{after}");
    let status = s.ok("system.status", json!({}));
    assert!(status["storage_ok"] == true && status["storage_note"].as_str().unwrap().contains(d.0.to_str().unwrap()), "{status}");
    std::fs::remove_file(&file).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1500));
    let gone = s.ok("feed.status", json!({}));
    assert!(gone["message"].as_str().unwrap().contains("not there"), "{gone}");
}
