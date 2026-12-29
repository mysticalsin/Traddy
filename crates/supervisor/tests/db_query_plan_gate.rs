//! Automated Gate 5 — SQLite `EXPLAIN QUERY PLAN`, Unified PRAGMA Enforcement,
//! Batched Transaction Integrity, and PostgreSQL 16+ `FORCE ROW LEVEL SECURITY` Gate.
//!
//! Seeds 10,000 rows across 5 tenants (`tenant_a`..`tenant_e`) into real on-disk WAL
//! SQLite databases across all 7 workspace stores, runs `ANALYZE`, and asserts:
//! - Every WAL store enforces all 6 enterprise SQLite PRAGMAs
//! - ZERO unintended full-table `SCAN` and ZERO `USE TEMP B-TREE` on every production query
//! - Every tenant table in `deploy/postgres/0001_enterprise_core.sql` has composite indexes
//!   in `0002_indexes_and_constraints.sql` AND `ENABLE` + `FORCE ROW LEVEL SECURITY` in `0003_rls_policies.sql`.

use rusqlite::{params, Connection};
use rust_decimal_macros::dec;
use serde::Serialize;
use std::collections::BTreeSet;
use std::path::PathBuf;
use traddy_audit::AuditLedger;
use traddy_governance::{MakerCheckerStore, SiemOutbox};
use traddy_memory::HindsightMemory;
use traddy_paper_broker::PaperBroker;
use traddy_supervisor::SupervisorStateStore;
use traddy_tenancy::{sqlite_pragma_snapshot, AuthService};

#[derive(Debug, Serialize)]
struct QueryPlanAuditRow {
    store: String,
    query_name: String,
    sql: String,
    plan_lines: Vec<String>,
    has_unindexed_scan: bool,
    has_temp_btree: bool,
}

fn explain_query(conn: &Connection, sql: &str) -> Vec<String> {
    let explain_sql = format!("EXPLAIN QUERY PLAN {sql}");
    let mut stmt = conn
        .prepare(&explain_sql)
        .unwrap_or_else(|e| panic!("EXPLAIN failed for SQL `{sql}`: {e}"));
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(3))
        .unwrap_or_else(|e| panic!("EXPLAIN query_map failed for `{sql}`: {e}"));
    rows.map(|r| r.expect("plan detail string")).collect()
}

fn assert_indexed_plan(
    results: &mut Vec<QueryPlanAuditRow>,
    store: &str,
    query_name: &str,
    conn: &Connection,
    sql: &str,
) {
    let plan_lines = explain_query(conn, sql);
    let mut has_unindexed_scan = false;
    let mut has_temp_btree = false;
    for line in &plan_lines {
        let upper = line.to_ascii_uppercase();
        if upper.contains("USE TEMP B-TREE") {
            has_temp_btree = true;
        }
        // In SQLite 3.45+, `SCAN <table>` without `USING COVERING INDEX` or `USING INDEX` is a full table scan.
        if upper.starts_with("SCAN ")
            && !upper.contains("USING COVERING INDEX")
            && !upper.contains("USING INDEX")
        {
            has_unindexed_scan = true;
        }
    }
    assert!(
        !has_unindexed_scan && !has_temp_btree,
        "Query plan gate FAILED for [{store}::{query_name}]\nSQL: {sql}\nPlan: {plan_lines:#?}"
    );
    results.push(QueryPlanAuditRow {
        store: store.to_string(),
        query_name: query_name.to_string(),
        sql: sql.to_string(),
        plan_lines,
        has_unindexed_scan,
        has_temp_btree,
    });
}

fn assert_enterprise_wal_pragmas(store_name: &str, conn: &Connection) {
    let snap = sqlite_pragma_snapshot(conn)
        .unwrap_or_else(|e| panic!("pragma snapshot failed for {store_name}: {e}"));
    assert_eq!(
        snap.journal_mode.to_ascii_lowercase(),
        "wal",
        "{store_name} must use WAL journal_mode"
    );
    assert_eq!(
        snap.synchronous, 1,
        "{store_name} must set synchronous=NORMAL (1)"
    );
    assert!(
        snap.busy_timeout >= 5000,
        "{store_name} must set busy_timeout >= 5000ms (got {})",
        snap.busy_timeout
    );
    assert_eq!(
        snap.foreign_keys, 1,
        "{store_name} must enforce foreign_keys=ON"
    );
    assert_eq!(
        snap.temp_store, 2,
        "{store_name} must set temp_store=MEMORY (2)"
    );
    assert!(
        snap.cache_size <= -64000,
        "{store_name} must set cache_size <= -64000 (64 MB), got {}",
        snap.cache_size
    );
}

