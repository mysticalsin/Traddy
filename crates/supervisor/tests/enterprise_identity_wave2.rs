//! Wave 2 enterprise identity & operability gate (real TCP server, `SaasPooled`):
//! - OIDC JWKS: public discovery doc, pooled-SaaS rotation requires SuperAdmin, kid-addressed
//!   EdDSA JWTs verify end-to-end, retired kids are rejected.
//! - SCIM 2.0: tenant-isolated provisioning, uniqueness 409, deactivation => 401 for every
//!   credential of that principal (API key AND JWT), live WebSocket kick (Close 4401).
//! - Tenant directory: own-tenant scope vs SuperAdmin scope, FSM-validated lifecycle, self-lockout guard.
//! - Trace spans are tenant-filtered; Copilot is read-only, `$0.00`, DLP-redacted, never executes orders.
//! - `/ws/stream` bidirectional control frames (`replay_step`, RBAC-gated for Viewers).

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use traddy_domain::{DeploymentMode, TenantId};
use traddy_supervisor::{build_enterprise_router, EnterpriseRuntime};
use traddy_tenancy::{AuthService, Role, TenantJwtClaims, TenantQuotaPolicy};

const ISS: &str = "https://idp.tier1-bank.test";
const AUD: &str = "traddy-enterprise-api";
const HS: &[u8] = b"traddy-enterprise-test-hs256-secret-key-32bytes!";
const KEK: &[u8] = b"traddy-enterprise-test-master-kek-material-32bytes!";

fn claims(tid: &str, sub: &str, roles: Vec<Role>, jti: &str) -> TenantJwtClaims {
    let now_s = chrono::Utc::now().timestamp();
    TenantJwtClaims {
        sub: sub.into(),
        tid: tid.into(),
        roles,
        iss: ISS.into(),
        aud: AUD.into(),
        jti: jti.into(),
        iat: now_s - 5,
        nbf: Some(now_s - 5),
        exp: now_s + 3600,
    }
}

fn hs(tid: &str, sub: &str, roles: Vec<Role>, jti: &str) -> String {
    AuthService::sign_hs256_jwt(&claims(tid, sub, roles, jti), HS).expect("sign")
}

