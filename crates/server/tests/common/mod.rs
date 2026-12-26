//! Starts the real program and talks to it the way a browser, a terminal or an agent does.
#![allow(dead_code)]
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new() -> TempDir {
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!("traddy-it-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub fn traddy(data: &Path) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_traddy"));
    // No program from this computer may be found by accident.
    c.env("TRADDY_DATA", data).env("PATH", "/usr/bin:/bin").env("HOME", data).env_remove("TRADDY_UI_DIR");
    c
}

pub fn run(data: &Path, args: &[&str]) -> Output {
    traddy(data).args(args).stdin(Stdio::null()).output().unwrap()
}

pub struct Server {
    pub child: Child,
    pub port: u16,
}

impl Server {
    pub fn start(data: &Path) -> Server {
        Server::with(traddy(data))
    }
    pub fn with(mut c: Command) -> Server {
        let mut child = c.args(["serve", "--port", "0"]).stdin(Stdio::null()).stdout(Stdio::piped()).spawn().unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut line).unwrap();
        let port = line.trim().rsplit(':').next().unwrap().parse().unwrap_or_else(|_| panic!("no address in {line:?}"));
        Server { child, port }
    }
    pub fn rpc(&self, method: &str, params: Value) -> Value {
        let (status, _, body) = self.post("/api/rpc", &json!({ "method": method, "params": params }).to_string());
        assert_eq!(status, 200);
        serde_json::from_str(&body).unwrap()
    }
    pub fn ok(&self, method: &str, params: Value) -> Value {
        let mut a = self.rpc(method, params);
        assert_eq!(a["ok"], true, "{method}: {a}");
        a["result"].take()
    }
    pub fn post(&self, path: &str, body: &str) -> (u16, String, String) {
        let host = format!("127.0.0.1:{}", self.port);
        self.send("POST", path, &[("host", &host), ("x-traddy", "1"), ("content-type", "application/json")], body.as_bytes())
    }
    pub fn get(&self, path: &str) -> (u16, String, String) {
        let host = format!("127.0.0.1:{}", self.port);
        self.send("GET", path, &[("host", &host)], b"")
    }
    /// Status, head in lower case, body.
    pub fn send(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> (u16, String, String) {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        let mut head = format!("{method} {path} HTTP/1.1\r\nconnection: close\r\ncontent-length: {}\r\n", body.len());
        for (k, v) in headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        s.write_all(format!("{head}\r\n").as_bytes()).unwrap();
        // The server may answer and hang up before it has read a body it does not want.
        let _ = s.write_all(body);
        let mut raw = Vec::new();
        let _ = s.read_to_end(&mut raw);
        let raw = String::from_utf8_lossy(&raw);
        let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
        (head.split(' ').nth(1).unwrap_or("0").parse().unwrap(), head.to_lowercase(), body.to_string())
    }
    pub fn signal(&mut self, name: &str) -> std::process::ExitStatus {
        assert!(Command::new("/bin/sh").args(["-c", &format!("kill -{name} {}", self.child.id())]).status().unwrap().success());
        self.child.wait().unwrap()
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