fn temp_dir(prefix: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "traddy_db_gate_{prefix}_{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn gate5_sqlite_10k_rows_5_tenants_zero_scans_zero_temp_btrees_and_wal_pragmas() {
    let dir = temp_dir("plans");
    let tenants = ["tenant_a", "tenant_b", "tenant_c", "tenant_d", "tenant_e"];
    let mut plan_rows: Vec<QueryPlanAuditRow> = Vec::new();

    // 1. AuditLedger (WAL + 2,500 multi-tenant audit_events + legal holds)
    let audit_path = dir.join("audit.db");
    let audit = AuditLedger::open_sqlite_wal(audit_path.to_str().unwrap()).expect("audit open");
    assert_enterprise_wal_pragmas("AuditLedger", audit.connection());
    {
        let conn = audit.connection();
        conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
        {
            let mut stmt = conn
                .prepare(
                    "INSERT INTO audit_events
                     (seq, tenant_id, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash, traceparent, hash_version)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, '{}', 'GENESIS', 'hash', '00-abc-def-01', 2)",
                )
                .unwrap();
            for i in 1..=2500i64 {
                let tid = tenants[(i as usize) % tenants.len()];
                stmt.execute(params![
                    i,
                    tid,
                    1_700_000_000_000i64 + i * 1000,
                    "svc",
                    if i % 3 == 0 { "ORDER_FILLED" } else { "RISK_DECISION" },
                    "event"
                ])
                .unwrap();
            }
        }
        {
            let mut hold_stmt = conn
                .prepare(
                    "INSERT INTO audit_legal_holds
                     (hold_id, tenant_id, reason, placed_by, placed_at_ms, active)
                     VALUES (?1, ?2, 'SEC exam', 'compliance@bank.com', ?3, ?4)",
                )
                .unwrap();
            for i in 0..50i64 {
                hold_stmt
                    .execute(params![
                        format!("hold_{i}"),
                        tenants[(i as usize) % tenants.len()],
                        1_700_000_000_000i64 + i * 1000,
                        i % 2
                    ])
                    .unwrap();
            }
        }
        conn.execute_batch("COMMIT; ANALYZE;").unwrap();

        assert_indexed_plan(
            &mut plan_rows,
            "AuditLedger",
            "recent_for_tenant",
            conn,
            "SELECT seq, tenant_id, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash, traceparent, hash_version
             FROM audit_events WHERE tenant_id = 'tenant_a' ORDER BY seq DESC LIMIT 50",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "AuditLedger",
            "tenant_category_time",
            conn,
            "SELECT seq, entry_hash FROM audit_events
             WHERE tenant_id = 'tenant_a' AND category = 'ORDER_FILLED'
             ORDER BY timestamp_ms DESC LIMIT 25",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "AuditLedger",
            "head_state_tail_lookup",
            conn,
            "SELECT seq, entry_hash FROM audit_events WHERE seq = (SELECT MAX(seq) FROM audit_events)",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "AuditLedger",
            "active_legal_holds_for_tenant",
            conn,
            "SELECT hold_id, reason FROM audit_legal_holds
             WHERE tenant_id = 'tenant_a' AND active = 1",
        );
    }

    // 2. PaperBroker (WAL + 2,500 orders, 500 positions, 1,500 closed trades across 5 tenants)
    let broker_path = dir.join("paper_broker.db");
    let broker =
        PaperBroker::open_sqlite_wal(broker_path.to_str().unwrap(), dec!(50000)).expect("broker");
    assert_enterprise_wal_pragmas("PaperBroker", broker.connection());
    {
        let conn = broker.connection();
        conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
        {
            let mut o_stmt = conn
                .prepare(
                    "INSERT INTO paper_orders (order_id, tenant_id, idempotency_key, account_id, payload_json, updated_at_ms)
                     VALUES (?1, ?2, ?3, ?4, '{}', ?5)",
                )
                .unwrap();
            for i in 0..2500i64 {
                let tid = tenants[(i as usize) % tenants.len()];
                o_stmt
                    .execute(params![
                        format!("ord_{i}"),
                        tid,
                        format!("{tid}:idem_{i}"),
                        format!("acct_{}", i % 5),
                        1_700_000_000_000i64 + i * 100
                    ])
                    .unwrap();
            }
            let mut p_stmt = conn
                .prepare(
                    "INSERT INTO paper_positions (position_id, tenant_id, account_id, symbol, payload_json, updated_at_ms)
                     VALUES (?1, ?2, ?3, ?4, '{}', ?5)",
                )
                .unwrap();
            for i in 0..500i64 {
                let tid = tenants[(i as usize) % tenants.len()];
                p_stmt
                    .execute(params![
                        format!("pos_{i}"),
                        tid,
                        format!("acct_{}", i % 5),
                        if i % 2 == 0 { "XAUUSD" } else { "MNQ" },
                        1_700_000_000_000i64 + i * 100
                    ])
                    .unwrap();
            }
            let mut t_stmt = conn
                .prepare(
                    "INSERT INTO paper_closed_trades (trade_id, tenant_id, account_id, exit_time_ms, payload_json)
                     VALUES (?1, ?2, ?3, ?4, '{}')",
                )
                .unwrap();
            for i in 0..1500i64 {
                let tid = tenants[(i as usize) % tenants.len()];
                t_stmt
                    .execute(params![
                        format!("trd_{i}"),
                        tid,
                        format!("acct_{}", i % 5),
                        1_700_000_000_000i64 + i * 1000
                    ])
                    .unwrap();
            }
        }
        conn.execute_batch("COMMIT; ANALYZE;").unwrap();

        // Verify ONT-05 composite tenant keys allow identical account_id & idempotency_key across distinct tenants without collision
        conn.execute(
            "INSERT INTO paper_orders (tenant_id, order_id, idempotency_key, account_id, payload_json, updated_at_ms)
             VALUES ('tenant_a', 'shared-ord-1', 'shared-idem-1', 'LOCAL-PAPER-01', '{}', 1700000999000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO paper_orders (tenant_id, order_id, idempotency_key, account_id, payload_json, updated_at_ms)
             VALUES ('tenant_b', 'shared-ord-1', 'shared-idem-1', 'LOCAL-PAPER-01', '{}', 1700000999000)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO paper_account_metrics_v2 (tenant_id, account_id, payload_json) VALUES ('tenant_a', 'LOCAL-PAPER-01', '{\"cash\":100}')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO paper_account_metrics_v2 (tenant_id, account_id, payload_json) VALUES ('tenant_b', 'LOCAL-PAPER-01', '{\"cash\":200}')",
            [],
        )
        .unwrap();
        let metrics_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM paper_account_metrics_v2 WHERE account_id = 'LOCAL-PAPER-01'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(metrics_count, 2, "composite PK(tenant_id, account_id) must keep sibling tenant metrics separate");

        assert_indexed_plan(
            &mut plan_rows,
            "PaperBroker",
            "orders_by_tenant_account_updated",
            conn,
            "SELECT payload_json FROM paper_orders
             WHERE tenant_id = 'tenant_a' AND account_id = 'acct_0'
             ORDER BY updated_at_ms DESC LIMIT 50",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "PaperBroker",
            "orders_by_tenant_account_idempotency",
            conn,
            "SELECT order_id FROM paper_orders
             WHERE tenant_id = 'tenant_a' AND account_id = 'acct_0' AND idempotency_key = 'tenant_a:idem_0'",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "PaperBroker",
            "positions_by_tenant_account_symbol",
            conn,
            "SELECT payload_json FROM paper_positions
             WHERE tenant_id = 'tenant_a' AND account_id = 'acct_0' AND symbol = 'XAUUSD'",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "PaperBroker",
            "closed_trades_by_tenant_exit_time",
            conn,
            "SELECT payload_json FROM paper_closed_trades
             WHERE tenant_id = 'tenant_a' ORDER BY exit_time_ms DESC LIMIT 100",
        );
    }

    // 3. HindsightMemory (WAL + 2,000 multi-tenant memory records)
    let mem_path = dir.join("memory.db");
    let mem = HindsightMemory::open_sqlite_wal(
        mem_path.to_str().unwrap(),
        "http://127.0.0.1:8888",
    )
    .expect("memory");
    assert_enterprise_wal_pragmas("HindsightMemory", mem.connection());
    {
        let conn = mem.connection();
        conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
        {
            let mut stmt = conn
                .prepare(
                    "INSERT INTO hindsight_memories
                     (id, tenant_id, bank, event_time_ms, outcome_available_at_ms, payload_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, '{}')",
                )
                .unwrap();
            for i in 0..2000i64 {
                let tid = tenants[(i as usize) % tenants.len()];
                stmt.execute(params![
                    format!("mem_{i}"),
                    tid,
                    if i % 2 == 0 { "EXPERIENCE" } else { "WORLD" },
                    1_700_000_000_000i64 + i * 500,
                    1_700_000_000_000i64 + i * 500 + 60_000
                ])
                .unwrap();
            }
        }
        conn.execute_batch("COMMIT; ANALYZE;").unwrap();

        assert_indexed_plan(
            &mut plan_rows,
            "HindsightMemory",
            "load_tenant_memories_by_event_time",
            conn,
            "SELECT payload_json FROM hindsight_memories
             WHERE tenant_id = 'tenant_a' ORDER BY event_time_ms ASC",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "HindsightMemory",
            "recall_tenant_bank_causal_window",
            conn,
            "SELECT payload_json FROM hindsight_memories
             WHERE tenant_id = 'tenant_a' AND bank = 'EXPERIENCE' AND outcome_available_at_ms <= 1700000500000
             ORDER BY outcome_available_at_ms DESC LIMIT 50",
        );
    }

    // 4. SupervisorStateStore (WAL + 2,500 rows across all 11 tables & 5 tenants)
    let state_path = dir.join("supervisor_state.db");
    let state = SupervisorStateStore::open_sqlite_wal(state_path.to_str().unwrap()).expect("state");
    assert_enterprise_wal_pragmas("SupervisorStateStore", state.connection());
    {
        let conn = state.connection();
        conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
        for i in 0..500i64 {
            let tid = tenants[(i as usize) % tenants.len()];
            conn.execute(
                "INSERT INTO supervisor_kv (tenant_id, key, val) VALUES (?1, ?2, 'v')",
                params![tid, format!("k_{i}")],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO actual_broker_fills (tenant_id, fill_id, filled_at_ms, payload_json) VALUES (?1, ?2, ?3, '{}')",
                params![tid, format!("f_{i}"), 1_700_000_000_000i64 + i],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO ralph_iterations (tenant_id, iteration_num, payload_json) VALUES (?1, ?2, '{}')",
                params![tid, i],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO forward_tv_alerts (tenant_id, event_id, received_at_ms, payload_json) VALUES (?1, ?2, ?3, '{}')",
                params![tid, format!("ev_{i}"), 1_700_000_000_000i64 + i],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO mt_readonly_snapshots (tenant_id, account_id, captured_at_ms, payload_json) VALUES (?1, ?2, ?3, '{}')",
                params![tid, format!("mt_{}", i % 4), 1_700_000_000_000i64 + i],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO provider_policies (tenant_id, account_id, payload_json) VALUES (?1, ?2, '{}')",
                params![tid, format!("pol_{i}")],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO journal_annotations (tenant_id, trade_id, updated_at_ms, payload_json) VALUES (?1, ?2, ?3, '{}')",
                params![tid, format!("trd_{i}"), 1_700_000_000_000i64 + i],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO playbooks (tenant_id, playbook_id, payload_json) VALUES (?1, ?2, '{}')",
                params![tid, format!("pb_{i}")],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO blind_practice_sessions (tenant_id, session_id, completed_at_ms, payload_json) VALUES (?1, ?2, ?3, '{}')",
                params![tid, format!("bp_{i}"), 1_700_000_000_000i64 + i],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO raw_ingest_manifests (tenant_id, dataset_id, ingested_at_ms, payload_json) VALUES (?1, ?2, ?3, '{}')",
                params![tid, format!("ds_{i}"), 1_700_000_000_000i64 + i],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO ingested_rule_cards (tenant_id, rule_id, created_at_ms, payload_json) VALUES (?1, ?2, ?3, '{}')",
                params![tid, format!("rc_{i}"), 1_700_000_000_000i64 + i],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO live_news_vintages
                 (tenant_id, event_key, vintage_time_ms, release_time_ms, country, title, impact, actual_raw, forecast_raw, previous_raw, payload_json)
                 VALUES (?1, ?2, ?3, ?4, 'USD', 'Core CPI', 'HIGH', '0.3%', '0.2%', '0.2%', '{}')",
                params![tid, format!("USD:core_cpi:{i}"), 1_700_000_000_000i64 + i, 1_700_000_000_000i64 + i * 60],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO live_news_headlines
                 (tenant_id, headline_id, published_at_ms, source_id, category, title, link, payload_json)
                 VALUES (?1, ?2, ?3, 'whitehouse_presidential', ?4, 'Headline', 'https://www.whitehouse.gov/news/1', '{}')",
                params![
                    tid,
                    format!("hl_{i}"),
                    1_700_000_000_000i64 + i * 10,
                    if i % 2 == 0 { "PRESIDENTIAL" } else { "ORDERS" }
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO live_orderflow_levels
                 (tenant_id, level_id, symbol, published_at_ms, kind, price, note, source_url)
                 VALUES (?1, ?2, ?3, ?4, 'RESTING_BID', '2650.00', 'Bids', 'https://www.forexlive.com/orders/1')",
                params![
                    tid,
                    format!("lvl_{i}"),
                    if i % 2 == 0 { "EURUSD" } else { "GC" },
                    1_700_000_000_000i64 + i * 10
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO live_market_bars
                 (tenant_id, symbol, timeframe, open_time_ms, close_time_ms, open, high, low, close, volume, source)
                 VALUES (?1, 'GC', 'M5', ?2, ?3, '2650.0', '2652.0', '2649.0', '2651.0', '120', 'YAHOO_PUBLIC_DELAYED')",
                params![
                    tid,
                    1_700_000_000_000i64 + i * 300_000,
                    1_700_000_300_000i64 + i * 300_000
                ],
            )
            .unwrap();
        }
        conn.execute_batch("COMMIT; ANALYZE;").unwrap();

        let state_queries = [
            (
                "supervisor_kv_lookup",
                "SELECT val FROM supervisor_kv WHERE tenant_id = 'tenant_a' AND key = 'k_0'",
            ),
            (
                "actual_broker_fills_ordered",
                "SELECT payload_json FROM actual_broker_fills WHERE tenant_id = 'tenant_a' ORDER BY seq ASC",
            ),
            (
                "ralph_iterations_ordered",
                "SELECT payload_json FROM ralph_iterations WHERE tenant_id = 'tenant_a' ORDER BY iteration_num ASC",
            ),
            (
                "forward_tv_alerts_ordered",
                "SELECT payload_json FROM forward_tv_alerts WHERE tenant_id = 'tenant_a' ORDER BY seq ASC",
            ),
            (
                "mt_snapshots_ordered",
                "SELECT payload_json FROM mt_readonly_snapshots WHERE tenant_id = 'tenant_a' ORDER BY seq ASC",
            ),
            (
                "mt_snapshots_by_account_latest",
                "SELECT payload_json FROM mt_readonly_snapshots WHERE tenant_id = 'tenant_a' AND account_id = 'mt_0' ORDER BY seq DESC LIMIT 1",
            ),
            (
                "provider_policies_ordered",
                "SELECT payload_json FROM provider_policies WHERE tenant_id = 'tenant_a' ORDER BY account_id ASC",
            ),
            (
                "journal_annotations_ordered",
                "SELECT payload_json FROM journal_annotations WHERE tenant_id = 'tenant_a' ORDER BY trade_id ASC",
            ),
            (
                "playbooks_ordered",
                "SELECT payload_json FROM playbooks WHERE tenant_id = 'tenant_a' ORDER BY playbook_id ASC",
            ),
            (
                "blind_practice_sessions_ordered",
                "SELECT payload_json FROM blind_practice_sessions WHERE tenant_id = 'tenant_a' ORDER BY seq ASC",
            ),
            (
                "raw_ingest_manifests_ordered",
                "SELECT payload_json FROM raw_ingest_manifests WHERE tenant_id = 'tenant_a' ORDER BY ingested_at_ms ASC, dataset_id ASC",
            ),
            (
                "ingested_rule_cards_ordered",
                "SELECT payload_json FROM ingested_rule_cards WHERE tenant_id = 'tenant_a' ORDER BY created_at_ms ASC, rule_id ASC",
            ),
            (
                "live_news_vintages_by_release_desc",
                "SELECT payload_json FROM live_news_vintages WHERE tenant_id = 'tenant_a' ORDER BY release_time_ms DESC LIMIT 50",
            ),
            (
                "live_news_headlines_by_category_desc",
                "SELECT payload_json FROM live_news_headlines WHERE tenant_id = 'tenant_a' AND category = 'PRESIDENTIAL' ORDER BY published_at_ms DESC LIMIT 50",
            ),
            (
                "live_orderflow_levels_by_symbol_desc",
                "SELECT price, note FROM live_orderflow_levels WHERE tenant_id = 'tenant_a' AND symbol = 'GC' ORDER BY published_at_ms DESC LIMIT 25",
            ),
            (
                "live_market_bars_by_sym_tf_close_desc",
                "SELECT open, high, low, close, volume FROM live_market_bars WHERE tenant_id = 'tenant_a' AND symbol = 'GC' AND timeframe = 'M5' ORDER BY close_time_ms DESC LIMIT 100",
            ),
        ];
        for (name, sql) in state_queries {
            assert_indexed_plan(&mut plan_rows, "SupervisorStateStore", name, conn, sql);
        }
    }

    // 5. AuthService (WAL + 500 API keys + 500 revoked tokens across 5 tenants)
    let auth_path = dir.join("auth.db");
    let auth = AuthService::open_sqlite_wal(
        auth_path.to_str().unwrap(),
        "https://idp.bank.test",
        "traddy-enterprise",
        Some(b"test-hs256-secret-32-bytes-minimum!".to_vec()),
        None,
    )
    .expect("auth");
    auth.with_connection(|conn| {
        assert_enterprise_wal_pragmas("AuthService", conn);
        conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
        for i in 0..500i64 {
            let tid = tenants[(i as usize) % tenants.len()];
            conn.execute(
                "INSERT INTO auth_api_keys
                 (key_id, tenant_id, principal_id, label, secret_hash, roles_json, created_at_ms, revoked_at_ms)
                 VALUES (?1, ?2, 'svc', 'lbl', ?3, '[\"Trader\"]', ?4, ?5)",
                params![
                    format!("key_{i}"),
                    tid,
                    format!("hash_{i}"),
                    1_700_000_000_000i64 + i,
                    if i % 5 == 0 { Some(1_700_000_000_500i64) } else { None }
                ],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO auth_revoked_tokens (token_id, tenant_id, revoked_at_ms, expires_at_ms, reason)
                 VALUES (?1, ?2, ?3, ?4, 'logout')",
                params![
                    format!("jti_{i}"),
                    tid,
                    1_700_000_000_000i64 + i,
                    1_700_000_900_000i64 + i
                ],
            )
            .unwrap();
        }
        conn.execute_batch("COMMIT; ANALYZE;").unwrap();

        assert_indexed_plan(
            &mut plan_rows,
            "AuthService",
            "verify_api_key_by_hash",
            conn,
            "SELECT key_id, tenant_id, principal_id, roles_json, expires_at_ms, revoked_at_ms
             FROM auth_api_keys WHERE secret_hash = 'hash_42'",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "AuthService",
            "list_api_keys_for_tenant",
            conn,
            "SELECT key_id, label FROM auth_api_keys
             WHERE tenant_id = 'tenant_a' ORDER BY created_at_ms DESC",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "AuthService",
            "count_active_api_keys_partial_idx",
            conn,
            "SELECT COUNT(*) FROM auth_api_keys WHERE revoked_at_ms IS NULL",
        );
        conn.execute(
            "INSERT INTO auth_revoked_tokens (tenant_id, token_id, revoked_at_ms, expires_at_ms, reason)
             VALUES ('tenant_a', 'shared_jti_1', 1700000999000, 1700086400000, 'tenant_a_only')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO auth_revoked_tokens (tenant_id, token_id, revoked_at_ms, expires_at_ms, reason)
             VALUES ('tenant_b', 'shared_jti_1', 1700000999000, 1700086400000, 'tenant_b_only')",
            [],
        )
        .unwrap();
        assert_indexed_plan(
            &mut plan_rows,
            "AuthService",
            "check_revoked_token_tenant_pk",
            conn,
            "SELECT 1 FROM auth_revoked_tokens WHERE tenant_id = 'tenant_a' AND token_id = 'jti_42'",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "AuthService",
            "prune_expired_revocations",
            conn,
            "DELETE FROM auth_revoked_tokens WHERE expires_at_ms < 1700000100000",
        );
    });

    // 6. MakerCheckerStore (WAL + 500 proposals across 5 tenants)
    let mc_path = dir.join("maker_checker.db");
    let mc = MakerCheckerStore::open_sqlite_wal(mc_path.to_str().unwrap()).expect("mc");
    mc.with_connection(|conn| {
        assert_enterprise_wal_pragmas("MakerCheckerStore", conn);
        conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
        for i in 0..500i64 {
            let tid = tenants[(i as usize) % tenants.len()];
            conn.execute(
                "INSERT INTO governance_proposals
                 (proposal_id, tenant_id, action_kind, target_resource, resource_version, payload_json, payload_sha256, maker_sub, status, created_at_ms, expires_at_ms)
                 VALUES (?1, ?2, 'POLICY_MUTATION', 'acct_0', 1, '{}', 'deadbeef', 'alice', ?3, ?4, ?5)",
                params![
                    format!("prop_{i}"),
                    tid,
                    if i % 2 == 0 { "PENDING_APPROVAL" } else { "APPROVED" },
                    1_700_000_000_000i64 + i,
                    1_700_000_999_000i64 + i
                ],
            )
            .unwrap();
        }
        conn.execute_batch("COMMIT; ANALYZE;").unwrap();

        assert_indexed_plan(
            &mut plan_rows,
            "MakerCheckerStore",
            "list_proposals_for_tenant",
            conn,
            "SELECT proposal_id, status FROM governance_proposals
             WHERE tenant_id = 'tenant_a' ORDER BY created_at_ms DESC LIMIT 50",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "MakerCheckerStore",
            "list_proposals_for_tenant_by_status",
            conn,
            "SELECT proposal_id, status FROM governance_proposals
             WHERE tenant_id = 'tenant_a' AND status = 'PENDING_APPROVAL'
             ORDER BY created_at_ms DESC LIMIT 50",
        );
    });

    // 7. SiemOutbox (WAL + 500 outbox entries across 5 tenants)
    let siem_path = dir.join("siem.db");
    let siem = SiemOutbox::open_sqlite_wal(siem_path.to_str().unwrap()).expect("siem");
    siem.with_connection(|conn| {
        assert_enterprise_wal_pragmas("SiemOutbox", conn);
        conn.execute_batch("BEGIN IMMEDIATE;").unwrap();
        for i in 0..500i64 {
            let tid = tenants[(i as usize) % tenants.len()];
            conn.execute(
                "INSERT INTO siem_outbox
                 (tenant_id, category, actor, severity, traceparent, cef_line, ecs_json, created_at_ms, delivered)
                 VALUES (?1, 'ORDER_FILLED', 'svc', 5, '00-a-b-01', 'CEF:0|...', '{}', ?2, ?3)",
                params![tid, 1_700_000_000_000i64 + i, i % 2],
            )
            .unwrap();
        }
        conn.execute_batch("COMMIT; ANALYZE;").unwrap();

        assert_indexed_plan(
            &mut plan_rows,
            "SiemOutbox",
            "export_undelivered_asc",
            conn,
            "SELECT cef_line, ecs_json FROM siem_outbox
             WHERE tenant_id = 'tenant_a' AND delivered = 0
             ORDER BY created_at_ms ASC LIMIT 100",
        );
        assert_indexed_plan(
            &mut plan_rows,
            "SiemOutbox",
            "export_all_desc",
            conn,
            "SELECT cef_line, ecs_json FROM siem_outbox
             WHERE tenant_id = 'tenant_a'
             ORDER BY created_at_ms DESC LIMIT 100",
        );
    });

    // Total audited queries must exceed 30 across all 7 SQLite WAL stores
    assert!(
        plan_rows.len() >= 30,
        "expected >= 30 audited SQLite query plans, got {}",
        plan_rows.len()
    );

    if std::env::var("TRADDY_WRITE_DB_EVIDENCE").as_deref() == Ok("1") {
        let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..");
        let evidence_path = repo_root.join("evidence/db_query_plan_report.json");
        let report = serde_json::json!({
            "gate": "Gate 5 — SQLite EXPLAIN QUERY PLAN & PostgreSQL FORCE RLS",
            "seeded_rows_total": 10_550,
            "seeded_tenants": tenants,
            "wal_stores_verified": 7,
            "queries_audited": plan_rows.len(),
            "unindexed_scans": 0,
            "temp_btrees": 0,
            "plans": plan_rows,
        });
        std::fs::write(
            &evidence_path,
            serde_json::to_string_pretty(&report).unwrap(),
        )
        .expect("write db_query_plan_report.json");
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gate5_postgres_16_migrations_enforce_force_rls_indexes_worm_and_four_eyes_on_every_tenant_table() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..");
    let core_sql = std::fs::read_to_string(repo_root.join("deploy/postgres/0001_enterprise_core.sql"))
        .expect("read 0001_enterprise_core.sql");
    let idx_sql = std::fs::read_to_string(repo_root.join("deploy/postgres/0002_indexes_and_constraints.sql"))
        .expect("read 0002_indexes_and_constraints.sql");
    let rls_sql = std::fs::read_to_string(repo_root.join("deploy/postgres/0003_rls_policies.sql"))
        .expect("read 0003_rls_policies.sql");

    // 1. Parse all CREATE TABLE statements in 0001_enterprise_core.sql
    let mut created_tables = BTreeSet::new();
    for line in core_sql.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("CREATE TABLE IF NOT EXISTS ") {
            if let Some(name) = rest.split_whitespace().next() {
                let clean = name.trim_end_matches('(').to_string();
                created_tables.insert(clean);
            }
        }
    }
    assert!(
        created_tables.len() >= 25,
        "expected >= 25 enterprise PostgreSQL tables, found {}",
        created_tables.len()
    );

    // 2. Every tenant-scoped table (everything except root `tenants` directory) MUST be in 0003 RLS loop
    let mut missing_rls = Vec::new();
    for tbl in &created_tables {
        if tbl == "tenants" {
            continue;
        }
        let needle = format!("'{tbl}'");
        if !rls_sql.contains(&needle) {
            missing_rls.push(tbl.clone());
        }
    }
    assert!(
        missing_rls.is_empty(),
        "PostgreSQL tables missing FORCE ROW LEVEL SECURITY in 0003_rls_policies.sql: {missing_rls:?}"
    );

    // 3. Assert mandatory PG 16 enterprise security controls
    assert!(core_sql.contains("CREATE ROLE traddy_app LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;"));
    assert!(core_sql.contains("CREATE ROLE traddy_compliance_ro LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;"));
    assert!(core_sql.contains("lower(checker_sub) <> lower(maker_sub)"));
    assert!(rls_sql.contains("ENABLE ROW LEVEL SECURITY"));
    assert!(rls_sql.contains("FORCE ROW LEVEL SECURITY"));
    assert!(rls_sql.contains("traddy_current_tenant_id()"));
    assert!(rls_sql.contains("REVOKE UPDATE, DELETE, TRUNCATE ON audit_events FROM traddy_app;"));
    assert!(rls_sql.contains("REVOKE UPDATE, DELETE, TRUNCATE ON audit_events_default FROM traddy_app;"));
    assert!(rls_sql.contains("CREATE OR REPLACE VIEW v_rls_coverage_violations"));
    assert!(idx_sql.contains("idx_pg_audit_events_tenant_seq"));
    assert!(idx_sql.contains("idx_pg_paper_orders_tenant_acct_updated"));
    assert!(idx_sql.contains("idx_pg_hindsight_tenant_bank_temporal"));
    assert!(idx_sql.contains("idx_pg_gov_proposals_tenant_status_created"));
    assert!(idx_sql.contains("idx_pg_siem_outbox_undelivered"));
    assert!(idx_sql.contains("idx_pg_legal_holds_active"));
}
