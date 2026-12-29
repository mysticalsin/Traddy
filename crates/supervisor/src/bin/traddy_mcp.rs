//! Native Zero-API-Key Traddy MCP Server (`traddy-mcp`).
//!
//! Exposes 26 live pure-Rust quantitative, risk, Brinson attribution, value-only rebalance,
//! options, shadow-journal, multi-agent committee, strategy IR, HindsightMemory, KnowledgeGraph,
//! and local paper-simulation tools over MCP JSON-RPC 2.0 (`protocolVersion: "2024-11-05"`).
//!
//! Transports:
//! - `--transport stdio` (default): line-delimited JSON-RPC 2.0 on stdin/stdout (logs on stderr)
//! - `--transport http --bind 127.0.0.1:9200`: Axum HTTP server exposing `POST /mcp` & `GET /health`
//!
//! Hard safety invariant:
//! - Live order execution is structurally barred off MCP (`-32601`).
//! - Zero paid external API keys required (`$0.00` deterministic Rust execution).

use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex};
use traddy_supervisor::vibe_api::{execute_mcp_tool, mcp_tool_catalog, McpToolError};
use traddy_supervisor::{SharedSupervisor, SupervisorEngine};

const MCP_PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "traddy-mcp";

#[derive(Debug, Clone, PartialEq, Eq)]
enum Transport {
    Stdio,
    Http,
}

#[derive(Debug, Clone)]
struct CliArgs {
    transport: Transport,
    bind: String,
    workspace_root: String,
    data_dir: Option<String>,
    show_help: bool,
}

fn print_help() {
    let tool_count = mcp_tool_catalog().len();
    println!(
        "{SERVER_NAME} v{} — Zero-API-Key Native Rust MCP Server ({tool_count} tools; live orders barred)\n\n\
         USAGE:\n\
           {SERVER_NAME} [--transport stdio|http] [--bind 127.0.0.1:9200] [--workspace-root .] [--data-dir PATH]\n\n\
         OPTIONS:\n\
           --transport <stdio|http>   Transport protocol (default: stdio)\n\
           --bind <ADDR:PORT>         Bind address for HTTP transport (default: 127.0.0.1:9200)\n\
           --workspace-root <DIR>     Workspace root directory (default: .)\n\
           --data-dir <DIR>           Optional SQLite WAL / Desk persistence directory\n\
           -h, --help                 Show this help message",
        env!("CARGO_PKG_VERSION")
    );
}

fn parse_args() -> Result<CliArgs, String> {
    let mut args = std::env::args().skip(1);
    let mut transport = Transport::Stdio;
    let mut bind = "127.0.0.1:9200".to_string();
    let mut workspace_root = ".".to_string();
    let mut data_dir = None;
    let mut show_help = false;

    while let Some(flag) = args.next() {
        match flag.as_str() {
            "-h" | "--help" => {
                show_help = true;
            }
            "--transport" => {
                let val = args
                    .next()
                    .ok_or_else(|| "missing value after --transport".to_string())?;
                transport = match val.trim().to_ascii_lowercase().as_str() {
                    "stdio" => Transport::Stdio,
                    "http" => Transport::Http,
                    other => {
                        return Err(format!(
                            "unsupported --transport '{other}': expected stdio or http"
                        ));
                    }
                };
            }
            "--bind" => {
                bind = args
                    .next()
                    .ok_or_else(|| "missing value after --bind".to_string())?;
            }
            "--workspace-root" => {
                workspace_root = args
                    .next()
                    .ok_or_else(|| "missing value after --workspace-root".to_string())?;
            }
            "--data-dir" => {
                let val = args
                    .next()
                    .ok_or_else(|| "missing value after --data-dir".to_string())?;
                if !val.trim().is_empty() {
                    data_dir = Some(val);
                }
            }
            other => {
                return Err(format!("unrecognized argument: {other}"));
            }
        }
    }

    Ok(CliArgs {
        transport,
        bind,
        workspace_root,
        data_dir,
        show_help,
    })
}

fn jsonrpc_ok(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result,
    })
}

fn jsonrpc_err(id: Value, code: i64, message: impl Into<String>) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message.into(),
        }
    })
}

