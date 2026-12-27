//! End-to-End Performance, Wire-Compression, Caching & Concurrency Stress Gate (real TCP server).
//!
//! Verifies empirically against a live Axum `EnterpriseRuntime` TCP server:
//!   1. Brotli (`br`) response compression reduces `/api/market` payload by > 66%
//!   2. `/assets/*` serves `Cache-Control: public, max-age=31536000, immutable`
//!   3. Lock-free `spawn_blocking` research memoization on `/api/evolution` returns
//!      byte-identical deterministic JSON on warm hits and accelerates warm `/api/evolution` (< 25ms)
//!   4. Strict tenant isolation in research memoization (Tenant A's coach report NEVER leaks to Tenant B)
//!   5. Cache invalidation when tenant state mutates (journal annotation added -> coach report updates immediately)
//!   6. High-concurrency stress: 24 parallel mixed `/api/overview`, `/api/evolution`, `/api/backtest`,
//!      `/api/coach/report`, and `/api/swarm/calibration` requests complete with 100% HTTP 200

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use traddy_domain::DeploymentMode;
use traddy_supervisor::{build_enterprise_router, EnterpriseRuntime};
use traddy_tenancy::{AuthService, Role, TenantJwtClaims, TenantQuotaPolicy};

const ISS: &str = "https://idp.perf-gate.test";
const AUD: &str = "traddy-enterprise-api";
const HS: &[u8] = b"traddy-perf-gate-hs256-secret-key-32bytes!!";
const KEK: &[u8] = b"traddy-perf-gate-master-kek-material-32bytes!";

fn workspace_root() -> String {
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .expect("workspace root")
        .to_string_lossy()
        .to_string()
}

fn sign_token(tid: &str, sub: &str, roles: Vec<Role>, jti: &str) -> String {
    let now_s = chrono::Utc::now().timestamp();
    AuthService::sign_hs256_jwt(
        &TenantJwtClaims {
            sub: sub.into(),
            tid: tid.into(),
            roles,
            iss: ISS.into(),
            aud: AUD.into(),
            jti: jti.into(),
            iat: now_s - 5,
            nbf: Some(now_s - 5),
            exp: now_s + 3600,
        },
        HS,
    )
    .expect("sign hs256")
}

async fn http_raw(
    addr: SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    bearer: Option<&str>,
    accept_encoding: Option<&str>,
) -> (u16, String, Vec<u8>) {
    let mut s = TcpStream::connect(addr).await.expect("connect");
    let payload = body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        payload.len()
    );
    if let Some(t) = bearer {
        req.push_str(&format!("Authorization: Bearer {t}\r\n"));
    }
    if let Some(ae) = accept_encoding {
        req.push_str(&format!("Accept-Encoding: {ae}\r\n"));
    }
    req.push_str("\r\n");
    req.push_str(payload);
    s.write_all(req.as_bytes()).await.expect("write");
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).await.expect("read");
    let split_idx = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..split_idx]).to_string();
    let body_bytes = if split_idx + 4 <= raw.len() {
        raw[split_idx + 4..].to_vec()
    } else {
        Vec::new()
    };
    let code = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse().ok())
        .unwrap_or(500);
    (code, head, body_bytes)
}

