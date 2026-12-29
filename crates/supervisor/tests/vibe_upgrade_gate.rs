//! Wave 2A Verification Gate: Vibe-Trading Upgrade REST API + Multi-Tenant Isolation + Native `traddy-mcp`.
//!
//! Verifies:
//! 1. All Vibe-Trading & institutional upgrade REST API routes (`/api/risk/xray`, `/api/risk/correlations`,
//!    `/api/risk/attribution`, `/api/portfolio/rebalance`, `/api/openapi.json`,
//!    `/api/options/lab`, `/api/options/payoff`, `/api/options/iv-diagnostics`,
//!    `/api/alpha/zoo`, `/api/alpha/bench`, `/api/strategy/compare`, `/api/journal/shadow`,
//!    `/api/desk/*`, `/api/schedule/*`, `/api/mcp/manifest`) over live HTTP.
//! 2. Strict multi-tenant isolation between `tenant_alpha` and `tenant_beta` on `SaasPooled`
//!    for Desk Runs, Alert Rules, and Scheduled Research Outbox deliveries.
//! 3. Live process round-trip against `traddy-mcp --transport stdio` (`initialize`,
//!    `notifications/initialized`, `ping`, `tools/list` [26 tools], `tools/call` across
//!    quant/attribution/rebalance/desk/paper-sim engines, and `-32601` hard rejection of live-order tools).
//! 4. Live HTTP transport check against `traddy-mcp --transport http` (`GET /health`, `POST /mcp`).

use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use traddy_domain::{DeploymentMode, TenantId};
use traddy_supervisor::{
    build_enterprise_router, build_router, EnterpriseRuntime, SupervisorEngine,
};
use traddy_tenancy::{AuthService, Role, TenantJwtClaims, TenantQuotaPolicy};

const TEST_ISSUER: &str = "https://idp.vibe-upgrade.test";
const TEST_AUDIENCE: &str = "traddy-vibe-api";
const TEST_HS256_SECRET: &[u8] = b"traddy-vibe-upgrade-hs256-secret-key-32bytes!!";
const TEST_MASTER_KEK: &[u8] = b"traddy-vibe-upgrade-master-kek-material-32bytes";

fn mint_jwt(tenant_id: &str, sub: &str, roles: Vec<Role>, jti: &str) -> String {
    let now_s = chrono::Utc::now().timestamp();
    let claims = TenantJwtClaims {
        sub: sub.to_string(),
        tid: tenant_id.to_string(),
        roles,
        iss: TEST_ISSUER.to_string(),
        aud: TEST_AUDIENCE.to_string(),
        jti: jti.to_string(),
        iat: now_s - 5,
        nbf: Some(now_s - 5),
        exp: now_s + 3600,
    };
    AuthService::sign_hs256_jwt(&claims, TEST_HS256_SECRET).expect("sign HS256 JWT")
}

async fn send_http(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    bearer: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let payload = body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nAccept-Encoding: identity\r\n"
    );
    if !payload.is_empty() || method == "POST" {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", payload.len()));
    }
    if let Some(tok) = bearer {
        req.push_str(&format!("Authorization: Bearer {tok}\r\n"));
    }
    req.push_str("\r\n");
    stream.write_all(req.as_bytes()).await.unwrap();
    if !payload.is_empty() {
        stream.write_all(payload.as_bytes()).await.unwrap();
    }
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).await.unwrap();
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, resp_body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(500);
    // Decode chunked transfer encoding if present
    let decoded = if head
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked")
    {
        decode_chunked(resp_body)
    } else {
        resp_body.to_string()
    };
    (status, decoded)
}

fn decode_chunked(raw: &str) -> String {
    let mut out = String::new();
    let mut rest = raw;
    while let Some((size_hex, after_size)) = rest.split_once("\r\n") {
        let size = usize::from_str_radix(size_hex.trim(), 16).unwrap_or(0);
        if size == 0 {
            break;
        }
        if after_size.len() < size {
            out.push_str(after_size);
            break;
        }
        out.push_str(&after_size[..size]);
        rest = after_size[size..].strip_prefix("\r\n").unwrap_or("");
    }
    out
}

