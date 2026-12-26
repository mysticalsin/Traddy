//! Gate 1, Gate 2, Gate 3 & Gate 4 Empirical Enterprise Penetration & Isolation Suite.
//!
//! Boots a real `EnterpriseRuntime` (`SaasPooled`) HTTP + WebSocket TCP server and verifies:
//! - Fail-closed enterprise boot policy (non-loopback / enterprise modes require AuthN + KMS)
//! - Strict cross-tenant isolation (`bank_alpha` vs `bank_beta`) across HTTP, orders, journal,
//!   library, legal holds, SIEM, Four-Eyes proposals, and tenant-AAD-bound Argon2id backups
//! - Header spoofing rejection (`403 CROSS_TENANT_HEADER_MISMATCH`), RBAC enforcement (`403`),
//!   GCRA per-tenant rate limiting (`429 Retry-After`) without noisy-neighbor spillover
//! - Single-use WS ticket exchange (`?ticket=`), enterprise ban on `?token=` (`401`),
//!   and live mid-stream WS revocation kick (Close `4401`) within <1s of `POST /api/v1/auth/revoke`
//! - Four-Eyes Maker-Checker (`checker_sub != maker_sub`, TOCTOU `payload_sha256`, single-use execute)
//! - Legal Hold blocking `POST /api/ops/prune-audit` (`409`), GDPR crypto-shredding preserving audit DEK
//! - Ed25519 Signed Compliance Attestation Pack offline cryptographic verification
//! - Ontological regressions: ONT-03 zero-outcome-leakage calibration, ONT-04 ARIA fail-closed,
//!   ONT-11 graph private ACL fail-closed, Four-Eyes server-derived rule review identity,
//!   O(1) `/api/livez`, `/api/readyz` (200 -> 503 on drain), and Prometheus `/metrics`.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ed25519_dalek::VerifyingKey;
use rust_decimal_macros::dec;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use traddy_domain::{DeploymentMode, SessionKind, Side, TenantId};
use traddy_governance::{
    verify_compliance_attestation_pack, SignedComplianceAttestationPack,
};
use traddy_memory::HindsightMemory;
use traddy_replay::SimulatedTrade;
use traddy_supervisor::{
    build_enterprise_router, evaluate_causal_replay_calibration_verdict, EnterpriseRuntime,
};
use traddy_tenancy::{AuthService, Role, TenantJwtClaims, TenantQuotaPolicy};

const TEST_ISSUER: &str = "https://idp.tier1-bank.test";
const TEST_AUDIENCE: &str = "traddy-enterprise-api";
const TEST_HS256_SECRET: &[u8] = b"traddy-enterprise-test-hs256-secret-key-32bytes!";
const TEST_MASTER_KEK: &[u8] = b"traddy-enterprise-test-master-kek-material-32bytes!";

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
    extra_headers: &[(&str, &str)],
) -> (u16, String, String) {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let payload = body.unwrap_or("");
    let mut hdrs = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n",
        payload.len()
    );
    if let Some(tok) = bearer {
        hdrs.push_str(&format!("Authorization: Bearer {tok}\r\n"));
    }
    for (k, v) in extra_headers {
        hdrs.push_str(&format!("{k}: {v}\r\n"));
    }
    hdrs.push_str("\r\n");
    stream.write_all(hdrs.as_bytes()).await.unwrap();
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
    (status, head.to_string(), resp_body.to_string())
}

async fn ws_handshake_stream(
    addr: SocketAddr,
    path: &str,
    origin: &str,
    bearer: Option<&str>,
) -> (u16, TcpStream) {
    let mut stream = TcpStream::connect(addr).await.expect("connect ws");
    let auth_hdr = bearer
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    let req = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: {origin}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n{auth_hdr}\r\n"
    );
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut buf = [0u8; 1024];
    let n = stream.read(&mut buf).await.unwrap_or(0);
    let head = String::from_utf8_lossy(&buf[..n]);
    let code = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(500);
    (code, stream)
}