fn header_val(head: &str, name: &str) -> Option<String> {
    let lower = name.to_ascii_lowercase();
    for line in head.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().to_ascii_lowercase() == lower {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn extract_json(bytes: &[u8]) -> serde_json::Value {
    let text = String::from_utf8_lossy(bytes);
    let span = match (text.find('{'), text.rfind('}')) {
        (Some(a), Some(b)) if b >= a => &text[a..=b],
        _ => &text,
    };
    serde_json::from_str(span).unwrap_or(serde_json::Value::Null)
}

#[tokio::test]
async fn compression_cache_headers_memoization_tenant_isolation_and_concurrency_stress() {
    let root = workspace_root();
    let tmp = format!(
        "/tmp/traddy_perf_gate_{}",
        uuid::Uuid::new_v4().simple()
    );
    std::fs::create_dir_all(&tmp).expect("mkdir");

    let rt = Arc::new(
        EnterpriseRuntime::for_enterprise(
            DeploymentMode::SaasPooled,
            "127.0.0.1:0".parse().expect("addr"),
            &root,
            Some(&tmp),
            ISS,
            AUD,
            Some(HS.to_vec()),
            None,
            Some(KEK),
            Some(TenantQuotaPolicy {
                requests_per_sec: 1_000,
                burst_capacity: 2_000,
                max_concurrent_ws: 16,
                max_storage_mb: 1024,
                max_llm_budget_usd_cents: 0,
            }),
            None,
        )
        .expect("boot pooled runtime"),
    );

    let app = build_enterprise_router(Arc::clone(&rt));
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
    let addr = listener.local_addr().expect("addr");
    let server = tokio::spawn(async move { axum::serve(listener, app).await.expect("serve") });

    let tok_a = sign_token("bank_perf_a", "alice@alpha.bank", vec![Role::Trader], "pf-a");
    let tok_b = sign_token("bank_perf_b", "bob@beta.bank", vec![Role::Trader], "pf-b");

    // 1. Brotli compression reduces /api/market payload by > 66%
    let (code_raw, _, raw_bytes) = http_raw(
        addr,
        "GET",
        "/api/market?symbol=XAUUSD&tf=M5",
        None,
        Some(&tok_a),
        Some("identity"),
    )
    .await;
    assert_eq!(code_raw, 200);

    let (code_br, head_br, br_bytes) = http_raw(
        addr,
        "GET",
        "/api/market?symbol=XAUUSD&tf=M5",
        None,
        Some(&tok_a),
        Some("br"),
    )
    .await;
    assert_eq!(code_br, 200);
    assert_eq!(header_val(&head_br, "content-encoding").as_deref(), Some("br"));
    assert!(
        br_bytes.len() * 3 < raw_bytes.len(),
        "Brotli should reduce /api/market payload by >66%: raw={} br={}",
        raw_bytes.len(),
        br_bytes.len()
    );

    // 2. Immutable Cache-Control on Vite hashed /assets/*.js
    let assets_dir = format!("{root}/apps/workstation/dist/assets");
    if let Ok(entries) = std::fs::read_dir(&assets_dir) {
        if let Some(first_js) = entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .find(|n| n.ends_with(".js"))
        {
            let (code_a, head_a, _) = http_raw(
                addr,
                "GET",
                &format!("/assets/{first_js}"),
                None,
                None,
                Some("br"),
            )
            .await;
            assert_eq!(code_a, 200);
            let cc = header_val(&head_a, "cache-control").unwrap_or_default();
            assert!(
                cc.contains("immutable") && cc.contains("31536000"),
                "expected immutable Cache-Control on /assets/*, got: {cc}"
            );
        }
    }

    // 3. Deterministic byte parity + warm memo speedup on /api/evolution
    let t_cold = Instant::now();
    let (c1, _, b1) = http_raw(
        addr,
        "GET",
        "/api/evolution?symbol=XAUUSD",
        None,
        Some(&tok_a),
        Some("identity"),
    )
    .await;
    let cold_ms = t_cold.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(c1, 200);

    let t_warm = Instant::now();
    let (c2, _, b2) = http_raw(
        addr,
        "GET",
        "/api/evolution?symbol=XAUUSD",
        None,
        Some(&tok_a),
        Some("identity"),
    )
    .await;
    let warm_ms = t_warm.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(c2, 200);
    assert_eq!(
        extract_json(&b1),
        extract_json(&b2),
        "warm memoized /api/evolution must be deterministically identical"
    );
    assert!(
        warm_ms < 25.0,
        "warm /api/evolution should be <25ms (cold={cold_ms:.2}ms, warm={warm_ms:.2}ms)"
    );

    // 4. Coach memo invalidation on mutation AND strict cross-tenant isolation in SaaS Pooled mode
    let (ca0, _, ba0) = http_raw(
        addr,
        "GET",
        "/api/coach/report?symbol=XAUUSD",
        None,
        Some(&tok_a),
        Some("identity"),
    )
    .await;
    assert_eq!(ca0, 200);
    let before_ann = extract_json(&ba0)["input_summary"]["annotations_count"]
        .as_u64()
        .unwrap_or(0);

    let ann_payload = serde_json::json!({
        "trade_id": "A-PRIVATE-01",
        "rating": 1,
        "mistake_tags": ["TENANT_A_ONLY_TAG"],
        "notes": "Private to bank_perf_a"
    })
    .to_string();
    let (cp, _, _) = http_raw(
        addr,
        "POST",
        "/api/journal/annotations",
        Some(&ann_payload),
        Some(&tok_a),
        Some("identity"),
    )
    .await;
    assert_eq!(cp, 200);

    let (ca1, _, ba1) = http_raw(
        addr,
        "GET",
        "/api/coach/report?symbol=XAUUSD",
        None,
        Some(&tok_a),
        Some("identity"),
    )
    .await;
    assert_eq!(ca1, 200);
    let ca1_json = extract_json(&ba1);
    assert_eq!(
        ca1_json["input_summary"]["annotations_count"].as_u64(),
        Some(before_ann + 1),
        "coach report memo must invalidate immediately when Tenant A adds an annotation"
    );
    assert_eq!(
        ca1_json["mistake_taxonomy"]["TENANT_A_ONLY_TAG"].as_u64(),
        Some(1)
    );

    // Tenant B must NEVER hit Tenant A's memoized coach report
    let (cb, _, bb) = http_raw(
        addr,
        "GET",
        "/api/coach/report?symbol=XAUUSD",
        None,
        Some(&tok_b),
        Some("identity"),
    )
    .await;
    assert_eq!(cb, 200);
    let bb_str = String::from_utf8_lossy(&bb);
    assert!(
        !bb_str.contains("TENANT_A_ONLY_TAG"),
        "Cross-tenant research memo leakage detected!"
    );
    assert_eq!(
        extract_json(&bb)["input_summary"]["annotations_count"].as_u64(),
        Some(0)
    );

    // 5. High-concurrency stress: 24 parallel mixed read + heavy compute requests -> 100% HTTP 200
    let mut handles = Vec::new();
    for i in 0..24 {
        let tok = if i % 2 == 0 { tok_a.clone() } else { tok_b.clone() };
        let uri = match i % 6 {
            0 => "/api/evolution?symbol=MNQ",
            1 => "/api/backtest?symbol=US30",
            2 => "/api/coach/report?symbol=USDJPY",
            3 => "/api/swarm/calibration",
            _ => "/api/overview?symbol=XAUUSD",
        };
        handles.push(tokio::spawn(async move {
            let (code, _, _) = http_raw(addr, "GET", uri, None, Some(&tok), Some("br")).await;
            code
        }));
    }
    for h in handles {
        assert_eq!(h.await.expect("join"), 200);
    }

    server.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}