#[tokio::test]
async fn vibe_upgrade_all_rest_endpoints_end_to_end() {
    let engine = SupervisorEngine::bootstrap_offline_vertical_slice(".").expect("bootstrap");
    let app = build_router(Arc::new(Mutex::new(engine)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    // 1a. GET /api/risk/xray
    let (st, body) = send_http(addr, "GET", "/api/risk/xray?symbol=XAUUSD&confidence=0.95", None, None).await;
    assert_eq!(st, 200, "GET /api/risk/xray failed: {body}");
    let xray_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(xray_json["provenance"], "SYNTHETIC_MULTI_ASSET_BASKET");
    assert!(xray_json["symbols"].as_array().unwrap().len() >= 5);
    assert!(xray_json["xray"]["sample_observations"].as_u64().unwrap() > 20);
    assert!(xray_json["var_backtest"]["observations"].as_u64().unwrap() > 20);
    assert!(xray_json["correlations"]["symbols"].as_array().unwrap().len() >= 5);
    let contrib_sum: f64 = xray_json["xray"]["risk_contributions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|c| c["contribution_pct"].as_f64())
        .sum();
    assert!(
        (contrib_sum - 100.0).abs() < 1e-3,
        "Euler risk contribution % must sum to 100%, got {contrib_sum}"
    );

    // 1b. POST /api/risk/xray with custom weights including zero-weight exclusion
    let post_xray_body = json!({
        "weights": { "XAUUSD": 0.60, "USDJPY": -0.40, "US30": 0.0 },
        "confidence": 0.99
    })
    .to_string();
    let (st, body) = send_http(addr, "POST", "/api/risk/xray", Some(&post_xray_body), None).await;
    assert_eq!(st, 200, "POST /api/risk/xray failed: {body}");
    let custom_xray: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(custom_xray["xray"]["confidence"], 0.99);
    assert!(custom_xray["xray"]["excluded_zero_weight_symbols"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "US30"));

    // 2. GET /api/risk/correlations
    let (st, body) = send_http(addr, "GET", "/api/risk/correlations", None, None).await;
    assert_eq!(st, 200, "GET /api/risk/correlations failed: {body}");
    let corr_json: Value = serde_json::from_str(&body).unwrap();
    assert!(corr_json["baseline_matrix"].as_array().unwrap().len() >= 5);
    assert!(corr_json["recent_matrix"].as_array().unwrap().len() >= 5);

    // 3a. GET /api/options/lab
    let (st, body) = send_http(
        addr,
        "GET",
        "/api/options/lab?symbol=XAUUSD&preset=iron_condor&alt_preset=bull_call_spread",
        None,
        None,
    )
    .await;
    assert_eq!(st, 200, "GET /api/options/lab failed: {body}");
    let opt_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(opt_json["symbol"], "XAUUSD");
    assert_eq!(opt_json["presets"].as_array().unwrap().len(), 5);
    assert_eq!(opt_json["payoff"]["primary_name"], "iron_condor");
    assert_eq!(opt_json["payoff"]["alternative_name"], "bull_call_spread");
    assert_eq!(opt_json["iv_diagnostics"]["clean"], true);
    assert_eq!(opt_json["iv_diagnostics"]["violation_count"], 0);
    assert_eq!(opt_json["default_iv_observations"].as_array().unwrap().len(), 10);

    // 3b. POST /api/options/payoff
    let primary_spec = opt_json["presets"][1].clone();
    let alt_spec = opt_json["presets"][2].clone();
    let payoff_req = json!({
        "primary": primary_spec,
        "alternative": alt_spec,
        "spot_steps": 41,
        "iv_shifts": [-0.05, 0.0, 0.05]
    })
    .to_string();
    let (st, body) = send_http(addr, "POST", "/api/options/payoff", Some(&payoff_req), None).await;
    assert_eq!(st, 200, "POST /api/options/payoff failed: {body}");
    let payoff_resp: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(payoff_resp["payoff"]["spot_grid"].as_array().unwrap().len(), 41);
    assert!(payoff_resp["payoff"]["relative_pnl_grid"].is_array());

    // 4. POST /api/options/iv-diagnostics (inject deliberate butterfly arbitrage)
    let bad_iv_req = json!({
        "spot": 100.0,
        "risk_free_rate": 0.045,
        "dividend_yield": 0.0,
        "observations": [
            { "strike": 90.0, "time_to_expiry": 0.25, "implied_volatility": 0.20 },
            { "strike": 100.0, "time_to_expiry": 0.25, "implied_volatility": 0.85 },
            { "strike": 110.0, "time_to_expiry": 0.25, "implied_volatility": 0.20 }
        ]
    })
    .to_string();
    let (st, body) = send_http(
        addr,
        "POST",
        "/api/options/iv-diagnostics",
        Some(&bad_iv_req),
        None,
    )
    .await;
    assert_eq!(st, 200, "POST /api/options/iv-diagnostics failed: {body}");
    let iv_diag: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(iv_diag["clean"], false);
    assert!(iv_diag["violation_count"].as_u64().unwrap() >= 1);

    // 5a. GET /api/alpha/zoo & 5b. POST /api/alpha/bench
    let (st, body) = send_http(
        addr,
        "GET",
        "/api/alpha/zoo?symbol=XAUUSD&slippage_bps=5&impact_coefficient=0.1&borrow_rate=0.03",
        None,
        None,
    )
    .await;
    assert_eq!(st, 200, "GET /api/alpha/zoo failed: {body}");
    let zoo_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(zoo_json["symbol"], "XAUUSD");
    assert_eq!(zoo_json["factors"].as_array().unwrap().len(), 16);
    assert!(zoo_json["top_factor_id"].is_string());
    assert!(zoo_json["cost_replay"].is_object());

    let bench_req = json!({
        "symbol": "US30",
        "capital": 250000.0,
        "slippage_bps": 8.0,
        "impact_coefficient": 0.15,
        "borrow_rate": 0.04,
        "max_participation": 0.08
    })
    .to_string();
    let (st, body) = send_http(addr, "POST", "/api/alpha/bench", Some(&bench_req), None).await;
    assert_eq!(st, 200, "POST /api/alpha/bench failed: {body}");
    let bench_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(bench_json["symbol"], "US30");
    assert_eq!(bench_json["factors"].as_array().unwrap().len(), 16);

    // 6. GET /api/strategy/compare
    let (st, body) = send_http(
        addr,
        "GET",
        "/api/strategy/compare?symbol=XAUUSD&a=icc_canonical&b=trend_baseline&start_idx=0&end_idx=9999",
        None,
        None,
    )
    .await;
    assert_eq!(st, 200, "GET /api/strategy/compare failed: {body}");
    let cmp_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(cmp_json["symbol"], "XAUUSD");
    assert_eq!(cmp_json["available_strategies"].as_array().unwrap().len(), 4);
    assert_eq!(cmp_json["strategy_a_id"], "icc_canonical");
    assert_eq!(cmp_json["strategy_b_id"], "trend_baseline");
    assert!(cmp_json["total_shared_bars"].as_u64().unwrap() > 50);
    assert!(cmp_json["comparison"]["aligned_points"].as_u64().unwrap() > 50);
    assert_eq!(cmp_json["decay_reports"].as_array().unwrap().len(), 4);

    // 7. GET /api/journal/shadow (strict stream segregation!)
    let (st, body) = send_http(
        addr,
        "GET",
        "/api/journal/shadow?symbol=XAUUSD&stream=simulated",
        None,
        None,
    )
    .await;
    assert_eq!(st, 200, "GET /api/journal/shadow simulated failed: {body}");
    let sim_shadow: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(sim_shadow["stream"], "simulated");
    assert!(sim_shadow["report"]["starting_equity"].as_f64().unwrap() > 0.0);

    let (st, body) = send_http(
        addr,
        "GET",
        "/api/journal/shadow?symbol=XAUUSD&stream=actual",
        None,
        None,
    )
    .await;
    assert_eq!(st, 200, "GET /api/journal/shadow actual failed: {body}");
    let act_shadow: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(act_shadow["stream"], "actual");
    // No actual broker CSV imported -> strictly 0 trades (never contaminated by simulated!)
    assert_eq!(act_shadow["report"]["total_trades"], 0);

    let (st, _) = send_http(
        addr,
        "GET",
        "/api/journal/shadow?symbol=XAUUSD&stream=mixed_invalid",
        None,
        None,
    )
    .await;
    assert_eq!(st, 400);

    // 8. Desk & Schedule endpoints
    let (st, body) = send_http(addr, "GET", "/api/desk/presets", None, None).await;
    assert_eq!(st, 200);
    let presets_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(presets_json["presets"].as_array().unwrap().len(), 6);

    // Path traversal / invalid preset rejected with 400
    let bad_desk = json!({ "preset_id": "../etc/passwd", "symbol": "XAUUSD" }).to_string();
    let (st, _) = send_http(addr, "POST", "/api/desk/run", Some(&bad_desk), None).await;
    assert_eq!(st, 400);

    // Valid desk run with secret in prompt -> masked & checkpointed
    let desk_req = json!({
        "preset_id": "investment_committee",
        "symbol": "XAUUSD",
        "prompt": "Audit gold setup with token sk-supersecret1234567890"
    })
    .to_string();
    let (st, body) = send_http(addr, "POST", "/api/desk/run", Some(&desk_req), None).await;
    assert_eq!(st, 200, "POST /api/desk/run failed: {body}");
    let run_rec: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(run_rec["preset_id"], "investment_committee");
    assert_eq!(run_rec["estimated_cost_usd"], 0.0);
    assert!(!run_rec["prompt"].as_str().unwrap().contains("sk-supersecret"));
    assert!(run_rec["checkpoint_digest"].as_str().unwrap().len() == 64);

    let (st, body) = send_http(addr, "GET", "/api/desk/runs", None, None).await;
    assert_eq!(st, 200);
    let runs_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(runs_json["runs"].as_array().unwrap().len(), 1);

    let (st, body) = send_http(addr, "GET", "/api/schedule/state", None, None).await;
    assert_eq!(st, 200);
    let sched_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(sched_json["playbooks"].as_array().unwrap().len(), 5);
    assert!(!sched_json["alert_rules"].as_array().unwrap().is_empty());

    let pb_req = json!({ "playbook_id": "premarket_brief", "symbol": "XAUUSD" }).to_string();
    let (st, body) = send_http(
        addr,
        "POST",
        "/api/schedule/playbooks/run",
        Some(&pb_req),
        None,
    )
    .await;
    assert_eq!(st, 200, "POST /api/schedule/playbooks/run failed: {body}");
    let delivery: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(delivery["channel"], "DRY_RUN_OUTBOX");
    assert_eq!(delivery["rule_or_playbook_id"], "premarket_brief");

    let alert_req = json!({
        "name": "Always Trigger Test Alert",
        "trigger_kind": "SCORE_ABOVE",
        "threshold": -1.0,
        "channel": "DRY_RUN_OUTBOX",
        "enabled": true
    })
    .to_string();
    let (st, body) = send_http(addr, "POST", "/api/schedule/alerts", Some(&alert_req), None).await;
    assert_eq!(st, 200, "POST /api/schedule/alerts failed: {body}");
    let saved_alert: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(saved_alert["name"], "Always Trigger Test Alert");

    let eval_req = json!({ "symbol": "XAUUSD" }).to_string();
    let (st, body) = send_http(
        addr,
        "POST",
        "/api/schedule/alerts/evaluate",
        Some(&eval_req),
        None,
    )
    .await;
    assert_eq!(st, 200, "POST /api/schedule/alerts/evaluate failed: {body}");
    let eval_json: Value = serde_json::from_str(&body).unwrap();
    assert!(!eval_json["triggered"].as_array().unwrap().is_empty());
    assert!(eval_json["outbox_count"].as_u64().unwrap() >= 2);

    // 9. GET /api/risk/attribution & POST /api/risk/attribution (Brinson-Fachler + Carino linking)
    let (st, body) = send_http(addr, "GET", "/api/risk/attribution?periods=4", None, None).await;
    assert_eq!(st, 200, "GET /api/risk/attribution failed: {body}");
    let attr_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(attr_json["provenance"], "SYNTHETIC_MULTI_ASSET_BASKET");
    assert_eq!(attr_json["periods"].as_array().unwrap().len(), 4);
    let linked_resid = attr_json["linked"]["identity_residual"]
        .as_f64()
        .unwrap()
        .abs();
    assert!(
        linked_resid < 1e-10,
        "Carino linked identity residual must be near 0, got {linked_resid}"
    );
    assert!(attr_json["linked"]["sectors"].as_array().unwrap().len() >= 5);

    // Custom weights POST /api/risk/attribution (unbalanced weights MUST return 400)
    let bad_attr_req = json!({
        "portfolio_weights": { "XAUUSD": 0.90, "EURUSD": 0.90 },
        "periods": 2
    })
    .to_string();
    let (st, _) = send_http(
        addr,
        "POST",
        "/api/risk/attribution",
        Some(&bad_attr_req),
        None,
    )
    .await;
    assert_eq!(st, 400, "unbalanced portfolio_weights must return 400");

    // 10. POST /api/portfolio/rebalance (deterministic value-only proposal, zero orders)
    let reb_req = json!({
        "total_equity_usd": 250_000.0,
        "current_weights": { "XAUUSD": 0.40, "EURUSD": 0.30, "US30": 0.30 },
        "target_weights": { "XAUUSD": 0.25, "EURUSD": 0.25, "US30": 0.25 },
        "slippage_bps": 6.0
    })
    .to_string();
    let (st, body) = send_http(
        addr,
        "POST",
        "/api/portfolio/rebalance",
        Some(&reb_req),
        None,
    )
    .await;
    assert_eq!(st, 200, "POST /api/portfolio/rebalance failed: {body}");
    let reb_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(reb_json["value_only_proposal"], true);
    assert_eq!(reb_json["executes_orders"], false);
    assert!(
        reb_json["net_delta_check_usd"].as_f64().unwrap().abs() < 1e-6,
        "rebalance USD deltas must conserve dollars"
    );
    assert!(reb_json["total_estimated_cost_usd"].as_f64().unwrap() > 0.0);
    assert!(reb_json["one_way_turnover_pct"].as_f64().unwrap() > 0.0);
    assert!(reb_json["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["symbol"] == "CASH"));

    // Invalid non-positive equity rejected with 400
    let bad_reb_req = json!({
        "total_equity_usd": -1000.0,
        "target_weights": { "XAUUSD": 1.0 }
    })
    .to_string();
    let (st, _) = send_http(
        addr,
        "POST",
        "/api/portfolio/rebalance",
        Some(&bad_reb_req),
        None,
    )
    .await;
    assert_eq!(st, 400);

    // 11. GET /api/openapi.json (OpenAPI 3.1.0 machine-readable contract + checked-in parity)
    let (st, body) = send_http(addr, "GET", "/api/openapi.json", None, None).await;
    assert_eq!(st, 200, "GET /api/openapi.json failed: {body}");
    let oapi: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(oapi["openapi"], "3.1.0");
    assert_eq!(oapi["info"]["x-paper-only-default"], true);
    assert_eq!(oapi["info"]["x-live-orders-barred-off-mcp"], true);
    assert!(oapi["paths"]["/api/risk/attribution"].is_object());
    assert!(oapi["paths"]["/api/portfolio/rebalance"].is_object());
    assert!(oapi["paths"]["/api/openapi.json"].is_object());
    let checked_in_oapi: Value =
        serde_json::from_str(include_str!("../../../docs/openapi.json"))
            .expect("valid checked-in docs/openapi.json");
    assert_eq!(
        oapi, checked_in_oapi,
        "live GET /api/openapi.json must match checked-in docs/openapi.json"
    );

    // 11b. Exhaustive live route-mount check: EVERY documented (method, path) in OpenAPI 3.1.0
    // MUST resolve on the mounted Axum router (zero 404 / zero 405 drift).
    let oapi_paths = oapi["paths"].as_object().expect("openapi paths object");
    assert_eq!(oapi_paths.len(), 51, "expected exact 51 OpenAPI paths");
    for required_intel_path in [
        "/api/intel/suite",
        "/api/intel/manipulation",
        "/api/intel/radar",
        "/api/intel/live-news",
        "/api/intel/sync",
        "/api/intel/feed-mode",
    ] {
        assert!(
            oapi_paths.contains_key(required_intel_path),
            "OpenAPI missing required live-intel path {required_intel_path}"
        );
    }
    for (path, methods_val) in oapi_paths {
        let methods = methods_val.as_object().expect("methods object");
        for method_lc in methods.keys() {
            let method = method_lc.to_ascii_uppercase();
            let body = if method == "POST" { Some("{") } else { None };
            let (route_st, route_body) = send_http(addr, &method, path, body, None).await;
            assert!(
                route_st != 404 && route_st != 405,
                "OpenAPI documented route {method} {path} returned HTTP {route_st} (body: {route_body})"
            );
        }
    }

    // 11b-2. GET /api/strategy-ide MUST expose all 7 Tony/Sin/twalteur Pine presets
    let (st_ide, body_ide) = send_http(addr, "GET", "/api/strategy-ide", None, None).await;
    assert_eq!(st_ide, 200, "GET /api/strategy-ide failed: {body_ide}");
    let ide_json: Value = serde_json::from_str(&body_ide).unwrap();
    let presets = ide_json["tony_suite_presets"]
        .as_array()
        .expect("tony_suite_presets array on /api/strategy-ide");
    assert_eq!(presets.len(), 7, "expected all 7 Tony/Sin Pine presets");

    // 11c. Unknown /api/* routes MUST return 404 JSON (never 200 HTML SPA fallback)
    let (st_404, body_404) =
        send_http(addr, "GET", "/api/nonexistent-route-verify-404", None, None).await;
    assert_eq!(st_404, 404, "unknown /api/* route must return 404, got {st_404}: {body_404}");
    let json_404: Value = serde_json::from_str(&body_404)
        .expect("unknown /api/* 404 body must be valid JSON");
    assert_eq!(json_404["code"], "API_NOT_FOUND");

    // 11d. POST /api/paper/order MUST fail closed with 403 on live execution attempts
    for live_payload in [
        json!({
            "symbol": "XAUUSD",
            "side": "BUY",
            "stop_loss": "2640.0",
            "take_profit": "2680.0",
            "mode": "live"
        }),
        json!({
            "symbol": "XAUUSD",
            "side": "BUY",
            "stop_loss": "2640.0",
            "take_profit": "2680.0",
            "mode": "paper",
            "is_live_order_attempt": true
        }),
    ] {
        let body_str = live_payload.to_string();
        let (st_live, resp_live) =
            send_http(addr, "POST", "/api/paper/order", Some(&body_str), None).await;
        assert_eq!(
            st_live, 403,
            "live order attempt {body_str} must fail closed with 403, got {st_live}: {resp_live}"
        );
    }

    // 12. GET /api/mcp/manifest (exact 32 tools)
    let (st, body) = send_http(addr, "GET", "/api/mcp/manifest", None, None).await;
    assert_eq!(st, 200, "GET /api/mcp/manifest failed: {body}");
    let manifest: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(manifest["server_name"], "traddy-mcp");
    assert_eq!(manifest["live_orders_barred_off_mcp"], true);
    assert_eq!(manifest["api_cost_usd"], 0.0);
    assert_eq!(manifest["tool_count"], 32);
    assert_eq!(manifest["tools"].as_array().unwrap().len(), 32);
    assert!(manifest["client_configs"]["claude_desktop"].is_string());
    assert!(manifest["client_configs"]["cursor_http"].is_string());
    assert!(manifest["client_configs"]["openclaw"].is_string());
}

#[tokio::test]
async fn vibe_upgrade_strict_multitenant_desk_and_outbox_isolation() {
    let bind: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let runtime = Arc::new(
        EnterpriseRuntime::for_enterprise(
            DeploymentMode::SaasPooled,
            bind,
            ".",
            None,
            TEST_ISSUER,
            TEST_AUDIENCE,
            Some(TEST_HS256_SECRET.to_vec()),
            None,
            Some(TEST_MASTER_KEK),
            None,
            None,
        )
        .expect("enterprise runtime"),
    );

    let now_ms = chrono::Utc::now().timestamp_millis();
    for (tid, name) in [("tenant_alpha", "Alpha Desk"), ("tenant_beta", "Beta Desk")] {
        let t = TenantId::new(tid).unwrap();
        runtime
            .tenant_directory
            .provision_tenant(&t, name, "institutional", TenantQuotaPolicy::default(), now_ms)
            .unwrap();
        runtime
            .tenant_directory
            .transition_state(
                &t,
                traddy_tenancy::TenantLifecycleState::Active,
                now_ms + 1,
            )
            .unwrap();
    }

    let jwt_a = mint_jwt("tenant_alpha", "alice@alpha.test", vec![Role::Trader], "jti-a-1");
    let jwt_b = mint_jwt("tenant_beta", "bob@beta.test", vec![Role::Trader], "jti-b-1");

    let app = build_enterprise_router(Arc::clone(&runtime));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    // Unauthenticated request to new Vibe API MUST fail closed with 401
    let (st, _) = send_http(addr, "GET", "/api/desk/runs", None, None).await;
    assert_eq!(st, 401);

    // Tenant A runs a desk committee, a scheduled playbook, and creates a custom alert rule
    let desk_a = json!({
        "preset_id": "investment_committee",
        "symbol": "XAUUSD",
        "prompt": "Tenant Alpha confidential thesis"
    })
    .to_string();
    let (st, body) = send_http(addr, "POST", "/api/desk/run", Some(&desk_a), Some(&jwt_a)).await;
    assert_eq!(st, 200, "Tenant A desk run failed: {body}");
    let rec_a: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(rec_a["tenant_id"], "tenant_alpha");

    let pb_a = json!({ "playbook_id": "premarket_brief", "symbol": "XAUUSD" }).to_string();
    let (st, body) = send_http(
        addr,
        "POST",
        "/api/schedule/playbooks/run",
        Some(&pb_a),
        Some(&jwt_a),
    )
    .await;
    assert_eq!(st, 200, "Tenant A playbook failed: {body}");
    let del_a: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(del_a["tenant_id"], "tenant_alpha");

    let rule_a = json!({
        "name": "Tenant Alpha Secret Rule",
        "trigger_kind": "SCORE_ABOVE",
        "threshold": 55.0,
        "channel": "DRY_RUN_OUTBOX",
        "enabled": true
    })
    .to_string();
    let (st, _) = send_http(
        addr,
        "POST",
        "/api/schedule/alerts",
        Some(&rule_a),
        Some(&jwt_a),
    )
    .await;
    assert_eq!(st, 200);

    // Tenant B MUST see ZERO desk runs, ZERO outbox deliveries, and NONE of Tenant A's custom rules!
    let (st, body) = send_http(addr, "GET", "/api/desk/runs", None, Some(&jwt_b)).await;
    assert_eq!(st, 200);
    let runs_b: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(runs_b["runs"].as_array().unwrap().len(), 0);

    let (st, body) = send_http(addr, "GET", "/api/schedule/state", None, Some(&jwt_b)).await;
    assert_eq!(st, 200);
    let sched_b: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(sched_b["outbox"].as_array().unwrap().len(), 0);
    assert!(!sched_b["alert_rules"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["name"] == "Tenant Alpha Secret Rule"));

    // Tenant B executes its own desk run -> Tenant A must remain isolated from Tenant B
    let desk_b = json!({
        "preset_id": "risk_committee",
        "symbol": "US30",
        "prompt": "Tenant Beta risk review"
    })
    .to_string();
    let (st, body) = send_http(addr, "POST", "/api/desk/run", Some(&desk_b), Some(&jwt_b)).await;
    assert_eq!(st, 200, "Tenant B desk run failed: {body}");
    let rec_b: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(rec_b["tenant_id"], "tenant_beta");

    let (st, body) = send_http(addr, "GET", "/api/desk/runs", None, Some(&jwt_a)).await;
    assert_eq!(st, 200);
    let runs_a: Value = serde_json::from_str(&body).unwrap();
    let runs_a_arr = runs_a["runs"].as_array().unwrap();
    assert_eq!(runs_a_arr.len(), 1);
    assert_eq!(runs_a_arr[0]["preset_id"], "investment_committee");
    assert_eq!(runs_a_arr[0]["tenant_id"], "tenant_alpha");
}

#[test]
fn traddy_mcp_stdio_roundtrip_and_live_order_prohibition() {
    let bin = env!("CARGO_BIN_EXE_traddy-mcp");
    let mut child = Command::new(bin)
        .args(["--transport", "stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn traddy-mcp stdio");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);

    fn send_and_read(
        stdin: &mut std::process::ChildStdin,
        reader: &mut BufReader<std::process::ChildStdout>,
        msg: Value,
    ) -> Value {
        writeln!(stdin, "{}", serde_json::to_string(&msg).unwrap()).unwrap();
        stdin.flush().unwrap();
        let mut line = String::new();
        reader.read_line(&mut line).expect("read mcp line");
        serde_json::from_str(&line).expect("parse mcp response json")
    }

    // 1. initialize
    let init_resp = send_and_read(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": { "name": "vibe-gate-test", "version": "1.0.0" }
            }
        }),
    );
    assert_eq!(init_resp["id"], 1);
    assert_eq!(init_resp["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(init_resp["result"]["serverInfo"]["name"], "traddy-mcp");

    // 2. notifications/initialized (must NOT produce a response; verified by next ping id == 2)
    writeln!(
        stdin,
        "{}",
        serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }))
        .unwrap()
    )
    .unwrap();
    stdin.flush().unwrap();

    // 3. ping
    let ping_resp = send_and_read(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "ping"
        }),
    );
    assert_eq!(ping_resp["id"], 2);
    assert_eq!(ping_resp["result"], json!({}));

    // 4. tools/list -> exact 32 live tools
    let list_resp = send_and_read(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/list"
        }),
    );
    let tools = list_resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 32, "traddy-mcp must expose exact 32 tools");
    for expected in [
        "get_market_state",
        "portfolio_risk_xray",
        "brinson_attribution",
        "propose_portfolio_rebalance",
        "analyze_options_payoff",
        "run_alpha_bench",
        "run_desk",
        "run_shadow_account",
        "simulate_paper_order",
        "get_manipulation_zones",
        "get_tony_apex_vfi",
        "get_crystal_ball_prediction",
        "get_sin_session_plans",
        "get_setup_radar",
        "get_live_drive_news",
    ] {
        assert!(
            tools.iter().any(|t| t["name"] == expected && t["inputSchema"].is_object()),
            "missing tool {expected}"
        );
    }

    // 4b. Call all 6 offline WAL deterministic Unfair Edge MCP tools
    for (req_id, tool_name, args) in [
        (51, "get_manipulation_zones", json!({ "symbol": "XAUUSD", "tf": "M5" })),
        (52, "get_tony_apex_vfi", json!({ "symbol": "XAUUSD", "tf": "M5" })),
        (53, "get_crystal_ball_prediction", json!({ "symbol": "XAUUSD", "tf": "M5" })),
        (54, "get_sin_session_plans", json!({ "symbol": "XAUUSD", "tf": "M5", "mode": "BALANCED" })),
        (55, "get_setup_radar", json!({})),
        (56, "get_live_drive_news", json!({})),
    ] {
        let resp = send_and_read(
            &mut stdin,
            &mut reader,
            json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "method": "tools/call",
                "params": {
                    "name": tool_name,
                    "arguments": args
                }
            }),
        );
        assert_eq!(resp["id"], req_id);
        assert_eq!(
            resp["result"]["isError"], false,
            "MCP tool {tool_name} failed: {resp}"
        );
        assert!(resp["result"]["structuredContent"].is_object());
    }

    // 5. tools/call -> portfolio_risk_xray
    let xray_resp = send_and_read(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "portfolio_risk_xray",
                "arguments": { "confidence": 0.95 }
            }
        }),
    );
    assert_eq!(xray_resp["id"], 4);
    assert_eq!(xray_resp["result"]["isError"], false);
    assert_eq!(
        xray_resp["result"]["structuredContent"]["provenance"],
        "SYNTHETIC_MULTI_ASSET_BASKET"
    );
    assert!(xray_resp["result"]["content"][0]["text"].is_string());

    // 5b. tools/call -> brinson_attribution (exact residual-free Carino linking)
    let attr_resp = send_and_read(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 41,
            "method": "tools/call",
            "params": {
                "name": "brinson_attribution",
                "arguments": { "periods": 4 }
            }
        }),
    );
    assert_eq!(attr_resp["id"], 41);
    assert_eq!(attr_resp["result"]["isError"], false);
    assert!(
        attr_resp["result"]["structuredContent"]["linked"]["identity_residual"]
            .as_f64()
            .unwrap()
            .abs()
            < 1e-10
    );

    // 5c. tools/call -> propose_portfolio_rebalance (strictly value-only, zero orders)
    let reb_resp = send_and_read(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 42,
            "method": "tools/call",
            "params": {
                "name": "propose_portfolio_rebalance",
                "arguments": {
                    "total_equity_usd": 100000.0,
                    "target_weights": { "XAUUSD": 0.40, "US30": 0.30, "EURUSD": 0.30 }
                }
            }
        }),
    );
    assert_eq!(reb_resp["id"], 42);
    assert_eq!(reb_resp["result"]["isError"], false);
    assert_eq!(
        reb_resp["result"]["structuredContent"]["value_only_proposal"],
        true
    );
    assert_eq!(
        reb_resp["result"]["structuredContent"]["executes_orders"],
        false
    );

    // 6. tools/call -> simulate_paper_order (local paper simulation ONLY)
    let sim_resp = send_and_read(
        &mut stdin,
        &mut reader,
        json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "simulate_paper_order",
                "arguments": { "symbol": "XAUUSD", "side": "BUY", "risk_pct": 0.5 }
            }
        }),
    );
    assert_eq!(sim_resp["id"], 5);
    assert_eq!(
        sim_resp["result"]["structuredContent"]["execution_mode"],
        "LOCAL_PAPER_SIMULATION_ONLY"
    );
    assert_eq!(
        sim_resp["result"]["structuredContent"]["live_broker_touched"],
        false
    );

    // 7. tools/call -> barred live order tools MUST return JSON-RPC error -32601
    for forbidden in ["place_live_order", "execute_live_trade"] {
        let err_resp = send_and_read(
            &mut stdin,
            &mut reader,
            json!({
                "jsonrpc": "2.0",
                "id": 6,
                "method": "tools/call",
                "params": {
                    "name": forbidden,
                    "arguments": { "symbol": "XAUUSD", "side": "BUY", "qty": 1.0 }
                }
            }),
        );
        assert_eq!(err_resp["error"]["code"], -32601);
        assert!(err_resp["error"]["message"]
            .as_str()
            .unwrap()
            .to_ascii_lowercase()
            .contains("barred"));
    }

    drop(stdin);
    let status = child.wait().expect("wait traddy-mcp");
    assert!(status.success(), "traddy-mcp exited with {status}");
}