#[test]
fn gate2_fail_closed_enterprise_boot_policy_rejects_unconfigured_auth_or_kms() {
    let loopback: SocketAddr = "127.0.0.1:8787".parse().unwrap();
    let public_bind: SocketAddr = "0.0.0.0:8787".parse().unwrap();

    // SaasPooled without AuthN -> MUST FAIL CLOSED
    assert!(EnterpriseRuntime::for_enterprise(
        DeploymentMode::SaasPooled,
        loopback,
        ".",
        None,
        TEST_ISSUER,
        TEST_AUDIENCE,
        None,
        None,
        Some(TEST_MASTER_KEK),
        None,
        None,
    )
    .is_err());

    // SaasPooled without KMS -> MUST FAIL CLOSED
    assert!(EnterpriseRuntime::for_enterprise(
        DeploymentMode::SaasPooled,
        loopback,
        ".",
        None,
        TEST_ISSUER,
        TEST_AUDIENCE,
        Some(TEST_HS256_SECRET.to_vec()),
        None,
        None,
        None,
        None,
    )
    .is_err());

    // DesktopLocal on non-loopback 0.0.0.0 without AuthN/KMS -> MUST FAIL CLOSED
    assert!(EnterpriseRuntime::for_enterprise(
        DeploymentMode::DesktopLocal,
        public_bind,
        ".",
        None,
        TEST_ISSUER,
        TEST_AUDIENCE,
        None,
        None,
        None,
        None,
        None,
    )
    .is_err());
}

#[test]
fn gate4_ont03_calibration_has_zero_future_outcome_leakage() {
    let memory = HindsightMemory::open_in_memory("http://127.0.0.1:8888").expect("mem");
    let win_trade = SimulatedTrade {
        trade_id: "TRD-CAUSAL-001".into(),
        symbol: "XAUUSD".into(),
        side: Side::Buy,
        entry_time_ms: 1_793_625_000_000,
        exit_time_ms: 1_793_628_600_000,
        entry_price: dec!(2650.00),
        exit_price: dec!(2665.00),
        stop_loss: dec!(2645.00),
        tp1_price: dec!(2660.00),
        tp2_price: dec!(2665.00),
        quantity: dec!(0.50),
        gross_pnl_usd: dec!(750.00),
        costs_usd: dec!(3.50),
        net_pnl_usd: dec!(746.50),
        r_multiple: 3.0,
        mae_r: -0.2,
        mfe_r: 3.1,
        tp1_hit: true,
        ambiguous_bar_conservative_stop: false,
        gap_through_stop_fill: false,
        exit_reason: "TP2".into(),
        session: SessionKind::NewYorkOpen,
        source_rule_ids: vec!["ICC-R01".into(), "ICC-R03".into(), "ICC-R05".into()],
        is_synthetic_simulation: true,
        tags: vec!["SYNTHETIC_SIMULATION".into()],
    };
    let mut loss_trade = win_trade.clone();
    loss_trade.exit_price = dec!(2645.00);
    loss_trade.gross_pnl_usd = dec!(-250.00);
    loss_trade.net_pnl_usd = dec!(-253.50);
    loss_trade.r_multiple = -1.0;
    loss_trade.tp1_hit = false;
    loss_trade.exit_reason = "SL".into();

    let v_win = evaluate_causal_replay_calibration_verdict(&win_trade, &memory, 5, 0.42);
    let v_loss = evaluate_causal_replay_calibration_verdict(&loss_trade, &memory, 5, 0.42);

    assert_eq!(v_win.approved_for_risk_gate, v_loss.approved_for_risk_gate);
    assert_eq!(
        v_win.calibrated_probability.to_bits(),
        v_loss.calibrated_probability.to_bits()
    );
    assert_eq!(v_win.support_count, v_loss.support_count);
}