async fn http(addr: SocketAddr, method: &str, path: &str, body: Option<&str>, bearer: Option<&str>) -> (u16, String) {
    let mut s = TcpStream::connect(addr).await.expect("connect");
    let payload = body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        payload.len()
    );
    if let Some(t) = bearer {
        req.push_str(&format!("Authorization: Bearer {t}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(payload);
    s.write_all(req.as_bytes()).await.expect("write");
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.expect("read");
    let text = String::from_utf8_lossy(&raw).to_string();
    let (head, rest) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let code = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .unwrap_or(500);
    // Handle chunked transfer-encoding by extracting the JSON object span.
    let body = match (rest.find('{'), rest.rfind('}')) {
        (Some(a), Some(b)) if b >= a => rest[a..=b].to_string(),
        _ => rest.to_string(),
    };
    (code, body)
}

fn j(body: &str) -> serde_json::Value {
    serde_json::from_str(body).unwrap_or(serde_json::Value::Null)
}

/// Minimal RFC 6455 client: masked text frame writer + unmasked server frame reader.
async fn ws_send_text(s: &mut TcpStream, text: &str) {
    let payload = text.as_bytes();
    let mut frame = vec![0x81u8];
    let mask = [0x12u8, 0x34, 0x56, 0x78];
    if payload.len() < 126 {
        frame.push(0x80 | payload.len() as u8);
    } else {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
    s.write_all(&frame).await.expect("ws write");
}

/// Reads server frames until one satisfies `pred` or a Close arrives. Returns (opcode, payload).
async fn ws_read_until(s: &mut TcpStream, pred: impl Fn(&str) -> bool, timeout: Duration) -> Option<(u8, Vec<u8>)> {
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return None;
        }
        let mut hdr = [0u8; 2];
        match tokio::time::timeout(remaining, s.read_exact(&mut hdr)).await {
            Ok(Ok(_)) => {}
            _ => return None,
        }
        let opcode = hdr[0] & 0x0f;
        let mut len = u64::from(hdr[1] & 0x7f);
        if len == 126 {
            let mut b = [0u8; 2];
            s.read_exact(&mut b).await.ok()?;
            len = u64::from(u16::from_be_bytes(b));
        } else if len == 127 {
            let mut b = [0u8; 8];
            s.read_exact(&mut b).await.ok()?;
            len = u64::from_be_bytes(b);
        }
        let mut payload = vec![0u8; len as usize];
        s.read_exact(&mut payload).await.ok()?;
        if opcode == 0x8 {
            return Some((opcode, payload));
        }
        if opcode == 0x1 && pred(&String::from_utf8_lossy(&payload)) {
            return Some((opcode, payload));
        }
    }
}

async fn ws_connect(addr: SocketAddr, ticket: &str) -> TcpStream {
    let mut s = TcpStream::connect(addr).await.expect("ws connect");
    let req = format!(
        "GET /ws/stream?ticket={ticket} HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: http://127.0.0.1:8787\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    s.write_all(req.as_bytes()).await.expect("ws hs");
    // Read handshake response headers byte-wise until CRLFCRLF so no frame bytes are consumed.
    let mut head = Vec::new();
    let mut b = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        s.read_exact(&mut b).await.expect("hs read");
        head.push(b[0]);
    }
    let text = String::from_utf8_lossy(&head);
    assert!(text.starts_with("HTTP/1.1 101"), "ws upgrade failed: {text}");
    s
}

#[tokio::test]
async fn wave2_identity_scim_tenants_traces_copilot_and_ws_control_e2e() {
    let tmp = std::env::temp_dir().join(format!("traddy_wave2_{}", uuid::Uuid::new_v4().simple()));
    let data_dir = tmp.to_string_lossy().to_string();
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| ".".into());
    let rt = Arc::new(
        EnterpriseRuntime::for_enterprise(
            DeploymentMode::SaasPooled,
            "127.0.0.1:0".parse().expect("addr"),
            &root,
            Some(&data_dir),
            ISS,
            AUD,
            Some(HS.to_vec()),
            None,
            Some(KEK),
            Some(TenantQuotaPolicy {
                requests_per_sec: 500,
                burst_capacity: 1_000,
                max_concurrent_ws: 16,
                max_storage_mb: 1024,
                max_llm_budget_usd_cents: 0,
            }),
            None,
        )
        .expect("boot"),
    );
    let app = build_enterprise_router(Arc::clone(&rt));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

    let alpha_admin = hs("bank_alpha", "alice@alpha.bank", vec![Role::TenantAdmin], "w2-alpha-admin");
    let alpha_viewer = hs("bank_alpha", "viewer@alpha.bank", vec![Role::Viewer], "w2-alpha-viewer");
    let beta_admin = hs("bank_beta", "carol@beta.bank", vec![Role::TenantAdmin], "w2-beta-admin");
    let root_admin = hs("ops_root", "root@vendor", vec![Role::SuperAdmin], "w2-root");

    // ---------------- JWKS ----------------
    let (code, body) = http(addr, "GET", "/.well-known/jwks.json", None, None).await;
    assert_eq!(code, 200, "public JWKS must be reachable without auth: {body}");
    assert_eq!(j(&body)["keys"].as_array().map(Vec::len), Some(0));

    let (code, body) = http(addr, "POST", "/api/v1/auth/jwks/rotate", Some("{}"), Some(&alpha_admin)).await;
    assert_eq!(code, 403, "pooled TenantAdmin must NOT rotate the shared key ring: {body}");

    let (code, body) = http(addr, "POST", "/api/v1/auth/jwks/rotate", Some(r#"{"grace_seconds":60}"#), Some(&root_admin)).await;
    assert_eq!(code, 200, "SuperAdmin rotate: {body}");
    let kid1 = j(&body)["active_kid"].as_str().expect("kid").to_string();

    let (code, body) = http(addr, "GET", "/.well-known/jwks.json", None, None).await;
    assert_eq!(code, 200);
    let doc = j(&body);
    let keys = doc["keys"].as_array().expect("keys");
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0]["kid"], kid1);
    assert_eq!(keys[0]["kty"], "OKP");
    assert!(keys[0].get("d").is_none(), "private key material must never be published");

    let eddsa = rt
        .auth
        .jwks()
        .sign_with_active(&claims("bank_alpha", "eddsa@alpha.bank", vec![Role::Viewer], "w2-eddsa"))
        .expect("sign eddsa");
    let (code, body) = http(addr, "GET", "/api/v1/tenants/me", None, Some(&eddsa)).await;
    assert_eq!(code, 200, "kid-addressed EdDSA JWT must verify: {body}");
    assert_eq!(j(&body)["tenant_id"], "bank_alpha");

    // Rotate again with zero grace => kid1 retired => old tokens rejected
    let (code, _) = http(addr, "POST", "/api/v1/auth/jwks/rotate", Some(r#"{"grace_seconds":0}"#), Some(&root_admin)).await;
    assert_eq!(code, 200);
    let (code, _) = http(addr, "GET", "/api/v1/tenants/me", None, Some(&eddsa)).await;
    assert_eq!(code, 401, "token signed by a retired kid must be rejected");

    // ---------------- SCIM ----------------
    let (code, body) = http(
        addr,
        "POST",
        "/api/v1/scim/v2/Users",
        Some(r#"{"schemas":["urn:ietf:params:scim:schemas:core:2.0:User"],"userName":"trader1@alpha.bank","emails":[{"value":"trader1@alpha.bank","primary":true}]}"#),
        Some(&alpha_admin),
    )
    .await;
    assert_eq!(code, 201, "SCIM create: {body}");
    let user_id = j(&body)["id"].as_str().expect("id").to_string();

    let (code, _) = http(addr, "POST", "/api/v1/scim/v2/Users", Some(r#"{"userName":"trader1@alpha.bank"}"#), Some(&alpha_admin)).await;
    assert_eq!(code, 409, "SCIM uniqueness within a tenant");

    let (code, _) = http(addr, "GET", &format!("/api/v1/scim/v2/Users/{user_id}"), None, Some(&beta_admin)).await;
    assert_eq!(code, 404, "cross-tenant SCIM read must not see bank_alpha users");
    let (code, body) = http(addr, "GET", "/api/v1/scim/v2/Users?filter=userName%20eq%20%22trader1@alpha.bank%22", None, Some(&beta_admin)).await;
    assert_eq!(code, 200);
    assert_eq!(j(&body)["totalResults"], 0, "beta must not enumerate alpha users");
    let (code, body) = http(addr, "GET", "/api/v1/scim/v2/Users?filter=userName%20eq%20%22trader1@alpha.bank%22", None, Some(&alpha_admin)).await;
    assert_eq!(code, 200);
    assert_eq!(j(&body)["totalResults"], 1);

    let (code, _) = http(addr, "GET", "/api/v1/scim/v2/Users", None, Some(&alpha_viewer)).await;
    assert_eq!(code, 403, "Viewer must not read the identity directory");

    let (code, body) = http(addr, "POST", "/api/v1/scim/v2/Groups", Some(&format!(r#"{{"displayName":"Desk Traders","members":[{{"value":"{user_id}"}}]}}"#)), Some(&alpha_admin)).await;
    assert_eq!(code, 201, "SCIM group create: {body}");
    assert_eq!(j(&body)["members"].as_array().map(Vec::len), Some(1));

    let tid_alpha = TenantId::new("bank_alpha").expect("tid");
    let now = chrono::Utc::now().timestamp_millis();
    let (trader_key, _) = rt
        .auth
        .create_api_key(&tid_alpha, "trader1@alpha.bank", "desk", vec![Role::Trader], now, None)
        .expect("api key");
    let trader_jwt = hs("bank_alpha", "trader1@alpha.bank", vec![Role::Trader], "w2-trader-jwt");
    let (code, _) = http(addr, "GET", "/api/v1/tenants/me", None, Some(&trader_key)).await;
    assert_eq!(code, 200);
    let (code, _) = http(addr, "GET", "/api/v1/tenants/me", None, Some(&trader_jwt)).await;
    assert_eq!(code, 200);

    // Open a live WS for the trader before deactivation
    let (code, body) = http(addr, "POST", "/api/v1/auth/ws-ticket", Some("{}"), Some(&trader_jwt)).await;
    assert_eq!(code, 200, "ws ticket: {body}");
    let ticket = j(&body)["ticket"].as_str().expect("ticket").to_string();
    let mut trader_ws = ws_connect(addr, &ticket).await;

    // WS control frame: replay_step works for a Trader
    ws_send_text(&mut trader_ws, r#"{"op":"replay_step","steps":1}"#).await;
    let ack = ws_read_until(&mut trader_ws, |t| t.contains("CONTROL_"), Duration::from_secs(5))
        .await
        .expect("control ack");
    let ack_json: serde_json::Value = serde_json::from_slice(&ack.1).expect("ack json");
    assert_eq!(ack_json["event"], "CONTROL_ACK", "{ack_json}");
    assert_eq!(ack_json["op"], "replay_step");

    let (code, body) = http(
        addr,
        "PATCH",
        &format!("/api/v1/scim/v2/Users/{user_id}"),
        Some(r#"{"schemas":["urn:ietf:params:scim:api:messages:2.0:PatchOp"],"Operations":[{"op":"replace","path":"active","value":false}]}"#),
        Some(&alpha_admin),
    )
    .await;
    assert_eq!(code, 200, "SCIM deactivate: {body}");
    assert_eq!(j(&body)["active"], false);

    let (code, _) = http(addr, "GET", "/api/v1/tenants/me", None, Some(&trader_key)).await;
    assert_eq!(code, 401, "deactivated principal's API key must be rejected");
    let (code, _) = http(addr, "GET", "/api/v1/tenants/me", None, Some(&trader_jwt)).await;
    assert_eq!(code, 401, "deactivated principal's JWT must be rejected");
    let kicked = ws_read_until(&mut trader_ws, |_| false, Duration::from_secs(3)).await;
    let (op, payload) = kicked.expect("WS must be closed after SCIM deactivation");
    assert_eq!(op, 0x8, "expected Close frame");
    assert!(payload.len() >= 2 && u16::from_be_bytes([payload[0], payload[1]]) == 4401, "close code 4401");

    // ---------------- Tenant directory ----------------
    let (code, body) = http(addr, "GET", "/api/v1/tenants", None, Some(&alpha_admin)).await;
    assert_eq!(code, 200);
    let v = j(&body);
    assert_eq!(v["scope"], "OWN_TENANT");
    assert!(v["tenants"].as_array().expect("arr").iter().all(|t| t["tenant_id"] == "bank_alpha"));

    let (code, body) = http(addr, "GET", "/api/v1/tenants", None, Some(&root_admin)).await;
    assert_eq!(code, 200);
    let v = j(&body);
    assert_eq!(v["scope"], "ALL_TENANTS");
    assert!(v["count"].as_u64().unwrap_or(0) >= 3, "{v}");

    let (code, _) = http(addr, "PATCH", "/api/v1/tenants/bank_beta/lifecycle", Some(r#"{"state":"SUSPENDED"}"#), Some(&alpha_admin)).await;
    assert_eq!(code, 403, "TenantAdmin cannot change other tenants' lifecycle");
    let (code, _) = http(addr, "PATCH", "/api/v1/tenants/ops_root/lifecycle", Some(r#"{"state":"SUSPENDED"}"#), Some(&root_admin)).await;
    assert_eq!(code, 409, "self-lockout guard");
    let (code, body) = http(addr, "PATCH", "/api/v1/tenants/bank_beta/lifecycle", Some(r#"{"state":"PURGED"}"#), Some(&root_admin)).await;
    assert_eq!(code, 409, "ACTIVE -> PURGED must violate the FSM: {body}");
    let (code, body) = http(addr, "PATCH", "/api/v1/tenants/bank_beta/lifecycle", Some(r#"{"state":"SUSPENDED"}"#), Some(&root_admin)).await;
    assert_eq!(code, 200, "suspend beta: {body}");
    let (code, _) = http(addr, "GET", "/api/v1/tenants/me", None, Some(&beta_admin)).await;
    assert_eq!(code, 403, "suspended tenant must be fenced");
    let (code, _) = http(addr, "PATCH", "/api/v1/tenants/bank_beta/lifecycle", Some(r#"{"state":"ACTIVE"}"#), Some(&root_admin)).await;
    assert_eq!(code, 200);

    // ---------------- Traces ----------------
    let (code, body) = http(addr, "GET", "/api/v1/telemetry/traces?limit=500", None, Some(&alpha_admin)).await;
    assert_eq!(code, 200);
    let v = j(&body);
    let spans = v["spans"].as_array().expect("spans");
    assert!(!spans.is_empty());
    assert!(spans.iter().all(|s| s["tenant_id"] == "bank_alpha"), "traces must be tenant-filtered");
    assert!(spans.iter().all(|s| !s["path"].as_str().unwrap_or("").contains('?')), "no query strings in spans");
    assert!(spans.iter().all(|s| s["trace_id"].as_str().map(str::len) == Some(32)));

    // ---------------- Copilot ----------------
    let (code, body) = http(addr, "GET", "/api/overview", None, Some(&alpha_admin)).await;
    assert_eq!(code, 200);
    let orders_before = j(&body)["paper_orders"].as_array().map(Vec::len).unwrap_or(0);
    let q = serde_json::json!({
        "question": "What is my risk and governance status? my key trd_bank_alpha_SECRETSECRET and eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJ4In0.c2lnbmF0dXJlLXg"
    })
    .to_string();
    let (code, body) = http(addr, "POST", "/api/v1/copilot/ask", Some(&q), Some(&alpha_viewer)).await;
    assert_eq!(code, 200, "copilot (Viewer read-only): {body}");
    let v = j(&body);
    assert_eq!(v["executes_orders"], false);
    assert_eq!(v["llm_cost_usd"], "0.00");
    assert_eq!(v["dlp"]["redactions"], 2);
    assert!(!body.contains("SECRETSECRET") && !body.contains("c2lnbmF0dXJlLXg"), "secrets must never echo back");
    let kinds: Vec<&str> = v["cards"].as_array().expect("cards").iter().filter_map(|c| c["kind"].as_str()).collect();
    assert!(kinds.contains(&"market_state") && kinds.contains(&"risk") && kinds.contains(&"governance"), "{kinds:?}");
    let (code, body) = http(addr, "GET", "/api/overview", None, Some(&alpha_admin)).await;
    assert_eq!(code, 200);
    assert_eq!(
        j(&body)["paper_orders"].as_array().map(Vec::len).unwrap_or(0),
        orders_before,
        "copilot must not create orders"
    );

    // Viewer WS control mutation is RBAC-denied
    let (code, body) = http(addr, "POST", "/api/v1/auth/ws-ticket", Some("{}"), Some(&alpha_viewer)).await;
    assert_eq!(code, 200, "{body}");
    let ticket = j(&body)["ticket"].as_str().expect("ticket").to_string();
    let mut viewer_ws = ws_connect(addr, &ticket).await;
    ws_send_text(&mut viewer_ws, r#"{"op":"replay_play"}"#).await;
    let deny = ws_read_until(&mut viewer_ws, |t| t.contains("CONTROL_"), Duration::from_secs(5))
        .await
        .expect("control reply");
    let deny_json: serde_json::Value = serde_json::from_slice(&deny.1).expect("json");
    assert_eq!(deny_json["event"], "CONTROL_ERROR", "{deny_json}");
    assert_eq!(deny_json["status"], 403);

    server.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}