#[tokio::test]
async fn traddy_mcp_http_transport_health_and_jsonrpc() {
    let probe = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);

    let bind = format!("127.0.0.1:{port}");
    let bin = env!("CARGO_BIN_EXE_traddy-mcp");
    let mut child = Command::new(bin)
        .args(["--transport", "http", "--bind", &bind])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn traddy-mcp http");

    let addr: SocketAddr = bind.parse().unwrap();
    // Wait briefly for HTTP listener to bind
    let mut ready = false;
    for _ in 0..40 {
        if TcpStream::connect(addr).await.is_ok() {
            ready = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(ready, "traddy-mcp HTTP failed to start on {bind}");

    // GET /health
    let (st, body) = send_http(addr, "GET", "/health", None, None).await;
    assert_eq!(st, 200, "GET /health failed: {body}");
    let health: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(health["server"], "traddy-mcp");
    assert_eq!(health["tool_count"], 32);
    assert_eq!(health["live_orders_barred_off_mcp"], true);

    // POST /mcp notifications/initialized -> 202 Accepted
    let notif = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }).to_string();
    let (st, _) = send_http(addr, "POST", "/mcp", Some(&notif), None).await;
    assert_eq!(st, 202);

    // POST /mcp tools/call -> list_desk_presets
    let call = json!({
        "jsonrpc": "2.0",
        "id": 99,
        "method": "tools/call",
        "params": { "name": "list_desk_presets", "arguments": {} }
    })
    .to_string();
    let (st, body) = send_http(addr, "POST", "/mcp", Some(&call), None).await;
    assert_eq!(st, 200, "POST /mcp failed: {body}");
    let resp: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(resp["id"], 99);
    assert_eq!(
        resp["result"]["structuredContent"]["presets"]
            .as_array()
            .unwrap()
            .len(),
        6
    );

    // POST /mcp with untrusted Origin MUST fail closed with 403 Forbidden (DNS rebinding / CSRF guard)
    let mut evil_stream = TcpStream::connect(addr).await.expect("connect evil origin");
    let evil_req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://evil.attacker.example\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        call.len(),
        call
    );
    evil_stream.write_all(evil_req.as_bytes()).await.unwrap();
    let mut evil_raw = Vec::new();
    evil_stream.read_to_end(&mut evil_raw).await.unwrap();
    let evil_text = String::from_utf8_lossy(&evil_raw);
    assert!(
        evil_text.starts_with("HTTP/1.1 403"),
        "expected HTTP 403 for untrusted Origin on POST /mcp, got: {evil_text}"
    );

    // POST /mcp with trusted loopback Origin MUST succeed with 200 OK
    let mut ok_stream = TcpStream::connect(addr).await.expect("connect ok origin");
    let ok_req = format!(
        "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://127.0.0.1:8787\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        call.len(),
        call
    );
    ok_stream.write_all(ok_req.as_bytes()).await.unwrap();
    let mut ok_raw = Vec::new();
    ok_stream.read_to_end(&mut ok_raw).await.unwrap();
    let ok_text = String::from_utf8_lossy(&ok_raw);
    assert!(
        ok_text.starts_with("HTTP/1.1 200"),
        "expected HTTP 200 for loopback Origin on POST /mcp, got: {ok_text}"
    );

    let _ = child.kill();
    let _ = child.wait();
}