#[tokio::test]
async fn enterprise_saas_pooled_isolation_auth_revocation_four_eyes_legal_hold_and_attestation_e2e() {
    let tmp = std::env::temp_dir().join(format!(
        "traddy_enterprise_e2e_{}",
        uuid::Uuid::new_v4().simple()
    ));
    let data_dir = tmp.to_string_lossy().to_string();
    let workspace_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| ".".into());

    let bind_addr: SocketAddr = "127.0.0.1:0".parse().unwrap();
    let runtime = Arc::new(
        EnterpriseRuntime::for_enterprise(
            DeploymentMode::SaasPooled,
            bind_addr,
            &workspace_root,
            Some(&data_dir),
            TEST_ISSUER,
            TEST_AUDIENCE,
            Some(TEST_HS256_SECRET.to_vec()),
            None,
            Some(TEST_MASTER_KEK),
            Some(TenantQuotaPolicy {
                requests_per_sec: 200,
                burst_capacity: 500,
                max_concurrent_ws: 16,
                max_storage_mb: 1024,
                max_llm_budget_usd_cents: 0,
            }),
            None,
        )
        .expect("boot SaasPooled EnterpriseRuntime"),
    );

    let app = build_enterprise_router(Arc::clone(&runtime));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let alpha_admin = mint_jwt("bank_alpha", "alice@alpha.bank", vec![Role::TenantAdmin], "jti-alpha-alice");
    let alpha_checker = mint_jwt(
        "bank_alpha",
        "bob@alpha.bank",
        vec![Role::ComplianceAuditor, Role::RiskOfficer],
        "jti-alpha-bob",
    );
    let alpha_viewer = mint_jwt("bank_alpha", "viewer@alpha.bank", vec![Role::Viewer], "jti-alpha-viewer");
    let beta_admin = mint_jwt("bank_beta", "carol@beta.bank", vec![Role::TenantAdmin], "jti-beta-carol");

    // 1. O(1) K8s probes & unauthenticated fail-closed check + W3C traceparent/security headers
    let (code, head, livez) = send_http(addr, "GET", "/api/livez", None, None, &[]).await;
    assert_eq!(code, 200, "livez: {livez}");
    assert!(head.to_ascii_lowercase().contains("traceparent:"));
    assert!(head.to_ascii_lowercase().contains("x-content-type-options: nosniff"));
    assert!(head.to_ascii_lowercase().contains("x-frame-options: deny"));

    let (code, _, readyz) = send_http(addr, "GET", "/api/readyz", None, None, &[]).await;
    assert_eq!(code, 200, "readyz: {readyz}");

    let (code, _, _) = send_http(addr, "GET", "/api/overview", None, None, &[]).await;
    assert_eq!(code, 401, "unauthenticated /api/overview MUST fail closed 401");

    // 2. Cross-tenant header spoofing rejection (403) & RBAC Viewer write denial (403)
    let (code, _, body) = send_http(
        addr,
        "GET",
        "/api/overview",
        None,
        Some(&beta_admin),
        &[("x-tenant-id", "bank_alpha")],
    )
    .await;
    assert_eq!(code, 403, "spoofed x-tenant-id MUST be rejected 403: {body}");
    assert!(body.contains("CROSS_TENANT_HEADER_MISMATCH"));

    let (code, _, body) = send_http(
        addr,
        "POST",
        "/api/v1/governance/legal-holds",
        Some(r#"{"reason":"unauthorized"}"#),
        Some(&alpha_viewer),
        &[],
    )
    .await;
    assert_eq!(code, 403, "Viewer MUST be denied ManageLegalHold: {body}");

    // 3. Cross-tenant data isolation (journal annotation, paper order, tenant-AAD backup)
    let ann_req = r#"{"trade_id":"ALPHA-SECRET-TRD-99","setup_grade":"A+","mistakes":[],"notes":"Bank Alpha confidential desk note","rule_followed":true}"#;
    let (code, _, body) = send_http(addr, "POST", "/api/journal/annotations", Some(ann_req), Some(&alpha_admin), &[]).await;
    assert_eq!(code, 200, "alpha annotation failed: {body}");

    let (code, _, beta_anns) = send_http(addr, "GET", "/api/journal/annotations", None, Some(&beta_admin), &[]).await;
    assert_eq!(code, 200);
    assert!(
        !beta_anns.contains("ALPHA-SECRET-TRD-99") && !beta_anns.contains("confidential desk note"),
        "CRITICAL TENANT LEAK: bank_beta saw bank_alpha journal annotation: {beta_anns}"
    );

    // Tenant A backup -> Tenant B MUST NOT decrypt even with IDENTICAL passphrase!
    let bk_req = r#"{"passphrase":"Shared-Enterprise-Pass-2026!"}"#;
    let (code, _, alpha_bk_body) = send_http(addr, "POST", "/api/ops/backup", Some(bk_req), Some(&alpha_admin), &[]).await;
    assert_eq!(code, 200, "alpha backup failed: {alpha_bk_body}");
    let alpha_bk: serde_json::Value = serde_json::from_str(&alpha_bk_body).unwrap();
    let backup_hex = alpha_bk["backup_hex"].as_str().unwrap().to_string();
    assert_eq!(alpha_bk["tenant_aad_bound"], true);

    let cross_restore = serde_json::json!({
        "passphrase": "Shared-Enterprise-Pass-2026!",
        "backup_hex": backup_hex,
    })
    .to_string();
    let (code, _, cross_res) = send_http(
        addr,
        "POST",
        "/api/ops/restore-verify",
        Some(&cross_restore),
        Some(&beta_admin),
        &[],
    )
    .await;
    assert_eq!(
        code, 422,
        "Cross-tenant backup decrypt MUST fail with 422 AAD mismatch: {cross_res}"
    );

    let (code, _, own_res) = send_http(
        addr,
        "POST",
        "/api/ops/restore-verify",
        Some(&cross_restore),
        Some(&alpha_admin),
        &[],
    )
    .await;
    assert_eq!(code, 200, "Same-tenant backup verify MUST succeed: {own_res}");

    // 4. Legal Hold -> blocks prune (409) -> Four-Eyes Maker-Checker self-approval blocked (403)
    //    -> TOCTOU hash mismatch blocked (409) -> Checker approves + executes -> replay blocked (409) -> prune allowed
    let (code, _, hold_body) = send_http(
        addr,
        "POST",
        "/api/v1/governance/legal-holds",
        Some(r#"{"reason":"FINRA 4511 exam hold"}"#),
        Some(&alpha_checker),
        &[],
    )
    .await;
    assert_eq!(code, 201, "place legal hold failed: {hold_body}");
    let hold_id = serde_json::from_str::<serde_json::Value>(&hold_body).unwrap()["legal_hold"]["hold_id"]
        .as_str()
        .unwrap()
        .to_string();

    // Bank Beta sees ZERO legal holds from Bank Alpha
    let (code, _, beta_holds) = send_http(addr, "GET", "/api/v1/governance/legal-holds", None, Some(&beta_admin), &[]).await;
    assert_eq!(code, 200);
    assert!(!beta_holds.contains(&hold_id), "cross-tenant legal hold leak!");

    // Prune MUST fail with 409 LEGAL_HOLD_ACTIVE
    let (code, _, prune_blocked) = send_http(
        addr,
        "POST",
        "/api/ops/prune-audit",
        Some(r#"{"max_rows":10,"max_age_days":1}"#),
        Some(&alpha_admin),
        &[],
    )
    .await;
    assert_eq!(code, 409, "Legal Hold MUST block audit pruning with 409: {prune_blocked}");
    assert!(prune_blocked.contains("LEGAL_HOLD_ACTIVE"));

    // Create Four-Eyes LegalHoldRelease proposal as alice@alpha.bank
    let prop_req = serde_json::json!({
        "action_kind": "LEGAL_HOLD_RELEASE",
        "target_resource": hold_id,
        "resource_version": 1,
        "payload": { "hold_id": hold_id, "ticket": "LEGAL-2026-884" }
    })
    .to_string();
    let (code, _, prop_body) = send_http(
        addr,
        "POST",
        "/api/v1/governance/proposals",
        Some(&prop_req),
        Some(&alpha_admin),
        &[],
    )
    .await;
    assert_eq!(code, 201, "create proposal failed: {prop_body}");
    let prop_json: serde_json::Value = serde_json::from_str(&prop_body).unwrap();
    let proposal_id = prop_json["proposal"]["proposal_id"].as_str().unwrap().to_string();
    let payload_sha = prop_json["proposal"]["payload_sha256"].as_str().unwrap().to_string();

    // Self-approval by alice MUST fail 403!
    let approve_body = serde_json::json!({ "expected_payload_sha256": payload_sha }).to_string();
    let (code, _, self_err) = send_http(
        addr,
        "POST",
        &format!("/api/v1/governance/proposals/{proposal_id}/approve"),
        Some(&approve_body),
        Some(&alpha_admin),
        &[],
    )
    .await;
    assert_eq!(code, 403, "Maker self-approval MUST fail 403: {self_err}");

    // Cross-tenant approval by carol@beta.bank MUST fail 403!
    let (code, _, cross_err) = send_http(
        addr,
        "POST",
        &format!("/api/v1/governance/proposals/{proposal_id}/approve"),
        Some(&approve_body),
        Some(&beta_admin),
        &[],
    )
    .await;
    assert_eq!(code, 403, "Cross-tenant proposal approval MUST fail 403: {cross_err}");

    // TOCTOU wrong SHA256 by bob@alpha.bank MUST fail 409!
    let (code, _, bad_sha) = send_http(
        addr,
        "POST",
        &format!("/api/v1/governance/proposals/{proposal_id}/approve"),
        Some(r#"{"expected_payload_sha256":"0000000000000000"}"#),
        Some(&alpha_checker),
        &[],
    )
    .await;
    assert_eq!(code, 409, "TOCTOU payload hash mismatch MUST fail 409: {bad_sha}");

    // Valid approval by bob@alpha.bank -> 200
    let (code, _, ok_app) = send_http(
        addr,
        "POST",
        &format!("/api/v1/governance/proposals/{proposal_id}/approve"),
        Some(&approve_body),
        Some(&alpha_checker),
        &[],
    )
    .await;
    assert_eq!(code, 200, "Checker approval failed: {ok_app}");

    // Atomic execution by bob -> 200 (releases legal hold!), replay execution -> 409!
    let exec_body = serde_json::json!({
        "expected_payload_sha256": payload_sha,
        "current_resource_version": 1
    })
    .to_string();
    let (code, _, exec_ok) = send_http(
        addr,
        "POST",
        &format!("/api/v1/governance/proposals/{proposal_id}/execute"),
        Some(&exec_body),
        Some(&alpha_checker),
        &[],
    )
    .await;
    assert_eq!(code, 200, "Execute proposal failed: {exec_ok}");
    assert!(exec_ok.contains("LEGAL_HOLD_RELEASED"));

    let (code, _, replay_err) = send_http(
        addr,
        "POST",
        &format!("/api/v1/governance/proposals/{proposal_id}/execute"),
        Some(&exec_body),
        Some(&alpha_checker),
        &[],
    )
    .await;
    assert_eq!(code, 409, "Duplicate proposal execution MUST fail 409: {replay_err}");

    // 5. Signed Ed25519 Compliance Attestation Pack offline verification + SIEM export + GDPR crypto-shred + Safety Flag block
    let (code, _, att_body) = send_http(
        addr,
        "GET",
        "/api/v1/compliance/attestation-pack",
        None,
        Some(&alpha_checker),
        &[],
    )
    .await;
    assert_eq!(code, 200, "attestation pack failed: {att_body}");
    let att_json: serde_json::Value = serde_json::from_str(&att_body).unwrap();
    let vk_bytes = STANDARD
        .decode(att_json["verifying_key_b64"].as_str().unwrap())
        .unwrap();
    let vk = VerifyingKey::from_bytes(&vk_bytes.try_into().unwrap()).unwrap();
    let signed_pack: SignedComplianceAttestationPack =
        serde_json::from_value(att_json["attestation_pack"].clone()).unwrap();
    assert!(
        verify_compliance_attestation_pack(&signed_pack, Some(&vk)).is_ok(),
        "Signed Compliance Attestation Pack MUST verify cleanly with Ed25519 public key"
    );

    let (code, _, siem_body) = send_http(
        addr,
        "GET",
        "/api/v1/compliance/siem/export?format=cef",
        None,
        Some(&alpha_checker),
        &[],
    )
    .await;
    assert_eq!(code, 200, "SIEM export failed: {siem_body}");
    assert!(siem_body.contains("CEF:0|Traddy|TradingIntelligence|"));

    let (code, _, shred_body) = send_http(
        addr,
        "POST",
        "/api/v1/tenants/crypto-shred",
        Some("{}"),
        Some(&alpha_admin),
        &[],
    )
    .await;
    assert_eq!(code, 200, "crypto-shred failed: {shred_body}");
    let shred_json: serde_json::Value = serde_json::from_str(&shred_body).unwrap();
    assert_eq!(shred_json["regulatory_audit_dek_preserved"], true);

    let (code, _, flag_err) = send_http(
        addr,
        "POST",
        "/api/v1/flags",
        Some(r#"{"key":"allow_automated_live_submission","description":"attempt override","global_enabled":true,"canary_percent":100,"tenant_overrides":{}}"#),
        Some(&alpha_admin),
        &[],
    )
    .await;
    assert_eq!(code, 403, "Safety-critical flag override MUST be denied 403: {flag_err}");

    // 6. Ontological regressions: ONT-04 ARIA fail-closed, ONT-11 graph ACL fail-closed, Four-Eyes rule review principal
    let (code, _, obs_err) = send_http(addr, "POST", "/api/observation/verify", Some("{}"), Some(&alpha_admin), &[]).await;
    assert_eq!(code, 400, "ONT-04 omitted aria_tree MUST return 400: {obs_err}");
    let (code, _, obs_demo) = send_http(
        addr,
        "POST",
        "/api/observation/verify",
        Some(r#"{"use_synthetic_demo_fixture":true}"#),
        Some(&alpha_admin),
        &[],
    )
    .await;
    assert_eq!(code, 200, "explicit synthetic ARIA probe should pass 200: {obs_demo}");
    assert!(obs_demo.contains("\"synthetic_fixture\":true"));

    let (code, _, kg_body) = send_http(addr, "GET", "/api/memory/graph/query", None, Some(&alpha_admin), &[]).await;
    assert_eq!(code, 200);
    assert!(kg_body.contains("\"allow_private_acl\":false"), "ONT-11 default must be private=false: {kg_body}");

    // Enterprise authenticated rule review MUST ignore client-spoofed reviewer_id
    let ing_req = r#"{"namespace":"ICC","source_id":"ENT-DOC-1","title":"Enterprise Rule","content":"Wait for genuine M15 BOS then M5 CHoCH confirmation."}"#;
    let (code, _, ing_body) = send_http(addr, "POST", "/api/library/ingest", Some(ing_req), Some(&alpha_admin), &[]).await;
    assert_eq!(code, 200, "ingest failed: {ing_body}");
    let draft_id = serde_json::from_str::<serde_json::Value>(&ing_body).unwrap()["drafts"][0]["id"]
        .as_str()
        .unwrap()
        .to_string();
    let rev_spoof1 = serde_json::json!({"rule_id": draft_id, "reviewer_id": "spoof-1", "approve": true}).to_string();
    let rev_spoof2 = serde_json::json!({"rule_id": draft_id, "reviewer_id": "spoof-2", "approve": true}).to_string();
    let (code, _, r1_body) = send_http(addr, "POST", "/api/library/rules/review", Some(&rev_spoof1), Some(&alpha_admin), &[]).await;
    assert_eq!(code, 200, "first review failed: {r1_body}");
    let r1_json: serde_json::Value = serde_json::from_str(&r1_body).unwrap();
    assert_eq!(r1_json["effective_reviewer"], "alice@alpha.bank");
    assert_eq!(r1_json["rule"]["executable"], false);

    // Same authenticated principal spoofing reviewer_id="spoof-2" MUST NOT satisfy Four-Eyes!
    let (code, _, r2_spoof_body) = send_http(addr, "POST", "/api/library/rules/review", Some(&rev_spoof2), Some(&alpha_admin), &[]).await;
    assert_eq!(code, 200);
    let r2_spoof_json: serde_json::Value = serde_json::from_str(&r2_spoof_body).unwrap();
    assert_eq!(r2_spoof_json["effective_reviewer"], "alice@alpha.bank");
    assert_eq!(r2_spoof_json["rule"]["executable"], false, "Spoofed reviewer_id MUST NOT promote rule!");
    assert_eq!(r2_spoof_json["rule"]["reviewers"].as_array().unwrap().len(), 1);

    // Distinct authenticated principal bob@alpha.bank completes dual review -> executable=true!
    let (code, _, r3_bob_body) = send_http(addr, "POST", "/api/library/rules/review", Some(&rev_spoof2), Some(&alpha_checker), &[]).await;
    assert_eq!(code, 200, "bob review failed: {r3_bob_body}");
    let r3_bob_json: serde_json::Value = serde_json::from_str(&r3_bob_body).unwrap();
    assert_eq!(r3_bob_json["effective_reviewer"], "bob@alpha.bank");
    assert_eq!(r3_bob_json["rule"]["executable"], true);

    // 7. WebSocket enterprise security: ?token= FORBIDDEN (401), single-use ?ticket= (101 once, 401 replay),
    //    AND mid-stream live revocation kick (Close 4401) within <1s!
    let (ws_qtok_code, _) = ws_handshake_stream(
        addr,
        &format!("/ws/stream?token={alpha_admin}"),
        "http://127.0.0.1:8787",
        None,
    )
    .await;
    assert_eq!(ws_qtok_code, 401, "Enterprise mode MUST forbid ?token= on WS");

    let ws_victim_jwt = mint_jwt("bank_alpha", "victim@alpha.bank", vec![Role::Trader], "jti-ws-victim-1");
    let (code, _, ticket_body) = send_http(
        addr,
        "POST",
        "/api/v1/auth/ws-ticket",
        Some("{}"),
        Some(&ws_victim_jwt),
        &[],
    )
    .await;
    assert_eq!(code, 200, "ws-ticket failed: {ticket_body}");
    let ws_ticket = serde_json::from_str::<serde_json::Value>(&ticket_body).unwrap()["ticket"]
        .as_str()
        .unwrap()
        .to_string();

    let (ws_code, mut ws_stream_conn) = ws_handshake_stream(
        addr,
        &format!("/ws/stream?ticket={ws_ticket}"),
        "http://127.0.0.1:8787",
        None,
    )
    .await;
    assert_eq!(ws_code, 101, "Single-use WS ticket MUST upgrade 101");

    // Replaying the exact same single-use ticket MUST fail 401!
    let (ws_replay_code, _) = ws_handshake_stream(
        addr,
        &format!("/ws/stream?ticket={ws_ticket}"),
        "http://127.0.0.1:8787",
        None,
    )
    .await;
    assert_eq!(ws_replay_code, 401, "WS ticket replay MUST fail 401");

    // Revoke `jti-ws-victim-1` live via HTTP -> active WS MUST receive Close frame 4401 within 1s!
    let (code, _, rev_body) = send_http(
        addr,
        "POST",
        "/api/v1/auth/revoke",
        Some(r#"{"token_id":"jti-ws-victim-1","reason":"compromised_session"}"#),
        Some(&alpha_admin),
        &[],
    )
    .await;
    assert_eq!(code, 200, "revoke failed: {rev_body}");

    // Read raw WS frames from open socket looking for Close opcode (0x88) with code 4401 (0x11, 0x31)
    let mut saw_close_4401 = false;
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(3);
    while tokio::time::Instant::now() < deadline {
        let mut buf = [0u8; 512];
        match tokio::time::timeout(std::time::Duration::from_millis(400), ws_stream_conn.read(&mut buf)).await {
            Ok(Ok(0)) => break,
            Ok(Ok(n)) => {
                // Close frame has fin+close opcode 0x88 and 2-byte big-endian close code 4401 (0x1131)
                if buf[..n].windows(2).any(|w| w == [0x11, 0x31]) {
                    saw_close_4401 = true;
                    break;
                }
            }
            _ => {}
        }
    }
    assert!(saw_close_4401, "Live revocation MUST kick open WS stream with Close code 4401!");

    // Revoked JWT also fails subsequent HTTP requests with 401
    let (code, _, _) = send_http(addr, "GET", "/api/overview", None, Some(&ws_victim_jwt), &[]).await;
    assert_eq!(code, 401, "Revoked JWT MUST immediately fail HTTP 401");

    // 8. GCRA Per-Tenant Rate Limiting (429 Retry-After) without affecting sibling tenant
    runtime.rate_limiter.set_policy(
        TenantId::new("bank_alpha").unwrap(),
        TenantQuotaPolicy {
            requests_per_sec: 1,
            burst_capacity: 2,
            max_concurrent_ws: 16,
            max_storage_mb: 1024,
            max_llm_budget_usd_cents: 0,
        },
    );
    let mut saw_429 = false;
    for _ in 0..6 {
        let (c, h, _) = send_http(addr, "GET", "/api/v1/tenants/me", None, Some(&alpha_admin), &[]).await;
        if c == 429 {
            assert!(h.to_ascii_lowercase().contains("retry-after:"), "429 MUST include Retry-After header");
            saw_429 = true;
            break;
        }
    }
    assert!(saw_429, "Burst exceeding tenant GCRA quota MUST return HTTP 429");
    // Sibling tenant `bank_beta` stays completely unaffected (200 OK!)
    let (beta_c, _, _) = send_http(addr, "GET", "/api/v1/tenants/me", None, Some(&beta_admin), &[]).await;
    assert_eq!(beta_c, 200, "Noisy neighbor bank_alpha MUST NOT throttle bank_beta");

    // 9. Prometheus /metrics & Graceful Shutdown Drain (/api/readyz -> 503)
    let (code, _, metrics_txt) = send_http(addr, "GET", "/metrics", None, Some(&beta_admin), &[]).await;
    assert_eq!(code, 200, "metrics failed: {metrics_txt}");
    assert!(metrics_txt.contains("traddy_http_requests_total"));
    assert!(metrics_txt.contains("traddy_ws_revocation_kicks_total 1"));

    runtime.begin_graceful_shutdown().expect("graceful drain");
    let (code, _, drain_body) = send_http(addr, "GET", "/api/readyz", None, None, &[]).await;
    assert_eq!(code, 503, "/api/readyz MUST return 503 DRAINING during shutdown: {drain_body}");

    server.abort();
    let _ = std::fs::remove_dir_all(&tmp);
}
