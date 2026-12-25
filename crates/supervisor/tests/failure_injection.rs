//! Failure-Injection, Crash-Recovery, DST Boundary, Data-Quality & End-to-End HTTP Integration Suite.
//!
//! Covers V8 RESILIENCE_AND_SECURITY.md and DATA_INFRASTRUCTURE.md invariants without mocks.

use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use traddy_domain::{classify_session, is_us_dst_utc, Candle, Quote, SessionKind, Side, Timeframe};
use traddy_market_data::{cross_source_disagreement_bps, validate_bar_series};
use traddy_memory::{MemoryBank, MemoryRecord, RecallQuery};
use traddy_paper_broker::{OrderType, PaperBrokerError, PaperOrderState};
use traddy_supervisor::{build_router, SupervisorEngine};

fn unique_temp_dir(label: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "traddy-v8-{}-{}",
        label,
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn sqlite_wal_crash_recovery_preserves_unknown_lock_idempotency_cash_audit_and_memory() {
    let tmp = unique_temp_dir("wal-recovery");
    let data_dir = tmp.to_str().unwrap().to_string();
    let workspace_root = std::env::current_dir()
        .unwrap()
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| ".".into());

    let locked_order_id: String;
    let cash_before_crash: Decimal;
    let audit_count_before_crash: usize;

    // Phase 1: Boot with disk WAL, execute fills, simulate mid-flight disconnect (UNKNOWN), retain memories
    {
        let mut engine =
            SupervisorEngine::bootstrap_with_storage(&workspace_root, Some(&data_dir)).unwrap();
        assert!(engine.storage_mode.starts_with("SQLITE_WAL:"));

        let ord1 = engine
            .paper_broker
            .submit_validated_paper_order(
                "crash-idem-001",
                "LOCAL-PAPER-01",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                dec!(0.10),
                dec!(2640.00),
                dec!(2670.00),
                "EV-CRASH-1",
                1_793_622_000_000,
            )
            .unwrap();
        engine
            .paper_broker
            .apply_fill(
                &ord1.order_id,
                dec!(0.10),
                dec!(2652.00),
                dec!(2.50),
                dec!(0.50),
                1_793_622_005_000,
            )
            .unwrap();

        let ord2 = engine
            .paper_broker
            .submit_validated_paper_order(
                "crash-idem-002",
                "LOCAL-PAPER-01",
                "XAUUSD",
                Side::Buy,
                OrderType::Limit,
                dec!(0.10),
                dec!(2642.00),
                dec!(2672.00),
                "EV-CRASH-2",
                1_793_623_000_000,
            )
            .unwrap();
        engine
            .paper_broker
            .mark_unknown(&ord2.order_id, "Simulated process kill mid-flight", 1_793_623_005_000)
            .unwrap();
        locked_order_id = ord2.order_id;
        cash_before_crash = engine.paper_broker.cash_usd;

        engine
            .audit
            .append(
                1_793_623_005_000,
                "chaos-harness",
                "DISCONNECT_UNKNOWN",
                "Process killed while order in UNKNOWN state; api_key=sk-ant-secret999999999",
                &serde_json::json!({"order_id": locked_order_id}),
            )
            .unwrap();

        // Retain one past memory and one future memory (outcome only available later)
        engine
            .memory
            .retain(MemoryRecord {
                id: "MEM-CRASH-PAST".into(),
                bank: MemoryBank::WaveExamples,
                instrument: Some("XAUUSD".into()),
                timeframe: Some("15m".into()),
                regime: Some("TREND".into()),
                strategy_version: "1.0.0".into(),
                source_hash: "crash-test".into(),
                event_time_ms: 1_793_621_000_000,
                outcome_available_at_ms: 1_793_621_500_000,
                confidence: 0.91,
                content: "CrashTestPastWave confirmed XAUUSD London open BOS".into(),
                tags: vec!["CRASH_RECOVERY".into()],
            })
            .unwrap();
        engine
            .memory
            .retain(MemoryRecord {
                id: "MEM-CRASH-FUTURE".into(),
                bank: MemoryBank::WaveExamples,
                instrument: Some("XAUUSD".into()),
                timeframe: Some("15m".into()),
                regime: Some("TREND".into()),
                strategy_version: "1.0.0".into(),
                source_hash: "crash-test".into(),
                event_time_ms: 1_793_621_000_000,
                outcome_available_at_ms: 1_793_699_000_000, // FUTURE!
                confidence: 0.99,
                content: "CrashTestPastWave FUTURE LEAKAGE TRAP".into(),
                tags: vec!["FUTURE_TRAP".into()],
            })
            .unwrap();

        // Engage emergency kill switch and import an actual broker CSV fill before simulated crash
        engine.set_kill_switch(true);
        let (csv_added, csv_errs, _) = engine.import_actual_fills_csv(
            "timestamp,symbol,side,qty,entry_price,exit_price,commission,net_pnl,notes\n2026-12-20T14:35:00Z,XAUUSD,BUY,0.20,2650.00,2660.00,1.60,198.40,Pre-crash actual fill",
            "Crash-Account",
        );
        assert_eq!(csv_added, 1);
        assert!(csv_errs.is_empty());
        audit_count_before_crash = engine.audit.verify_chain().unwrap();
        // Drop engine simulating sudden process exit
    }

    // Phase 2: Cold restart from same SQLite WAL directory
    {
        let mut recovered =
            SupervisorEngine::bootstrap_with_storage(&workspace_root, Some(&data_dir)).unwrap();

        // 0. Kill switch MUST remain engaged across crash/restart (fail-closed) and actual CSV fills restored
        assert!(
            recovered.kill_switch_engaged,
            "engaged kill switch must persist across SQLite WAL crash recovery"
        );
        assert_eq!(recovered.imported_actual_fills.len(), 1);
        assert_eq!(recovered.imported_actual_fills[0].provenance, "ACTUAL_BROKER_IMPORT");
        assert_eq!(recovered.imported_actual_fills[0].net_pnl_usd, dec!(198.40));

        // 1. Exact cash restored (starting 100,000 - seed 2.00 - ord1 3.00 = 99,995.00)
        assert_eq!(recovered.paper_broker.cash_usd, cash_before_crash);
        assert_eq!(recovered.paper_broker.cash_usd, dec!(99995.00));

        // 2. UNKNOWN order lock still active after restart -> blocks new orders
        assert!(recovered.paper_broker.has_unknown_order("LOCAL-PAPER-01"));
        let err = recovered
            .paper_broker
            .submit_validated_paper_order(
                "crash-idem-003",
                "LOCAL-PAPER-01",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                dec!(0.10),
                dec!(2640.00),
                dec!(2670.00),
                "EV-CRASH-3",
                1_793_624_000_000,
            )
            .unwrap_err();
        assert_eq!(err, PaperBrokerError::UnknownOrderLock("LOCAL-PAPER-01".into()));

        // 3. Reconcile UNKNOWN order, then verify duplicate idempotency key is STILL rejected
        recovered
            .paper_broker
            .reconcile_unknown(
                &locked_order_id,
                PaperOrderState::Canceled,
                "Post-restart reconciliation confirmed canceled",
                1_793_624_010_000,
            )
            .unwrap();
        let dup_err = recovered
            .paper_broker
            .submit_validated_paper_order(
                "crash-idem-001",
                "LOCAL-PAPER-01",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                dec!(0.10),
                dec!(2640.00),
                dec!(2670.00),
                "EV-DUP",
                1_793_624_020_000,
            )
            .unwrap_err();
        assert_eq!(dup_err, PaperBrokerError::DuplicateIdempotencyKey("crash-idem-001".into()));

        // 4. Audit hash chain intact across restart, secrets redacted, no duplicate boot entries
        let verified_count = recovered.audit.verify_chain().unwrap();
        assert_eq!(verified_count, audit_count_before_crash);
        let recent = recovered.audit.recent(10).unwrap();
        assert!(recent.iter().all(|e| !e.summary.contains("sk-ant-")));

        // 5. Hindsight memory survived restart with strict as_of_ms zero-leakage filtering
        let hits = recovered.memory.recall(&RecallQuery {
            text: "CrashTestPastWave".into(),
            banks: vec![MemoryBank::WaveExamples],
            instrument: Some("XAUUSD".into()),
            timeframe: None,
            regime: None,
            as_of_ms: 1_793_622_000_000,
            top_k: 5,
        });
        assert!(hits.iter().any(|h| h.record.id == "MEM-CRASH-PAST"));
        assert!(
            hits.iter().all(|h| h.record.id != "MEM-CRASH-FUTURE"),
            "future outcome leaked after SQLite WAL recovery!"
        );
    }

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn us_dst_exact_spring_forward_and_fall_back_transitions() {
    use chrono::TimeZone;

    // 2026: 2nd Sunday of March is March 8, 2026 (DST starts at 07:00 UTC)
    let before_spring = chrono::Utc.with_ymd_and_hms(2026, 3, 8, 6, 59, 0).unwrap();
    let at_spring = chrono::Utc.with_ymd_and_hms(2026, 3, 8, 7, 0, 0).unwrap();
    assert!(!is_us_dst_utc(before_spring));
    assert!(is_us_dst_utc(at_spring));

    // 2026: 1st Sunday of November is November 1, 2026 (DST ends at 06:00 UTC)
    let before_fall = chrono::Utc.with_ymd_and_hms(2026, 11, 1, 5, 59, 0).unwrap();
    let at_fall = chrono::Utc.with_ymd_and_hms(2026, 11, 1, 6, 0, 0).unwrap();
    assert!(is_us_dst_utc(before_fall));
    assert!(!is_us_dst_utc(at_fall));

    // Verify 13:30 UTC shifts between LondonOpen (08:30 EST in winter) and NewYorkOpen (09:30 EDT in summer)
    let winter_1330 = chrono::Utc
        .with_ymd_and_hms(2026, 3, 7, 13, 30, 0)
        .unwrap()
        .timestamp_millis();
    let summer_1330 = chrono::Utc
        .with_ymd_and_hms(2026, 3, 9, 13, 30, 0)
        .unwrap()
        .timestamp_millis();
    assert_eq!(classify_session(winter_1330), SessionKind::LondonOpen);
    assert_eq!(classify_session(summer_1330), SessionKind::NewYorkOpen);

    // Verify Nov 2 (post fall-back) returns 13:30 UTC back to LondonOpen (08:30 EST)
    let post_fall_1330 = chrono::Utc
        .with_ymd_and_hms(2026, 11, 2, 13, 30, 0)
        .unwrap()
        .timestamp_millis();
    assert_eq!(classify_session(post_fall_1330), SessionKind::LondonOpen);
}

#[test]
fn data_quality_validator_catches_gaps_duplicates_unclosed_non_monotonic_and_feed_disagreement() {
    let base_ts = 1_793_620_000_000i64;
    let tf = Timeframe::M5;
    let d = tf.duration_ms();

    let mk_bar = |idx: i64, is_closed: bool, bad_ohlc: bool| Candle {
        symbol: "XAUUSD".into(),
        timeframe: tf,
        open_time_ms: base_ts + idx * d,
        close_time_ms: base_ts + (idx + 1) * d,
        open: dec!(2650.00),
        high: if bad_ohlc { dec!(2640.00) } else { dec!(2655.00) },
        low: dec!(2648.00),
        close: dec!(2652.00),
        volume: dec!(100),
        spread_ticks: 10,
        is_closed,
        source: "TEST_INJECT".into(),
        is_synthetic: true,
    };

    let dirty = vec![
        mk_bar(0, true, false),
        mk_bar(0, true, false),  // duplicate
        mk_bar(3, true, false),  // intraday gap (skipped 1, 2)
        mk_bar(2, false, true),  // non-monotonic + unclosed + invalid OHLC (high < low)
    ];

    let rep = validate_bar_series(&dirty);
    assert!(!rep.is_clean);
    assert_eq!(rep.duplicate_count, 1);
    assert_eq!(rep.gap_count, 1);
    assert_eq!(rep.non_monotonic_count, 1);
    assert_eq!(rep.unclosed_count, 1);
    assert_eq!(rep.invalid_ohlc_count, 1);

    // Cross-source disagreement in bps
    let q_primary = Quote {
        symbol: "XAUUSD".into(),
        bid: dec!(2650.00),
        ask: dec!(2650.20),
        event_time_ms: base_ts,
        ingestion_time_ms: base_ts + 5,
        source: "FEED_A".into(),
        is_synthetic: true,
    };
    let q_secondary = Quote {
        symbol: "XAUUSD".into(),
        bid: dec!(2655.00),
        ask: dec!(2655.20),
        event_time_ms: base_ts,
        ingestion_time_ms: base_ts + 5,
        source: "FEED_B".into(),
        is_synthetic: true,
    };
    let bps = cross_source_disagreement_bps(&q_primary, &q_secondary);
    assert!(bps > 15.0, "expected > 15 bps disagreement, got {bps}");
}

#[test]
fn actual_broker_csv_importer_tags_provenance_and_handles_malformed_rows() {
    let mut engine = SupervisorEngine::bootstrap_offline_vertical_slice(".").unwrap();
    let csv = "\
timestamp,symbol,side,qty,entry_price,exit_price,commission,net_pnl,notes
2026-12-20T14:35:00Z,XAUUSD,BUY,0.20,2650.10,2662.60,1.60,248.40,NY Open 5m CHoCH
2026-12-21T13:15:00Z,MNQ,SELL,1,21180.00,21195.00,1.24,-31.24,Stopped behind local creator
BAD_ROW_MISSING_COLS,XAUUSD
2026-12-21T15:00:00Z,XAUUSD,INVALID_SIDE,0.10,2650,2660,1.0,99,bad side
";

    let (added, errors, summary) = engine.import_actual_fills_csv(csv, "FTMO-Live-Review");
    assert_eq!(added, 2);
    assert_eq!(errors.len(), 2);
    assert_eq!(summary.provenance, "ACTUAL_BROKER_IMPORT");
    assert_eq!(summary.imported_count, 2);
    assert_eq!(summary.total_net_pnl_usd, dec!(217.16));
    assert_eq!(summary.total_commission_usd, dec!(2.84));
    assert_eq!(summary.win_count, 1);
    assert_eq!(summary.loss_count, 1);
    assert!((summary.win_rate_pct - 50.0).abs() < 1e-6);
    assert!(summary.fills.iter().all(|f| f.provenance == "ACTUAL_BROKER_IMPORT"));
}

async fn send_http_request(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.expect("connect to test server");
    let req = if let Some(b) = body {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
            b.len()
        )
    } else {
        format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
    };
    stream.write_all(req.as_bytes()).await.unwrap();
    let mut resp = String::new();
    stream.read_to_string(&mut resp).await.unwrap();
    let status_line = resp.lines().next().unwrap_or("");
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let body_part = resp.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (status, body_part)
}

