//! The agent side: a Model Context Protocol server over standard input and output (JSON-RPC 2.0, one message per
//! line). Nothing but protocol messages goes to standard output; remarks go to standard error.
use crate::data_dir::DataDir;
use crate::host::{Host, log};
use crate::limit::Limiter;
use crate::{client, tools};
use serde_json::{Value, json};
use std::io::{BufRead, Read, Write};
use std::time::Duration;
use traddy_domain::ApiResult;

/// Newest first. A client asking for anything else is offered the newest.
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_LINE: u64 = 1 << 20;

const INSTRUCTIONS: &str = "Traddy is a paper-trading research workstation on this computer. You can read its markets, strategies, sessions, \
library and calendar, and store notes for the trader. You cannot place orders, approve anything, change limits or release the kill switch: \
suggest it to the trader instead. Start with get_adapter_health. Say so when data is synthetic, and never state more certainty than an answer gives.";

const PARSE: i64 = -32700;
const INVALID: i64 = -32600;
const NO_METHOD: i64 = -32601;
const BAD_PARAMS: i64 = -32602;

/// Serves until the other side closes standard input.
pub fn serve(dir: DataDir, input: impl BufRead, output: impl Write) -> std::io::Result<()> {
    let limiter = Limiter::per_minute(120);
    talk(input, output, |name, args| {
        limiter.pass()?;
        // The data is taken for one call at a time, so an agent left open never keeps the trader out.
        call(&dir, name, args)
    })
}

fn call(dir: &DataDir, name: &str, args: &Value) -> ApiResult<Value> {
    if let Some(port) = client::find(dir) {
        return through(port, name, args);
    }
    match dir.lock(Duration::from_secs(5)) {
        Ok(_lock) => {
            let host = Host::on(dir, None, false)?;
            let r = host.tool(name, args);
            host.close();
            r
        }
        // A server may have started in between.
        Err(e) => client::find(dir).map_or(Err(e), |port| through(port, name, args)),
    }
}

fn through(port: u16, name: &str, args: &Value) -> ApiResult<Value> {
    let answer = client::post(port, "/api/tool", &json!({ "name": name, "arguments": args }).to_string())?;
    client::open(&answer)
}

fn talk(mut input: impl BufRead, mut output: impl Write, mut run: impl FnMut(&str, &Value) -> ApiResult<Value>) -> std::io::Result<()> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if (&mut input).take(MAX_LINE).read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        let answer = if line.len() as u64 == MAX_LINE && line.last() != Some(&b'\n') {
            skip_line(&mut input)?;
            Some(error(&Value::Null, INVALID, "The message is longer than 1 MB."))
        } else if line.trim_ascii().is_empty() {
            None
        } else {
            match serde_json::from_slice(&line) {
                Err(_) => Some(error(&Value::Null, PARSE, "The message is not valid JSON.")),
                // Some versions allow several messages in one list.
                Ok(Value::Array(list)) if !list.is_empty() => {
                    let answers: Vec<Value> = list.iter().filter_map(|m| answer(m, &mut run)).collect();
                    (!answers.is_empty()).then_some(Value::Array(answers))
                }
                Ok(message) => answer(&message, &mut run),
            }
        };
        if let Some(a) = answer {
            writeln!(output, "{a}")?;
            output.flush()?;
        }
    }
}

fn skip_line(input: &mut impl BufRead) -> std::io::Result<()> {
    loop {
        let buf = input.fill_buf()?;
        let (n, done) = match buf.iter().position(|b| *b == b'\n') {
            Some(i) => (i + 1, true),
            None => (buf.len(), buf.is_empty()),
        };
        input.consume(n);
        if done {
            return Ok(());
        }
    }
}

