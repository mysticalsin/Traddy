//! Talks to a Traddy server that already runs on this computer.
use crate::data_dir::DataDir;
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;
use traddy_domain::{ApiError, ApiResult};

/// The port of the server that uses this data folder, when one answers.
pub fn find(dir: &DataDir) -> Option<u16> {
    let port = dir.running()?.port;
    let answer = http(port, "GET", "/api/health", "", Duration::from_secs(3)).ok()?;
    (serde_json::from_str::<Value>(&answer).ok()?["name"] == "traddy").then_some(port)
}

/// Sends one JSON request and returns the whole answer envelope.
pub fn post(port: u16, path: &str, body: &str) -> ApiResult<String> {
    // Long, because a test over years of prices is one request.
    http(port, "POST", path, body, Duration::from_secs(600))
        .map_err(|e| ApiError::unavailable(format!("The Traddy server on port {port} did not answer: {e}.")).hint("Check that it is still running."))
}

fn http(port: u16, method: &str, path: &str, body: &str, patience: Duration) -> std::io::Result<String> {
    let mut s = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, port)), Duration::from_secs(2))?;
    s.set_read_timeout(Some(patience))?;
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nhost: 127.0.0.1:{port}\r\nx-traddy: 1\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    )?;
    s.write_all(body.as_bytes())?;
    let mut answer = String::new();
    s.read_to_string(&mut answer)?;
    // Our own server always sends a length and never chunks, so the rest is the body.
    match answer.split_once("\r\n\r\n") {
        Some((_, body)) => Ok(body.to_string()),
        None => Err(std::io::Error::other("the answer was cut short")),
    }
}

/// Takes the result out of an answer envelope.
pub fn open(answer: &str) -> ApiResult<Value> {
    let mut v: Value = serde_json::from_str(answer).map_err(|_| ApiError::unavailable("The Traddy server gave an answer that cannot be read."))?;
    if v["ok"] == true {
        return Ok(v["result"].take());
    }
    Err(serde_json::from_value(v["error"].take()).unwrap_or_else(|_| ApiError::internal("The Traddy server failed without saying why.")))
}