#[tokio::test]
async fn end_to_end_http_router_enforces_kill_switch_experiments_memory_contract_and_csv_import() {
    let workspace_root = std::env::current_dir()
        .unwrap()
        .parent()
        .and_then(|p| p.parent())
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| ".".into());

    let engine = SupervisorEngine::bootstrap_offline_vertical_slice(&workspace_root).unwrap();
    let app = build_router(Arc::new(Mutex::new(engine)));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();

    let server_handle = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    // 1. GET /api/health
    let (code, body) = send_http_request(addr, "GET", "/api/health", None).await;
    assert_eq!(code, 200);
    let health: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(health["allow_automated_live_submission"], false);
    assert_eq!(health["kill_switch_engaged"], false);

    // 2. GET /api/experiments reads live EXPERIMENTS.jsonl
    let (code, body) = send_http_request(addr, "GET", "/api/experiments", None).await;
    assert_eq!(code, 200);
    let exps: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert!(
        exps["total_experiments"].as_u64().unwrap_or(0) >= 8,
        "expected >= 8 logged Karpathy experiments in EXPERIMENTS.jsonl"
    );

    // 3. GET /api/memory includes verified upstream Hindsight contract
    let (code, body) = send_http_request(addr, "GET", "/api/memory", None).await;
    assert_eq!(code, 200);
    let mem: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(mem["upstream_contract"]["pinned_upstream_commit"], "fc7ea87f381d");
    assert!(mem["upstream_contract"]["sample_routes"]["recall"]
        .as_str()
        .unwrap()
        .contains("/v1/default/banks/"));

    // 4. Engage Kill Switch -> Paper Order MUST return HTTP 422 with KILL_SWITCH_ACTIVE
    let (code, _) = send_http_request(
        addr,
        "POST",
        "/api/kill-switch",
        Some(r#"{"engaged":true,"reason":"Integration test halt"}"#),
    )
    .await;
    assert_eq!(code, 200);

    let (code, body) = send_http_request(
        addr,
        "POST",
        "/api/paper/order",
        Some(r#"{"symbol":"XAUUSD","side":"BUY","stop_loss":"2635.00","take_profit":"2690.00","risk_pct":"0.5","idempotency_key":"http-ks-1"}"#),
    )
    .await;
    assert_eq!(code, 422);
    assert!(body.contains("KILL_SWITCH_ACTIVE"), "expected KILL_SWITCH_ACTIVE veto, got: {body}");

    // 5. Disengage Kill Switch -> Fetch live quote -> Valid paper order returns HTTP 200 PAPER_FILLED
    let (code, _) = send_http_request(
        addr,
        "POST",
        "/api/kill-switch",
        Some(r#"{"engaged":false,"reason":"Resume paper test"}"#),
    )
    .await;
    assert_eq!(code, 200);

    let (code, mkt_body) = send_http_request(addr, "GET", "/api/market?symbol=XAUUSD&tf=M5", None).await;
    assert_eq!(code, 200);
    let mkt: serde_json::Value = serde_json::from_str(&mkt_body).unwrap();
    let ask: f64 = mkt["quote"]["ask"].as_str().unwrap().parse().unwrap();
    let valid_order_body = serde_json::json!({
        "symbol": "XAUUSD",
        "side": "BUY",
        "stop_loss": format!("{:.2}", ask - 5.0),
        "take_profit": format!("{:.2}", ask + 15.0),
        "risk_pct": "0.5",
        "idempotency_key": "http-ok-1"
    })
    .to_string();

    let (code, body) = send_http_request(
        addr,
        "POST",
        "/api/paper/order",
        Some(&valid_order_body),
    )
    .await;
    assert_eq!(code, 200, "expected 200 OK after kill switch disengage, got {code}: {body}");
    assert!(body.contains("PAPER_FILLED"));

    // 6. POST /api/journal/import-csv + GET /api/journal/actual-fills
    let csv_payload = serde_json::json!({
        "account_alias": "Broker-Real-Account",
        "csv_text": "timestamp,symbol,side,qty,entry_price,exit_price,commission,net_pnl,notes\n2026-12-22T14:30:00Z,XAUUSD,BUY,0.20,2651.00,2666.00,1.60,298.40,Clean ICC BOS+FVG"
    })
    .to_string();
    let (code, body) =
        send_http_request(addr, "POST", "/api/journal/import-csv", Some(&csv_payload)).await;
    assert_eq!(code, 200);
    assert!(body.contains("ACTUAL_BROKER_IMPORT"));

    let (code, body) = send_http_request(addr, "GET", "/api/journal/actual-fills", None).await;
    assert_eq!(code, 200);
    let summary: serde_json::Value = serde_json::from_str(&body).unwrap();
    assert_eq!(summary["imported_count"], 1);
    assert_eq!(summary["provenance"], "ACTUAL_BROKER_IMPORT");

    server_handle.abort();
}