#[tokio::test]
async fn live_mode_preserves_spot_futures_basis_separation_vetoes_stale_bars_and_enforces_egress_and_prop_lock() {
    use rust_decimal_macros::dec;
    use traddy_domain::{Candle, Timeframe};
    use traddy_market_data::live_feeds::{
        BoxFeedFuture, CalendarImpact, DriveNewsBundle, FeedError, FeedSourceHealth,
        InstitutionalOrderLevel, LiveNewsHeadline, LiveSymbolMtfBundle, MarketFeedAdapter,
        OrderFlowLevelKind, RawCalendarItem,
    };
    use traddy_market_data::resample_causal;

    struct DeterministicLiveAdapter {
        gc_latest_close_ms: i64,
        red_event_release_ms: i64,
    }

    impl MarketFeedAdapter for DeterministicLiveAdapter {
        fn fetch_all_drive_news<'a>(
            &'a self,
            mode: DeploymentMode,
            egress_opt_in: Option<bool>,
        ) -> BoxFeedFuture<'a, DriveNewsBundle> {
            Box::pin(async move {
                traddy_market_data::live_feeds::enforce_egress_policy(mode, egress_opt_in)?;
                let now_ms = chrono::Utc::now().timestamp_millis();
                Ok(DriveNewsBundle {
                    forexfactory_items: vec![RawCalendarItem {
                        source_id: "forexfactory_calendar".into(),
                        event_id: "ff_nfp".into(),
                        title: "Non-Farm Employment Change".into(),
                        country: "USD".into(),
                        release_time_ms: self.red_event_release_ms,
                        fetched_at_ms: now_ms,
                        impact: CalendarImpact::High,
                        impact_raw: "High".into(),
                        actual_raw: "".into(),
                        forecast_raw: "195K".into(),
                        previous_raw: "180K".into(),
                        actual_value: None,
                        forecast_value: Some(195.0),
                        previous_value: Some(180.0),
                        unit: "K".into(),
                        actual_unit: "".into(),
                        forecast_unit: "K".into(),
                        previous_unit: "K".into(),
                        url: None,
                    }],
                    myfxbook_items: Vec::new(),
                    headlines: vec![LiveNewsHeadline {
                        headline_id: "wh_1".into(),
                        source_id: "whitehouse_presidential".into(),
                        category: "PRESIDENTIAL".into(),
                        title: "White House announces reciprocal tariff order impacting gold and FX".into(),
                        summary: "Executive order signed.".into(),
                        link: "https://www.whitehouse.gov/news/tariff-order".into(),
                        published_at_ms: now_ms - 60_000,
                        fetched_at_ms: now_ms,
                        platform_brand: "WHITE_HOUSE".into(),
                        shock_tier: "EXECUTIVE_TARIFF_SHOCK".into(),
                        affected_symbols: vec!["GC".into(), "XAUUSD".into(), "EURUSD".into()],
                        fast_edge_priority: 96,
                    }],
                    orderflow_levels: vec![InstitutionalOrderLevel {
                        level_id: "of_gc_1".into(),
                        symbol: "GC".into(),
                        kind: OrderFlowLevelKind::RestingBid,
                        price: 2648.0,
                        price_decimal: dec!(2648.00),
                        size_text: Some("$250m".into()),
                        note: "Real-money resting bids".into(),
                        source_id: "forexlive_orders".into(),
                        source_url: "https://www.forexlive.com/orders/gc".into(),
                        headline_id: "wh_1".into(),
                        published_at_ms: now_ms - 60_000,
                    }],
                    source_health: vec![FeedSourceHealth {
                        source_id: "whitehouse_presidential".into(),
                        platform_brand: "WHITE_HOUSE".into(),
                        url: "https://www.whitehouse.gov/news/feed/".into(),
                        ok: true,
                        http_status: Some(200),
                        items_parsed: 1,
                        latency_ms: 12,
                        cache_hit_304: false,
                        error: None,
                    }],
                    fetched_at_ms: now_ms,
                })
            })
        }

        fn fetch_live_mtf_bars<'a>(
            &'a self,
            symbol: &'a str,
            mode: DeploymentMode,
            egress_opt_in: Option<bool>,
        ) -> BoxFeedFuture<'a, LiveSymbolMtfBundle> {
            let sym = symbol.trim().to_ascii_uppercase();
            let latest_close = self.gc_latest_close_ms;
            Box::pin(async move {
                traddy_market_data::live_feeds::enforce_egress_policy(mode, egress_opt_in)?;
                match sym.as_str() {
                    "XAUUSD" => {
                        return Err(FeedError::NoDirectPublicSpotFeed {
                            symbol: "XAUUSD".into(),
                            proxy_symbol: "GC".into(),
                        });
                    }
                    "XAGUSD" => {
                        return Err(FeedError::NoDirectPublicSpotFeed {
                            symbol: "XAGUSD".into(),
                            proxy_symbol: "SI".into(),
                        });
                    }
                    "MNQ" => {
                        return Err(FeedError::NoDirectPublicSpotFeed {
                            symbol: "MNQ".into(),
                            proxy_symbol: "NQ".into(),
                        });
                    }
                    _ => {}
                }
                let count = 96usize;
                let start_open = latest_close - (count as i64) * 300_000;
                let mut m5 = Vec::with_capacity(count);
                for i in 0..count {
                    let open_t = start_open + (i as i64) * 300_000;
                    let base = dec!(2640.00) + rust_decimal::Decimal::from(i as i64) * dec!(0.20);
                    m5.push(Candle {
                        symbol: sym.clone(),
                        timeframe: Timeframe::M5,
                        open_time_ms: open_t,
                        close_time_ms: open_t + 300_000,
                        open: base,
                        high: base + dec!(1.20),
                        low: base - dec!(0.80),
                        close: base + dec!(0.50),
                        volume: dec!(300),
                        spread_ticks: 2,
                        is_closed: true,
                        source: "YAHOO_PUBLIC_DELAYED".into(),
                        is_synthetic: false,
                    });
                }
                let m15 = resample_causal(&m5, Timeframe::M15);
                let m30 = resample_causal(&m5, Timeframe::M30);
                let h1 = resample_causal(&m5, Timeframe::H1);
                let h4 = resample_causal(&m5, Timeframe::H4);
                let d1 = h4.clone();
                Ok(LiveSymbolMtfBundle {
                    symbol: sym,
                    upstream_ticker: "GC=F".into(),
                    m5_bars: m5,
                    m15_bars: m15,
                    m30_bars: m30,
                    h1_bars: h1,
                    h4_bars: h4,
                    d1_bars: d1,
                    rollover_jump_warning: false,
                    fetched_at_ms: chrono::Utc::now().timestamp_millis(),
                })
            })
        }
    }

    // (A) Enterprise OnPremAirGapped & SaasPooled (without opt-in) MUST hard-reject POST /api/intel/sync with HTTP 403
    for (mode, expected_code) in [
        (DeploymentMode::OnPremAirGapped, "AIRGAP_EGRESS_BLOCKED"),
        (DeploymentMode::SaasPooled, "EXTERNAL_EGRESS_DISABLED_BY_POLICY"),
    ] {
        let bind: SocketAddr = "127.0.0.1:0".parse().unwrap();
        let rt = Arc::new(
            EnterpriseRuntime::for_enterprise(
                mode,
                bind,
                ".",
                None,
                TEST_ISSUER,
                TEST_AUDIENCE,
                Some(TEST_HS256_SECRET.to_vec()),
                None,
                Some(TEST_MASTER_KEK),
                None,
                None,
            )
            .expect("init enterprise runtime"),
        );
        let t_egress = TenantId::new("bank_airgap").unwrap();
        let now_e = chrono::Utc::now().timestamp_millis();
        let _ = rt.tenant_directory.provision_tenant(
            &t_egress,
            "Airgap Bank",
            "institutional",
            TenantQuotaPolicy::default(),
            now_e,
        );
        let _ = rt.tenant_directory.transition_state(
            &t_egress,
            traddy_tenancy::TenantLifecycleState::Active,
            now_e + 1,
        );
        let app = build_enterprise_router(rt);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let jwt = mint_jwt(
            "bank_airgap",
            "trader@bank",
            vec![Role::Trader],
            "jti-egress-1",
        );
        let (st, body) = send_http(addr, "POST", "/api/intel/sync", Some("{}"), Some(&jwt)).await;
        assert_eq!(st, 403, "expected 403 for {mode:?}, got {st}: {body}");
        let err_json: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(err_json["error_code"], expected_code);
    }

    // (B) DesktopLocal with fresh (<30m delayed) GC bars, XAUUSD basis separation, and Red-Folder Prop-Lock
    let wall_now = chrono::Utc::now().timestamp_millis();
    let engine = SupervisorEngine::bootstrap_offline_vertical_slice(".").expect("bootstrap");
    let mut rt_local = EnterpriseRuntime::for_desktop_local(
        Arc::new(Mutex::new(engine)),
        traddy_supervisor::LoopbackAuthConfig::default(),
    )
    .expect("desktop runtime");
    rt_local.set_feed_adapter_for_testing(Arc::new(DeterministicLiveAdapter {
        gc_latest_close_ms: wall_now - 8 * 60_000, // 8m delayed (<30m fresh!)
        red_event_release_ms: wall_now + 6 * 60_000, // T-6m inside T-15m..T+5m Red-Folder blackout!
    }));
    let app_local = build_enterprise_router(Arc::new(rt_local));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app_local).await.unwrap();
    });

    // Switch feed mode to LIVE_PUBLIC_DELAYED (strict_prop_blackout_lock = false initially)
    let mode_req = json!({
        "feed_mode": "LIVE_PUBLIC_DELAYED",
        "strict_prop_blackout_lock": false
    })
    .to_string();
    let (st, body) = send_http(addr, "POST", "/api/intel/feed-mode", Some(&mode_req), None).await;
    assert_eq!(st, 200, "POST /api/intel/feed-mode failed: {body}");

    // Sync news + GC live bars
    let sync_req = json!({ "symbols": ["GC", "XAUUSD"] }).to_string();
    let (st, body) = send_http(addr, "POST", "/api/intel/sync", Some(&sync_req), None).await;
    assert_eq!(st, 200, "POST /api/intel/sync failed: {body}");
    let sync_json: Value = serde_json::from_str(&body).unwrap();
    assert_eq!(sync_json["feed_mode"], "LIVE_PUBLIC_DELAYED");

    // Basis separation check: XAUUSD in LIVE_PUBLIC_DELAYED MUST return NO_DIRECT_PUBLIC_SPOT_FEED + proxy_symbol="GC"
    let xau_ord = json!({
        "account_id": "LOCAL-PAPER-01",
        "symbol": "XAUUSD",
        "side": "BUY",
        "stop_loss": "2640.00",
        "take_profit": "2680.00",
        "mode": "paper"
    })
    .to_string();
    let (st_xau, body_xau) = send_http(addr, "POST", "/api/paper/order", Some(&xau_ord), None).await;
    assert_eq!(st_xau, 422, "XAUUSD without direct spot feed must reject with 422: {body_xau}");
    let xau_err: Value = serde_json::from_str(&body_xau).unwrap();
    assert_eq!(xau_err["error_code"], "NO_DIRECT_PUBLIC_SPOT_FEED");
    assert_eq!(xau_err["proxy_symbol"], "GC");

    // GC with <30m delayed bar succeeds when strict_prop_blackout_lock is false on LOCAL-PAPER-01
    let gc_ord = json!({
        "account_id": "LOCAL-PAPER-01",
        "symbol": "GC",
        "side": "BUY",
        "stop_loss": "2657.60",
        "take_profit": "2665.60",
        "risk_pct": "0.75",
        "mode": "paper"
    })
    .to_string();
    let (st_gc, body_gc) = send_http(addr, "POST", "/api/paper/order", Some(&gc_ord), None).await;
    assert_eq!(st_gc, 200, "fresh <30m GC paper order should pass: {body_gc}");

    // Enabling strict_prop_blackout_lock during active Red-Folder Blackout MUST veto paper orders via RiskGate!
    let lock_req = json!({
        "feed_mode": "LIVE_PUBLIC_DELAYED",
        "strict_prop_blackout_lock": true
    })
    .to_string();
    let (st_lk, _) = send_http(addr, "POST", "/api/intel/feed-mode", Some(&lock_req), None).await;
    assert_eq!(st_lk, 200);

    let (st_blk, body_blk) = send_http(addr, "POST", "/api/paper/order", Some(&gc_ord), None).await;
    assert_eq!(st_blk, 422, "strict_prop_blackout_lock must veto order during Red-Folder window: {body_blk}");
    assert!(
        body_blk.to_ascii_uppercase().contains("BLACKOUT")
            || body_blk.to_ascii_uppercase().contains("NEWS"),
        "expected news blackout veto reason in {body_blk}"
    );

    // Verify /api/intel/{suite,manipulation,radar,live-news} all return rich live payloads
    for get_path in [
        "/api/intel/suite?symbol=GC&tf=M5",
        "/api/intel/manipulation?symbol=GC&tf=M5",
        "/api/intel/radar",
        "/api/intel/live-news",
    ] {
        let (st_i, body_i) = send_http(addr, "GET", get_path, None, None).await;
        assert_eq!(st_i, 200, "GET {get_path} failed: {body_i}");
    }

    // (C) Stale >= 30m weekend/delayed bar MUST trigger QUOTE_STALE veto on POST /api/paper/order!
    let engine_stale = SupervisorEngine::bootstrap_offline_vertical_slice(".").expect("bootstrap");
    let mut rt_stale = EnterpriseRuntime::for_desktop_local(
        Arc::new(Mutex::new(engine_stale)),
        traddy_supervisor::LoopbackAuthConfig::default(),
    )
    .expect("desktop runtime stale");
    rt_stale.set_feed_adapter_for_testing(Arc::new(DeterministicLiveAdapter {
        gc_latest_close_ms: wall_now - 45 * 60_000, // 45m old (>= 30m stale!)
        red_event_release_ms: wall_now + 6 * 3_600_000, // no blackout
    }));
    let app_stale = build_enterprise_router(Arc::new(rt_stale));
    let listener_stale = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr_stale = listener_stale.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener_stale, app_stale).await.unwrap();
    });

    let _ = send_http(addr_stale, "POST", "/api/intel/feed-mode", Some(&mode_req), None).await;
    let _ = send_http(
        addr_stale,
        "POST",
        "/api/intel/sync",
        Some(&json!({ "symbols": ["GC"] }).to_string()),
        None,
    )
    .await;
    let (st_stale, body_stale) =
        send_http(addr_stale, "POST", "/api/paper/order", Some(&gc_ord), None).await;
    assert_eq!(st_stale, 422, "45m stale live bar must veto order: {body_stale}");
    assert!(
        body_stale.contains("QUOTE_STALE") || body_stale.to_ascii_uppercase().contains("STALE"),
        "expected QUOTE_STALE veto in {body_stale}"
    );
}