/// Handles a single MCP JSON-RPC 2.0 request. Returns `None` for notifications that require no response.
fn handle_jsonrpc_message(state: &SharedSupervisor, msg: &Value) -> Option<Value> {
    let method = msg.get("method").and_then(|v| v.as_str()).unwrap_or("");
    let id = msg.get("id").cloned();

    // JSON-RPC notifications (no `id` or explicit `notifications/initialized`) return no body.
    if method == "notifications/initialized" || (id.is_none() && method.starts_with("notifications/"))
    {
        return None;
    }

    let req_id = id.unwrap_or(Value::Null);
    if method.is_empty() {
        return Some(jsonrpc_err(req_id, -32600, "Invalid Request: missing method"));
    }

    match method {
        "initialize" => Some(jsonrpc_ok(
            req_id,
            json!({
                "protocolVersion": MCP_PROTOCOL_VERSION,
                "capabilities": {
                    "tools": {}
                },
                "serverInfo": {
                    "name": SERVER_NAME,
                    "version": env!("CARGO_PKG_VERSION")
                },
                "instructions": "Traddy zero-API-key paper-research & quant intelligence MCP server. Live order execution is structurally barred off MCP."
            }),
        )),
        "ping" => Some(jsonrpc_ok(req_id, json!({}))),
        "tools/list" => Some(jsonrpc_ok(
            req_id,
            json!({
                "tools": mcp_tool_catalog()
            }),
        )),
        "tools/call" => {
            let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));
            let Some(tool_name) = params.get("name").and_then(|v| v.as_str()) else {
                return Some(jsonrpc_err(
                    req_id,
                    -32602,
                    "Invalid params: tools/call requires params.name",
                ));
            };
            let arguments = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match execute_mcp_tool(state, tool_name, &arguments) {
                Ok(val) => {
                    let pretty = serde_json::to_string_pretty(&val)
                        .unwrap_or_else(|_| val.to_string());
                    Some(jsonrpc_ok(
                        req_id,
                        json!({
                            "content": [
                                {
                                    "type": "text",
                                    "text": pretty
                                }
                            ],
                            "structuredContent": val,
                            "isError": false
                        }),
                    ))
                }
                Err(McpToolError::MethodNotFound(err_msg)) => {
                    Some(jsonrpc_err(req_id, -32601, err_msg))
                }
                Err(McpToolError::InvalidParams(err_msg)) => {
                    Some(jsonrpc_err(req_id, -32602, err_msg))
                }
            }
        }
        other => Some(jsonrpc_err(
            req_id,
            -32601,
            format!("Method not found: {other}"),
        )),
    }
}

fn run_stdio(state: SharedSupervisor) -> Result<(), String> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = io::BufWriter::new(stdout.lock());

    for line_res in stdin.lock().lines() {
        let line = line_res.map_err(|e| format!("stdin read error: {e}"))?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<Value>(trimmed) {
            Ok(req) => handle_jsonrpc_message(&state, &req),
            Err(e) => Some(jsonrpc_err(
                Value::Null,
                -32700,
                format!("Parse error: {e}"),
            )),
        };
        if let Some(resp) = response {
            let encoded = serde_json::to_string(&resp)
                .map_err(|e| format!("response serialize error: {e}"))?;
            writeln!(out, "{encoded}").map_err(|e| format!("stdout write error: {e}"))?;
            out.flush().map_err(|e| format!("stdout flush error: {e}"))?;
        }
    }
    Ok(())
}

async fn http_health() -> impl IntoResponse {
    Json(json!({
        "status": "ok",
        "server": SERVER_NAME,
        "version": env!("CARGO_PKG_VERSION"),
        "protocol_version": MCP_PROTOCOL_VERSION,
        "tool_count": mcp_tool_catalog().len(),
        "live_orders_barred_off_mcp": true,
        "api_cost_usd": 0.0
    }))
}

async fn http_mcp(
    headers: axum::http::HeaderMap,
    State(state): State<SharedSupervisor>,
    Json(payload): Json<Value>,
) -> impl IntoResponse {
    if let Some(origin_hdr) = headers.get(axum::http::header::ORIGIN) {
        let origin_ok = origin_hdr
            .to_str()
            .map(traddy_supervisor::is_allowed_loopback_origin)
            .unwrap_or(false);
        if !origin_ok {
            return (
                StatusCode::FORBIDDEN,
                Json(jsonrpc_err(
                    Value::Null,
                    -32000,
                    "Forbidden: untrusted Origin header on loopback MCP HTTP endpoint",
                )),
            )
                .into_response();
        }
    }
    let result = tokio::task::spawn_blocking(move || handle_jsonrpc_message(&state, &payload))
        .await;
    match result {
        Ok(Some(resp)) => (StatusCode::OK, Json(resp)).into_response(),
        Ok(None) => StatusCode::ACCEPTED.into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(jsonrpc_err(
                Value::Null,
                -32603,
                format!("Internal worker error: {e}"),
            )),
        )
            .into_response(),
    }
}

async fn run_http(state: SharedSupervisor, bind: &str) -> Result<(), String> {
    let app = Router::new()
        .route("/mcp", post(http_mcp))
        .route("/health", get(http_health))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(bind)
        .await
        .map_err(|e| format!("failed to bind {bind}: {e}"))?;
    let tool_count = mcp_tool_catalog().len();
    eprintln!(
        "{SERVER_NAME} v{} listening on http://{bind}/mcp ({tool_count} tools, $0.00 API, live orders barred)",
        env!("CARGO_PKG_VERSION")
    );
    axum::serve(listener, app)
        .await
        .map_err(|e| format!("http server error: {e}"))
}

#[tokio::main]
async fn main() {
    let cli = match parse_args() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(2);
        }
    };

    if cli.show_help {
        print_help();
        return;
    }

    let engine = match SupervisorEngine::bootstrap_with_storage(
        &cli.workspace_root,
        cli.data_dir.as_deref(),
    ) {
        Ok(eng) => eng,
        Err(e) => {
            eprintln!("failed to bootstrap Traddy supervisor engine: {e}");
            std::process::exit(1);
        }
    };
    let shared: SharedSupervisor = Arc::new(Mutex::new(engine));

    let res = match cli.transport {
        Transport::Stdio => run_stdio(shared),
        Transport::Http => run_http(shared, &cli.bind).await,
    };

    if let Err(e) = res {
        eprintln!("{SERVER_NAME} fatal error: {e}");
        std::process::exit(1);
    }
}
