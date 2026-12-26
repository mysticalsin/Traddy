//! Asking a command-line model, with small stand-in scripts instead of real programs.
#![cfg(unix)]
mod common;
use common::*;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, Instant};

fn script(dir: &Path, name: &str, body: &str) {
    let p = dir.join(name);
    std::fs::write(&p, format!("#!/bin/sh\nif [ \"$1\" = --version ]; then echo 1.2.3; exit; fi\n{body}\n")).unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn with_programs(d: &TempDir) -> (Server, Value) {
    let bin = d.0.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    script(&bin, "claude", &format!("cat > {}/prompt; sleep 2; echo '{{\"vote\":\"oppose\",\"confidence\":0.6,\"headline\":\"Stand-in answer\",\"evidence\":[\"One.\"],\"counterexamples\":[\"Two.\"]}}'", d.0.display()));
    script(&bin, "codex", "cat >/dev/null; head -c 3000 /dev/urandom");
    script(&bin, "gemini", "yes flood");
    let mut c = traddy(&d.0);
    c.env("PATH", format!("{}:/usr/bin:/bin", bin.display()));
    let s = Server::with(c);
    s.ok("system.load_sample", json!({}));
    let set = s.ok("market.watch", json!({}))[0]["dataset_id"].clone();
    let session = s.ok("session.create", json!({ "kind": "replay", "dataset_id": set }))["meta"]["id"].clone();
    let review = s.ok("swarm.review", json!({ "session_id": session }));
    (s, review)
}

#[test]
fn a_thinking_model_holds_nobody_up_and_changes_no_verdict() {
    let d = TempDir::new();
    let (s, review) = with_programs(&d);
    let ask = |id: &str| s.rpc("swarm.ask", json!({ "provider": id, "review_id": review["id"] }));
    let off = ask("claude");
    assert!(off["ok"] == false && off["error"]["message"].as_str().unwrap().contains("switched off"), "{off}");
    let list = s.ok("swarm.providers", json!({}));
    let status = |id: &str| list.as_array().unwrap().iter().find(|p| p["id"] == id).unwrap()["status"].clone();
    assert_eq!((status("claude"), status("ollama")), (json!("disabled"), json!("not_found")), "{list}");
    for id in ["claude", "codex", "gemini"] {
        s.ok("swarm.set_provider", json!({ "id": id, "enabled": true }));
    }
    std::thread::scope(|t| {
        let asked = t.spawn(|| ask("claude"));
        std::thread::sleep(Duration::from_millis(900));
        let start = Instant::now();
        s.ok("settings.get", json!({}));
        assert!(start.elapsed() < Duration::from_millis(700), "the application was held");
        let second = ask("claude");
        assert!(second["error"]["message"].as_str().unwrap().contains("already thinking"), "{second}");
        let answer = asked.join().unwrap();
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["result"]["verdict"], review["verdict"]);
        assert!(answer.to_string().contains("Stand-in answer"), "{answer}");
    });
    assert!(std::fs::read_to_string(d.0.join("prompt")).unwrap().len() > 100);
    for id in ["codex", "gemini"] {
        let a = ask(id);
        assert_eq!((&a["ok"], &a["result"]["verdict"]), (&json!(true), &review["verdict"]), "{a}");
        assert!(a.to_string().contains("no advice that could be used"));
    }
}

#[test]
fn closing_does_not_wait_for_a_model() {
    let d = TempDir::new();
    let (mut s, review) = with_programs(&d);
    script(&d.0.join("bin"), "claude", "sleep 80");
    s.ok("swarm.set_provider", json!({ "id": "claude", "enabled": true }));
    let (port, body) = (s.port, json!({ "method": "swarm.ask", "params": { "provider": "claude", "review_id": review["id"] } }).to_string());
    let waiting = std::thread::spawn(move || {
        use std::io::{Read, Write};
        let mut c = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(c, "POST /api/rpc HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\nx-traddy: 1\r\ncontent-type: application/json\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut a = String::new();
        c.read_to_string(&mut a).unwrap();
        a
    });
    std::thread::sleep(Duration::from_millis(1500));
    let t = Instant::now();
    assert!(s.signal("TERM").success());
    assert!(t.elapsed() < Duration::from_secs(4), "{:?}", t.elapsed());
    assert!(waiting.join().unwrap().contains("closed before the answer came"));
}
