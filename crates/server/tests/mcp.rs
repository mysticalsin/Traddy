//! The agent tools over a real child process, with and without a server running on the same data.
#![cfg(unix)]
mod common;
use common::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, ChildStdout, Stdio};

struct Agent {
    child: Child,
    to: Option<ChildStdin>,
    from: BufReader<ChildStdout>,
    n: i64,
}

impl Agent {
    fn start(data: &Path) -> Agent {
        let mut child = traddy(data).arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut a = Agent { to: child.stdin.take(), from: BufReader::new(child.stdout.take().unwrap()), child, n: 0 };
        let hello = a.ask("initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "1" } }));
        assert_eq!(hello["result"]["protocolVersion"], "2025-06-18");
        a.write("{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}");
        a
    }
    fn write(&mut self, line: &str) {
        writeln!(self.to.as_mut().unwrap(), "{line}").unwrap();
    }
    fn ask(&mut self, method: &str, params: Value) -> Value {
        self.n += 1;
        let n = self.n;
        self.write(&json!({ "jsonrpc": "2.0", "id": n, "method": method, "params": params }).to_string());
        let mut line = String::new();
        self.from.read_line(&mut line).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap_or_else(|e| panic!("{e}: {line:?}"));
        assert_eq!(v["id"], n, "{v}");
        v
    }
    /// Whether it was refused, and the text.
    fn tool(&mut self, name: &str, args: Value) -> (bool, String) {
        let r = self.ask("tools/call", json!({ "name": name, "arguments": args }));
        (r["result"]["isError"].as_bool().unwrap_or_else(|| panic!("{r}")), r["result"]["content"][0]["text"].as_str().unwrap().into())
    }
    fn good(&mut self, name: &str, args: Value) -> Value {
        let (refused, text) = self.tool(name, args.clone());
        assert!(!refused, "{name} {args}: {text}");
        serde_json::from_str(&text).unwrap()
    }
    fn end(mut self) {
        self.to = None;
        assert!(self.child.wait().unwrap().success());
    }
}

fn every_tool(a: &mut Agent) {
    let markets = a.good("get_wave_observation", json!({}));
    let first = markets["markets"][0].clone();
    let dataset = first["dataset_id"].as_str().unwrap().to_string();
    let market = a.good("get_wave_observation", json!({ "dataset_id": dataset }));
    assert_eq!(market["market"]["provenance"], "synthetic");
    let end = market["market"]["event_time"].as_i64().unwrap();
    let earlier = a.good("get_wave_observation", json!({ "dataset_id": dataset, "at": end - 5 * 86_400_000 }));
    assert!(earlier["market"]["event_time"].as_i64().unwrap() <= end - 5 * 86_400_000);

    let list = a.good("get_strategy_version", json!({}));
    let id = list["strategies"][0]["strategy_id"].clone();
    let one = a.good("get_strategy_version", json!({ "strategy_id": id, "version": 1 }));
    assert_eq!(one["strategy"]["id"], id);
    assert!(!one["rules_in_words"].as_array().unwrap().is_empty());
    assert!(a.tool("get_strategy_version", json!({ "strategy_id": id, "version": 999 })).1.contains("no such version"));

    let found = a.good("get_course_evidence", json!({ "query": "correction indication" }));
    assert!(!found["rule_cards"].as_array().unwrap().is_empty());
    let news = a.good("get_news_context", json!({ "as_of": end, "hours_after": 72, "hours_before": 72 }));
    for e in news["calendar"]["events"].as_array().unwrap() {
        assert!(e["at"].as_i64().unwrap() <= end || e["actual"].is_null(), "{e}");
    }
    let health = a.good("get_adapter_health", json!({}));
    assert_eq!((&health["mode"], &health["audit_ok"]), (&json!("paper"), &json!(true)), "{health}");

    let args = json!({ "kind": "counterexample", "text": "The correction went past the origin and the engine still waited.", "idempotency_key": "observation-1" });
    let stored = a.good("submit_observation", args.clone());
    assert_eq!((&stored["stored_as"], &stored["duplicate"]), (&json!("counterexamples"), &json!(false)));
    let again = a.good("submit_observation", args);
    assert_eq!((&again["id"], &again["duplicate"]), (&stored["id"], &json!(true)));
    let (refused, text) = a.tool("submit_observation", json!({ "kind": "counterexample", "text": "Something else entirely here.", "idempotency_key": "observation-1" }));
    assert!(refused && text.contains("already used"), "{text}");
    a.good("submit_research_hypothesis", json!({ "statement": "Waves confirmed in the London session fail less often.", "refuted_if": "The failure rate is the same over 200 waves.", "idempotency_key": "hypothesis-1" }));
    let result = json!({ "instrument_id": first["instrument_id"], "direction": "long", "opened_at": 1_760_000_000_000i64, "closed_at": 1_760_003_600_000i64, "entry": 1.1, "exit": 1.2, "result_r": 1.5, "idempotency_key": "paper-result-1" });
    a.good("submit_paper_result", result.clone());
    let mut future = result.clone();
    future["closed_at"] = json!(4_000_000_000_000i64);
    future["idempotency_key"] = json!("paper-result-2");
    assert!(a.tool("submit_paper_result", future).0);
    let (refused, text) = a.tool("submit_paper_result", json!({ "rule": true }));
    assert!(refused && text.contains("no argument called"), "{text}");

    let sessions = a.good("get_replay_case", json!({}));
    for s in sessions["sessions"].as_array().unwrap() {
        let case = a.good("get_replay_case", json!({ "session_id": s["id"] }));
        assert_eq!(case["session"]["id"], s["id"]);
        let review = a.good("request_review", json!({ "session_id": s["id"], "idempotency_key": format!("review-of-{}", s["id"].as_str().unwrap()) }));
        assert_eq!(review["opinions"].as_array().unwrap().len(), 8);
    }
    assert_eq!(sessions["sessions"].as_array().unwrap().len(), 2);
}

#[test]
fn every_tool_answers_with_and_without_a_server() {
    let d = TempDir::new();
    let mut s = Server::start(&d.0);
    let sample = s.ok("system.load_sample", json!({}));
    let markets = s.ok("market.watch", json!({}));
    let (first, other) = (markets[0].clone(), markets[1]["dataset_id"].clone());
    assert!(sample["datasets"].as_array().unwrap().len() >= 5);
    s.ok("session.create", json!({ "kind": "replay", "dataset_id": other }));
    let mut blind = s.ok("settings.get", json!({}))["default_config"].clone();
    blind["blind"] = json!(true);
    let hidden = s.ok("session.create", json!({ "kind": "replay", "dataset_id": first["dataset_id"], "config": blind }))["meta"]["id"].clone();
    let mut a = Agent::start(&d.0);

    // Whichever market an agent asks about, the answer is the same, so asking does not find the hidden one.
    let mut said: Vec<String> = markets.as_array().unwrap().iter().map(|m| a.tool("get_wave_observation", json!({ "dataset_id": m["dataset_id"] })).1).collect();
    said.push(a.tool("get_wave_observation", json!({})).1);
    assert!(said.len() >= 6 && said.iter().all(|x| *x == said[0] && x.contains("blind session")), "{said:?}");
    let case = a.good("get_replay_case", json!({ "session_id": hidden }));
    let review = a.good("request_review", json!({ "session_id": hidden, "idempotency_key": "review-of-the-hidden-one" }));
    assert_eq!(review["opinions"].as_array().unwrap().len(), 8);
    let all = format!("{case}{review}{}", a.good("get_replay_case", json!({})));
    for word in [&first["dataset_id"], &first["instrument_id"]] {
        assert!(!all.contains(word.as_str().unwrap()), "the hidden market shows: {all}");
    }
    assert!(case["session"]["bars_total"].is_null() && case["session"]["end_at"].is_null(), "{case}");
    s.ok("session.finish", json!({ "id": hidden }));
    assert_eq!(a.good("get_replay_case", json!({ "session_id": hidden }))["session"]["dataset_id"], first["dataset_id"], "finishing it reveals the market");
    every_tool(&mut a);
    // The person sees what the agent did, marked as such, in an intact log.
    let log = s.ok("system.audit", json!({ "limit": 500 }));
    let mine: Vec<&Value> = log["events"].as_array().unwrap().iter().filter(|e| e["actor"] == "tool" && e["kind"] == "model").collect();
    assert!(mine.len() >= 20 && mine.iter().any(|e| e["summary"].as_str().unwrap().contains("turned down")), "{}", mine.len());
    assert_eq!(s.ok("system.verify_audit", json!({}))["ok"], true);
    let notes = s.ok("memory.list", json!({}));
    assert!(notes.to_string().contains("not verified by Traddy"));

    // The server goes away in the middle of the conversation; the agent does not notice, and its keys still hold.
    assert!(s.signal("TERM").success());
    let again = a.good("submit_observation", json!({ "kind": "counterexample", "text": "The correction went past the origin and the engine still waited.", "idempotency_key": "observation-1" }));
    assert_eq!(again["duplicate"], true);
    // An agent that is only connected does not keep the trader from starting Traddy.
    let s = Server::start(&d.0);
    a.good("get_adapter_health", json!({}));
    drop(s);
    a.end();
}

#[test]
fn stops_at_120_calls_a_minute() {
    let d = TempDir::new();
    let _s = Server::start(&d.0);
    let mut a = Agent::start(&d.0);
    let mut refused = Vec::new();
    for i in 0..125 {
        if a.tool("get_replay_case", json!({})).0 {
            refused.push(i);
        }
    }
    assert_eq!(refused, [120, 121, 122, 123, 124]);
    assert_eq!(a.ask("ping", json!({}))["result"], json!({}));
    a.end();
}