fn error(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

/// The answer to one message, or nothing for a notification.
fn answer(m: &Value, run: &mut impl FnMut(&str, &Value) -> ApiResult<Value>) -> Option<Value> {
    let id = &m["id"];
    let usable = id.is_string() || id.is_i64() || id.is_u64();
    let Some(method) = m["method"].as_str().filter(|_| m["jsonrpc"] == "2.0") else {
        // An answer to a question we never asked needs no reply; anything else is a mistake worth reporting.
        let is_answer = m.get("result").is_some() || m.get("error").is_some();
        return (!is_answer).then(|| error(if usable { id } else { &Value::Null }, INVALID, "This is not a JSON-RPC 2.0 request."));
    };
    m.get("id")?;
    if !usable {
        return Some(error(&Value::Null, INVALID, "The id must be text or a whole number."));
    }
    let params = &m["params"];
    let result = match method {
        "initialize" => {
            let Some(asked) = params["protocolVersion"].as_str() else {
                return Some(error(id, BAD_PARAMS, "protocolVersion is missing."));
            };
            let version = VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]);
            json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": { "name": "traddy", "title": "Traddy", "version": env!("CARGO_PKG_VERSION") },
                "instructions": INSTRUCTIONS,
            })
        }
        "ping" => json!({}),
        "tools/list" => json!({ "tools": tools::all().iter().map(tools::Tool::published).collect::<Vec<_>>() }),
        "tools/call" => {
            let args = &params["arguments"];
            let Some(name) = params["name"].as_str() else { return Some(error(id, BAD_PARAMS, "The name of the tool is missing.")) };
            if !tools::all().iter().any(|t| t.name == name) {
                return Some(error(id, BAD_PARAMS, "There is no tool with this name. Ask for tools/list."));
            }
            if !args.is_null() && !args.is_object() {
                return Some(error(id, BAD_PARAMS, "The arguments must be an object."));
            }
            // A refusal is an answer the agent can read and act on, so it is a result and not a protocol error.
            match run(name, args) {
                Ok(v) => json!({ "content": [{ "type": "text", "text": v.to_string() }], "isError": false }),
                Err(e) => {
                    if e.code == "internal" {
                        log(&e.to_string());
                    }
                    json!({ "content": [{ "type": "text", "text": e.to_string() }], "isError": true })
                }
            }
        }
        _ => return Some(error(id, NO_METHOD, "This server does not offer that method.")),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use traddy_domain::ApiError;

    fn exchange(input: &str) -> Vec<Value> {
        let mut out = Vec::new();
        talk(input.as_bytes(), &mut out, |name, args| {
            if args["fail"] == true { Err(ApiError::invalid("No.").hint("Try yes.")) } else { Ok(json!({ "tool": name })) }
        })
        .unwrap();
        String::from_utf8(out).unwrap().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
    }

    fn one(input: Value) -> Value {
        let mut a = exchange(&format!("{input}\n"));
        assert_eq!(a.len(), 1, "{input}");
        a.remove(0)
    }

    #[test]
    fn agrees_on_a_version_both_sides_know() {
        for (asked, given) in [("2025-11-25", "2025-11-25"), ("2025-06-18", "2025-06-18"), ("2025-03-26", "2025-03-26"), ("2024-11-05", "2024-11-05"), ("1999-01-01", "2025-11-25")] {
            let a = one(json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": asked, "capabilities": {}, "clientInfo": { "name": "t", "version": "1" } } }));
            assert_eq!(a["result"]["protocolVersion"], given);
            assert_eq!(a["result"]["serverInfo"]["name"], "traddy");
        }
    }

    #[test]
    fn mistakes_get_the_right_code_and_notifications_get_silence() {
        for (message, code) in [
            ("{oops", PARSE), ("[]", INVALID), ("5", INVALID), ("{\"id\":1,\"method\":\"ping\"}", INVALID),
            ("{\"jsonrpc\":\"2.0\",\"id\":null,\"method\":\"ping\"}", INVALID), ("{\"jsonrpc\":\"2.0\",\"id\":{},\"method\":\"ping\"}", INVALID),
            ("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"resources/list\"}", NO_METHOD),
            ("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\"}", BAD_PARAMS),
            ("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"place_order\"}}", BAD_PARAMS),
            ("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"get_replay_case\",\"arguments\":[1]}}", BAD_PARAMS),
            ("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{}}", BAD_PARAMS),
        ] {
            let a = exchange(&format!("{message}\n"));
            assert_eq!((a.len(), a[0]["error"]["code"].as_i64()), (1, Some(code)), "{message}");
        }
        let quiet = "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n\n{\"jsonrpc\":\"2.0\",\"method\":\"whatever\"}\n{\"jsonrpc\":\"2.0\",\"id\":4,\"result\":{}}\n";
        assert!(exchange(quiet).is_empty());
    }

    #[test]
    fn tools_answer_and_refuse_in_the_result() {
        let call = |args: Value| one(json!({ "jsonrpc": "2.0", "id": "a", "method": "tools/call", "params": { "name": "get_replay_case", "arguments": args } }));
        let a = call(json!({}));
        assert_eq!((a["id"].as_str(), a["result"]["isError"].as_bool()), (Some("a"), Some(false)));
        let a = call(json!({ "fail": true }));
        assert_eq!((a["result"]["isError"].as_bool(), a["result"]["content"][0]["text"].as_str()), (Some(true), Some("No. Try yes.")));
        assert_eq!(one(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))["result"]["tools"].as_array().unwrap().len(), 10);
    }

    #[test]
    fn a_batch_is_answered_together_and_an_endless_line_is_dropped() {
        let a = exchange("[{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"},{\"jsonrpc\":\"2.0\",\"method\":\"n\"},{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}]\n");
        assert_eq!(a[0].as_array().unwrap().len(), 2);
        let long = format!("{}\n{{\"jsonrpc\":\"2.0\",\"id\":9,\"method\":\"ping\"}}", "x".repeat(3 << 20));
        let a = exchange(&long);
        assert_eq!((a.len(), a[0]["error"]["code"].as_i64(), a[1]["id"].as_i64()), (2, Some(INVALID), Some(9)));
    }
}
