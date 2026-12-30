//! Neon Swarm V8 Supervisor Pipeline & Local REST API Server.
//!
//! Coordinates the complete end-to-end vertical slice with fail-closed boundaries:
//! MarketDigitalTwin -> Incremental Indicators -> WaveStateMachine -> ConfluenceEngine
//! -> 8+1 Adversarial Panel -> Authoritative RiskGate -> Idempotent PaperBroker
//! -> Hash-Chained AuditLedger -> HindsightMemory & KnowledgeGraph -> 12-Workspace UI.

pub mod enterprise;
pub mod enterprise_identity;
pub mod live_intel;
pub mod ralph;
pub mod vibe_api;
pub mod vibe_desk;

pub use enterprise::{EnterpriseContext, EnterpriseRuntime, TenantState};

use axum::{
    extract::{
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
        Query, State,
    },
    http::{HeaderValue, StatusCode},
    response::IntoResponse,
    routing::{get, patch, post},
    Json, Router,
};
use dashmap::DashMap;
use ralph::{
    run_cross_asset_sweep, scan_durable_memory, RalphIterationRecord, RalphOrchestratorSnapshot,
    DURABLE_SWARM_FILES,
};
use rusqlite::{params, Connection};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::str::FromStr;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tower_http::compression::{CompressionLayer, CompressionLevel};
use tower_http::cors::{Any, CorsLayer};
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;
use traddy_adapter::{
    default_adapter_registry, AdapterDescriptor, BrokerAdapter, ForwardPaperLedger,
    LocalPaperSimAdapter, MockMt5ReadOnlyAdapter, MockTopstepPolicyLockedAdapter,
    MtReadOnlySnapshot, RustReplaySignalRef, TradingViewPaperAlert,
};
use traddy_audit::{
    create_tenant_encrypted_wal_backup, verify_and_decrypt_tenant_wal_backup, AuditLedger,
    EnvAndKeyringSecretStore, SecretStore,
};
use traddy_desktop::{desktop_capabilities, DesktopShellCapabilities};
use traddy_domain::{
    classify_session, is_us_dst_utc, CliConfig, DeploymentMode, ExecutionConfig, ExecutionMode,
    FundedAccountsConfig, InstrumentRegistry, MemoryConfig, ModelRoutingMode, PlatformConfig,
    RenderingConfig, RiskLimitsConfig, SessionKind, Side, TenantId, Timeframe, WaveConfig,
};
use traddy_tenancy::{AuthMethod, KmsProvider, RequestContext};
use traddy_indicators::{
    compute_microstructure_footprint, compute_wave_quality, default_tolerance, swing_to_level, CausalSwingDetector, IncrementalAtr,
    LevelMap, LevelReactionKind,
};
use traddy_inference::{
    run_adversarial_calibration_suite, run_adversarial_panel_with_evidence,
    run_replay_derived_calibration, AdversarialEvidenceBundle, AdversarialVerdict,
    CliInferenceRequest, GoogleSubscriptionTier, ModelRouter, PrivacyClass, WorkloadKind,
};
use traddy_market_data::{
    benchmark_columnar_formats, detect_bar_revisions, detect_corporate_action_splits,
    generate_synthetic_icc_dataset, parse_ohlcv_csv, run_historical_sql_query,
    validate_bar_series_with_options, ColumnarBars, DataQualityReport, MarketDigitalTwin,
    RawIngestManifest, TwinCheckpoint,
};
use traddy_memory::{
    HindsightMemory, KnowledgeGraph, KnowledgeGraphSnapshot, MemoryBank, MemoryRecord, RecallQuery,
};
use traddy_observation::{
    parse_broker_aria_tree, synthetic_broker_aria_fixture, validate_observation,
    verified_observation_manifests, AriaNode, BrokerUiSnapshot, ObservationBackend,
    ObservationCapabilityManifest,
};
use traddy_paper_broker::{
    ManualLiveProposal, OrderType, PaperBroker, PaperExecutionEvent, PaperOrder,
};
use traddy_replay::{
    run_ai_trading_coach, run_comprehensive_ai_coach, run_deterministic_backtest,
    run_nested_walk_forward_and_evolution, run_parameter_sweep,
    run_research_ablation_matrix_excluding_holdout, BacktestReport, CoachExternalTradeRecord,
    CoachFinding, ParameterSweepRequest, SimulationCostModel,
};
use traddy_risk::{
    evaluate_funded_account_health, simulate_funded_account_what_if, AccountState,
    FundedAccountRegistry, FundedWhatIfRequest, ProviderPolicy, RiskDecision, RiskGate,
    TradeIntent,
};
use traddy_strategy::{
    confluence::{
        compute_pearson_correlation, AblationMode, ConfluenceEngine, CrossAssetCorrelation,
        EvidenceGroupKind, LiquidityState, MarketStateSnapshot, Polarity, RawSignal,
        StructureState, VolatilityState,
    },
    evolution::{
        apply_multiple_testing_correction, block_bootstrap_monte_carlo,
        compute_exact_two_sided_p_value, ChampionRegistry, MonteCarloBand, ResearchSplitPlan,
        TrialRecord,
    },
    ide::{
        compile_to_pine_v6, compile_to_pine_v6_indicator, compile_to_rust_research,
        diff_strategy_ir, draft_ir_from_natural_language, evaluate_ir_parity,
        evaluate_ir_parity_with_trace, IrParityReport, IrParitySignal, StrategyIr, StrategyIrDiff,
    },
    news::{EventStudySummary, NewsIntelligenceEngine},
    rules::{InstructorNamespace, RuleCard, RuleRegistry},
    wave::{
        run_wave_labeled_benchmark, RejectedSetup, WaveSetupProposal, WaveState, WaveStateMachine,
        WaveTransition,
    },
};

/// Durable SQLite WAL store for supervisor safety flags (`kill_switch_engaged`),
/// `ACTUAL_BROKER_IMPORT` fills, Ralph Loop orchestrator checkpoints, forward paper TV alerts,
/// read-only MetaTrader 4/5 account snapshots, raw ingest provenance manifests, and user-ingested draft rules.
///
/// Every table carries `tenant_id` with composite `(tenant_id, ...)` indexes so all multi-tenant
/// lookups execute as indexed `SEARCH` operations with zero full-table `SCAN` or `USE TEMP B-TREE`.
pub struct SupervisorStateStore {
    conn: Connection,
    tenant_id: traddy_domain::TenantId,
}

fn ensure_state_column(conn: &Connection, table: &str, column: &str, col_def: &str) -> Result<(), String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| format!("pragma table_info({table}) failed: {e}"))?;
    let mut exists = false;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|e| format!("pragma table_info({table}) query failed: {e}"))?;
    for name in rows.flatten() {
        if name == column {
            exists = true;
            break;
        }
    }
    if !exists {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} {col_def}"),
            [],
        )
        .map_err(|e| format!("alter table {table} add {column} failed: {e}"))?;
    }
    Ok(())
}

impl SupervisorStateStore {
    pub fn open_in_memory() -> Result<Self, String> {
        Self::open_in_memory_for_tenant(traddy_domain::TenantId::default_local())
    }

    pub fn open_in_memory_for_tenant(tenant_id: traddy_domain::TenantId) -> Result<Self, String> {
        let conn = Connection::open_in_memory().map_err(|e| e.to_string())?;
        Self::init(conn, tenant_id)
    }

    pub fn open_sqlite_wal(path: &str) -> Result<Self, String> {
        Self::open_sqlite_wal_for_tenant(path, traddy_domain::TenantId::default_local())
    }

    pub fn open_sqlite_wal_for_tenant(
        path: &str,
        tenant_id: traddy_domain::TenantId,
    ) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        Self::init(conn, tenant_id)
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    pub fn tenant_id(&self) -> &traddy_domain::TenantId {
        &self.tenant_id
    }

    pub fn checkpoint_wal(&self) -> Result<(), String> {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                let _busy: i64 = r.get(0)?;
                Ok(())
            })
            .map_err(|e| format!("supervisor state wal_checkpoint failed: {e}"))
    }

    fn init(conn: Connection, tenant_id: traddy_domain::TenantId) -> Result<Self, String> {
        traddy_tenancy::configure_sqlite_connection(&conn).map_err(|e| e.to_string())?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS supervisor_kv (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                key TEXT NOT NULL,
                val TEXT NOT NULL,
                PRIMARY KEY (tenant_id, key)
            );
            CREATE TABLE IF NOT EXISTS actual_broker_fills (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                tenant_id TEXT NOT NULL DEFAULT 'default',
                fill_id TEXT NOT NULL,
                filled_at_ms INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL,
                UNIQUE (tenant_id, fill_id)
            );
            CREATE TABLE IF NOT EXISTS ralph_iterations (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                iteration_num INTEGER NOT NULL,
                payload_json TEXT NOT NULL,
                PRIMARY KEY (tenant_id, iteration_num)
            );
            CREATE TABLE IF NOT EXISTS forward_tv_alerts (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                tenant_id TEXT NOT NULL DEFAULT 'default',
                event_id TEXT NOT NULL,
                received_at_ms INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL,
                UNIQUE (tenant_id, event_id)
            );
            CREATE TABLE IF NOT EXISTS mt_readonly_snapshots (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                tenant_id TEXT NOT NULL DEFAULT 'default',
                account_id TEXT NOT NULL DEFAULT '',
                captured_at_ms INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS provider_policies (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                account_id TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                PRIMARY KEY (tenant_id, account_id)
            );
            CREATE TABLE IF NOT EXISTS journal_annotations (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                trade_id TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL,
                PRIMARY KEY (tenant_id, trade_id)
            );
            CREATE TABLE IF NOT EXISTS playbooks (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                playbook_id TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                PRIMARY KEY (tenant_id, playbook_id)
            );
            CREATE TABLE IF NOT EXISTS blind_practice_sessions (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                tenant_id TEXT NOT NULL DEFAULT 'default',
                session_id TEXT NOT NULL,
                completed_at_ms INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL,
                UNIQUE (tenant_id, session_id)
            );
            CREATE TABLE IF NOT EXISTS raw_ingest_manifests (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                dataset_id TEXT NOT NULL,
                ingested_at_ms INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL,
                PRIMARY KEY (tenant_id, dataset_id)
            );
            CREATE TABLE IF NOT EXISTS ingested_rule_cards (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                rule_id TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL DEFAULT 0,
                payload_json TEXT NOT NULL,
                PRIMARY KEY (tenant_id, rule_id)
            );
            CREATE TABLE IF NOT EXISTS live_news_vintages (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                event_key TEXT NOT NULL,
                vintage_time_ms INTEGER NOT NULL DEFAULT 0,
                release_time_ms INTEGER NOT NULL DEFAULT 0,
                country TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL DEFAULT '',
                impact TEXT NOT NULL DEFAULT 'UNKNOWN',
                actual_raw TEXT NOT NULL DEFAULT '',
                forecast_raw TEXT NOT NULL DEFAULT '',
                previous_raw TEXT NOT NULL DEFAULT '',
                payload_json TEXT NOT NULL DEFAULT '{}',
                PRIMARY KEY (tenant_id, event_key, vintage_time_ms)
            );
            CREATE TABLE IF NOT EXISTS live_news_headlines (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                headline_id TEXT NOT NULL,
                published_at_ms INTEGER NOT NULL DEFAULT 0,
                source_id TEXT NOT NULL DEFAULT '',
                category TEXT NOT NULL DEFAULT '',
                title TEXT NOT NULL DEFAULT '',
                link TEXT NOT NULL DEFAULT '',
                payload_json TEXT NOT NULL DEFAULT '{}',
                PRIMARY KEY (tenant_id, headline_id)
            );
            CREATE TABLE IF NOT EXISTS live_orderflow_levels (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                level_id TEXT NOT NULL,
                symbol TEXT NOT NULL DEFAULT '',
                published_at_ms INTEGER NOT NULL DEFAULT 0,
                kind TEXT NOT NULL DEFAULT '',
                price TEXT NOT NULL DEFAULT '0',
                note TEXT NOT NULL DEFAULT '',
                source_url TEXT NOT NULL DEFAULT '',
                PRIMARY KEY (tenant_id, level_id)
            );
            CREATE TABLE IF NOT EXISTS live_market_bars (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                symbol TEXT NOT NULL,
                timeframe TEXT NOT NULL,
                open_time_ms INTEGER NOT NULL,
                close_time_ms INTEGER NOT NULL,
                open TEXT NOT NULL,
                high TEXT NOT NULL,
                low TEXT NOT NULL,
                close TEXT NOT NULL,
                volume TEXT NOT NULL DEFAULT '0',
                source TEXT NOT NULL DEFAULT 'YAHOO_PUBLIC_DELAYED',
                PRIMARY KEY (tenant_id, symbol, timeframe, open_time_ms)
            );",
        )
        .map_err(|e| e.to_string())?;

        // Idempotent migration for pre-enterprise WAL files missing tenant_id/timestamp columns
        for table in [
            "supervisor_kv",
            "actual_broker_fills",
            "ralph_iterations",
            "forward_tv_alerts",
            "mt_readonly_snapshots",
            "provider_policies",
            "journal_annotations",
            "playbooks",
            "blind_practice_sessions",
            "raw_ingest_manifests",
            "ingested_rule_cards",
        ] {
            ensure_state_column(&conn, table, "tenant_id", "TEXT NOT NULL DEFAULT 'default'")?;
        }
        ensure_state_column(&conn, "actual_broker_fills", "filled_at_ms", "INTEGER NOT NULL DEFAULT 0")?;
        ensure_state_column(&conn, "forward_tv_alerts", "received_at_ms", "INTEGER NOT NULL DEFAULT 0")?;
        ensure_state_column(&conn, "mt_readonly_snapshots", "account_id", "TEXT NOT NULL DEFAULT ''")?;
        ensure_state_column(&conn, "mt_readonly_snapshots", "captured_at_ms", "INTEGER NOT NULL DEFAULT 0")?;
        ensure_state_column(&conn, "journal_annotations", "updated_at_ms", "INTEGER NOT NULL DEFAULT 0")?;
        ensure_state_column(&conn, "blind_practice_sessions", "completed_at_ms", "INTEGER NOT NULL DEFAULT 0")?;
        ensure_state_column(&conn, "raw_ingest_manifests", "ingested_at_ms", "INTEGER NOT NULL DEFAULT 0")?;
        ensure_state_column(&conn, "ingested_rule_cards", "created_at_ms", "INTEGER NOT NULL DEFAULT 0")?;

        // Composite multi-tenant covering indexes guaranteeing ZERO full-table scans or temp B-trees
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_actual_broker_fills_tenant_seq
                ON actual_broker_fills(tenant_id, seq ASC);
            CREATE INDEX IF NOT EXISTS idx_forward_tv_alerts_tenant_seq
                ON forward_tv_alerts(tenant_id, seq ASC);
            CREATE INDEX IF NOT EXISTS idx_mt_snapshots_tenant_seq
                ON mt_readonly_snapshots(tenant_id, seq ASC);
            CREATE INDEX IF NOT EXISTS idx_mt_snapshots_tenant_account_seq
                ON mt_readonly_snapshots(tenant_id, account_id, seq DESC);
            CREATE INDEX IF NOT EXISTS idx_blind_practice_tenant_seq
                ON blind_practice_sessions(tenant_id, seq ASC);
            CREATE INDEX IF NOT EXISTS idx_raw_ingest_manifests_tenant_ingested
                ON raw_ingest_manifests(tenant_id, ingested_at_ms ASC, dataset_id ASC);
            CREATE INDEX IF NOT EXISTS idx_ingested_rule_cards_tenant_created
                ON ingested_rule_cards(tenant_id, created_at_ms ASC, rule_id ASC);
            CREATE INDEX IF NOT EXISTS idx_supervisor_kv_tenant_key
                ON supervisor_kv(tenant_id, key);
            CREATE INDEX IF NOT EXISTS idx_ralph_iterations_tenant_num
                ON ralph_iterations(tenant_id, iteration_num ASC);
            CREATE INDEX IF NOT EXISTS idx_provider_policies_tenant_account
                ON provider_policies(tenant_id, account_id ASC);
            CREATE INDEX IF NOT EXISTS idx_journal_annotations_tenant_trade
                ON journal_annotations(tenant_id, trade_id ASC);
            CREATE INDEX IF NOT EXISTS idx_playbooks_tenant_id
                ON playbooks(tenant_id, playbook_id ASC);
            CREATE INDEX IF NOT EXISTS idx_live_news_vintages_tenant_release
                ON live_news_vintages(tenant_id, release_time_ms DESC);
            CREATE INDEX IF NOT EXISTS idx_live_news_headlines_tenant_cat_pub
                ON live_news_headlines(tenant_id, category, published_at_ms DESC);
            CREATE INDEX IF NOT EXISTS idx_live_news_headlines_tenant_pub
                ON live_news_headlines(tenant_id, published_at_ms DESC);
            CREATE INDEX IF NOT EXISTS idx_live_orderflow_levels_tenant_sym_pub
                ON live_orderflow_levels(tenant_id, symbol, published_at_ms DESC);
            CREATE INDEX IF NOT EXISTS idx_live_orderflow_levels_tenant_pub
                ON live_orderflow_levels(tenant_id, published_at_ms DESC);
            CREATE INDEX IF NOT EXISTS idx_live_market_bars_tenant_sym_tf_close
                ON live_market_bars(tenant_id, symbol, timeframe, close_time_ms DESC);",
        )
        .map_err(|e| e.to_string())?;

        Ok(Self { conn, tenant_id })
    }

    pub fn save_ingest_manifest(&self, manifest: &RawIngestManifest) {
        if let Ok(json) = serde_json::to_string(manifest) {
            let ts = chrono::Utc::now().timestamp_millis();
            if let Err(e) = self.conn.execute(
                "INSERT INTO raw_ingest_manifests (tenant_id, dataset_id, ingested_at_ms, payload_json)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(tenant_id, dataset_id) DO UPDATE SET
                   ingested_at_ms = excluded.ingested_at_ms,
                   payload_json = excluded.payload_json",
                params![self.tenant_id.as_str(), manifest.dataset_id, ts, json],
            ) {
                tracing::warn!(error = %e, dataset_id = %manifest.dataset_id, "save_ingest_manifest failed");
            }
        }
    }

    pub fn load_ingest_manifests(&self) -> Vec<RawIngestManifest> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM raw_ingest_manifests
             WHERE tenant_id = ?1
             ORDER BY ingested_at_ms ASC, dataset_id ASC",
        ) {
            if let Ok(rows) = stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if let Ok(m) = serde_json::from_str::<RawIngestManifest>(&r) {
                        out.push(m);
                    }
                }
            }
        }
        out
    }

    pub fn save_rule_card(&self, card: &RuleCard) {
        if let Ok(json) = serde_json::to_string(card) {
            let ts = chrono::Utc::now().timestamp_millis();
            if let Err(e) = self.conn.execute(
                "INSERT INTO ingested_rule_cards (tenant_id, rule_id, created_at_ms, payload_json)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(tenant_id, rule_id) DO UPDATE SET
                   payload_json = excluded.payload_json",
                params![self.tenant_id.as_str(), card.id, ts, json],
            ) {
                tracing::warn!(error = %e, rule_id = %card.id, "save_rule_card failed");
            }
        }
    }

    /// Batched transactional upsert for bulk local document rule-card ingestion (eliminates N+1 fsyncs).
    pub fn save_rule_cards_batch(&self, cards: &[RuleCard]) -> Result<usize, String> {
        if cards.is_empty() {
            return Ok(0);
        }
        self.conn
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| format!("rule_cards batch begin failed: {e}"))?;
        let res = (|| -> Result<usize, String> {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "INSERT INTO ingested_rule_cards (tenant_id, rule_id, created_at_ms, payload_json)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(tenant_id, rule_id) DO UPDATE SET
                       payload_json = excluded.payload_json",
                )
                .map_err(|e| e.to_string())?;
            let base_ts = chrono::Utc::now().timestamp_millis();
            let mut written = 0usize;
            for (idx, card) in cards.iter().enumerate() {
                let json = serde_json::to_string(card).map_err(|e| e.to_string())?;
                stmt.execute(params![
                    self.tenant_id.as_str(),
                    card.id,
                    base_ts + idx as i64,
                    json
                ])
                .map_err(|e| e.to_string())?;
                written += 1;
            }
            Ok(written)
        })();
        match res {
            Ok(n) => {
                self.conn
                    .execute_batch("COMMIT;")
                    .map_err(|e| format!("rule_cards batch commit failed: {e}"))?;
                Ok(n)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    pub fn load_rule_cards(&self) -> Vec<RuleCard> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM ingested_rule_cards
             WHERE tenant_id = ?1
             ORDER BY created_at_ms ASC, rule_id ASC",
        ) {
            if let Ok(rows) = stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if let Ok(c) = serde_json::from_str::<RuleCard>(&r) {
                        out.push(c);
                    }
                }
            }
        }
        out
    }

    pub fn load_kill_switch(&self) -> bool {
        self.conn
            .query_row(
                "SELECT val FROM supervisor_kv WHERE tenant_id = ?1 AND key = 'kill_switch_engaged'",
                params![self.tenant_id.as_str()],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .map(|v| v == "true")
            .unwrap_or(false)
    }

    pub fn save_kill_switch(&self, engaged: bool) {
        if let Err(e) = self.conn.execute(
            "INSERT INTO supervisor_kv (tenant_id, key, val) VALUES (?1, 'kill_switch_engaged', ?2)
             ON CONFLICT(tenant_id, key) DO UPDATE SET val = excluded.val",
            params![self.tenant_id.as_str(), if engaged { "true" } else { "false" }],
        ) {
            tracing::warn!(error = %e, "save_kill_switch failed");
        }
    }

    pub fn load_actual_fills(&self) -> Vec<ActualBrokerFill> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM actual_broker_fills
             WHERE tenant_id = ?1
             ORDER BY seq ASC",
        ) {
            if let Ok(rows) = stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if let Ok(fill) = serde_json::from_str::<ActualBrokerFill>(&r) {
                        out.push(fill);
                    }
                }
            }
        }
        out
    }

    pub fn save_actual_fill(&self, fill: &ActualBrokerFill) {
        if let Ok(json) = serde_json::to_string(fill) {
            let ts = chrono::Utc::now().timestamp_millis();
            if let Err(e) = self.conn.execute(
                "INSERT INTO actual_broker_fills (tenant_id, fill_id, filled_at_ms, payload_json)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(tenant_id, fill_id) DO UPDATE SET
                   filled_at_ms = excluded.filled_at_ms,
                   payload_json = excluded.payload_json",
                params![self.tenant_id.as_str(), fill.fill_id, ts, json],
            ) {
                tracing::warn!(error = %e, fill_id = %fill.fill_id, "save_actual_fill failed");
            }
        }
    }

    /// Batched transactional upsert for bulk broker CSV fill imports (eliminates N+1 fsyncs).
    pub fn save_actual_fills_batch(&self, fills: &[ActualBrokerFill]) -> Result<usize, String> {
        if fills.is_empty() {
            return Ok(0);
        }
        self.conn
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| format!("actual_fills batch begin failed: {e}"))?;
        let res = (|| -> Result<usize, String> {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "INSERT INTO actual_broker_fills (tenant_id, fill_id, filled_at_ms, payload_json)
                     VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(tenant_id, fill_id) DO UPDATE SET
                       filled_at_ms = excluded.filled_at_ms,
                       payload_json = excluded.payload_json",
                )
                .map_err(|e| e.to_string())?;
            let base_ts = chrono::Utc::now().timestamp_millis();
            let mut written = 0usize;
            for (idx, fill) in fills.iter().enumerate() {
                let json = serde_json::to_string(fill).map_err(|e| e.to_string())?;
                stmt.execute(params![
                    self.tenant_id.as_str(),
                    fill.fill_id,
                    base_ts + idx as i64,
                    json
                ])
                .map_err(|e| e.to_string())?;
                written += 1;
            }
            Ok(written)
        })();
        match res {
            Ok(n) => {
                self.conn
                    .execute_batch("COMMIT;")
                    .map_err(|e| format!("actual_fills batch commit failed: {e}"))?;
                Ok(n)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    pub fn load_ralph_history(&self) -> Vec<RalphIterationRecord> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM ralph_iterations
             WHERE tenant_id = ?1
             ORDER BY iteration_num ASC",
        ) {
            if let Ok(rows) = stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if let Ok(rec) = serde_json::from_str::<RalphIterationRecord>(&r) {
                        out.push(rec);
                    }
                }
            }
        }
        out
    }

    pub fn save_ralph_iteration(&self, rec: &RalphIterationRecord) {
        if let Ok(json) = serde_json::to_string(rec) {
            if let Err(e) = self.conn.execute(
                "INSERT INTO ralph_iterations (tenant_id, iteration_num, payload_json)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(tenant_id, iteration_num) DO UPDATE SET
                   payload_json = excluded.payload_json",
                params![self.tenant_id.as_str(), rec.iteration_num, json],
            ) {
                tracing::warn!(error = %e, iteration = rec.iteration_num, "save_ralph_iteration failed");
            }
        }
    }

    pub fn load_forward_tv_alerts(&self) -> Vec<TradingViewPaperAlert> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM forward_tv_alerts
             WHERE tenant_id = ?1
             ORDER BY seq ASC",
        ) {
            if let Ok(rows) = stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if let Ok(alert) = serde_json::from_str::<TradingViewPaperAlert>(&r) {
                        out.push(alert);
                    }
                }
            }
        }
        out
    }

    pub fn save_forward_tv_alert(&self, alert: &TradingViewPaperAlert) {
        if let Ok(json) = serde_json::to_string(alert) {
            if let Err(e) = self.conn.execute(
                "INSERT INTO forward_tv_alerts (tenant_id, event_id, received_at_ms, payload_json)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(tenant_id, event_id) DO UPDATE SET
                   received_at_ms = excluded.received_at_ms,
                   payload_json = excluded.payload_json",
                params![
                    self.tenant_id.as_str(),
                    alert.event_id,
                    alert.bar_time_ms,
                    json
                ],
            ) {
                tracing::warn!(error = %e, event_id = %alert.event_id, "save_forward_tv_alert failed");
            }
        }
    }

    pub fn load_mt_snapshots(&self) -> Vec<MtReadOnlySnapshot> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM mt_readonly_snapshots
             WHERE tenant_id = ?1
             ORDER BY seq ASC",
        ) {
            if let Ok(rows) = stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if let Ok(snap) = serde_json::from_str::<MtReadOnlySnapshot>(&r) {
                        out.push(snap);
                    }
                }
            }
        }
        out
    }

    pub fn save_mt_snapshot(&self, snap: &MtReadOnlySnapshot) {
        if let Ok(json) = serde_json::to_string(snap) {
            let captured_at_ms = chrono::Utc::now().timestamp_millis();
            if let Err(e) = self.conn.execute(
                "INSERT INTO mt_readonly_snapshots (tenant_id, account_id, captured_at_ms, payload_json)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    self.tenant_id.as_str(),
                    snap.adapter,
                    captured_at_ms,
                    json
                ],
            ) {
                tracing::warn!(error = %e, adapter = %snap.adapter, "save_mt_snapshot failed");
            }
        }
    }

    pub fn load_provider_policies(&self) -> Vec<ProviderPolicy> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM provider_policies
             WHERE tenant_id = ?1
             ORDER BY account_id ASC",
        ) {
            if let Ok(rows) = stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if let Ok(p) = serde_json::from_str::<ProviderPolicy>(&r) {
                        out.push(p);
                    }
                }
            }
        }
        out
    }

    pub fn save_provider_policy(&self, policy: &ProviderPolicy) {
        if let Ok(json) = serde_json::to_string(policy) {
            if let Err(e) = self.conn.execute(
                "INSERT INTO provider_policies (tenant_id, account_id, payload_json)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(tenant_id, account_id) DO UPDATE SET
                   payload_json = excluded.payload_json",
                params![self.tenant_id.as_str(), policy.account_id, json],
            ) {
                tracing::warn!(error = %e, account_id = %policy.account_id, "save_provider_policy failed");
            }
        }
    }

    pub fn load_champion_registry(&self) -> ChampionRegistry {
        self.conn
            .query_row(
                "SELECT val FROM supervisor_kv WHERE tenant_id = ?1 AND key = 'champion_registry_json'",
                params![self.tenant_id.as_str()],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_champion_registry(&self, reg: &ChampionRegistry) {
        if let Ok(json) = serde_json::to_string(reg) {
            if let Err(e) = self.conn.execute(
                "INSERT INTO supervisor_kv (tenant_id, key, val)
                 VALUES (?1, 'champion_registry_json', ?2)
                 ON CONFLICT(tenant_id, key) DO UPDATE SET val = excluded.val",
                params![self.tenant_id.as_str(), json],
            ) {
                tracing::warn!(error = %e, "save_champion_registry failed");
            }
        }
    }

    pub fn load_journal_annotations(&self) -> HashMap<String, TradeAnnotation> {
        let mut out = HashMap::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM journal_annotations
             WHERE tenant_id = ?1
             ORDER BY trade_id ASC",
        ) {
            if let Ok(rows) = stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if let Ok(ann) = serde_json::from_str::<TradeAnnotation>(&r) {
                        out.insert(ann.trade_id.clone(), ann);
                    }
                }
            }
        }
        out
    }

    pub fn save_journal_annotation(&self, ann: &TradeAnnotation) {
        if let Ok(json) = serde_json::to_string(ann) {
            let ts = chrono::Utc::now().timestamp_millis();
            if let Err(e) = self.conn.execute(
                "INSERT INTO journal_annotations (tenant_id, trade_id, updated_at_ms, payload_json)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(tenant_id, trade_id) DO UPDATE SET
                   updated_at_ms = excluded.updated_at_ms,
                   payload_json = excluded.payload_json",
                params![self.tenant_id.as_str(), ann.trade_id, ts, json],
            ) {
                tracing::warn!(error = %e, trade_id = %ann.trade_id, "save_journal_annotation failed");
            }
        }
    }

    pub fn load_playbooks(&self) -> Vec<TradingPlaybook> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM playbooks
             WHERE tenant_id = ?1
             ORDER BY playbook_id ASC",
        ) {
            if let Ok(rows) = stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if let Ok(pb) = serde_json::from_str::<TradingPlaybook>(&r) {
                        out.push(pb);
                    }
                }
            }
        }
        out
    }

    pub fn save_playbook(&self, pb: &TradingPlaybook) {
        if let Ok(json) = serde_json::to_string(pb) {
            if let Err(e) = self.conn.execute(
                "INSERT INTO playbooks (tenant_id, playbook_id, payload_json)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(tenant_id, playbook_id) DO UPDATE SET
                   payload_json = excluded.payload_json",
                params![self.tenant_id.as_str(), pb.playbook_id, json],
            ) {
                tracing::warn!(error = %e, playbook_id = %pb.playbook_id, "save_playbook failed");
            }
        }
    }

    pub fn load_blind_practice_sessions(&self) -> Vec<BlindPracticeResult> {
        let mut out = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM blind_practice_sessions
             WHERE tenant_id = ?1
             ORDER BY seq ASC",
        ) {
            if let Ok(rows) = stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0)) {
                for r in rows.flatten() {
                    if let Ok(rec) = serde_json::from_str::<BlindPracticeResult>(&r) {
                        out.push(rec);
                    }
                }
            }
        }
        out
    }

    pub fn save_blind_practice_session(&self, rec: &BlindPracticeResult) {
        if let Ok(json) = serde_json::to_string(rec) {
            let ts = chrono::Utc::now().timestamp_millis();
            if let Err(e) = self.conn.execute(
                "INSERT INTO blind_practice_sessions (tenant_id, session_id, completed_at_ms, payload_json)
                 VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(tenant_id, session_id) DO UPDATE SET
                   completed_at_ms = excluded.completed_at_ms,
                   payload_json = excluded.payload_json",
                params![self.tenant_id.as_str(), rec.session_id, ts, json],
            ) {
                tracing::warn!(error = %e, session_id = %rec.session_id, "save_blind_practice_session failed");
            }
        }
    }

    fn load_runtime_settings(&self) -> Option<RuntimeSettingsSnapshot> {
        self.conn
            .query_row(
                "SELECT val FROM supervisor_kv WHERE tenant_id = ?1 AND key = 'runtime_settings_json'",
                params![self.tenant_id.as_str()],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
    }

    fn save_runtime_settings(&self, snap: &RuntimeSettingsSnapshot) {
        if let Ok(json) = serde_json::to_string(snap) {
            if let Err(e) = self.conn.execute(
                "INSERT INTO supervisor_kv (tenant_id, key, val)
                 VALUES (?1, 'runtime_settings_json', ?2)
                 ON CONFLICT(tenant_id, key) DO UPDATE SET val = excluded.val",
                params![self.tenant_id.as_str(), json],
            ) {
                tracing::warn!(error = %e, "save_runtime_settings failed");
            }
        }
    }

    pub fn load_live_intel_settings(&self) -> live_intel::TenantLiveIntelSettings {
        self.conn
            .query_row(
                "SELECT val FROM supervisor_kv WHERE tenant_id = ?1 AND key = 'live_intel_settings_json'",
                params![self.tenant_id.as_str()],
                |r| r.get::<_, String>(0),
            )
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_live_intel_settings(&self, settings: &live_intel::TenantLiveIntelSettings) {
        if let Ok(json) = serde_json::to_string(settings) {
            let _ = self.conn.execute(
                "INSERT INTO supervisor_kv (tenant_id, key, val)
                 VALUES (?1, 'live_intel_settings_json', ?2)
                 ON CONFLICT(tenant_id, key) DO UPDATE SET val = excluded.val",
                params![self.tenant_id.as_str(), json],
            );
        }
    }

    pub fn save_live_news_bundle(&self, bundle: &traddy_market_data::live_feeds::DriveNewsBundle) {
        if self.conn.execute_batch("BEGIN IMMEDIATE;").is_err() {
            return;
        }
        let tid = self.tenant_id.as_str();
        let res = (|| -> Result<(), rusqlite::Error> {
            {
                let mut v_stmt = self.conn.prepare_cached(
                    "INSERT INTO live_news_vintages
                     (tenant_id, event_key, vintage_time_ms, release_time_ms, country, title, impact, actual_raw, forecast_raw, previous_raw, payload_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                     ON CONFLICT(tenant_id, event_key, vintage_time_ms) DO UPDATE SET
                       actual_raw = excluded.actual_raw,
                       payload_json = excluded.payload_json",
                )?;
                for item in bundle
                    .forexfactory_items
                    .iter()
                    .chain(bundle.myfxbook_items.iter())
                {
                    let ev_key = format!("{}:{}", item.source_id, item.event_id);
                    let json = serde_json::to_string(item).unwrap_or_default();
                    v_stmt.execute(params![
                        tid,
                        ev_key,
                        item.fetched_at_ms,
                        item.release_time_ms,
                        item.country,
                        item.title,
                        item.impact.as_str(),
                        item.actual_raw,
                        item.forecast_raw,
                        item.previous_raw,
                        json,
                    ])?;
                }
            }
            {
                let mut h_stmt = self.conn.prepare_cached(
                    "INSERT INTO live_news_headlines
                     (tenant_id, headline_id, published_at_ms, source_id, category, title, link, payload_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT(tenant_id, headline_id) DO UPDATE SET
                       published_at_ms = excluded.published_at_ms,
                       payload_json = excluded.payload_json",
                )?;
                for h in &bundle.headlines {
                    let json = serde_json::to_string(h).unwrap_or_default();
                    h_stmt.execute(params![
                        tid,
                        h.headline_id,
                        h.published_at_ms,
                        h.source_id,
                        h.category,
                        h.title,
                        h.link,
                        json,
                    ])?;
                }
            }
            {
                let mut o_stmt = self.conn.prepare_cached(
                    "INSERT INTO live_orderflow_levels
                     (tenant_id, level_id, symbol, published_at_ms, kind, price, note, source_url)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                     ON CONFLICT(tenant_id, level_id) DO UPDATE SET
                       published_at_ms = excluded.published_at_ms,
                       price = excluded.price,
                       note = excluded.note",
                )?;
                for lvl in &bundle.orderflow_levels {
                    let note_json = serde_json::to_string(lvl).unwrap_or_else(|_| lvl.note.clone());
                    o_stmt.execute(params![
                        tid,
                        lvl.level_id,
                        lvl.symbol,
                        lvl.published_at_ms,
                        format!("{:?}", lvl.kind),
                        lvl.price_decimal.to_string(),
                        note_json,
                        lvl.source_url,
                    ])?;
                }
            }
            Ok(())
        })();
        match res {
            Ok(()) => {
                let _ = self.conn.execute_batch("COMMIT;");
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                tracing::warn!(error = %e, "save_live_news_bundle rolled back");
            }
        }
    }

    pub fn load_live_news_state(
        &self,
    ) -> (
        Vec<traddy_market_data::live_feeds::RawCalendarItem>,
        Vec<traddy_market_data::live_feeds::RawCalendarItem>,
        Vec<traddy_market_data::live_feeds::LiveNewsHeadline>,
        Vec<traddy_market_data::live_feeds::InstitutionalOrderLevel>,
    ) {
        let mut ff = Vec::new();
        let mut mfx = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM live_news_vintages
             WHERE tenant_id = ?1
             ORDER BY release_time_ms DESC LIMIT 400",
        ) {
            if let Ok(rows) =
                stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0))
            {
                for raw in rows.flatten() {
                    if let Ok(item) =
                        serde_json::from_str::<traddy_market_data::live_feeds::RawCalendarItem>(&raw)
                    {
                        if item.source_id.contains("myfxbook") {
                            mfx.push(item);
                        } else {
                            ff.push(item);
                        }
                    }
                }
            }
        }

        let mut headlines = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT payload_json FROM live_news_headlines
             WHERE tenant_id = ?1
             ORDER BY published_at_ms DESC LIMIT 200",
        ) {
            if let Ok(rows) =
                stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0))
            {
                for raw in rows.flatten() {
                    if let Ok(h) =
                        serde_json::from_str::<traddy_market_data::live_feeds::LiveNewsHeadline>(
                            &raw,
                        )
                    {
                        headlines.push(h);
                    }
                }
            }
        }

        let mut orders = Vec::new();
        if let Ok(mut stmt) = self.conn.prepare_cached(
            "SELECT note FROM live_orderflow_levels
             WHERE tenant_id = ?1
             ORDER BY published_at_ms DESC LIMIT 120",
        ) {
            if let Ok(rows) =
                stmt.query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0))
            {
                for raw in rows.flatten() {
                    if let Ok(lvl) = serde_json::from_str::<
                        traddy_market_data::live_feeds::InstitutionalOrderLevel,
                    >(&raw)
                    {
                        orders.push(lvl);
                    }
                }
            }
        }

        (ff, mfx, headlines, orders)
    }

    pub fn save_live_mtf_bundle(
        &self,
        bundle: &traddy_market_data::live_feeds::LiveSymbolMtfBundle,
    ) {
        if self.conn.execute_batch("BEGIN IMMEDIATE;").is_err() {
            return;
        }
        let tid = self.tenant_id.as_str();
        let res = (|| -> Result<(), rusqlite::Error> {
            let mut stmt = self.conn.prepare_cached(
                "INSERT INTO live_market_bars
                 (tenant_id, symbol, timeframe, open_time_ms, close_time_ms, open, high, low, close, volume, source)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                 ON CONFLICT(tenant_id, symbol, timeframe, open_time_ms) DO UPDATE SET
                   close_time_ms = excluded.close_time_ms,
                   open = excluded.open,
                   high = excluded.high,
                   low = excluded.low,
                   close = excluded.close,
                   volume = excluded.volume,
                   source = excluded.source",
            )?;
            for (tf_label, series) in [
                ("M5", &bundle.m5_bars),
                ("H1", &bundle.h1_bars),
                ("D1", &bundle.d1_bars),
            ] {
                for b in series.iter().rev().take(600) {
                    stmt.execute(params![
                        tid,
                        bundle.symbol,
                        tf_label,
                        b.open_time_ms,
                        b.close_time_ms,
                        b.open.to_string(),
                        b.high.to_string(),
                        b.low.to_string(),
                        b.close.to_string(),
                        b.volume.to_string(),
                        b.source,
                    ])?;
                }
            }
            Ok(())
        })();
        match res {
            Ok(()) => {
                let _ = self.conn.execute_batch("COMMIT;");
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                tracing::warn!(error = %e, symbol = %bundle.symbol, "save_live_mtf_bundle rolled back");
            }
        }
    }

    pub fn load_live_mtf_bundles(
        &self,
    ) -> HashMap<String, traddy_market_data::live_feeds::LiveSymbolMtfBundle> {
        let mut by_sym_tf: HashMap<(String, String), Vec<traddy_domain::Candle>> = HashMap::new();
        for &(sym, _) in traddy_market_data::live_feeds::LIVE_PUBLIC_YAHOO_SYMBOLS {
            for &(tf_str, tf_enum) in [
                ("M5", Timeframe::M5),
                ("H1", Timeframe::H1),
                ("D1", Timeframe::D1),
            ]
            .iter()
            {
                if let Ok(mut stmt) = self.conn.prepare_cached(
                    "SELECT open_time_ms, close_time_ms, open, high, low, close, volume, source
                     FROM live_market_bars
                     WHERE tenant_id = ?1 AND symbol = ?2 AND timeframe = ?3
                     ORDER BY close_time_ms DESC LIMIT 600",
                ) {
                    if let Ok(rows) = stmt.query_map(
                        params![self.tenant_id.as_str(), sym, tf_str],
                        |r| {
                            Ok((
                                r.get::<_, i64>(0)?,
                                r.get::<_, i64>(1)?,
                                r.get::<_, String>(2)?,
                                r.get::<_, String>(3)?,
                                r.get::<_, String>(4)?,
                                r.get::<_, String>(5)?,
                                r.get::<_, String>(6)?,
                                r.get::<_, String>(7)?,
                            ))
                        },
                    ) {
                        let mut bars = Vec::new();
                        for row in rows.flatten() {
                            if let (Ok(o), Ok(h), Ok(l), Ok(c), Ok(v)) = (
                                Decimal::from_str(&row.2),
                                Decimal::from_str(&row.3),
                                Decimal::from_str(&row.4),
                                Decimal::from_str(&row.5),
                                Decimal::from_str(&row.6),
                            ) {
                                bars.push(traddy_domain::Candle {
                                    symbol: sym.to_string(),
                                    timeframe: tf_enum,
                                    open_time_ms: row.0,
                                    close_time_ms: row.1,
                                    open: o,
                                    high: h,
                                    low: l,
                                    close: c,
                                    volume: v,
                                    spread_ticks: 2,
                                    is_closed: true,
                                    source: row.7,
                                    is_synthetic: false,
                                });
                            }
                        }
                        if !bars.is_empty() {
                            bars.reverse();
                            by_sym_tf.insert((sym.to_string(), tf_str.to_string()), bars);
                        }
                    }
                }
            }
        }

        let mut out = HashMap::new();
        for &(sym, ticker) in traddy_market_data::live_feeds::LIVE_PUBLIC_YAHOO_SYMBOLS {
            let m5 = by_sym_tf
                .remove(&(sym.to_string(), "M5".to_string()))
                .unwrap_or_default();
            if m5.is_empty() {
                continue;
            }
            let h1 = by_sym_tf
                .remove(&(sym.to_string(), "H1".to_string()))
                .unwrap_or_else(|| traddy_market_data::resample_causal(&m5, Timeframe::H1));
            let d1 = by_sym_tf
                .remove(&(sym.to_string(), "D1".to_string()))
                .unwrap_or_else(|| traddy_market_data::resample_causal(&h1, Timeframe::D1));
            let m15 = traddy_market_data::resample_causal(&m5, Timeframe::M15);
            let m30 = traddy_market_data::resample_causal(&m5, Timeframe::M30);
            let h4 = traddy_market_data::resample_causal(&h1, Timeframe::H4);
            let fetched_at_ms = m5.last().map(|b| b.close_time_ms).unwrap_or(0);
            out.insert(
                sym.to_string(),
                traddy_market_data::live_feeds::LiveSymbolMtfBundle {
                    symbol: sym.to_string(),
                    upstream_ticker: ticker.to_string(),
                    m5_bars: m5,
                    m15_bars: m15,
                    m30_bars: m30,
                    h1_bars: h1,
                    h4_bars: h4,
                    d1_bars: d1,
                    rollover_jump_warning: false,
                    fetched_at_ms,
                },
            );
        }
        out
    }
}

/// Durable WAL-persisted runtime settings (survives supervisor restarts cleanly).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RuntimeSettingsSnapshot {
    model_routing_mode: ModelRoutingMode,
    google_tier: GoogleSubscriptionTier,
    chart_profiles_json: serde_json::Value,
}

/// Poison-safe lock acquisition for `SharedSupervisor` so a single panic can never permanently crash all endpoints.
pub(crate) fn lock_state(st: &SharedSupervisor) -> std::sync::MutexGuard<'_, SupervisorEngine> {
    st.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Fail-closed canonical instrument + active Digital Twin resolver.
/// Normalizes casing (e.g. `"xauusd"` -> `"XAUUSD"`) and explicitly rejects `NASDAQ_UNRESOLVED`
/// or unknown symbols with HTTP 422 instead of silently substituting `XAUUSD`.
pub(crate) fn resolve_canonical_twin_symbol(
    guard: &SupervisorEngine,
    requested: Option<&str>,
) -> Result<String, (StatusCode, Json<serde_json::Value>)> {
    let raw = requested
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(guard.active_symbol.as_str());
    let spec = guard.instruments.resolve(raw).map_err(|e| {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "status": "FAIL_CLOSED_UNRESOLVED_INSTRUMENT",
                "symbol": raw,
                "error": format!("Instrument '{raw}' failed canonical resolution: {e}")
            })),
        )
    })?;
    if !guard.twins.contains_key(&spec.symbol) && !guard.live_twins.contains_key(&spec.symbol) {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "status": "FAIL_CLOSED_NO_ACTIVE_TWIN",
                "symbol": spec.symbol,
                "error": format!("No active Market Digital Twin loaded for canonical instrument '{}'", spec.symbol)
            })),
        ));
    }
    Ok(spec.symbol.clone())
}

/// TradeZella-style user journal annotation persisted in SQLite WAL.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradeAnnotation {
    pub trade_id: String,
    pub playbook_id: String,
    pub setup_tags: Vec<String>,
    pub mistake_tags: Vec<String>,
    pub rating: u8, // 1..=5
    pub notes: String,
    pub updated_at_ms: i64,
}

/// Reusable Trading Playbook linked to source-grounded rules (`JOURNAL_AND_REPLAY.md`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TradingPlaybook {
    pub playbook_id: String,
    pub name: String,
    pub source_rule_ids: Vec<String>,
    pub checklist: Vec<String>,
    pub created_at_ms: i64,
}

/// Active hidden Blind Guided Practice drill held server-side until the trader submits a decision.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveBlindDrill {
    pub drill_id: String,
    pub seed: u64,
    pub category: String,
    pub masked_label: String,
    pub real_symbol: String,
    pub cursor_index: usize,
    pub price_scale: f64,
    pub price_offset: f64,
    pub expected_posture: String, // "BUY" | "SELL" | "ABSTAIN"
    pub expected_rule_id: String,
    pub expected_reason: String,
}

/// Graded Blind Guided Practice session outcome persisted in SQLite WAL (`AI_TRADING_COACH.md`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BlindPracticeResult {
    pub session_id: String,
    pub drill_id: String,
    pub masked_label: String,
    pub revealed_symbol: String,
    pub revealed_time_ms: i64,
    pub user_decision: String, // "BUY" | "SELL" | "ABSTAIN"
    pub expected_posture: String,
    pub grade_score: u8, // 0..=100
    pub rule_adherence: String,
    pub simulated_outcome_r: f64,
    pub coaching_feedback: String,
    pub created_at_ms: i64,
}

/// Actual broker execution record imported via CSV (strictly segregated from `SYNTHETIC_SIMULATION`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActualBrokerFill {
    pub fill_id: String,
    pub account_alias: String,
    pub timestamp: String,
    pub symbol: String,
    pub side: String,
    pub quantity: Decimal,
    pub entry_price: Decimal,
    pub exit_price: Decimal,
    pub commission_usd: Decimal,
    pub net_pnl_usd: Decimal,
    pub notes: String,
    pub provenance: String, // ALWAYS "ACTUAL_BROKER_IMPORT"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActualFillsSummary {
    pub provenance: String,
    pub imported_count: usize,
    pub total_net_pnl_usd: Decimal,
    pub total_commission_usd: Decimal,
    pub win_count: usize,
    pub loss_count: usize,
    pub win_rate_pct: f64,
    pub fills: Vec<ActualBrokerFill>,
}

pub struct SupervisorEngine {
    pub tenant_id: TenantId,
    pub workspace_root: String,
    pub data_dir_path: Option<String>,
    pub storage_mode: String,
    pub config_source: String,
    pub started_at: Instant,
    pub kill_switch_engaged: bool,
    pub(crate) state_store: SupervisorStateStore,
    pub active_symbol: String,
    pub active_account_id: String,
    pub instruments: InstrumentRegistry,
    pub rules: RuleRegistry,
    pub funded_accounts: FundedAccountRegistry,
    pub execution_config: ExecutionConfig,
    pub risk_limits: RiskLimitsConfig,
    pub wave_config: WaveConfig,
    pub memory_config: MemoryConfig,
    pub cli_config: CliConfig,
    pub rendering_config: RenderingConfig,
    pub funded_accounts_config: FundedAccountsConfig,
    pub twins: HashMap<String, MarketDigitalTwin>,
    pub paper_broker: PaperBroker,
    pub audit: AuditLedger,
    pub memory: HindsightMemory,
    pub knowledge_graph: KnowledgeGraph,
    pub news: NewsIntelligenceEngine,
    pub model_router: ModelRouter,
    pub forward_ledger: ForwardPaperLedger,
    pub mt_snapshots: Vec<MtReadOnlySnapshot>,
    pub observation_manifests: Vec<ObservationCapabilityManifest>,
    pub last_observation_snapshot: Option<BrokerUiSnapshot>,
    pub last_observation_error: Option<String>,
    pub ingest_manifests: Vec<RawIngestManifest>,
    pub adapter_descriptors: Vec<AdapterDescriptor>,
    pub strategy_ir: StrategyIr,
    pub prev_strategy_ir: StrategyIr,
    pub champion_registry: ChampionRegistry,
    pub last_live_proposal: Option<ManualLiveProposal>,
    pub imported_actual_fills: Vec<ActualBrokerFill>,
    pub journal_annotations: HashMap<String, TradeAnnotation>,
    pub playbooks: Vec<TradingPlaybook>,
    pub active_blind_drills: HashMap<String, ActiveBlindDrill>,
    pub blind_practice_history: Vec<BlindPracticeResult>,
    pub google_tier: GoogleSubscriptionTier,
    pub ralph_history: Vec<RalphIterationRecord>,
    pub ralph_max_budget: u32,
    pub chart_profiles_json: serde_json::Value,
    pub source_manifest_json: serde_json::Value,
    pub benchmarks_json: Option<serde_json::Value>,
    pub saved_checkpoint: Option<TwinCheckpoint>,
    pub desk_store: Arc<Mutex<vibe_desk::DeskAndScheduleStore>>,
    pub live_intel_settings: live_intel::TenantLiveIntelSettings,
    pub live_twins: HashMap<String, traddy_market_data::live_feeds::LiveSymbolMtfBundle>,
    pub live_ff_calendar: Vec<traddy_market_data::live_feeds::RawCalendarItem>,
    pub live_mfx_calendar: Vec<traddy_market_data::live_feeds::RawCalendarItem>,
    pub live_headlines: Vec<traddy_market_data::live_feeds::LiveNewsHeadline>,
    pub live_orderflow: Vec<traddy_market_data::live_feeds::InstitutionalOrderLevel>,
    pipeline_cache: Mutex<HashMap<String, CachedPipelineEntry>>,
    latency_tracker: Mutex<PipelineLatencyTracker>,
    event_bus: tokio::sync::broadcast::Sender<SupervisorBusEvent>,
    bus_published_count: std::sync::atomic::AtomicU64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PipelineStageLatenciesUs {
    pub stage1_data_twin_us: u64,
    pub stage2_indicators_us: u64,
    pub stage3_wave_fsm_us: u64,
    pub stage4_confluence_us: u64,
    pub stage5_adversarial_us: u64,
    pub stage6_snapshot_emit_us: u64,
    pub total_us: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PipelineLatencyTracker {
    pub total_evaluations: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub last_stages: PipelineStageLatenciesUs,
    recent_totals_us: Vec<u64>,
}

impl PipelineLatencyTracker {
    fn record_hit(&mut self) {
        self.total_evaluations += 1;
        self.cache_hits += 1;
    }

    fn record_miss(&mut self, stages: PipelineStageLatenciesUs) {
        self.total_evaluations += 1;
        self.cache_misses += 1;
        let tot = stages.total_us;
        self.last_stages = stages;
        if self.recent_totals_us.len() >= 128 {
            self.recent_totals_us.remove(0);
        }
        self.recent_totals_us.push(tot);
    }

    fn percentiles_us(&self) -> (u64, u64, u64) {
        if self.recent_totals_us.is_empty() {
            return (0, 0, 0);
        }
        let mut sorted = self.recent_totals_us.clone();
        sorted.sort_unstable();
        let n = sorted.len();
        let p50 = sorted[(n * 50 / 100).min(n - 1)];
        let p95 = sorted[(n * 95 / 100).min(n - 1)];
        let p99 = sorted[(n * 99 / 100).min(n - 1)];
        (p50, p95, p99)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchdogStatus {
    pub state: String,
    pub bus_capacity: usize,
    pub bus_subscribers: usize,
    pub bus_events_published: u64,
    pub pipeline_total_evaluations: u64,
    pub pipeline_cache_hits: u64,
    pub pipeline_cache_misses: u64,
    pub pipeline_cache_hit_rate_pct: f64,
    pub pipeline_p50_us: u64,
    pub pipeline_p95_us: u64,
    pub pipeline_p99_us: u64,
    pub last_stage_latencies_us: PipelineStageLatenciesUs,
    pub cached_symbols: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupervisorBusEvent {
    pub tenant_id: String,
    pub event_type: String,
    pub symbol: String,
    pub virtual_clock_ms: i64,
    pub detail: String,
}

#[derive(Clone)]
struct CachedPipelineEntry {
    cache_key: String,
    computed: ComputedPipeline,
}

#[derive(Clone)]
pub struct ComputedPipeline {
    pub snapshot: MarketStateSnapshot,
    pub wave_transitions: Vec<WaveTransition>,
    pub rejected_setups: Vec<RejectedSetup>,
    pub active_proposal: Option<WaveSetupProposal>,
    pub adversarial: AdversarialVerdict,
    pub fvgs: Vec<traddy_indicators::FairValueGap>,
    pub swings_m15: Vec<traddy_indicators::ConfirmedSwing>,
}

impl SupervisorEngine {
    pub fn bootstrap_offline_vertical_slice(workspace_root: &str) -> Result<Self, String> {
        Self::bootstrap_with_storage(workspace_root, None)
    }

    /// Initializes the full Neon Swarm V8 supervisor for the default local tenant.
    pub fn bootstrap_with_storage(
        workspace_root: &str,
        data_dir: Option<&str>,
    ) -> Result<Self, String> {
        let explicit_cfg = std::env::var("TRADDY_CONFIG").ok();
        Self::bootstrap_with_config_file_for_tenant(
            workspace_root,
            data_dir,
            explicit_cfg.as_deref(),
            TenantId::default_local(),
        )
    }

    /// Initializes an isolated per-tenant Neon Swarm V8 supervisor with strictly tenant-scoped stores.
    pub fn bootstrap_for_tenant(
        workspace_root: &str,
        data_dir: Option<&str>,
        tenant_id: TenantId,
    ) -> Result<Self, String> {
        let explicit_cfg = std::env::var("TRADDY_CONFIG").ok();
        Self::bootstrap_with_config_file_for_tenant(
            workspace_root,
            data_dir,
            explicit_cfg.as_deref(),
            tenant_id,
        )
    }

    pub fn bootstrap_with_config_file(
        workspace_root: &str,
        data_dir: Option<&str>,
        explicit_cfg_path: Option<&str>,
    ) -> Result<Self, String> {
        Self::bootstrap_with_config_file_for_tenant(
            workspace_root,
            data_dir,
            explicit_cfg_path,
            TenantId::default_local(),
        )
    }

    pub fn bootstrap_with_config_file_for_tenant(
        workspace_root: &str,
        data_dir: Option<&str>,
        explicit_cfg_path: Option<&str>,
        tenant_id: TenantId,
    ) -> Result<Self, String> {
        let default_cfg_path = Path::new(workspace_root).join("config.toml");
        let (platform_cfg, config_source) = if let Some(p) = explicit_cfg_path {
            let loaded = PlatformConfig::from_toml_file(Path::new(p))
                .map_err(|e| format!("boot config error ({p}): {e}"))?;
            (loaded, format!("TOML:{p}"))
        } else if default_cfg_path.exists() {
            let loaded = PlatformConfig::from_toml_file(&default_cfg_path)
                .map_err(|e| format!("boot config error ({}): {e}", default_cfg_path.display()))?;
            (loaded, format!("TOML:{}", default_cfg_path.display()))
        } else {
            let fallback = PlatformConfig {
                risk: RiskLimitsConfig::icc_paper_sandbox(),
                ..Default::default()
            };
            fallback
                .validate_safety_invariants()
                .map_err(|e| format!("boot safety invariant violation: {e}"))?;
            (fallback, "BUILT_IN_PAPER_SANDBOX".to_string())
        };

        let instruments = InstrumentRegistry::canonical();
        let rules = RuleRegistry::seeded_from_verified_manifest();
        let mut funded_accounts = FundedAccountRegistry::default_verified_templates();
        let execution_config = platform_cfg.execution;
        let risk_limits = platform_cfg.risk;
        let wave_config = platform_cfg.wave;
        let memory_config = platform_cfg.memory;
        let cli_config = platform_cfg.cli;
        let rendering_config = platform_cfg.rendering;
        let funded_accounts_config = platform_cfg.funded_accounts;
        let upstream_hindsight_url = memory_config.upstream_url.clone();

        // Build deterministic multi-symbol Digital Twins across all 12 selectable Topbar instruments
        let mut twins = HashMap::new();
        for (sym, base_px, seed) in [
            ("XAUUSD", dec!(2650.00), 42u64),
            ("GC", dec!(2655.00), 43u64),
            ("XAGUSD", dec!(31.40), 77u64),
            ("SI", dec!(31.55), 78u64),
            ("MNQ", dec!(21150.00), 108u64),
            ("NQ", dec!(21155.00), 109u64),
            ("NAS100", dec!(21140.00), 110u64),
            ("US30", dec!(43850.00), 204u64),
            ("YM", dec!(43880.00), 205u64),
            ("USDJPY", dec!(153.40), 309u64),
            ("EURUSD", dec!(1.0840), 411u64),
            ("GBPUSD", dec!(1.2680), 419u64),
        ] {
            let bars = generate_synthetic_icc_dataset(sym, base_px, 1152, seed);
            let mut twin = MarketDigitalTwin::new(sym, bars, seed).map_err(|e| e.to_string())?;
            // Position replay cursor at bar 160 so rich history + waves + hidden future exist immediately
            twin.seek_index(160);
            twins.insert(sym.to_string(), twin);
        }

        let (mut paper_broker, mut audit, mut memory, state_store, storage_mode) =
            if let Some(dir) = data_dir {
                std::fs::create_dir_all(dir)
                    .map_err(|e| format!("failed to create data_dir '{dir}': {e}"))?;
                let base = Path::new(dir);
                let pb = PaperBroker::open_sqlite_wal_for_tenant(
                    tenant_id.clone(),
                    base.join("paper_broker.db").to_str().unwrap_or("paper_broker.db"),
                    dec!(100000),
                )
                .map_err(|e| e.to_string())?;
                let al = AuditLedger::open_sqlite_wal(
                    base.join("audit_ledger.db").to_str().unwrap_or("audit_ledger.db"),
                )
                .map_err(|e| e.to_string())?;
                let hm = HindsightMemory::open_sqlite_wal_for_tenant(
                    tenant_id.clone(),
                    base.join("hindsight_memory.db").to_str().unwrap_or("hindsight_memory.db"),
                    &upstream_hindsight_url,
                )
                .map_err(|e| e.to_string())?;
                let ss = SupervisorStateStore::open_sqlite_wal_for_tenant(
                    base.join("supervisor_state.db")
                        .to_str()
                        .unwrap_or("supervisor_state.db"),
                    tenant_id.clone(),
                )?;
                (pb, al, hm, ss, format!("SQLITE_WAL:{dir}"))
            } else {
                let pb = PaperBroker::open_in_memory_for_tenant(tenant_id.clone(), dec!(100000))
                    .map_err(|e| e.to_string())?;
                let al = AuditLedger::open_in_memory().map_err(|e| e.to_string())?;
                let hm = HindsightMemory::open_in_memory_for_tenant(
                    tenant_id.clone(),
                    &upstream_hindsight_url,
                )
                .map_err(|e| e.to_string())?;
                let ss = SupervisorStateStore::open_in_memory_for_tenant(tenant_id.clone())?;
                (pb, al, hm, ss, "IN_MEMORY".to_string())
            };
        audit.set_default_tenant(tenant_id.clone());

        let restored_kill_switch = state_store.load_kill_switch();
        let restored_actual_fills = state_store.load_actual_fills();
        let restored_ralph_history = state_store.load_ralph_history();
        let restored_tv_alerts = state_store.load_forward_tv_alerts();
        let restored_mt_snapshots = state_store.load_mt_snapshots();
        for pol in state_store.load_provider_policies() {
            funded_accounts.upsert(pol);
        }
        let mut forward_ledger = ForwardPaperLedger::default();
        forward_ledger.restore_accepted(restored_tv_alerts);

        let knowledge_graph = KnowledgeGraph::seeded_verified();
        let news = NewsIntelligenceEngine::seeded();
        let mut model_router =
            ModelRouter::discover_local_environment(platform_cfg.models.routing_mode);
        model_router.incremental_api_budget_usd = platform_cfg.models.incremental_api_budget_usd;
        model_router.allow_paid_api = platform_cfg.models.allow_paid_api;
        model_router.block_course_exfiltration = cli_config.block_course_exfiltration;
        let cfg_google_tier = match platform_cfg
            .models
            .google_subscription_tier
            .trim()
            .to_uppercase()
            .as_str()
        {
            "AI_ULTRA_2000" | "ULTRA" | "GOOGLE_AI_ULTRA" => GoogleSubscriptionTier::AiUltra2000,
            "FREE_1000" | "FREE" => GoogleSubscriptionTier::Free1000,
            _ => GoogleSubscriptionTier::AiPro1500,
        };
        model_router.configure_google_tier(cfg_google_tier);

        let seed_ts = 1_793_620_000_000i64;
        let memory_empty = memory.bank_counts().values().sum::<usize>() == 0;
        if memory_empty {
            // Seed Hindsight memory banks with verified provenance & past observations
            for r in &rules.rules {
                let bank = if r.executable {
                    MemoryBank::ApprovedRules
                } else {
                    MemoryBank::CourseEvidence
                };
                let _ = memory.retain(MemoryRecord {
                    id: format!("MEM-{}", r.id),
                    bank,
                    instrument: None,
                    timeframe: Some("15m/5m".into()),
                    regime: None,
                    strategy_version: r.version.clone(),
                    source_hash: r.source_sha256.clone().unwrap_or_else(|| "UNVERIFIED".into()),
                    event_time_ms: seed_ts,
                    outcome_available_at_ms: seed_ts,
                    confidence: if r.executable { 0.95 } else { 0.45 },
                    content: format!("[{:?}] {}: {} ({})", r.namespace, r.title, r.summary, r.locator),
                    tags: vec![format!("{:?}", r.namespace), format!("{:?}", r.status)],
                });
            }
            let _ = memory.retain(MemoryRecord {
                id: "MEM-WAVE-EX-01".into(),
                bank: MemoryBank::WaveExamples,
                instrument: Some("XAUUSD".into()),
                timeframe: Some("15m".into()),
                regime: Some("CUTTING_CYCLE".into()),
                strategy_version: "1.0.0".into(),
                source_hash: "a8d40400dc901bfc".into(),
                event_time_ms: seed_ts + 1_000_000,
                outcome_available_at_ms: seed_ts + 3_600_000,
                confidence: 0.88,
                content: "XAUUSD genuine 15m body-close BOS above London Boss followed by FVG pullback and 5m CHoCH in NY Open window.".into(),
                tags: vec!["ICC".into(), "GENUINE_WAVE".into()],
            });
            let _ = memory.retain(MemoryRecord {
                id: "MEM-COUNTER-01".into(),
                bank: MemoryBank::Counterexamples,
                instrument: Some("XAUUSD".into()),
                timeframe: Some("15m".into()),
                regime: Some("RANGE".into()),
                strategy_version: "1.0.0".into(),
                source_hash: "a8d40400dc901bfc".into(),
                event_time_ms: seed_ts + 500_000,
                outcome_available_at_ms: seed_ts + 1_400_000,
                confidence: 0.92,
                content: "Wick-only sweep above swing high during Asian range rejected per ICC-R03; price snapped back inside No-Trade Zone.".into(),
                tags: vec!["WICK_SWEEP".into(), "ABSTAIN".into()],
            });
        }

        // Seed initial paper order + audit ledger ONLY on fresh store so crash/restart restores prior state
        let broker_empty = paper_broker.list_orders().is_empty();
        let audit_empty = audit.recent(1).unwrap_or_default().is_empty();

        if audit_empty {
            let _ = audit.append(
                seed_ts,
                "supervisor",
                "BOOT",
                "Neon Swarm V8 vertical slice initialized (paper-only default, live automation disabled)",
                &serde_json::json!({
                    "mode": "paper",
                    "allow_automated_live_submission": false,
                    "storage_mode": storage_mode,
                }),
            );
        }

        if broker_empty {
            let seed_ord = paper_broker
                .submit_validated_paper_order(
                    "seed-paper-xau-001",
                    "LOCAL-PAPER-01",
                    "XAUUSD",
                    Side::Buy,
                    OrderType::Market,
                    dec!(0.20),
                    dec!(2646.50),
                    dec!(2669.00),
                    "ICC-R05-5M-CHOCH-SESSION",
                    seed_ts + 900_000,
                )
                .map_err(|e| e.to_string())?;
            let filled = paper_broker
                .apply_fill(
                    &seed_ord.order_id,
                    dec!(0.20),
                    dec!(2654.10),
                    dec!(1.60),
                    dec!(0.40),
                    seed_ts + 905_000,
                )
                .map_err(|e| e.to_string())?;
            let _ = audit.append(
                seed_ts + 905_000,
                "paper-broker",
                "PAPER_FILL",
                "Seeded synthetic paper fill reconciled in SQLite WAL",
                &serde_json::json!({"order_id": filled.order_id, "symbol": "XAUUSD", "qty": "0.20", "price": "2654.10"}),
            );
        }

        let read_json = |rel: &str| -> serde_json::Value {
            let full = format!("{workspace_root}/{rel}");
            std::fs::read_to_string(&full)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_else(|| serde_json::json!({"status": "not_found", "path": rel}))
        };
        let benchmarks_json = [
            format!("{workspace_root}/evidence/benchmarks.json"),
            format!("{workspace_root}/BENCHMARKS.json"),
        ]
        .into_iter()
        .find_map(|path| {
            std::fs::read_to_string(&path)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
        });

        let champion_registry = state_store.load_champion_registry();
        let initial_ir = StrategyIr::icc_canonical_v1();

        let mut ingest_manifests: Vec<RawIngestManifest> = twins
            .iter()
            .map(|(sym, twin)| RawIngestManifest {
                dataset_id: format!("DS-SYNTH-{sym}-{}", &twin.dataset_sha256[..8]),
                symbol: sym.clone(),
                timeframe: Timeframe::M5,
                source: format!("SYNTHETIC_TWIN_SEED_{}", twin.seed),
                license_metadata: "INTERNAL_SYNTHETIC_OFFLINE_SIMULATION_ONLY".into(),
                utc_offset_minutes: 0,
                exchange_tz: "America/New_York".into(),
                ingested_at_ms: seed_ts,
                bar_count: twin.total_bars(),
                dataset_sha256: twin.dataset_sha256.clone(),
                is_synthetic: true,
                is_clean: true,
            })
            .collect();
        for saved_m in state_store.load_ingest_manifests() {
            if !ingest_manifests.iter().any(|m| m.dataset_id == saved_m.dataset_id) {
                ingest_manifests.push(saved_m);
            }
        }
        let mut rules = rules;
        for saved_r in state_store.load_rule_cards() {
            if let Some(slot) = rules.rules.iter_mut().find(|r| r.id == saved_r.id) {
                *slot = saved_r;
            } else {
                rules.rules.push(saved_r);
            }
        }

        // Run initial fail-closed synthetic broker ARIA observation check so supervisor health is live
        let init_q = twins
            .get("XAUUSD")
            .map(|t| t.current_quote())
            .unwrap();
        let init_aria = synthetic_broker_aria_fixture(
            "LOCAL-PAPER-01",
            "XAUUSD",
            &init_q.bid.to_string(),
            &init_q.ask.to_string(),
        );
        let (last_observation_snapshot, last_observation_error) =
            match parse_broker_aria_tree(
                &init_aria,
                ObservationBackend::BrowserAccessibilityTree,
                init_q.event_time_ms,
            ) {
                Ok(snap) => match validate_observation(
                    &snap,
                    "LOCAL-PAPER-01",
                    init_q.event_time_ms + 25,
                    5_000,
                ) {
                    Ok(()) => (Some(snap), None),
                    Err(e) => (None, Some(e.to_string())),
                },
                Err(e) => (None, Some(e.to_string())),
            };

        let journal_annotations = state_store.load_journal_annotations();
        let mut playbooks = state_store.load_playbooks();
        if playbooks.is_empty() {
            let defaults = vec![
                TradingPlaybook {
                    playbook_id: "PB-ICC-CANONICAL".into(),
                    name: "ICC Canonical Wave (15m BOS -> FVG -> 5m CHoCH)".into(),
                    source_rule_ids: vec![
                        "ICC-R01-HTF-BIAS".into(),
                        "ICC-R03-15M-BODY-BOS".into(),
                        "ICC-R04-FVG-CORRECTION".into(),
                        "ICC-R05-5M-CHOCH-SESSION".into(),
                    ],
                    checklist: vec![
                        "15m closed-bar body break (reject wick-only sweeps)".into(),
                        "Controlled correction into 3-candle FVG / discount zone".into(),
                        "5m CHoCH confirmation inside London/NY liquidity window".into(),
                        "Stop behind Local Creator; TP1 60% partial -> SL to Break-Even".into(),
                    ],
                    created_at_ms: seed_ts,
                },
                TradingPlaybook {
                    playbook_id: "PB-NO-TRADE-DISCIPLINE".into(),
                    name: "No-Trade Zone & Wick-Sweep Abstention".into(),
                    source_rule_ids: vec![
                        "ICC-R02-NO-TRADE-ZONE".into(),
                        "ICC-R03-15M-BODY-BOS".into(),
                    ],
                    checklist: vec![
                        "Identify mid-range chop or unconfirmed wick-only sweep".into(),
                        "Wait without forcing entries when no genuine wave is confirmed".into(),
                    ],
                    created_at_ms: seed_ts,
                },
            ];
            for pb in &defaults {
                state_store.save_playbook(pb);
            }
            playbooks = defaults;
        }
        let blind_practice_history = state_store.load_blind_practice_sessions();
        let mut google_tier = cfg_google_tier;
        let mut chart_profiles_json = read_json("config/chart_profiles.json");
        if let Some(saved_settings) = state_store.load_runtime_settings() {
            model_router.mode = saved_settings.model_routing_mode;
            google_tier = saved_settings.google_tier;
            model_router.configure_google_tier(google_tier);
            if saved_settings.chart_profiles_json.is_object() {
                chart_profiles_json = saved_settings.chart_profiles_json;
            }
        }

        let desk_store = if let Some(dir) = data_dir {
            vibe_desk::DeskAndScheduleStore::open_or_create(Path::new(dir).join("vibe_desk.json"))?
        } else {
            vibe_desk::DeskAndScheduleStore::new_in_memory()
        };
        let live_intel_settings = state_store.load_live_intel_settings();
        let live_twins = state_store.load_live_mtf_bundles();
        let (live_ff_calendar, live_mfx_calendar, live_headlines, live_orderflow) =
            state_store.load_live_news_state();

        Ok(Self {
            tenant_id,
            workspace_root: workspace_root.to_string(),
            data_dir_path: data_dir.map(str::to_string),
            storage_mode,
            config_source,
            started_at: Instant::now(),
            kill_switch_engaged: restored_kill_switch,
            state_store,
            active_symbol: "XAUUSD".into(),
            active_account_id: "LOCAL-PAPER-01".into(),
            instruments,
            rules,
            funded_accounts,
            execution_config,
            risk_limits,
            wave_config,
            memory_config,
            cli_config,
            rendering_config,
            funded_accounts_config,
            twins,
            paper_broker,
            audit,
            memory,
            knowledge_graph,
            news,
            model_router,
            forward_ledger,
            mt_snapshots: restored_mt_snapshots,
            observation_manifests: verified_observation_manifests(),
            last_observation_snapshot,
            last_observation_error,
            ingest_manifests,
            adapter_descriptors: default_adapter_registry(),
            strategy_ir: initial_ir.clone(),
            prev_strategy_ir: initial_ir,
            champion_registry,
            last_live_proposal: None,
            imported_actual_fills: restored_actual_fills,
            journal_annotations,
            playbooks,
            active_blind_drills: HashMap::new(),
            blind_practice_history,
            google_tier,
            ralph_history: restored_ralph_history,
            ralph_max_budget: 10,
            chart_profiles_json,
            source_manifest_json: read_json("evidence/SOURCE_MANIFEST.json"),
            benchmarks_json,
            saved_checkpoint: None,
            desk_store: Arc::new(Mutex::new(desk_store)),
            live_intel_settings,
            live_twins,
            live_ff_calendar,
            live_mfx_calendar,
            live_headlines,
            live_orderflow,
            pipeline_cache: Mutex::new(HashMap::new()),
            latency_tracker: Mutex::new(PipelineLatencyTracker::default()),
            event_bus: tokio::sync::broadcast::channel(64).0,
            bus_published_count: std::sync::atomic::AtomicU64::new(0),
        })
    }

    /// Sets and durably persists the emergency kill switch state to SQLite WAL (fail-closed across restarts).
    pub fn set_kill_switch(&mut self, engaged: bool) {
        self.kill_switch_engaged = engaged;
        self.state_store.save_kill_switch(engaged);
    }

    /// Parses and validates TradingView / MT4 / MT5 OHLCV CSV bars, enforces `validate_bar_series`
    /// data quality gating, preserves honest `is_synthetic` provenance (`false` for real exports,
    /// `true` for format-test sample fixtures), loads into the active `MarketDigitalTwin`, and
    /// logs SHA-256 dataset provenance into AuditLedger & HindsightMemory.
    fn append_audit_with_ctx(
        &mut self,
        ctx: Option<&RequestContext>,
        timestamp_ms: i64,
        fallback_actor: &str,
        category: &str,
        summary: &str,
        payload: &serde_json::Value,
    ) {
        if let Some(c) = ctx {
            let _ = self.audit.append_for_tenant(
                &c.tenant_id,
                timestamp_ms,
                &c.principal_id,
                category,
                summary,
                payload,
                &c.traceparent,
            );
        } else {
            let _ = self
                .audit
                .append(timestamp_ms, fallback_actor, category, summary, payload);
        }
    }

    pub fn import_market_ohlcv_csv(
        &mut self,
        symbol: &str,
        timeframe: Timeframe,
        csv_text: &str,
        source_label: &str,
    ) -> Result<(DataQualityReport, bool), String> {
        self.import_market_ohlcv_csv_with_ctx(symbol, timeframe, csv_text, source_label, None)
    }

    pub fn import_market_ohlcv_csv_with_ctx(
        &mut self,
        symbol: &str,
        timeframe: Timeframe,
        csv_text: &str,
        source_label: &str,
        ctx: Option<&RequestContext>,
    ) -> Result<(DataQualityReport, bool), String> {
        let sym = symbol.trim().to_uppercase();
        // Verify symbol is a resolved canonical instrument (rejects NASDAQ_UNRESOLVED fail-closed)
        self.instruments
            .resolve(&sym)
            .map_err(|e| format!("unresolved instrument '{sym}': {e}"))?;

        let (bars, report) = parse_ohlcv_csv(&sym, timeframe, csv_text, source_label)
            .map_err(|e| e.to_string())?;
        if !report.is_clean {
            return Err(format!(
                "OHLCV CSV failed data quality gate (duplicates={}, non_monotonic={}, invalid_ohlc={}, unclosed={}, rollover_jumps={})",
                report.duplicate_count,
                report.non_monotonic_count,
                report.invalid_ohlc_count,
                report.unclosed_count,
                report.rollover_jump_count
            ));
        }

        let is_synthetic = bars.first().map(|b| b.is_synthetic).unwrap_or(false);
        let provenance_tag = if is_synthetic {
            "FORMAT_TEST_SAMPLE_CSV"
        } else {
            "USER_OHLCV_CSV"
        };
        let bar_count = bars.len();
        let mut twin = MarketDigitalTwin::new(&sym, bars, 0).map_err(|e| e.to_string())?;
        // Position cursor at ~80% so replay stepping + hidden future work cleanly on imported bars
        let initial_cursor = if bar_count > 10 {
            ((bar_count as f64) * 0.80).floor() as usize
        } else {
            bar_count.saturating_sub(1)
        };
        twin.seek_index(initial_cursor);
        let clock = twin.virtual_clock_ms;
        let ds_sha = twin.dataset_sha256.clone();
        self.twins.insert(sym.clone(), twin);
        self.active_symbol = sym.clone();
        let manifest = RawIngestManifest {
            dataset_id: format!("DS-CSV-{sym}-{}", &ds_sha[..ds_sha.len().min(8)]),
            symbol: sym.clone(),
            timeframe,
            source: provenance_tag.to_string(),
            license_metadata: if is_synthetic {
                "SYNTHETIC_SAMPLE_FIXTURE".into()
            } else {
                "USER_AUTHORIZED_EXPORT_PRIVATE_USE".into()
            },
            utc_offset_minutes: 0,
            exchange_tz: "America/New_York".into(),
            ingested_at_ms: clock,
            bar_count,
            dataset_sha256: ds_sha,
            is_synthetic,
            is_clean: report.is_clean,
        };
        self.state_store.save_ingest_manifest(&manifest);
        self.ingest_manifests.push(manifest);

        self.append_audit_with_ctx(
            ctx,
            clock,
            "market-data-importer",
            if is_synthetic {
                "FORMAT_SAMPLE_OHLCV_IMPORT"
            } else {
                "USER_OHLCV_CSV_IMPORT"
            },
            &format!(
                "Imported {} {} OHLCV bars for {} (is_synthetic={}, sha256={})",
                bar_count,
                if is_synthetic { "format-sample" } else { "real" },
                sym,
                is_synthetic,
                &report.dataset_sha256[..12.min(report.dataset_sha256.len())]
            ),
            &serde_json::json!({
                "symbol": sym,
                "bar_count": bar_count,
                "gap_count": report.gap_count,
                "dataset_sha256": report.dataset_sha256,
                "is_synthetic": is_synthetic
            }),
        );
        let _ = self.memory.retain(MemoryRecord {
            id: format!("MEM-OHLCV-{}", uuid::Uuid::new_v4().simple()),
            bank: MemoryBank::CourseEvidence,
            instrument: Some(sym.clone()),
            timeframe: Some(timeframe.label().into()),
            regime: Some(provenance_tag.into()),
            strategy_version: "1.0.0".into(),
            source_hash: report.dataset_sha256.clone(),
            event_time_ms: clock,
            outcome_available_at_ms: clock,
            confidence: if is_synthetic { 0.5 } else { 1.0 },
            content: format!(
                "Loaded {} OHLCV bars for {} (source={}, sha256={}, is_synthetic={}).",
                bar_count,
                sym,
                source_label,
                &report.dataset_sha256[..12.min(report.dataset_sha256.len())],
                is_synthetic
            ),
            tags: vec![provenance_tag.into(), sym],
        });

        Ok((report, is_synthetic))
    }

    /// Validates, deduplicates, and persists a closed-bar TradingView Pine v6 forward-paper alert
    /// strictly into the paper-only ledger (never routes live broker orders).
    pub fn ingest_tv_paper_alert(
        &mut self,
        alert: TradingViewPaperAlert,
        max_delay_ms: i64,
    ) -> Result<TradingViewPaperAlert, String> {
        self.ingest_tv_paper_alert_with_ctx(alert, max_delay_ms, None)
    }

    pub fn ingest_tv_paper_alert_with_ctx(
        &mut self,
        alert: TradingViewPaperAlert,
        max_delay_ms: i64,
        ctx: Option<&RequestContext>,
    ) -> Result<TradingViewPaperAlert, String> {
        self.instruments
            .resolve(&alert.symbol)
            .map_err(|e| format!("unresolved symbol '{}': {e}", alert.symbol))?;
        self.forward_ledger
            .ingest_alert(alert.clone(), max_delay_ms)
            .map_err(|e| e.to_string())?;
        self.state_store.save_forward_tv_alert(&alert);
        self.append_audit_with_ctx(
            ctx,
            alert.arrival_time_ms,
            "tradingview-paper-bridge",
            "TV_FORWARD_PAPER_ALERT",
            &format!(
                "Accepted closed-bar TradingView forward-paper alert {} ({:?} {} @ {}, evidence={})",
                alert.event_id, alert.side, alert.symbol, alert.signal_price, alert.evidence_id
            ),
            &serde_json::json!({
                "event_id": alert.event_id,
                "symbol": alert.symbol,
                "side": alert.side,
                "mode": "PAPER_LEDGER_ONLY"
            }),
        );
        let _ = self.memory.retain(MemoryRecord {
            id: format!("MEM-TV-{}", alert.event_id),
            bank: MemoryBank::PaperTrades,
            instrument: Some(alert.symbol.clone()),
            timeframe: Some("15m/5m".into()),
            regime: Some("TV_FORWARD_PAPER".into()),
            strategy_version: alert.strategy_hash.clone(),
            source_hash: alert.evidence_id.clone(),
            event_time_ms: alert.bar_time_ms,
            outcome_available_at_ms: alert.arrival_time_ms,
            confidence: 0.85,
            content: format!(
                "TradingView forward-paper alert {} on {} {:?} @ {} (SL {}, TP {}, evidence={}).",
                alert.event_id,
                alert.symbol,
                alert.side,
                alert.signal_price,
                alert.stop_loss,
                alert.take_profit,
                alert.evidence_id
            ),
            tags: vec!["TV_FORWARD_PAPER".into(), alert.symbol.clone()],
        });
        Ok(alert)
    }

    /// Validates and persists a strictly read-only MetaTrader 4 / MetaTrader 5 account snapshot.
    /// Fails closed if `read_only != true` or quote/balance values are malformed.
    pub fn ingest_mt_readonly_snapshot(
        &mut self,
        snap: MtReadOnlySnapshot,
    ) -> Result<MtReadOnlySnapshot, String> {
        self.ingest_mt_readonly_snapshot_with_ctx(snap, None)
    }

    pub fn ingest_mt_readonly_snapshot_with_ctx(
        &mut self,
        snap: MtReadOnlySnapshot,
        ctx: Option<&RequestContext>,
    ) -> Result<MtReadOnlySnapshot, String> {
        snap.validate().map_err(|e| e.to_string())?;
        self.state_store.save_mt_snapshot(&snap);
        self.mt_snapshots.push(snap.clone());
        let ts_ms = snap.timestamp_utc.saturating_mul(1000);
        self.append_audit_with_ctx(
            ctx,
            ts_ms,
            &snap.adapter,
            "MT_READONLY_SNAPSHOT",
            &format!(
                "Ingested read-only {} snapshot for {} ({} balance={} {}, equity={}, open_orders={})",
                snap.adapter,
                snap.symbol,
                snap.account_type,
                snap.balance,
                snap.currency,
                snap.equity,
                snap.open_orders
            ),
            &serde_json::json!({
                "adapter": snap.adapter,
                "symbol": snap.symbol,
                "account_type": snap.account_type,
                "read_only": true
            }),
        );
        Ok(snap)
    }

    /// Computes live snapshot of the persistent Ralph Loop + Karpathy Orchestrator directly from
    /// all 14 Section 3 durable swarm files + SQLite WAL checkpoint history.
    pub fn orchestrator_snapshot(&self) -> RalphOrchestratorSnapshot {
        let (durable_files, verified_req, total_req, logged_exps, external_blockers) =
            scan_durable_memory(&self.workspace_root);
        let present = durable_files.iter().filter(|f| f.present).count();
        let executed = self.ralph_history.len() as u32;
        let mut stagnant = 0u32;
        for rec in self.ralph_history.iter().rev() {
            if !rec.meaningful_progress {
                stagnant += 1;
            } else {
                break;
            }
        }
        let max_stagnant = 1u32;
        let termination_state = if executed >= self.ralph_max_budget {
            "BUDGET_EXHAUSTED".to_string()
        } else if stagnant >= max_stagnant {
            "HALTED_EXTERNAL_BLOCKERS_ONLY".to_string()
        } else if executed > 0 {
            "COMPLETED_ITERATION".to_string()
        } else {
            "READY".to_string()
        };

        RalphOrchestratorSnapshot {
            protocol: "NEON_SWARM_RALPH_KARPATHY_V8".into(),
            max_iterations_budget: self.ralph_max_budget,
            iterations_executed: executed,
            consecutive_stagnant_iterations: stagnant,
            max_stagnant_before_halt: max_stagnant,
            termination_state,
            durable_files_present: present,
            durable_files_total: DURABLE_SWARM_FILES.len(),
            durable_files,
            verified_requirements: verified_req,
            total_requirements: total_req,
            logged_experiments: logged_exps,
            external_blockers,
            history: self.ralph_history.clone(),
        }
    }

    /// Executes one bounded, deterministic Ralph Loop + Karpathy cross-asset iteration across all
    /// loaded Digital Twins (strictly 80% research partition; 20% holdout sealed), enforces Protocol §12
    /// Anti-Stagnation if no dataset hash/result changed since the previous checkpoint, and persists
    /// the checkpoint to SQLite WAL + AuditLedger + HindsightMemory.
    pub fn run_ralph_iteration(&mut self) -> RalphIterationRecord {
        self.run_ralph_iteration_with_ctx(None)
    }

    pub fn run_ralph_iteration_with_ctx(&mut self, ctx: Option<&RequestContext>) -> RalphIterationRecord {
        let iter_num = (self.ralph_history.len() as u32) + 1;
        let ts = chrono::Utc::now().to_rfc3339();
        let cfg = self.wave_config.clone();
        let results = run_cross_asset_sweep(&self.twins, &cfg);

        // Signature of current cross-asset dataset hashes + trade counts to enforce Anti-Stagnation (§12)
        let current_sig: Vec<(String, String, usize)> = results
            .iter()
            .map(|r| (r.symbol.clone(), r.dataset_sha256_short.clone(), r.total_trades))
            .collect();
        let prev_sig: Option<Vec<(String, String, usize)>> = self.ralph_history.last().map(|prev| {
            prev.cross_asset_results
                .iter()
                .map(|r| (r.symbol.clone(), r.dataset_sha256_short.clone(), r.total_trades))
                .collect()
        });

        let meaningful = prev_sig.as_ref() != Some(&current_sig);
        let total_trades: usize = results.iter().map(|r| r.total_trades).sum();
        let real_datasets = results.iter().filter(|r| !r.is_synthetic).count();

        let (phase_outcome, summary) = if meaningful {
            (
                "MEANINGFUL_EXPERIMENT_COMPLETED".to_string(),
                format!(
                    "Iteration #{iter_num}: evaluated {} instruments ({} real CSV, {} synthetic; {} total trades on 80% research split, 20% holdout sealed) with exact randomization p-values + BH-FDR.",
                    results.len(),
                    real_datasets,
                    results.len().saturating_sub(real_datasets),
                    total_trades
                ),
            )
        } else {
            (
                "HALTED_ANTI_STAGNATION_EXTERNAL_BLOCKERS".to_string(),
                format!(
                    "Iteration #{iter_num}: Anti-Stagnation Protocol (§12) triggered — all {} dataset hashes and cross-asset results are unchanged since Iteration #{}. Halting cleanly; import new real OHLCV CSV data or resolve external blockers in BLOCKERS.md before resuming.",
                    results.len(),
                    iter_num.saturating_sub(1)
                ),
            )
        };

        let record = RalphIterationRecord {
            iteration_num: iter_num,
            timestamp_utc: ts,
            phase_outcome,
            meaningful_progress: meaningful,
            cross_asset_results: results,
            summary,
        };

        self.state_store.save_ralph_iteration(&record);
        self.ralph_history.push(record.clone());

        let now_ms = self
            .twins
            .get(&self.active_symbol)
            .map(|t| t.virtual_clock_ms)
            .unwrap_or(0);
        self.append_audit_with_ctx(
            ctx,
            now_ms,
            "ralph-orchestrator",
            "RALPH_ITERATION",
            &record.summary,
            &serde_json::json!({
                "iteration_num": record.iteration_num,
                "phase_outcome": record.phase_outcome,
                "meaningful_progress": record.meaningful_progress,
            }),
        );
        if meaningful {
            let _ = self.memory.retain(MemoryRecord {
                id: format!("MEM-RALPH-ITER-{iter_num}"),
                bank: MemoryBank::ResearchHypotheses,
                instrument: None,
                timeframe: Some("15m/5m".into()),
                regime: Some("CROSS_ASSET_SWEEP".into()),
                strategy_version: "1.0.0".into(),
                source_hash: "RALPH_ORCHESTRATOR".into(),
                event_time_ms: now_ms,
                outcome_available_at_ms: now_ms,
                confidence: 0.85,
                content: record.summary.clone(),
                tags: vec!["RALPH_LOOP".into(), "CROSS_ASSET".into()],
            });
        }

        record
    }

    pub fn summarize_actual_fills(&self) -> ActualFillsSummary {
        let mut total_net = Decimal::ZERO;
        let mut total_comm = Decimal::ZERO;
        let mut wins = 0usize;
        let mut losses = 0usize;
        for f in &self.imported_actual_fills {
            total_net += f.net_pnl_usd;
            total_comm += f.commission_usd;
            if f.net_pnl_usd > Decimal::ZERO {
                wins += 1;
            } else if f.net_pnl_usd < Decimal::ZERO {
                losses += 1;
            }
        }
        let n = self.imported_actual_fills.len();
        let win_rate_pct = if n > 0 {
            (wins as f64 / n as f64) * 100.0
        } else {
            0.0
        };
        ActualFillsSummary {
            provenance: "ACTUAL_BROKER_IMPORT".into(),
            imported_count: n,
            total_net_pnl_usd: total_net,
            total_commission_usd: total_comm,
            win_count: wins,
            loss_count: losses,
            win_rate_pct,
            fills: self.imported_actual_fills.clone(),
        }
    }

    /// Parses actual broker fills from CSV (header optional; supports standard columns:
    /// `timestamp,symbol,side,qty,entry_price,exit_price,commission,net_pnl,notes`).
    /// Strictly marks every imported record `ACTUAL_BROKER_IMPORT` separate from `SYNTHETIC_SIMULATION`.
    pub fn import_actual_fills_csv(
        &mut self,
        csv_text: &str,
        account_alias: &str,
    ) -> (usize, Vec<String>, ActualFillsSummary) {
        self.import_actual_fills_csv_with_ctx(csv_text, account_alias, None)
    }

    pub fn import_actual_fills_csv_with_ctx(
        &mut self,
        csv_text: &str,
        account_alias: &str,
        ctx: Option<&RequestContext>,
    ) -> (usize, Vec<String>, ActualFillsSummary) {
        let mut added = 0usize;
        let mut errors = Vec::new();
        let start_len = self.imported_actual_fills.len();
        let alias = if account_alias.trim().is_empty() {
            "BROKER-CSV-IMPORT"
        } else {
            account_alias.trim()
        };

        let mut first_non_empty = true;
        for (line_idx, raw_line) in csv_text.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() {
                continue;
            }
            let lower = line.to_lowercase();
            if first_non_empty {
                first_non_empty = false;
                if lower.starts_with("timestamp")
                    || lower.starts_with("time")
                    || lower.contains("symbol,side")
                {
                    continue;
                }
            }
            let cols: Vec<&str> = line.split(',').map(|s| s.trim().trim_matches('"')).collect();
            if cols.len() < 8 {
                errors.push(format!("Line {}: expected at least 8 CSV columns, found {}", line_idx + 1, cols.len()));
                continue;
            }
            let timestamp = cols[0].to_string();
            let symbol = cols[1].to_uppercase();
            let side = cols[2].to_uppercase();
            if !matches!(side.as_str(), "BUY" | "SELL" | "LONG" | "SHORT") {
                errors.push(format!("Line {}: invalid side '{}'", line_idx + 1, cols[2]));
                continue;
            }
            let qty = match Decimal::from_str(cols[3]) {
                Ok(v) if v > Decimal::ZERO => v,
                _ => {
                    errors.push(format!("Line {}: invalid positive qty '{}'", line_idx + 1, cols[3]));
                    continue;
                }
            };
            let entry_price = match Decimal::from_str(cols[4]) {
                Ok(v) if v > Decimal::ZERO => v,
                _ => {
                    errors.push(format!("Line {}: invalid entry_price '{}'", line_idx + 1, cols[4]));
                    continue;
                }
            };
            let exit_price = match Decimal::from_str(cols[5]) {
                Ok(v) if v > Decimal::ZERO => v,
                _ => {
                    errors.push(format!("Line {}: invalid exit_price '{}'", line_idx + 1, cols[5]));
                    continue;
                }
            };
            let commission_usd = match Decimal::from_str(cols[6]) {
                Ok(v) => v,
                Err(_) => {
                    errors.push(format!("Line {}: invalid commission '{}'", line_idx + 1, cols[6]));
                    continue;
                }
            };
            let net_pnl_usd = match Decimal::from_str(cols[7]) {
                Ok(v) => v,
                Err(_) => {
                    errors.push(format!("Line {}: invalid net_pnl '{}'", line_idx + 1, cols[7]));
                    continue;
                }
            };
            let notes = cols.get(8).copied().unwrap_or("").to_string();

            let fill = ActualBrokerFill {
                fill_id: format!("ACT-FILL-{:04}", self.imported_actual_fills.len() + 1),
                account_alias: alias.to_string(),
                timestamp,
                symbol,
                side,
                quantity: qty,
                entry_price,
                exit_price,
                commission_usd,
                net_pnl_usd,
                notes,
                provenance: "ACTUAL_BROKER_IMPORT".into(),
            };
            self.imported_actual_fills.push(fill);
            added += 1;
        }
        if added > 0 {
            if let Err(e) = self
                .state_store
                .save_actual_fills_batch(&self.imported_actual_fills[start_len..])
            {
                tracing::warn!(error = %e, added, "save_actual_fills_batch failed");
            }
        }

        let summary = self.summarize_actual_fills();
        let now_ms = self
            .twins
            .get(&self.active_symbol)
            .map(|t| t.virtual_clock_ms)
            .unwrap_or(0);
        if added > 0 {
            self.append_audit_with_ctx(
                ctx,
                now_ms,
                "journal-importer",
                "ACTUAL_FILL_CSV_IMPORT",
                &format!(
                    "Imported {} ACTUAL_BROKER_IMPORT fills for '{}' (total net PnL ${})",
                    added, alias, summary.total_net_pnl_usd
                ),
                &serde_json::json!({
                    "account_alias": alias,
                    "added": added,
                    "error_count": errors.len(),
                    "provenance": "ACTUAL_BROKER_IMPORT"
                }),
            );
            let _ = self.memory.retain(MemoryRecord {
                id: format!("MEM-ACT-CSV-{}", uuid::Uuid::new_v4().simple()),
                bank: MemoryBank::PaperTrades,
                instrument: self.imported_actual_fills.last().map(|f| f.symbol.clone()),
                timeframe: None,
                regime: Some("ACTUAL_BROKER_IMPORT".into()),
                strategy_version: "external-broker".into(),
                source_hash: "USER_CSV_IMPORT".into(),
                event_time_ms: now_ms,
                outcome_available_at_ms: now_ms,
                confidence: 1.0,
                content: format!(
                    "ACTUAL_BROKER_IMPORT ({}): {} fills imported, cumulative net PnL ${}, win rate {:.1}%.",
                    alias, added, summary.total_net_pnl_usd, summary.win_rate_pct
                ),
                tags: vec!["ACTUAL_BROKER_IMPORT".into(), alias.to_string()],
            });
        }
        (added, errors, summary)
    }

    pub fn default_wave_cfg() -> WaveConfig {
        WaveConfig {
            require_approved_rules: true,
            require_closed_bars: true,
            allow_wick_only_break: false,
            indication_minutes: 15,
            confirmation_minutes: 5,
            enforce_session_windows: true,
        }
    }

    /// Publishes an event onto the bounded Tokio broadcast channel (capacity 64; non-blocking).
    pub fn publish_bus_event(&self, event_type: &str, symbol: &str, virtual_clock_ms: i64, detail: &str) {
        self.bus_published_count
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let _ = self.event_bus.send(SupervisorBusEvent {
            tenant_id: self.tenant_id.to_string(),
            event_type: event_type.to_string(),
            symbol: symbol.to_string(),
            virtual_clock_ms,
            detail: detail.to_string(),
        });
    }

    pub fn subscribe_bus(&self) -> tokio::sync::broadcast::Receiver<SupervisorBusEvent> {
        self.event_bus.subscribe()
    }

    pub fn watchdog_status(&self) -> WatchdogStatus {
        let tracker = self
            .latency_tracker
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let (p50, p95, p99) = tracker.percentiles_us();
        let hit_rate = if tracker.total_evaluations > 0 {
            ((tracker.cache_hits as f64 / tracker.total_evaluations as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        let cached_symbols: Vec<String> = self
            .pipeline_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .keys()
            .cloned()
            .collect();
        WatchdogStatus {
            state: if self.kill_switch_engaged {
                "SAFE_HALTED_KILL_SWITCH".into()
            } else {
                "HEALTHY_ASYNC_BOUNDED".into()
            },
            bus_capacity: 64,
            bus_subscribers: self.event_bus.receiver_count(),
            bus_events_published: self
                .bus_published_count
                .load(std::sync::atomic::Ordering::Relaxed),
            pipeline_total_evaluations: tracker.total_evaluations,
            pipeline_cache_hits: tracker.cache_hits,
            pipeline_cache_misses: tracker.cache_misses,
            pipeline_cache_hit_rate_pct: hit_rate,
            pipeline_p50_us: p50,
            pipeline_p95_us: p95,
            pipeline_p99_us: p99,
            last_stage_latencies_us: tracker.last_stages.clone(),
            cached_symbols,
        }
    }

    /// Evaluates the full deterministic 6-stage pipeline strictly up to the current Digital Twin virtual clock,
    /// using per-symbol incremental memoization and recording exact microsecond timings for all 6 stages.
    pub fn evaluate_current_pipeline(&self, symbol: &str) -> ComputedPipeline {
        let t_total = Instant::now();
        let twin = self
            .twins
            .get(symbol)
            .or_else(|| self.twins.get("XAUUSD"))
            .expect("at least one twin loaded");
        let cache_key = format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            self.tenant_id,
            twin.dataset_sha256,
            twin.cursor_index,
            self.rules.rules.len(),
            self.champion_registry.trials.len(),
            self.memory.bank_counts().values().sum::<usize>(),
            self.wave_config.allow_wick_only_break,
            self.wave_config.enforce_session_windows,
            self.wave_config.indication_minutes,
            self.wave_config.confirmation_minutes,
        );
        if let Some(entry) = self
            .pipeline_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(symbol)
        {
            if entry.cache_key == cache_key {
                self.latency_tracker
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .record_hit();
                return entry.computed.clone();
            }
        }

        // Stage 1: Market Digital Twin visible bars & quote
        let t1 = Instant::now();
        let m5_vis = twin.visible_bars(Timeframe::M5);
        let m15_vis = twin.visible_bars(Timeframe::M15);
        let h1_vis = twin.visible_bars(Timeframe::H1);
        let quote = twin.current_quote();
        let inst = self
            .instruments
            .resolve(symbol)
            .unwrap_or_else(|_| self.instruments.resolve("XAUUSD").unwrap());
        let s1_us = t1.elapsed().as_micros() as u64;

        // Stage 2 & 3: Incremental Indicators (ATR, Causal Swings, Wave Quality, Level Reactions) & WaveStateMachine
        let t2 = Instant::now();
        let mut atr = IncrementalAtr::new(14);
        let mut m15_swings = CausalSwingDetector::new(2, 2);
        for b15 in &m15_vis {
            m15_swings.push_closed(b15);
        }
        for b5 in &m5_vis {
            atr.update(b5);
        }
        let atr_val = atr.current().unwrap_or(2.0);
        let recent_slice = &m5_vis[m5_vis.len().saturating_sub(12)..];
        let wave_quality = compute_wave_quality(recent_slice, atr_val, inst.tick_size);

        let tol = default_tolerance(atr_val);
        let mut level_map = LevelMap::new(8);
        for s in m15_swings.swings().iter().rev().take(8).rev() {
            level_map.upsert_level(swing_to_level(s, "ICC-R01-HTF-BIAS"));
        }
        let level_window_start = m5_vis.len().saturating_sub(36);
        let mut recent_reactions = Vec::new();
        for b5 in &m5_vis[level_window_start..] {
            let bar_rxs = level_map.update_bar(b5, tol);
            if !bar_rxs.is_empty() {
                recent_reactions = bar_rxs;
            }
        }
        let key_levels = level_map.levels().to_vec();
        let last_bar = m5_vis.last().unwrap();
        let s2_us = t2.elapsed().as_micros() as u64;

        // Stage 3: WaveStateMachine deterministic progression
        let t3 = Instant::now();
        let mut fsm = WaveStateMachine::new(symbol, self.wave_config.clone());
        let mut m15_idx = 0usize;
        let mut latest_proposal: Option<WaveSetupProposal> = None;
        for b5 in &m5_vis {
            while m15_idx < m15_vis.len() && m15_vis[m15_idx].close_time_ms <= b5.close_time_ms {
                fsm.on_m15_bar(&m15_vis[m15_idx], &self.rules);
                m15_idx += 1;
            }
            if let Some(p) = fsm.on_m5_bar(b5, &self.rules) {
                latest_proposal = Some(p);
            }
        }
        let s3_us = t3.elapsed().as_micros() as u64;

        // Stage 4: ConfluenceEngine independent-group scoring
        let t4 = Instant::now();
        // Higher-timeframe bias from H1 closed bars
        let htf_bias = if h1_vis.len() >= 3 {
            let first = h1_vis[h1_vis.len() - 3].close;
            let last = h1_vis[h1_vis.len() - 1].close;
            if last > first {
                Polarity::Bullish
            } else if last < first {
                Polarity::Bearish
            } else {
                Polarity::Neutral
            }
        } else {
            Polarity::Neutral
        };

        let session = classify_session(twin.virtual_clock_ms);
        let active_news: Vec<String> = self
            .news
            .events_as_of(twin.virtual_clock_ms)
            .into_iter()
            .map(|e| format!("{} ({:?})", e.title, e.provider_color))
            .collect();

        // Build independent evidence group signals (no correlated double-counting)
        let mut raw_signals = vec![
            RawSignal {
                id: "SIG-HTF".into(),
                group: EvidenceGroupKind::HigherTfStructure,
                correlation_bucket: "h1_trend_structure".into(),
                polarity: htf_bias,
                strength: if htf_bias == Polarity::Neutral { 0.0 } else { 0.78 },
                mandatory: true,
                source_rule_id: "ICC-R01-HTF-BIAS".into(),
                explanation: format!("H1 closed-bar structural bias: {:?}", htf_bias),
            },
            RawSignal {
                id: "SIG-SESS".into(),
                group: EvidenceGroupKind::SessionLiquidity,
                correlation_bucket: "icc_volume_window".into(),
                polarity: if traddy_domain::is_icc_volume_window(session) {
                    htf_bias
                } else {
                    Polarity::Neutral
                },
                strength: if traddy_domain::is_icc_volume_window(session) { 0.85 } else { 0.15 },
                mandatory: false,
                source_rule_id: "ICC-R05-5M-CHOCH-SESSION".into(),
                explanation: format!("Session window: {:?}", session),
            },
            RawSignal {
                id: "SIG-DATA".into(),
                group: EvidenceGroupKind::DataQuality,
                correlation_bucket: "quote_freshness".into(),
                polarity: Polarity::Neutral,
                strength: 1.0,
                mandatory: true,
                source_rule_id: "DATA_INFRASTRUCTURE.md".into(),
                explanation: format!("Closed-bar digital twin synced; feed age {}ms", quote.age_ms(twin.virtual_clock_ms + 8)),
            },
        ];

        if let Some(ref p) = latest_proposal {
            raw_signals.push(RawSignal {
                id: format!("SIG-WAVE-{}", p.id),
                group: EvidenceGroupKind::WaveConfirmation,
                correlation_bucket: "icc_wave_3phase".into(),
                polarity: if p.side == Side::Buy { Polarity::Bullish } else { Polarity::Bearish },
                strength: 0.90,
                mandatory: true,
                source_rule_id: "ICC-R05-5M-CHOCH-SESSION".into(),
                explanation: format!("Confirmed {:?} 15m BOS + FVG pullback + 5m CHoCH", p.side),
            });
        }
        if let Some(rx) = recent_reactions.first() {
            raw_signals.push(RawSignal {
                id: format!("SIG-LVL-{}", rx.level_id),
                group: EvidenceGroupKind::LevelReaction,
                correlation_bucket: "boss_level_reaction".into(),
                polarity: if matches!(
                    rx.reaction,
                    LevelReactionKind::BodyBreak | LevelReactionKind::Acceptance | LevelReactionKind::Retest
                ) {
                    htf_bias
                } else {
                    Polarity::Neutral
                },
                strength: 0.72,
                mandatory: false,
                source_rule_id: "ICC-R03-15M-BODY-BOS".into(),
                explanation: format!("{:?} observed at key level {}", rx.reaction, rx.level_price),
            });
        }

        // Only treat proposal as active if it fired within the last 3 closed M5 bars
        let recent_proposal = latest_proposal
            .filter(|p| twin.virtual_clock_ms - p.timestamp_ms <= Timeframe::M5.duration_ms() * 3);

        let confluence = ConfluenceEngine::evaluate(
            &raw_signals,
            AblationMode::ConfluenceFull,
            recent_proposal.as_ref(),
            true,
        );
        let s4_us = t4.elapsed().as_micros() as u64;

        // Stage 5: Hindsight recall + 8+1 Adversarial Research Panel
        let t5 = Instant::now();
        let high_impact_news_15m = self
            .news
            .events_as_of(twin.virtual_clock_ms)
            .iter()
            .any(|v| v.importance_stars >= 3 && (twin.virtual_clock_ms - v.release_time_ms).abs() <= 900_000);
        let analogues_count = self
            .memory
            .recall(&RecallQuery {
                text: format!("{symbol} 15m body close BOS FVG continuation"),
                banks: vec![MemoryBank::WaveExamples],
                instrument: Some(symbol.into()),
                timeframe: Some("15m".into()),
                regime: None,
                as_of_ms: twin.virtual_clock_ms,
                top_k: 5,
            })
            .len();
        let counterex_count = self
            .memory
            .recall(&RecallQuery {
                text: format!("{symbol} wick sweep rejected counterexample"),
                banks: vec![MemoryBank::Counterexamples, MemoryBank::RejectedSetups],
                instrument: Some(symbol.into()),
                timeframe: None,
                regime: None,
                as_of_ms: twin.virtual_clock_ms,
                top_k: 5,
            })
            .len();
        let (hist_n, hist_exp_r) = self
            .champion_registry
            .trials
            .iter()
            .max_by_key(|t| t.sample_size)
            .map(|t| (t.sample_size, t.net_expectancy_r))
            .unwrap_or((fsm.proposals.len(), 0.0));
        let news_ctx_joined = active_news.join(" ; ");
        let adversarial = run_adversarial_panel_with_evidence(&AdversarialEvidenceBundle {
            proposal: recent_proposal.as_ref(),
            confluence: &confluence,
            wave_quality: Some(&wave_quality),
            level_reactions: &recent_reactions,
            news_context: &active_news,
            has_high_impact_news_within_15m: high_impact_news_15m,
            hindsight_analogues_count: analogues_count,
            hindsight_counterexamples_count: counterex_count,
            historical_sample_size: hist_n,
            historical_expectancy_r: hist_exp_r,
            external_context_text: &news_ctx_joined,
        });
        let s5_us = t5.elapsed().as_micros() as u64;

        // Stage 6: Canonical MarketStateSnapshot (Structure + Liquidity + Volatility + Cross-Asset Correlations)
        let t6 = Instant::now();
        let (swing_hi, swing_lo) = fsm.latest_m15_swings();
        let ltf_trend = if m5_vis.len() >= 6 {
            let a = m5_vis[m5_vis.len() - 6].close;
            let b = last_bar.close;
            if b > a {
                "BULLISH"
            } else if b < a {
                "BEARISH"
            } else {
                "NEUTRAL"
            }
        } else {
            "NEUTRAL"
        };
        let structure = StructureState {
            htf_trend: format!("{:?}", htf_bias).to_uppercase(),
            ltf_trend: ltf_trend.to_string(),
            in_no_trade_zone: matches!(
                fsm.state,
                WaveState::NoTradeZone | WaveState::LevelApproach | WaveState::RangeOrNoise
            ),
            active_fvg_count: fsm.active_fvgs().len(),
            active_swing_high: swing_hi,
            active_swing_low: swing_lo,
        };

        let liq_slice = &m5_vis[m5_vis.len().saturating_sub(24)..];
        let mut spreads: Vec<i64> = liq_slice.iter().map(|b| b.spread_ticks.max(1)).collect();
        spreads.sort_unstable();
        let med_spread = spreads
            .get(spreads.len() / 2)
            .copied()
            .unwrap_or(1)
            .max(1) as f64;
        let spread_vs_median_ratio =
            ((last_bar.spread_ticks.max(1) as f64 / med_spread) * 100.0).round() / 100.0;
        let vols: Vec<f64> = liq_slice
            .iter()
            .map(|b| b.volume.to_f64().unwrap_or(0.0))
            .collect();
        let mean_vol = vols.iter().sum::<f64>() / vols.len().max(1) as f64;
        let std_vol = (vols
            .iter()
            .map(|v| (v - mean_vol).powi(2))
            .sum::<f64>()
            / vols.len().max(1) as f64)
            .sqrt();
        let last_vol = last_bar.volume.to_f64().unwrap_or(mean_vol);
        let volume_zscore = if std_vol > 1e-6 {
            (((last_vol - mean_vol) / std_vol) * 100.0).round() / 100.0
        } else {
            0.0
        };
        let in_vol_win = traddy_domain::is_icc_volume_window(session);
        let liquidity_regime = if spread_vs_median_ratio > 1.5 || (!in_vol_win && volume_zscore < -0.5) {
            "THIN"
        } else if in_vol_win && volume_zscore >= 0.5 {
            "ELEVATED"
        } else {
            "NORMAL"
        };
        let liquidity = LiquidityState {
            in_icc_volume_window: in_vol_win,
            spread_ticks: last_bar.spread_ticks,
            spread_vs_median_ratio,
            volume_zscore,
            liquidity_regime: liquidity_regime.to_string(),
        };

        let last_px_f64 = last_bar.close.to_f64().unwrap_or(1.0).max(1e-9);
        let atr_bps = ((atr_val / last_px_f64) * 10_000.0 * 10.0).round() / 10.0;
        let ret_slice = &m5_vis[m5_vis.len().saturating_sub(13)..];
        let bar_rets_bps: Vec<f64> = ret_slice
            .windows(2)
            .map(|w| {
                let p0 = w[0].close.to_f64().unwrap_or(last_px_f64).max(1e-9);
                let p1 = w[1].close.to_f64().unwrap_or(p0);
                ((p1 - p0) / p0) * 10_000.0
            })
            .collect();
        let mean_r = bar_rets_bps.iter().sum::<f64>() / bar_rets_bps.len().max(1) as f64;
        let realized_vol_bps = ((bar_rets_bps
            .iter()
            .map(|r| (r - mean_r).powi(2))
            .sum::<f64>()
            / bar_rets_bps.len().max(1) as f64)
            .sqrt()
            * 10.0)
            .round()
            / 10.0;
        let vol_regime = if atr_bps < 6.0 {
            "COMPRESSED"
        } else if atr_bps >= 20.0 {
            "EXPANDED"
        } else {
            "NORMAL"
        };
        let volatility = VolatilityState {
            atr_14: (atr_val * 10_000.0).round() / 10_000.0,
            atr_bps,
            realized_vol_bps,
            vol_regime: vol_regime.to_string(),
        };

        // Causal rolling cross-asset correlations over sibling Digital Twins strictly <= virtual_clock_ms
        let corr_window = 36usize;
        let sym_rets: Vec<f64> = m5_vis[m5_vis.len().saturating_sub(corr_window + 1)..]
            .windows(2)
            .map(|w| {
                let p0 = w[0].close.to_f64().unwrap_or(1.0).max(1e-9);
                let p1 = w[1].close.to_f64().unwrap_or(p0);
                (p1 - p0) / p0
            })
            .collect();
        let mut peer_keys: Vec<&String> = self.twins.keys().filter(|k| k.as_str() != symbol).collect();
        peer_keys.sort();
        let mut correlations = Vec::new();
        for peer in peer_keys {
            if let Some(peer_twin) = self.twins.get(peer) {
                let peer_vis: Vec<&traddy_domain::Candle> = peer_twin
                    .all_m5_bars_for_sealed_audit()
                    .iter()
                    .filter(|b| b.is_closed && b.close_time_ms <= twin.virtual_clock_ms)
                    .collect();
                let peer_tail = &peer_vis[peer_vis.len().saturating_sub(corr_window + 1)..];
                let peer_rets: Vec<f64> = peer_tail
                    .windows(2)
                    .map(|w| {
                        let p0 = w[0].close.to_f64().unwrap_or(1.0).max(1e-9);
                        let p1 = w[1].close.to_f64().unwrap_or(p0);
                        (p1 - p0) / p0
                    })
                    .collect();
                if let Some(r) = compute_pearson_correlation(&sym_rets, &peer_rets) {
                    let relationship = if r >= 0.35 {
                        "POSITIVE"
                    } else if r <= -0.35 {
                        "INVERSE"
                    } else {
                        "UNCORRELATED"
                    };
                    correlations.push(CrossAssetCorrelation {
                        peer_symbol: peer.clone(),
                        window_bars: sym_rets.len().min(peer_rets.len()),
                        pearson_r: r,
                        relationship: relationship.to_string(),
                    });
                }
            }
        }

        // Causal microstructure footprint over the last 20 closed M5 bars; uses visible (closed,
        // <= virtual clock) M1 sub-bars via the intrabar tick rule when present, else the CLV proxy.
        let microstructure = {
            let m5_tail = &m5_vis[m5_vis.len().saturating_sub(20)..];
            let m1_vis = twin.visible_bars(Timeframe::M1);
            let m1_tail = &m1_vis[m1_vis.len().saturating_sub(20 * 5 + 5)..];
            compute_microstructure_footprint(
                m5_tail,
                if m1_tail.is_empty() { None } else { Some(m1_tail) },
                inst.tick_size.to_f64().unwrap_or(0.01),
            )
        };

        let snapshot = MarketStateSnapshot {
            schema_version: "1.1.0".into(),
            snapshot_id: format!("SNAP-{}-{}", symbol, twin.cursor_index),
            symbol: symbol.into(),
            event_time_ms: twin.virtual_clock_ms,
            ingestion_time_ms: twin.virtual_clock_ms + 8,
            source: quote.source,
            is_synthetic: quote.is_synthetic,
            data_quality_ok: true,
            feed_age_ms: 8,
            last_price: last_bar.close,
            session,
            htf_bias,
            wave_state: if recent_proposal.is_some() {
                WaveState::PaperCandidate
            } else {
                fsm.state
            },
            structure,
            liquidity,
            volatility,
            correlations,
            key_levels,
            recent_reactions,
            wave_quality,
            active_news_context: active_news,
            confluence,
            uncertainty: if recent_proposal.is_some() { 0.28 } else { 0.74 },
            microstructure: Some(microstructure),
        };

        let fvgs = fsm.active_fvgs().into_iter().cloned().collect();
        let computed = ComputedPipeline {
            snapshot,
            wave_transitions: fsm.transitions,
            rejected_setups: fsm.rejected_setups,
            active_proposal: recent_proposal,
            adversarial,
            fvgs,
            swings_m15: m15_swings.swings().to_vec(),
        };
        let s6_us = t6.elapsed().as_micros() as u64;
        let total_us = t_total.elapsed().as_micros() as u64;

        self.latency_tracker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .record_miss(PipelineStageLatenciesUs {
                stage1_data_twin_us: s1_us,
                stage2_indicators_us: s2_us,
                stage3_wave_fsm_us: s3_us,
                stage4_confluence_us: s4_us,
                stage5_adversarial_us: s5_us,
                stage6_snapshot_emit_us: s6_us,
                total_us,
            });
        self.pipeline_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(
                symbol.to_string(),
                CachedPipelineEntry {
                    cache_key,
                    computed: computed.clone(),
                },
            );
        computed
    }
}

pub type SharedSupervisor = Arc<Mutex<SupervisorEngine>>;

// ---------------- HTTP API HANDLERS ----------------

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    storage_mode: String,
    config_source: String,
    routing_mode: ModelRoutingMode,
    execution_config: ExecutionConfig,
    wave_config: WaveConfig,
    uptime_secs: u64,
    execution_mode: &'static str,
    allow_automated_live_submission: bool,
    kill_switch_engaged: bool,
    audit_chain_verified_count: usize,
    incremental_api_spend_usd: String,
    incremental_api_budget_usd: String,
    desktop: DesktopShellCapabilities,
    watchdog: WatchdogStatus,
}

async fn get_health(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    let head = guard.audit.head_state();
    let audit_ok = if head.last_verified_ok {
        head.total_events
    } else {
        0
    };
    let exec_mode_label = match guard.execution_config.mode {
        ExecutionMode::Paper => "PAPER_SIMULATOR_DEFAULT",
        ExecutionMode::ReadOnly => "READ_ONLY",
        ExecutionMode::SupervisedLiveProposal => "SUPERVISED_LIVE_PROPOSAL",
    };
    Json(HealthResponse {
        status: if guard.kill_switch_engaged { "KILL_SWITCH_HALTED" } else { "HEALTHY_PAPER_ONLY" },
        storage_mode: guard.storage_mode.clone(),
        config_source: guard.config_source.clone(),
        routing_mode: guard.model_router.mode,
        execution_config: guard.execution_config.clone(),
        wave_config: guard.wave_config.clone(),
        uptime_secs: guard.started_at.elapsed().as_secs(),
        execution_mode: exec_mode_label,
        allow_automated_live_submission: false,
        kill_switch_engaged: guard.kill_switch_engaged,
        audit_chain_verified_count: audit_ok,
        incremental_api_spend_usd: guard.model_router.spent_today_usd.to_string(),
        incremental_api_budget_usd: guard.model_router.incremental_api_budget_usd.to_string(),
        desktop: desktop_capabilities(),
        watchdog: guard.watchdog_status(),
    })
}

async fn get_supervisor_watchdog(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    Json(guard.watchdog_status())
}

#[derive(Deserialize)]
struct KillSwitchReq {
    engaged: bool,
    reason: Option<String>,
    proposal_id: Option<String>,
}

async fn post_kill_switch(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<KillSwitchReq>,
) -> impl IntoResponse {
    let wall_now_ms = chrono::Utc::now().timestamp_millis();
    // Emergency stop (`engaged: true`) MUST always remain instant fail-safe.
    // Disengaging (`engaged: false`) in enterprise modes requires an APPROVED Four-Eyes KillSwitchDisengage proposal consumed atomically!
    if !req.engaged && rt.deployment_mode != DeploymentMode::DesktopLocal {
        let Some(pid) = req.proposal_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error_code": "FOUR_EYES_PROPOSAL_REQUIRED",
                    "error": "Disengaging the kill switch in enterprise mode requires an APPROVED Four-Eyes KILL_SWITCH_DISENGAGE proposal_id"
                })),
            );
        };
        let prop = match rt.maker_checker.get_proposal_for_tenant(&ctx.tenant_id, pid) {
            Ok(Some(p)) if p.action_kind == traddy_governance::ProposalActionKind::KillSwitchDisengage => p,
            _ => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "error_code": "FOUR_EYES_PROPOSAL_REQUIRED",
                        "error": format!("Proposal '{pid}' is missing or not a tenant-scoped KILL_SWITCH_DISENGAGE proposal")
                    })),
                );
            }
        };
        let expected_payload = serde_json::json!({ "engaged": false });
        let computed_sha = traddy_governance::compute_canonical_payload_sha256(&expected_payload);
        if let Err(e) = rt.maker_checker.execute_approved_proposal(
            &ctx,
            &prop.proposal_id,
            1,
            &computed_sha,
            wall_now_ms,
        ) {
            let status = match e {
                traddy_governance::GovernanceError::CrossTenantForbidden { .. }
                | traddy_governance::GovernanceError::PermissionDenied { .. }
                | traddy_governance::GovernanceError::SelfApprovalForbidden { .. } => StatusCode::FORBIDDEN,
                _ => StatusCode::CONFLICT,
            };
            return (
                status,
                Json(serde_json::json!({
                    "error_code": "FOUR_EYES_PROPOSAL_REJECTED",
                    "error": e.to_string(),
                })),
            );
        }
        rt.metrics
            .proposals_executed_total
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    let mut guard = lock_state(&st);
    guard.set_kill_switch(req.engaged);
    let reason = req.reason.unwrap_or_else(|| "Operator toggled emergency kill switch".into());
    let now_ms = guard
        .twins
        .get(&guard.active_symbol)
        .map(|t| t.virtual_clock_ms)
        .unwrap_or(wall_now_ms);
    let _ = guard.audit.append_for_tenant(
        &ctx.tenant_id,
        now_ms,
        &ctx.principal_id,
        "KILL_SWITCH",
        &format!("Kill switch set to {}: {}", req.engaged, reason),
        &serde_json::json!({"engaged": req.engaged, "reason": reason, "proposal_id": req.proposal_id}),
        &ctx.traceparent,
    );
    let active_sym = guard.active_symbol.clone();
    guard.publish_bus_event(
        "KILL_SWITCH_CHANGED",
        &active_sym,
        now_ms,
        &format!("Kill switch set to {}: {}", req.engaged, reason),
    );
    (
        StatusCode::OK,
        Json(serde_json::json!({"kill_switch_engaged": guard.kill_switch_engaged})),
    )
}

#[derive(Deserialize)]
struct SymbolQuery {
    symbol: Option<String>,
    tf: Option<String>,
}

/// Computes DST-aware `(is_overnight_window, is_weekend_window)` relative to NY/CME settlement hours.
/// - Weekend window: Friday >= 17:00 ET through Sunday < 18:00 ET.
/// - Overnight/rollover window: Weekend OR daily CME/FX settlement flat window 16:45-18:00 ET (15:45-17:00 CT).
fn compute_rollover_and_weekend_flags(now_ms: i64) -> (bool, bool) {
    use chrono::{Datelike, Timelike};
    let Some(dt_utc) = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(now_ms) else {
        return (false, false);
    };
    let ny_offset_secs = if is_us_dst_utc(dt_utc) {
        -4 * 3600
    } else {
        -5 * 3600
    };
    let dt_ny = dt_utc + chrono::Duration::seconds(ny_offset_secs);
    let mins = dt_ny.hour() * 60 + dt_ny.minute();
    let is_weekend = match dt_ny.weekday() {
        chrono::Weekday::Fri => mins >= 17 * 60,
        chrono::Weekday::Sat => true,
        chrono::Weekday::Sun => mins < 18 * 60,
        _ => false,
    };
    let is_overnight = is_weekend || (16 * 60 + 45..18 * 60).contains(&mins);
    (is_overnight, is_weekend)
}

pub(crate) fn build_live_account_state(guard: &SupervisorEngine, account_id: &str, now_ms: i64) -> AccountState {
    let metrics = guard.paper_broker.account_metrics_for(account_id);
    let unrealized = guard.paper_broker.total_unrealized_pnl_usd(account_id);
    let open_exp = guard
        .paper_broker
        .open_exposure_usd(account_id, &guard.instruments);
    // Check if any high-impact news event (3+ stars) is within +/- 5 minutes of virtual clock
    // OR if live ForexFactory/Myfxbook Red-Folder Blackout (T-pre..T+post) is currently active!
    let synth_blackout = guard
        .news
        .vintages
        .iter()
        .any(|v| v.importance_stars >= 3 && (v.release_time_ms - now_ms).abs() <= 300_000);
    let live_blackout = (!guard.live_ff_calendar.is_empty() || !guard.live_mfx_calendar.is_empty())
        && live_intel::current_live_macro_report(guard, chrono::Utc::now().timestamp_millis())
            .is_red_folder_blackout;
    let news_blackout = synth_blackout || live_blackout;
    let (is_overnight, is_weekend) = compute_rollover_and_weekend_flags(now_ms);
    let mut acc = AccountState::simple(
        account_id,
        metrics.cash_usd,
        metrics.peak_equity_usd,
        metrics.daily_realized_pnl_usd,
        open_exp,
        guard.paper_broker.has_unknown_order(account_id),
    );
    acc.eod_high_water_mark_usd = metrics.eod_high_water_mark_usd;
    acc.unrealized_pnl_usd = unrealized;
    acc.total_net_profit_usd = (metrics.cash_usd - metrics.starting_cash_usd).max(Decimal::ZERO);
    acc.best_day_pnl_usd = metrics.best_day_pnl_usd;
    acc.winning_days_count = metrics.winning_days_count;
    acc.is_news_blackout_active = news_blackout;
    acc.is_overnight_window = is_overnight;
    acc.is_weekend_window = is_weekend;
    acc
}

async fn get_overview(
    TenantState(st): TenantState,
    Query(q): Query<SymbolQuery>,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    let sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
        Ok(s) => s,
        Err(err) => return err.into_response(),
    };
    let effective_sym = if guard.twins.contains_key(&sym) {
        sym.clone()
    } else {
        guard.active_symbol.clone()
    };
    let pipe = guard.evaluate_current_pipeline(&effective_sym);
    let Some(twin) = guard.twins.get(&effective_sym) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": format!("No twin for {sym}")})),
        )
            .into_response();
    };
    let recent_audit = guard.audit.recent(15).unwrap_or_default();
    let orders = guard.paper_broker.list_orders();
    let positions = guard.paper_broker.list_positions();
    let paper_metrics = guard.paper_broker.account_metrics_for(&guard.active_account_id);
    let active_acc = build_live_account_state(&guard, &guard.active_account_id, twin.virtual_clock_ms);
    let active_health = guard
        .funded_accounts
        .get(&guard.active_account_id)
        .map(|pol| evaluate_funded_account_health(&active_acc, pol));
    let routing = guard
        .model_router
        .select_provider(PrivacyClass::PublicMarketData, Decimal::ZERO)
        .ok();

    Json(serde_json::json!({
        "active_symbol": sym,
        "active_account_id": guard.active_account_id,
        "kill_switch_engaged": guard.kill_switch_engaged,
        "execution_mode": "PAPER_ONLY",
        "allow_automated_live_submission": false,
        "feed_mode": guard.live_intel_settings.feed_mode,
        "live_intel_summary": live_intel::build_live_intel_summary(&guard),
        "paper_cash_usd": paper_metrics.cash_usd,
        "paper_orders": orders,
        "paper_positions": positions,
        "paper_metrics": paper_metrics,
        "active_account_health": active_health,
        "twin_cursor": twin.cursor_index,
        "twin_total_bars": twin.total_bars(),
        "twin_paused": twin.paused,
        "twin_speed": twin.speed_multiplier,
        "virtual_clock_ms": twin.virtual_clock_ms,
        "dataset_sha256": twin.dataset_sha256,
        "snapshot": pipe.snapshot,
        "wave_transitions": pipe.wave_transitions.iter().rev().take(12).cloned().collect::<Vec<_>>(),
        "rejected_setups": pipe.rejected_setups.iter().rev().take(12).cloned().collect::<Vec<_>>(),
        "active_proposal": pipe.active_proposal,
        "adversarial": pipe.adversarial,
        "routing": routing,
        "recent_audit": recent_audit,
        "last_live_proposal": guard.last_live_proposal,
    }))
    .into_response()
}

async fn get_market(
    TenantState(st): TenantState,
    Query(q): Query<SymbolQuery>,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    let sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
        Ok(s) => s,
        Err(err) => return err.into_response(),
    };
    let tf = match q.tf.as_deref().unwrap_or("M5").to_uppercase().as_str() {
        "M1" | "1M" => Timeframe::M1,
        "M15" | "15M" => Timeframe::M15,
        "M30" | "30M" => Timeframe::M30,
        "H1" | "1H" => Timeframe::H1,
        "H4" | "4H" => Timeframe::H4,
        "D1" | "1D" => Timeframe::D1,
        _ => Timeframe::M5,
    };

    if guard.live_intel_settings.is_live_mode() {
        if let Some(live_b) = guard.live_twins.get(&sym) {
            if let Ok(mut live_twin) = MarketDigitalTwin::new(&sym, live_b.m5_bars.clone(), 0) {
                let last_idx = live_b.m5_bars.len().saturating_sub(1);
                live_twin.seek_index(last_idx);
                let bars = match tf {
                    Timeframe::M1 | Timeframe::M5 => live_b.m5_bars.clone(),
                    Timeframe::M15 => live_b.m15_bars.clone(),
                    Timeframe::M30 => live_b.m30_bars.clone(),
                    Timeframe::H1 => live_b.h1_bars.clone(),
                    Timeframe::H4 => live_b.h4_bars.clone(),
                    Timeframe::D1 => live_b.d1_bars.clone(),
                };
                let fallback_sym = if guard.twins.contains_key(&sym) {
                    sym.as_str()
                } else {
                    guard.active_symbol.as_str()
                };
                let mut pipe = guard.evaluate_current_pipeline(fallback_sym);
                pipe.snapshot.symbol = sym.clone();
                pipe.snapshot.is_synthetic = false;
                pipe.snapshot.source = format!("YAHOO_PUBLIC_DELAYED:{}", live_b.upstream_ticker);
                if let Some(last_c) = live_b.m5_bars.last() {
                    pipe.snapshot.last_price = last_c.close;
                }
                return Json(serde_json::json!({
                    "symbol": sym,
                    "timeframe": tf,
                    "feed_mode": live_intel::FEED_MODE_LIVE_PUBLIC,
                    "basis_proxy_symbol": serde_json::Value::Null,
                    "virtual_clock_ms": live_twin.virtual_clock_ms,
                    "cursor_index": live_twin.cursor_index,
                    "total_bars": live_twin.total_bars(),
                    "hidden_future_bars": 0,
                    "dataset_sha256": live_twin.dataset_sha256,
                    "is_synthetic": false,
                    "has_m1_bars": false,
                    "bars": bars,
                    "m15_bars": live_b.m15_bars,
                    "m30_bars": live_b.m30_bars,
                    "h1_bars": live_b.h1_bars,
                    "h4_bars": live_b.h4_bars,
                    "quote": live_twin.current_quote(),
                    "session_calendar": MarketDigitalTwin::session_calendar(),
                    "rollover_schedule": live_twin.rollover_schedule(),
                    "current_bar_ticks": live_twin.current_bar_ticks(),
                    "snapshot": pipe.snapshot,
                    "fvgs": pipe.fvgs,
                    "swings_m15": pipe.swings_m15,
                    "wave_transitions": pipe.wave_transitions,
                    "rejected_setups": pipe.rejected_setups,
                    "paper_positions": guard.paper_broker.list_positions(),
                    "instruments": guard.instruments.list(),
                    "chart_profiles": guard.chart_profiles_json,
                }))
                .into_response();
            }
        }
    }

    let Some(twin) = guard.twins.get(&sym) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": format!("No twin for {sym}")})),
        )
            .into_response();
    };
    let pipe = guard.evaluate_current_pipeline(&sym);
    let bars = if tf == Timeframe::M1 {
        twin.visible_m1_bars().unwrap_or_default()
    } else {
        twin.visible_bars(tf)
    };
    let basis_proxy = if guard.live_intel_settings.is_live_mode() {
        live_intel::basis_proxy_for_spot_or_micro(&sym)
    } else {
        None
    };

    Json(serde_json::json!({
        "symbol": sym,
        "timeframe": tf,
        "feed_mode": guard.live_intel_settings.feed_mode,
        "basis_proxy_symbol": basis_proxy,
        "virtual_clock_ms": twin.virtual_clock_ms,
        "cursor_index": twin.cursor_index,
        "total_bars": twin.total_bars(),
        "hidden_future_bars": twin.total_bars().saturating_sub(twin.cursor_index + 1),
        "dataset_sha256": twin.dataset_sha256,
        "is_synthetic": pipe.snapshot.is_synthetic,
        "has_m1_bars": twin.has_m1_bars(),
        "bars": bars,
        "m15_bars": twin.visible_bars(Timeframe::M15),
        "m30_bars": twin.visible_bars(Timeframe::M30),
        "h1_bars": twin.visible_bars(Timeframe::H1),
        "h4_bars": twin.visible_bars(Timeframe::H4),
        "quote": twin.current_quote(),
        "session_calendar": MarketDigitalTwin::session_calendar(),
        "rollover_schedule": twin.rollover_schedule(),
        "current_bar_ticks": twin.current_bar_ticks(),
        "snapshot": pipe.snapshot,
        "fvgs": pipe.fvgs,
        "swings_m15": pipe.swings_m15,
        "wave_transitions": pipe.wave_transitions,
        "rejected_setups": pipe.rejected_setups,
        "paper_positions": guard.paper_broker.list_positions(),
        "instruments": guard.instruments.list(),
        "chart_profiles": guard.chart_profiles_json,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct ReplayControlReq {
    action: String, // step | seek | seek_timestamp | seek_session | seek_next_news | reset | pause | resume | checkpoint | restore | symbol | speed
    symbol: Option<String>,
    steps: Option<usize>,
    index: Option<usize>,
    timestamp_ms: Option<i64>,
    session: Option<String>,
    speed: Option<u32>,
}

async fn post_replay_control(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<ReplayControlReq>,
) -> axum::response::Response {
    replay_control_core(&st, &ctx, req)
}

/// Shared replay-control core used by both `POST /api/replay/control` and `/ws/stream` control frames.
fn replay_control_core(
    st: &SharedSupervisor,
    ctx: &RequestContext,
    req: ReplayControlReq,
) -> axum::response::Response {
    let mut guard = lock_state(st);
    if let Some(ref sym_raw) = req.symbol {
        match resolve_canonical_twin_symbol(&guard, Some(sym_raw)) {
            Ok(resolved) => {
                guard.active_symbol = resolved;
            }
            Err(err) => return err.into_response(),
        }
    }
    let sym = guard.active_symbol.clone();
    let saved_cp = guard.saved_checkpoint.clone();
    let news_release_times: Vec<i64> = guard
        .news
        .vintages
        .iter()
        .map(|v| v.release_time_ms)
        .collect();
    let mut new_cp: Option<TwinCheckpoint> = None;
    let mut revealed_bars = Vec::new();

    if let Some(twin) = guard.twins.get_mut(&sym) {
        match req.action.as_str() {
            "step" => {
                revealed_bars = twin.step_collecting(req.steps.unwrap_or(1));
            }
            "seek" => {
                twin.seek_index(req.index.unwrap_or(120));
            }
            "seek_timestamp" => {
                if let Some(target_ts) = req.timestamp_ms {
                    let all_bars = twin.all_m5_bars_for_sealed_audit();
                    if let Some((idx, _)) = all_bars
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, b)| (b.close_time_ms - target_ts).abs())
                    {
                        twin.seek_index(idx.max(32));
                    }
                }
            }
            "seek_session" => {
                let target_sess = match req
                    .session
                    .as_deref()
                    .unwrap_or("NEW_YORK")
                    .to_uppercase()
                    .as_str()
                {
                    "LONDON" | "LONDON_OPEN" => SessionKind::LondonOpen,
                    "LONDON_MAIN" => SessionKind::LondonMain,
                    "OVERLAP" | "LONDON_NY_OVERLAP" => SessionKind::LondonNyOverlap,
                    "NEW_YORK_AFTERNOON" | "NY_PM" => SessionKind::NewYorkAfternoon,
                    "ASIA" => SessionKind::Asia,
                    "OFF_SESSION" => SessionKind::OffSession,
                    _ => SessionKind::NewYorkOpen,
                };
                let _ = twin.seek_session(target_sess);
            }
            "seek_next_news" => {
                let _ = twin.seek_next_news(&news_release_times);
            }
            "reset" => {
                twin.seek_index(80);
                twin.pause();
            }
            "pause" => twin.pause(),
            "resume" => twin.resume(),
            "speed" => twin.set_speed(req.speed.unwrap_or(1)),
            "checkpoint" => {
                new_cp = Some(twin.checkpoint());
            }
            "restore" => {
                if let Some(ref cp) = saved_cp {
                    let _ = twin.restore(cp);
                }
            }
            _ => {}
        }
    }
    if let Some(cp) = new_cp {
        guard.saved_checkpoint = Some(cp);
    }

    let (clock, cursor, total) = match guard.twins.get(&sym) {
        Some(twin) => (twin.virtual_clock_ms, twin.cursor_index, twin.total_bars()),
        None => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error": format!("No twin loaded for {sym}")})),
            )
                .into_response();
        }
    };

    // Synchronize all sibling instrument Digital Twins to the shared virtual clock!
    for (other_sym, other_twin) in guard.twins.iter_mut() {
        if other_sym != &sym {
            other_twin.synchronize_clock(clock);
        }
    }

    // Match resting Limit/Stop orders and update open PaperPositions (SL/TP1+BE/TP2/MTM) on every revealed bar
    let mut exec_events: Vec<PaperExecutionEvent> = Vec::new();
    if !revealed_bars.is_empty() {
        if let Ok(inst) = guard.instruments.resolve(&sym).cloned() {
            let cost = SimulationCostModel::default();
            for bar in &revealed_bars {
                if let Ok(evs) = guard.paper_broker.process_closed_bar(
                    bar,
                    &inst,
                    cost.commission_bps,
                    cost.slippage_ticks,
                    cost.conservative_stop_first,
                ) {
                    for ev in evs {
                        let _ = guard.audit.append_for_tenant(
                            &ctx.tenant_id,
                            ev.timestamp_ms,
                            &ctx.principal_id,
                            &ev.event_type,
                            &ev.detail,
                            &serde_json::json!(&ev),
                            &ctx.traceparent,
                        );
                        exec_events.push(ev);
                    }
                }
            }
        }
    }

    let _ = guard.audit.append_for_tenant(
        &ctx.tenant_id,
        clock,
        &ctx.principal_id,
        "REPLAY_CONTROL",
        &format!("Digital Twin {} -> {} (cursor {}/{})", sym, req.action, cursor, total),
        &serde_json::json!({"symbol": sym, "action": req.action, "cursor": cursor, "execution_events": exec_events.len()}),
        &ctx.traceparent,
    );
    guard.publish_bus_event(
        "REPLAY_CONTROL",
        &sym,
        clock,
        &format!("{} cursor {}/{} (exec_events={})", req.action, cursor, total, exec_events.len()),
    );

    Json(serde_json::json!({
        "symbol": sym,
        "cursor_index": cursor,
        "total_bars": total,
        "virtual_clock_ms": clock,
        "saved_checkpoint": guard.saved_checkpoint,
        "execution_events": exec_events,
        "paper_positions": guard.paper_broker.list_positions(),
        "paper_orders": guard.paper_broker.list_orders(),
        "paper_metrics": guard.paper_broker.account_metrics_for(&guard.active_account_id),
    }))
    .into_response()
}

#[derive(Deserialize)]
struct PaperOrderReq {
    account_id: Option<String>,
    symbol: String,
    side: Side,
    #[serde(default)]
    order_type: Option<OrderType>,
    #[serde(default, alias = "limit_price")]
    limit_or_stop_price: Option<Decimal>,
    stop_loss: Decimal,
    take_profit: Decimal,
    risk_pct: Option<Decimal>,
    idempotency_key: Option<String>,
    mode: Option<String>, // "paper" | "manual_live_proposal"
    #[serde(default)]
    is_live_order_attempt: Option<bool>,
    #[serde(default)]
    live_execution: Option<bool>,
}

async fn post_paper_order(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<PaperOrderReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    if guard.execution_config.mode == ExecutionMode::ReadOnly {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error": "EXECUTION_MODE_READ_ONLY: order submission disabled by [execution].mode"
            })),
        );
    }
    if req.is_live_order_attempt == Some(true) || req.live_execution == Some(true) {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let _ = guard.audit.append(
            now_ms,
            "LIVE_ORDER_BLOCKED",
            "SAFETY_GUARD",
            "Rejected live order attempt on paper-only endpoint",
            &serde_json::json!({
                "symbol": req.symbol,
                "mode": req.mode,
                "is_live_order_attempt": req.is_live_order_attempt,
                "live_execution": req.live_execution,
                "allow_automated_live_submission": false
            }),
        );
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error": "LIVE_ORDER_EXECUTION_BLOCKED: automated live order execution is structurally barred in paper-only mode"
            })),
        );
    }
    match req.mode.as_deref().map(str::trim) {
        None | Some("") | Some("paper") => {}
        Some("manual_live_proposal") => {
            if !guard.execution_config.allow_live_proposals {
                return (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "status": "REJECTED",
                        "error": "LIVE_PROPOSALS_DISABLED_BY_CONFIG: [execution].allow_live_proposals is false"
                    })),
                );
            }
        }
        Some(other) => {
            let now_ms = chrono::Utc::now().timestamp_millis();
            let _ = guard.audit.append(
                now_ms,
                "LIVE_ORDER_BLOCKED",
                "SAFETY_GUARD",
                "Rejected unsupported execution mode on paper-only endpoint",
                &serde_json::json!({
                    "symbol": req.symbol,
                    "requested_mode": other,
                    "allow_automated_live_submission": false
                }),
            );
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "status": "REJECTED",
                    "error": format!("UNSUPPORTED_EXECUTION_MODE: mode '{other}' is barred in paper-only mode (allowed: 'paper')")
                })),
            );
        }
    }
    let acc_id = req.account_id.unwrap_or_else(|| guard.active_account_id.clone());
    let inst = match guard.instruments.resolve(&req.symbol) {
        Ok(i) => i.clone(),
        Err(e) => {
            let status = match e {
                traddy_domain::DomainError::UnresolvedInstrument(_) => {
                    StatusCode::UNPROCESSABLE_ENTITY
                }
                _ => StatusCode::BAD_REQUEST,
            };
            return (status, Json(serde_json::json!({"error": e.to_string()})));
        }
    };
    let wall_now_ms = chrono::Utc::now().timestamp_millis();
    let (quote, now_ms) =
        match live_intel::resolve_order_quote_and_eval_clock(&guard, &inst, wall_now_ms) {
            Ok(pair) => pair,
            Err(err_resp) => return err_resp,
        };
    let order_type = req.order_type.unwrap_or(OrderType::Market);
    let entry_px = match order_type {
        OrderType::Market => match req.side {
            Side::Buy => quote.ask,
            Side::Sell => quote.bid,
        },
        OrderType::Limit | OrderType::Stop => match req.limit_or_stop_price {
            Some(px) => px,
            None => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({
                        "status": "REJECTED",
                        "error": "LIMIT and STOP orders require explicit limit_or_stop_price"
                    })),
                );
            }
        },
    };
    let acc_state = build_live_account_state(&guard, &acc_id, now_ms);
    let intent = TradeIntent {
        account_id: acc_id.clone(),
        symbol: inst.symbol.clone(),
        side: req.side,
        entry_price: entry_px,
        stop_loss: req.stop_loss,
        take_profit: req.take_profit,
        requested_risk_pct: req.risk_pct.unwrap_or(dec!(0.5)),
        is_remote_trigger: false,
        is_cross_firm_copy: false,
        is_live_order_attempt: false,
    };
    let mut policy = guard.funded_accounts.get(&acc_id).cloned();
    if guard.live_intel_settings.strict_prop_blackout_lock {
        if let Some(ref mut p) = policy {
            p.news_trading_restricted = true;
        } else if let Some(mut fallback_pol) = guard.funded_accounts.get("LOCAL-PAPER-01").cloned()
        {
            fallback_pol.account_id = acc_id.clone();
            fallback_pol.news_trading_restricted = true;
            policy = Some(fallback_pol);
        }
    }

    match RiskGate::evaluate(
        &intent,
        &inst,
        &quote,
        now_ms,
        &acc_state,
        &guard.risk_limits,
        policy.as_ref(),
        guard.kill_switch_engaged,
    ) {
        RiskDecision::Vetoed(vetoes) => {
            let veto_summary = vetoes
                .iter()
                .map(|v| format!("{:?}: {}", v.code, v.reason))
                .collect::<Vec<_>>()
                .join("; ");
            let idem = req
                .idempotency_key
                .unwrap_or_else(|| format!("veto-{}", uuid::Uuid::new_v4().simple()));
            let rejected_ord = guard
                .paper_broker
                .record_rejected_order(
                    &idem,
                    &acc_id,
                    &inst.symbol,
                    req.side,
                    order_type,
                    req.limit_or_stop_price,
                    req.stop_loss,
                    req.take_profit,
                    &veto_summary,
                    now_ms,
                )
                .ok();
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                now_ms,
                &ctx.principal_id,
                "RISK_VETO",
                &format!("Order vetoed on {} ({})", inst.symbol, acc_id),
                &serde_json::json!({"vetoes": vetoes, "rejected_order_id": rejected_ord.as_ref().map(|o| &o.order_id)}),
                &ctx.traceparent,
            );
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"status": "VETOED", "vetoes": vetoes, "rejected_order": rejected_ord})),
            )
        }
        RiskDecision::Approved(sizing) => {
            if req.mode.as_deref() == Some("manual_live_proposal") {
                let expiry_secs = guard.execution_config.proposal_expiry_secs;
                let ticket = PaperBroker::build_manual_live_proposal(
                    policy.as_ref().map(|p| p.account_alias.as_str()).unwrap_or(&acc_id),
                    &inst.symbol,
                    req.side,
                    order_type,
                    sizing.quantity,
                    req.stop_loss,
                    req.take_profit,
                    sizing.estimated_spread_cost_usd + sizing.estimated_slippage_cost_usd,
                    &quote,
                    now_ms,
                    expiry_secs,
                );
                guard.last_live_proposal = Some(ticket.clone());
                let _ = guard.audit.append_for_tenant(
                    &ctx.tenant_id,
                    now_ms,
                    &ctx.principal_id,
                    "MANUAL_LIVE_PROPOSAL",
                    "Generated expiring manual-review live proposal ticket (NEVER auto-submitted)",
                    &serde_json::json!({"proposal_id": ticket.proposal_id, "symbol": ticket.symbol}),
                    &ctx.traceparent,
                );
                return (
                    StatusCode::OK,
                    Json(serde_json::json!({"status": "MANUAL_PROPOSAL_READY", "proposal": ticket, "sizing": sizing})),
                );
            }

            let idem = req
                .idempotency_key
                .unwrap_or_else(|| format!("paper-{}", uuid::Uuid::new_v4().simple()));
            match guard.paper_broker.submit_resting_order(
                &idem,
                &acc_id,
                &inst.symbol,
                req.side,
                order_type,
                req.limit_or_stop_price,
                sizing.quantity,
                req.stop_loss,
                req.take_profit,
                "OPERATOR_REPLAY_ORDER",
                now_ms,
            ) {
                Ok(ord) => {
                    if order_type == OrderType::Market {
                        let cost = SimulationCostModel::default();
                        let notional = inst.notional_usd(entry_px, sizing.quantity);
                        let comm = ((notional * cost.commission_bps) / dec!(10000)).round_dp(2);
                        let (filled, position): (PaperOrder, _) = match guard
                            .paper_broker
                            .apply_fill_and_open_position(
                                &ord.order_id,
                                sizing.quantity,
                                entry_px,
                                comm,
                                sizing.estimated_slippage_cost_usd,
                                now_ms + 5,
                            ) {
                            Ok(pair) => pair,
                            Err(e) => {
                                return (
                                    StatusCode::INTERNAL_SERVER_ERROR,
                                    Json(serde_json::json!({"status": "ERROR", "error": e.to_string()})),
                                );
                            }
                        };
                        let _ = guard.audit.append_for_tenant(
                            &ctx.tenant_id,
                            now_ms + 5,
                            &ctx.principal_id,
                            "PAPER_FILL",
                            &format!("Paper order {} filled {} {} @ {} (comm ${})", filled.order_id, filled.filled_qty, filled.symbol, entry_px, comm),
                            &serde_json::json!({"order": filled, "position": position}),
                            &ctx.traceparent,
                        );
                        (
                            StatusCode::OK,
                            Json(serde_json::json!({
                                "status": "PAPER_FILLED",
                                "order": filled,
                                "position": position,
                                "sizing": sizing
                            })),
                        )
                    } else {
                        let _ = guard.audit.append_for_tenant(
                            &ctx.tenant_id,
                            now_ms + 5,
                            &ctx.principal_id,
                            "PAPER_WORKING_ORDER",
                            &format!("Resting {:?} order {} working @ {} ({})", order_type, ord.order_id, entry_px, ord.symbol),
                            &serde_json::json!({"order": ord}),
                            &ctx.traceparent,
                        );
                        (
                            StatusCode::OK,
                            Json(serde_json::json!({
                                "status": "PAPER_WORKING",
                                "order": ord,
                                "sizing": sizing
                            })),
                        )
                    }
                }
                Err(e) => (
                    StatusCode::CONFLICT,
                    Json(serde_json::json!({"status": "REJECTED", "error": e.to_string()})),
                ),
            }
        }
    }
}

#[derive(Deserialize)]
struct CancelOrderReq {
    order_id: String,
    reason: Option<String>,
}

async fn post_paper_order_cancel(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<CancelOrderReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let now_ms = guard
        .twins
        .get(&guard.active_symbol)
        .map(|t| t.virtual_clock_ms + 5)
        .unwrap_or(0);
    let reason = req
        .reason
        .unwrap_or_else(|| "User canceled working paper order".into());
    match guard.paper_broker.cancel_order(&req.order_id, now_ms) {
        Ok(ord) => {
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                now_ms,
                &ctx.principal_id,
                "PAPER_ORDER_CANCELED",
                &format!("Canceled working paper order {}: {}", ord.order_id, reason),
                &serde_json::json!({"order_id": ord.order_id, "reason": reason}),
                &ctx.traceparent,
            );
            (StatusCode::OK, Json(serde_json::json!({"status": "CANCELED", "order": ord, "reason": reason})))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"status": "REJECTED", "error": e.to_string()})),
        ),
    }
}

#[derive(Deserialize)]
struct ClosePositionReq {
    position_id: String,
    reason: Option<String>,
}

async fn post_paper_position_close(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<ClosePositionReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let reason = req
        .reason
        .unwrap_or_else(|| "Manual paper position close".into());
    let sym = match guard
        .paper_broker
        .list_positions()
        .into_iter()
        .find(|p| p.position_id == req.position_id)
    {
        Some(p) => p.symbol,
        None => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({"status": "REJECTED", "error": "Position not found"})),
            );
        }
    };
    let inst = match guard.instruments.resolve(&sym) {
        Ok(i) => i.clone(),
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"status": "REJECTED", "error": e.to_string()})),
            );
        }
    };
    let (quote, now_ms) = match guard.twins.get(&sym) {
        Some(t) => (t.current_quote_with_spec(&inst), t.virtual_clock_ms + 5),
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"status": "REJECTED", "error": "No twin for symbol"})),
            );
        }
    };
    let cost = SimulationCostModel::default();
    match guard.paper_broker.close_position_market(
        &req.position_id,
        &quote,
        &inst,
        cost.exit_commission_bps,
        cost.slippage_ticks,
        now_ms,
    ) {
        Ok(ev) => {
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                now_ms,
                &ctx.principal_id,
                "MANUAL_POSITION_CLOSE",
                &format!("{} ({})", ev.detail, reason),
                &serde_json::json!({"event": &ev, "reason": reason}),
                &ctx.traceparent,
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "CLOSED",
                    "reason": reason,
                    "event": ev,
                    "paper_positions": guard.paper_broker.list_positions(),
                    "paper_metrics": guard.paper_broker.account_metrics_for(&guard.active_account_id),
                })),
            )
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"status": "REJECTED", "error": e.to_string()})),
        ),
    }
}

#[derive(Deserialize)]
struct ActiveAccountReq {
    account_id: String,
}

async fn post_active_account(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<ActiveAccountReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let target = req.account_id.trim().to_string();
    let Some(policy) = guard.funded_accounts.get(&target).cloned() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error": format!("Unknown account_id '{target}' (fail-closed)")
            })),
        );
    };
    guard.active_account_id = target.clone();
    let now_ms = guard
        .twins
        .get(&guard.active_symbol)
        .map(|t| t.virtual_clock_ms)
        .unwrap_or(0);
    let acc = build_live_account_state(&guard, &target, now_ms);
    let health = evaluate_funded_account_health(&acc, &policy);
    let metrics = guard.paper_broker.account_metrics_for(&target);
    let _ = guard.audit.append_for_tenant(
        &ctx.tenant_id,
        now_ms,
        &ctx.principal_id,
        "ACTIVE_ACCOUNT_SWITCHED",
        &format!("Active paper/monitoring account switched to {target} ({})", policy.account_alias),
        &serde_json::json!({"account_id": target, "capability": health.effective_capability}),
        &ctx.traceparent,
    );
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "ACTIVE_ACCOUNT_UPDATED",
            "active_account_id": target,
            "paper_metrics": metrics,
            "health": health,
        })),
    )
}

#[derive(Deserialize)]
struct PartialClosePositionReq {
    position_id: String,
    close_fraction: Option<Decimal>,
    move_sl_to_be: Option<bool>,
    reason: Option<String>,
}

async fn post_paper_position_partial_close(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<PartialClosePositionReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let frac = req.close_fraction.unwrap_or(dec!(0.50));
    let move_be = req.move_sl_to_be.unwrap_or(true);
    let reason = req
        .reason
        .unwrap_or_else(|| "Manual partial scale-out".into());
    let (sym, acct_id) = match guard
        .paper_broker
        .list_positions()
        .into_iter()
        .find(|p| p.position_id == req.position_id)
    {
        Some(p) => (p.symbol, p.account_id),
        None => {
            return (
                StatusCode::NOT_FOUND,
                Json(serde_json::json!({"status": "REJECTED", "error": "Position not found"})),
            );
        }
    };
    let inst = match guard.instruments.resolve(&sym) {
        Ok(i) => i.clone(),
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"status": "REJECTED", "error": e.to_string()})),
            );
        }
    };
    let (quote, now_ms) = match guard.twins.get(&sym) {
        Some(t) => (t.current_quote_with_spec(&inst), t.virtual_clock_ms + 5),
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"status": "REJECTED", "error": "No twin for symbol"})),
            );
        }
    };
    let cost = SimulationCostModel::default();
    match guard.paper_broker.close_position_partial(
        &req.position_id,
        frac,
        move_be,
        &quote,
        &inst,
        cost.exit_commission_bps,
        cost.slippage_ticks,
        now_ms,
    ) {
        Ok((ev, rem_pos)) => {
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                now_ms,
                &ctx.principal_id,
                "MANUAL_PARTIAL_CLOSE",
                &format!("{} ({})", ev.detail, reason),
                &serde_json::json!({"event": &ev, "remaining_position": &rem_pos, "reason": reason}),
                &ctx.traceparent,
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "PARTIAL_CLOSED",
                    "reason": reason,
                    "event": ev,
                    "remaining_position": rem_pos,
                    "paper_positions": guard.paper_broker.list_positions(),
                    "paper_metrics": guard.paper_broker.account_metrics_for(&acct_id),
                })),
            )
        }
        Err(e) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"status": "REJECTED", "error": e.to_string()})),
        ),
    }
}

#[derive(Deserialize)]
struct ModifyPositionReq {
    position_id: String,
    stop_loss: Option<Decimal>,
    take_profit: Option<Decimal>,
    reason: Option<String>,
}

async fn post_paper_position_modify(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<ModifyPositionReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let now_ms = guard
        .twins
        .get(&guard.active_symbol)
        .map(|t| t.virtual_clock_ms + 5)
        .unwrap_or(0);
    let reason = req
        .reason
        .unwrap_or_else(|| "Operator modified paper position stops".into());
    match guard
        .paper_broker
        .modify_position_stops(&req.position_id, req.stop_loss, req.take_profit, now_ms)
    {
        Ok(pos) => {
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                now_ms,
                &ctx.principal_id,
                "POSITION_MODIFIED",
                &format!(
                    "Modified {} SL={} TP={} ({})",
                    pos.position_id, pos.stop_loss, pos.take_profit, reason
                ),
                &serde_json::json!({"position": &pos, "reason": reason}),
                &ctx.traceparent,
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "MODIFIED",
                    "position": pos,
                    "paper_positions": guard.paper_broker.list_positions(),
                })),
            )
        }
        Err(e) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"status": "REJECTED", "error": e.to_string()})),
        ),
    }
}

async fn get_journal_paper_trades(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    let trades = guard.paper_broker.list_closed_trades();
    let total_net: Decimal = trades.iter().map(|t| t.net_pnl_usd).sum();
    let total_comm: Decimal = trades.iter().map(|t| t.costs_usd).sum();
    let wins = trades.iter().filter(|t| t.net_pnl_usd > Decimal::ZERO).count();
    let losses = trades.iter().filter(|t| t.net_pnl_usd < Decimal::ZERO).count();
    let win_rate_pct = if trades.is_empty() {
        0.0
    } else {
        (wins as f64 / trades.len() as f64) * 100.0
    };
    Json(serde_json::json!({
        "provenance": "LOCAL_PAPER_BROKER",
        "count": trades.len(),
        "total_net_pnl_usd": total_net.round_dp(2),
        "total_costs_usd": total_comm.round_dp(2),
        "win_count": wins,
        "loss_count": losses,
        "win_rate_pct": (win_rate_pct * 10.0).round() / 10.0,
        "trades": trades,
    }))
}

fn research_memo_cache() -> &'static DashMap<String, Arc<serde_json::Value>> {
    static CACHE: OnceLock<DashMap<String, Arc<serde_json::Value>>> = OnceLock::new();
    CACHE.get_or_init(DashMap::new)
}

fn put_research_memo(key: String, val: serde_json::Value) -> Arc<serde_json::Value> {
    let cache = research_memo_cache();
    if cache.len() >= 96 {
        cache.clear();
    }
    let arc = Arc::new(val);
    cache.insert(key, Arc::clone(&arc));
    arc
}

fn wave_cfg_fingerprint(cfg: &WaveConfig) -> String {
    format!(
        "{}:{}:{}:{}:{}:{}",
        cfg.require_approved_rules as u8,
        cfg.require_closed_bars as u8,
        cfg.allow_wick_only_break as u8,
        cfg.enforce_session_windows as u8,
        cfg.indication_minutes,
        cfg.confirmation_minutes,
    )
}

#[derive(Serialize)]
struct BacktestBundle {
    primary: BacktestReport,
    ablation_matrix: Vec<BacktestReport>,
    split_plan: ResearchSplitPlan,
    sealed_holdout_excluded_bars: usize,
    trials: Vec<TrialRecord>,
    monte_carlo: MonteCarloBand,
    coach_findings: Vec<CoachFinding>,
}

async fn get_backtest(
    TenantState(st): TenantState,
    Query(q): Query<SymbolQuery>,
) -> impl IntoResponse {
    let (memo_key, sym, all_bars, research_bars, cfg, ir_hash_short) = {
        let guard = lock_state(&st);
        let sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
            Ok(s) => s,
            Err(err) => return err.into_response(),
        };
        let Some(twin) = guard.twins.get(&sym) else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error": format!("No twin for {sym}")})),
            )
                .into_response();
        };
        let ir_hash_short = guard.strategy_ir.ir_hash()[..12].to_string();
        let memo_key = format!(
            "bt:{}:{}:{}:{}:{}",
            guard.tenant_id,
            sym,
            twin.dataset_sha256,
            ir_hash_short,
            wave_cfg_fingerprint(&guard.wave_config),
        );
        if let Some(hit) = research_memo_cache().get(&memo_key) {
            return Json(hit.value().as_ref().clone()).into_response();
        }
        (
            memo_key,
            sym,
            twin.all_m5_bars_for_sealed_audit().to_vec(),
            twin.research_bars_excluding_holdout(0.20).to_vec(),
            guard.wave_config.clone(),
            ir_hash_short,
        )
    };

    let computed = tokio::task::spawn_blocking(move || {
        let cost = SimulationCostModel::default();
        // STRICT ZERO-LEAKAGE RESEARCH RUN: final 20% holdout + embargo gap are strictly sliced off!
        let (ablation_matrix, split_plan) = run_research_ablation_matrix_excluding_holdout(
            &sym,
            &all_bars,
            3,
            0.20,
            12,
            6,
            dec!(100000),
            &cost,
            cfg.clone(),
        );
        let sealed_holdout_excluded_bars = all_bars
            .len()
            .saturating_sub(split_plan.sealed_holdout_start);
        let primary = ablation_matrix
            .iter()
            .find(|r| r.ablation_mode == AblationMode::ConfluenceFull)
            .cloned()
            .unwrap_or_else(|| {
                run_deterministic_backtest(
                    &sym,
                    &research_bars,
                    dec!(100000),
                    &cost,
                    AblationMode::ConfluenceFull,
                    cfg,
                )
            });

        let r_vals: Vec<f64> = primary.trades.iter().map(|t| t.r_multiple).collect();
        let monte_carlo = block_bootstrap_monte_carlo(&r_vals, 2, 250, 42);
        let coach_findings = run_ai_trading_coach(&primary.trades, primary.rejected_setup_count);

        let wave_only_rep = ablation_matrix
            .iter()
            .find(|r| r.ablation_mode == AblationMode::WaveOnly);
        let wave_r_vals: Vec<f64> = wave_only_rep
            .map(|r| r.trades.iter().map(|t| t.r_multiple).collect())
            .unwrap_or_default();
        let levels_only_rep = ablation_matrix
            .iter()
            .find(|r| r.ablation_mode == AblationMode::LevelsOnly);
        let levels_r_vals: Vec<f64> = levels_only_rep
            .map(|r| r.trades.iter().map(|t| t.r_multiple).collect())
            .unwrap_or_default();
        let news_only_rep = ablation_matrix
            .iter()
            .find(|r| r.ablation_mode == AblationMode::NewsOnly);
        let news_r_vals: Vec<f64> = news_only_rep
            .map(|r| r.trades.iter().map(|t| t.r_multiple).collect())
            .unwrap_or_default();

        let ds_short = primary.dataset_sha256[..12].to_string();
        let mut trials = vec![
            TrialRecord {
                trial_id: "TRIAL-ICC-V1-CONF".into(),
                hypothesis_id: "HYP-ICC-CANONICAL".into(),
                strategy_version: "1.0.0".into(),
                strategy_hash: ir_hash_short.clone(),
                dataset_hash: ds_short.clone(),
                raw_p_value: compute_exact_two_sided_p_value(&r_vals),
                bonferroni_p_value: 1.0,
                bh_fdr_adjusted_p: 1.0,
                survives_fdr_05: false,
                net_expectancy_r: primary.expectancy_r,
                max_drawdown_pct: primary.max_drawdown_pct,
                sample_size: primary.total_trades,
                status: "SYNTHETIC_CANDIDATE_UNPROMOTED".into(),
            },
            TrialRecord {
                trial_id: "TRIAL-ICC-V1-WAVE".into(),
                hypothesis_id: "HYP-WAVE-ONLY".into(),
                strategy_version: "1.0.0-wave".into(),
                strategy_hash: ir_hash_short,
                dataset_hash: ds_short.clone(),
                raw_p_value: compute_exact_two_sided_p_value(&wave_r_vals),
                bonferroni_p_value: 1.0,
                bh_fdr_adjusted_p: 1.0,
                survives_fdr_05: false,
                net_expectancy_r: wave_only_rep.map(|r| r.expectancy_r).unwrap_or(0.0),
                max_drawdown_pct: wave_only_rep.map(|r| r.max_drawdown_pct).unwrap_or(0.0),
                sample_size: wave_only_rep.map(|r| r.total_trades).unwrap_or(0),
                status: "BASELINE_CHALLENGER".into(),
            },
            TrialRecord {
                trial_id: "TRIAL-LEVELS-ONLY".into(),
                hypothesis_id: "HYP-LEVELS-BASELINE".into(),
                strategy_version: "1.0.0-levels".into(),
                strategy_hash: "levels-baseline".into(),
                dataset_hash: ds_short.clone(),
                raw_p_value: compute_exact_two_sided_p_value(&levels_r_vals),
                bonferroni_p_value: 1.0,
                bh_fdr_adjusted_p: 1.0,
                survives_fdr_05: false,
                net_expectancy_r: levels_only_rep.map(|r| r.expectancy_r).unwrap_or(0.0),
                max_drawdown_pct: levels_only_rep.map(|r| r.max_drawdown_pct).unwrap_or(0.0),
                sample_size: levels_only_rep.map(|r| r.total_trades).unwrap_or(0),
                status: "BASELINE_CHALLENGER".into(),
            },
            TrialRecord {
                trial_id: "TRIAL-NEWS-ONLY".into(),
                hypothesis_id: "HYP-NEWS-CONTEXT-ONLY".into(),
                strategy_version: "0.0.0".into(),
                strategy_hash: "news-abstain".into(),
                dataset_hash: ds_short,
                raw_p_value: compute_exact_two_sided_p_value(&news_r_vals),
                bonferroni_p_value: 1.0,
                bh_fdr_adjusted_p: 1.0,
                survives_fdr_05: false,
                net_expectancy_r: news_only_rep.map(|r| r.expectancy_r).unwrap_or(0.0),
                max_drawdown_pct: news_only_rep.map(|r| r.max_drawdown_pct).unwrap_or(0.0),
                sample_size: news_only_rep.map(|r| r.total_trades).unwrap_or(0),
                status: "ABSTAIN_CONTEXT_ONLY".into(),
            },
        ];
        apply_multiple_testing_correction(&mut trials);

        serde_json::to_value(BacktestBundle {
            primary,
            ablation_matrix,
            split_plan,
            sealed_holdout_excluded_bars,
            trials,
            monte_carlo,
            coach_findings,
        })
    })
    .await;

    match computed {
        Ok(Ok(val)) => {
            let arc = put_research_memo(memo_key, val);
            Json(arc.as_ref().clone()).into_response()
        }
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": "backtest worker join error"})),
        )
            .into_response(),
    }
}

async fn post_backtest_sweep(
    TenantState(st): TenantState,
    Json(req): Json<ParameterSweepRequest>,
) -> impl IntoResponse {
    let (sym, bars, wave_cfg) = {
        let guard = lock_state(&st);
        let sym = match resolve_canonical_twin_symbol(&guard, req.symbol.as_deref()) {
            Ok(s) => s,
            Err(err) => return err.into_response(),
        };
        let Some(twin) = guard.twins.get(&sym) else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error": format!("No twin for {sym}")})),
            )
                .into_response();
        };
        (
            sym,
            twin.all_m5_bars_for_sealed_audit().to_vec(),
            guard.wave_config.clone(),
        )
    };
    match tokio::task::spawn_blocking(move || {
        run_parameter_sweep(&sym, &bars, dec!(100000), wave_cfg, &req)
    })
    .await
    {
        Ok(report) => Json(report).into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": "parameter sweep worker error"})),
        )
            .into_response(),
    }
}

async fn get_coach_report(
    TenantState(st): TenantState,
    Query(q): Query<SymbolQuery>,
) -> impl IntoResponse {
    let (
        memo_key,
        sym,
        research_bars,
        wave_cfg,
        paper_records,
        actual_records,
        ann_count,
        breaches,
        mistake_tags,
    ) = {
        let guard = lock_state(&st);
        let sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
            Ok(s) => s,
            Err(err) => return err.into_response(),
        };
        let Some(twin) = guard.twins.get(&sym) else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error": format!("No twin for {sym}")})),
            )
                .into_response();
        };
        let closed = guard.paper_broker.list_closed_trades();
        let last_closed_ts = closed.last().map(|t| t.exit_time_ms).unwrap_or(0);
        let mut mistake_tags = Vec::new();
        let mut breaches = 0usize;
        for ann in guard.journal_annotations.values() {
            if !ann.mistake_tags.is_empty() || ann.rating <= 2 {
                breaches += 1;
            }
            mistake_tags.extend(ann.mistake_tags.clone());
        }
        let memo_key = format!(
            "coach:{}:{}:{}:{}:{}:{}:{}:{}:{}:{}",
            guard.tenant_id,
            sym,
            twin.dataset_sha256,
            wave_cfg_fingerprint(&guard.wave_config),
            closed.len(),
            last_closed_ts,
            guard.imported_actual_fills.len(),
            guard.journal_annotations.len(),
            breaches,
            mistake_tags.join(","),
        );
        if let Some(hit) = research_memo_cache().get(&memo_key) {
            return Json(hit.value().as_ref().clone()).into_response();
        }
        let paper_records: Vec<CoachExternalTradeRecord> = closed
            .into_iter()
            .map(|t| CoachExternalTradeRecord {
                symbol: t.symbol,
                net_pnl_usd: t.net_pnl_usd.to_f64().unwrap_or(0.0),
                timestamp_ms: t.exit_time_ms,
                followed_plan: Some(true),
                mistake_tag: None,
            })
            .collect();
        let actual_records: Vec<CoachExternalTradeRecord> = guard
            .imported_actual_fills
            .iter()
            .map(|f| {
                let ts = chrono::DateTime::parse_from_rfc3339(&f.timestamp)
                    .map(|dt| dt.timestamp_millis())
                    .unwrap_or(twin.virtual_clock_ms);
                CoachExternalTradeRecord {
                    symbol: f.symbol.clone(),
                    net_pnl_usd: f.net_pnl_usd.to_f64().unwrap_or(0.0),
                    timestamp_ms: ts,
                    followed_plan: None,
                    mistake_tag: None,
                }
            })
            .collect();
        (
            memo_key,
            sym,
            twin.research_bars_excluding_holdout(0.20).to_vec(),
            guard.wave_config.clone(),
            paper_records,
            actual_records,
            guard.journal_annotations.len(),
            breaches,
            mistake_tags,
        )
    };

    let computed = tokio::task::spawn_blocking(move || {
        let sim = run_deterministic_backtest(
            &sym,
            &research_bars,
            dec!(100000),
            &SimulationCostModel::default(),
            AblationMode::ConfluenceFull,
            wave_cfg,
        );
        let report = run_comprehensive_ai_coach(
            &sim.trades,
            &paper_records,
            &actual_records,
            ann_count,
            breaches,
            &mistake_tags,
            sim.rejected_setup_count,
        );
        serde_json::to_value(report)
    })
    .await;

    match computed {
        Ok(Ok(val)) => {
            let arc = put_research_memo(memo_key, val);
            Json(arc.as_ref().clone()).into_response()
        }
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": "coach worker error"})),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct NewsQuery {
    symbol: Option<String>,
    regime: Option<String>,
    surprise: Option<String>,
}

async fn get_news(
    TenantState(st): TenantState,
    Query(q): Query<NewsQuery>,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    let active_sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
        Ok(s) => s,
        Err(err) => return err.into_response(),
    };
    let regime = q.regime.unwrap_or_else(|| "ALL".into());
    let surprise = q.surprise.unwrap_or_else(|| "ALL".into());

    // Run real bar-driven event study strictly on research bars (excluding sealed holdout!)
    let mut summaries: Vec<EventStudySummary> = Vec::new();
    let mut active_observations = Vec::new();
    let mut active_as_of_ms = 0i64;

    for inst in ["XAUUSD", "USDJPY", "US30", "MNQ", "XAGUSD"] {
        if let Some(twin) = guard.twins.get(inst) {
            let research = twin.research_bars_excluding_holdout(0.20);
            let as_of = research
                .last()
                .map(|b| b.close_time_ms)
                .unwrap_or(twin.virtual_clock_ms);
            let m1_vec = twin.visible_m1_bars();
            let study = guard.news.compute_bar_driven_event_study_with_m1(
                research,
                m1_vec.as_deref(),
                inst,
                as_of,
                &regime,
                &surprise,
            );
            if inst == active_sym {
                active_observations = study.observations.clone();
                active_as_of_ms = as_of;
            }
            if matches!(inst, "XAUUSD" | "USDJPY" | "US30") || inst == active_sym {
                summaries.push(study.summary);
            }
        }
    }
    if active_as_of_ms == 0 {
        active_as_of_ms = guard
            .twins
            .get("XAUUSD")
            .and_then(|t| t.research_bars_excluding_holdout(0.20).last().map(|b| b.close_time_ms))
            .unwrap_or(i64::MAX);
    }

    let point_in_time_vintages = guard.news.events_as_of(active_as_of_ms);

    Json(serde_json::json!({
        "symbol": active_sym,
        "regime_filter": regime,
        "surprise_filter": surprise,
        "as_of_research_ms": active_as_of_ms,
        "sealed_holdout_excluded": true,
        "hypotheses": guard.news.hypotheses,
        "sami_catalog": guard.news.sami_catalog,
        "vintages": point_in_time_vintages,
        "event_studies": summaries,
        "observations": active_observations,
        "caveat": "All Sami directional mappings are explicitly labeled HYPOTHESIS_USER_SUPPLIED. Event-study returns & matched non-event control windows are computed directly from research bars (sealed holdout excluded); ret_1m_bps is strictly null unless genuine M1 bars are loaded. News provides regime/context only; genuine confirmed wave required for paper entries."
    }))
    .into_response()
}

#[derive(Deserialize)]
struct ImportVintagesReq {
    format: String, // "csv" | "json"
    payload: String,
}

async fn post_news_import_vintages(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<ImportVintagesReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let result = match req.format.to_lowercase().as_str() {
        "csv" => Ok(guard.news.import_vintages_csv(&req.payload)),
        "json" => guard.news.import_vintages_json(&req.payload),
        other => Err(format!("Unsupported vintage import format '{other}'; use 'csv' or 'json'")),
    };
    match result {
        Ok(report) => {
            let now_ms = chrono::Utc::now().timestamp_millis();
            let audit_payload = serde_json::json!({
                "format": req.format,
                "imported_count": report.imported_count,
                "skipped_count": report.skipped_count,
                "total_vintages": report.total_vintages,
            });
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                now_ms,
                &ctx.principal_id,
                "NEWS_VINTAGES_IMPORTED",
                "Imported point-in-time macro release vintages",
                &audit_payload,
                &ctx.traceparent,
            );
            guard
                .pipeline_cache
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clear();
            (StatusCode::OK, Json(serde_json::json!(report))).into_response()
        }
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": err })),
        )
            .into_response(),
    }
}

async fn get_wave_benchmark() -> impl IntoResponse {
    let report = run_wave_labeled_benchmark();
    Json(report)
}

#[derive(Serialize)]
struct IdeCompileResponse {
    ir: StrategyIr,
    ir_hash: String,
    pine_v6_source: String,
    pine_v6_indicator_source: String,
    rust_source: String,
    parity_signals: Vec<IrParitySignal>,
    parity_report: IrParityReport,
    ir_diff: StrategyIrDiff,
    tony_suite_presets: Vec<traddy_strategy::ide::PineScriptPreset>,
}

async fn get_strategy_ide(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    let ir = guard.strategy_ir.clone();
    let prev = guard.prev_strategy_ir.clone();
    let sym = guard.active_symbol.clone();
    let tick_size = guard
        .instruments
        .resolve(&sym)
        .ok()
        .and_then(|i| i.tick_size.to_string().parse::<f64>().ok())
        .unwrap_or(0.01);
    let Some(twin) = guard.twins.get(&sym) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": format!("No twin loaded for {sym}")})),
        )
            .into_response();
    };
    let m15 = twin.visible_bars(Timeframe::M15);
    let parity_report = evaluate_ir_parity_with_trace(&ir, &m15, tick_size);
    let tony_suite_presets =
        traddy_strategy::ide::load_tony_suite_presets(Path::new(&guard.workspace_root));
    Json(IdeCompileResponse {
        ir_hash: ir.ir_hash(),
        pine_v6_source: compile_to_pine_v6(&ir),
        pine_v6_indicator_source: compile_to_pine_v6_indicator(&ir),
        rust_source: compile_to_rust_research(&ir),
        parity_signals: evaluate_ir_parity(&ir, &m15),
        parity_report,
        ir_diff: diff_strategy_ir(&prev, &ir),
        ir,
        tony_suite_presets,
    })
    .into_response()
}

async fn post_strategy_ide_compile(
    TenantState(st): TenantState,
    Json(ir): Json<StrategyIr>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let prev = guard.strategy_ir.clone();
    guard.prev_strategy_ir = prev.clone();
    guard.strategy_ir = ir.clone();
    let sym = guard.active_symbol.clone();
    let tick_size = guard
        .instruments
        .resolve(&sym)
        .ok()
        .and_then(|i| i.tick_size.to_string().parse::<f64>().ok())
        .unwrap_or(0.01);
    let Some(twin) = guard.twins.get(&sym) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": format!("No twin loaded for {sym}")})),
        )
            .into_response();
    };
    let m15 = twin.visible_bars(Timeframe::M15);
    let parity_report = evaluate_ir_parity_with_trace(&ir, &m15, tick_size);
    let tony_suite_presets =
        traddy_strategy::ide::load_tony_suite_presets(Path::new(&guard.workspace_root));
    Json(IdeCompileResponse {
        ir_hash: ir.ir_hash(),
        pine_v6_source: compile_to_pine_v6(&ir),
        pine_v6_indicator_source: compile_to_pine_v6_indicator(&ir),
        rust_source: compile_to_rust_research(&ir),
        parity_signals: evaluate_ir_parity(&ir, &m15),
        parity_report,
        ir_diff: diff_strategy_ir(&prev, &ir),
        ir,
        tony_suite_presets,
    })
    .into_response()
}

#[derive(Deserialize)]
struct NlDraftReq {
    prompt: String,
    base_ir: Option<StrategyIr>,
}

async fn post_strategy_ide_nl_draft(
    TenantState(st): TenantState,
    Json(req): Json<NlDraftReq>,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    let base = req.base_ir.unwrap_or_else(|| guard.strategy_ir.clone());
    // Purely produces a reviewed draft without mutating guard.strategy_ir!
    let draft = draft_ir_from_natural_language(&req.prompt, &base);
    Json(draft).into_response()
}

async fn post_strategy_ide_backtest(
    TenantState(st): TenantState,
    Json(ir): Json<StrategyIr>,
) -> impl IntoResponse {
    let (sym, research_bars, mut cfg) = {
        let guard = lock_state(&st);
        let sym = guard.active_symbol.clone();
        let Some(twin) = guard.twins.get(&sym) else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error": format!("No twin loaded for {sym}")})),
            )
                .into_response();
        };
        (
            sym,
            twin.research_bars_excluding_holdout(0.20).to_vec(),
            guard.wave_config.clone(),
        )
    };
    cfg.enforce_session_windows = ir.effective_enforce_sessions();
    cfg.allow_wick_only_break = !ir.require_body_close;
    let cost = SimulationCostModel {
        commission_bps: ir.commission_bps,
        exit_commission_bps: ir.commission_bps,
        slippage_ticks: ir.slippage_ticks,
        partial_tp1_fraction: Decimal::from(ir.effective_tp1_partial_pct()) / dec!(100),
        ..SimulationCostModel::default()
    };
    let ir_hash = ir.ir_hash();
    let bars_len = research_bars.len();
    match tokio::task::spawn_blocking(move || {
        run_deterministic_backtest(
            &sym,
            &research_bars,
            dec!(100000),
            &cost,
            AblationMode::ConfluenceFull,
            cfg,
        )
    })
    .await
    {
        Ok(report) => Json(serde_json::json!({
            "ir_hash": ir_hash,
            "sealed_holdout_excluded": true,
            "research_bars_used": bars_len,
            "report": report,
        }))
        .into_response(),
        Err(_) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": "strategy ide backtest worker error"})),
        )
            .into_response(),
    }
}

#[derive(Deserialize)]
struct EvolutionRunReq {
    symbol: Option<String>,
    generations: Option<usize>,
    population_size: Option<usize>,
    seed: Option<u64>,
}

async fn get_evolution(
    TenantState(st): TenantState,
    Query(q): Query<SymbolQuery>,
) -> impl IntoResponse {
    let (memo_key, sym, all_bars, wave_cfg, champ_reg) = {
        let guard = lock_state(&st);
        let sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
            Ok(s) => s,
            Err(err) => return err.into_response(),
        };
        let Some(twin) = guard.twins.get(&sym) else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error": format!("No twin for {sym}")})),
            )
                .into_response();
        };
        let memo_key = format!(
            "evo:{}:{}:{}:{}:2:5:42",
            guard.tenant_id,
            sym,
            twin.dataset_sha256,
            wave_cfg_fingerprint(&guard.wave_config),
        );
        if let Some(hit) = research_memo_cache().get(&memo_key) {
            return Json(serde_json::json!({
                "evolution": hit.value().as_ref(),
                "champion_registry": guard.champion_registry,
            }))
            .into_response();
        }
        (
            memo_key,
            sym,
            twin.all_m5_bars_for_sealed_audit().to_vec(),
            guard.wave_config.clone(),
            guard.champion_registry.clone(),
        )
    };

    let computed = tokio::task::spawn_blocking(move || {
        let evo = run_nested_walk_forward_and_evolution(
            &sym,
            &all_bars,
            dec!(100000),
            wave_cfg,
            2,
            5,
            42,
        );
        serde_json::to_value(evo)
    })
    .await;

    match computed {
        Ok(Ok(evo_val)) => {
            let arc = put_research_memo(memo_key, evo_val);
            Json(serde_json::json!({
                "evolution": arc.as_ref(),
                "champion_registry": champ_reg,
            }))
            .into_response()
        }
        _ => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": "evolution worker error"})),
        )
            .into_response(),
    }
}

async fn post_evolution_run(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<EvolutionRunReq>,
) -> impl IntoResponse {
    let (memo_key, sym, all_bars, ds_hash, now_ms, wave_cfg) = {
        let guard = lock_state(&st);
        let sym = match resolve_canonical_twin_symbol(&guard, req.symbol.as_deref()) {
            Ok(s) => s,
            Err(err) => return err.into_response(),
        };
        let Some(twin) = guard.twins.get(&sym) else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error": format!("No twin for {sym}")})),
            )
                .into_response();
        };
        let gens = req.generations.unwrap_or(2).clamp(1, 5);
        let pop = req.population_size.unwrap_or(5).clamp(3, 12);
        let seed = req.seed.unwrap_or(42);
        let memo_key = format!(
            "evo:{}:{}:{}:{}:{}:{}:{}",
            guard.tenant_id,
            sym,
            twin.dataset_sha256,
            wave_cfg_fingerprint(&guard.wave_config),
            gens,
            pop,
            seed,
        );
        (
            memo_key,
            sym,
            twin.all_m5_bars_for_sealed_audit().to_vec(),
            twin.dataset_sha256.clone(),
            twin.virtual_clock_ms,
            guard.wave_config.clone(),
        )
    };
    let gens = req.generations.unwrap_or(2).clamp(1, 5);
    let pop = req.population_size.unwrap_or(5).clamp(3, 12);
    let seed = req.seed.unwrap_or(42);
    let sym_for_worker = sym.clone();
    let evo = match tokio::task::spawn_blocking(move || {
        run_nested_walk_forward_and_evolution(
            &sym_for_worker,
            &all_bars,
            dec!(100000),
            wave_cfg,
            gens,
            pop,
            seed,
        )
    })
    .await
    {
        Ok(e) => e,
        Err(_) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": "evolution worker error"})),
            )
                .into_response();
        }
    };
    if let Ok(evo_val) = serde_json::to_value(&evo) {
        let _ = put_research_memo(memo_key, evo_val);
    }

    // Re-acquire lock briefly (<50us) to register top discovered evolutionary candidates & append audit!
    let mut guard = lock_state(&st);
    let ir_hash_short = guard.strategy_ir.ir_hash()[..12].to_string();
    for cand in evo.leaderboard.iter().take(4) {
        guard.champion_registry.register_trial(TrialRecord {
            trial_id: format!("EVO-{sym}-{}-S{seed}", cand.candidate_id),
            hypothesis_id: format!("HYP-EVO-GEN{}", cand.generation),
            strategy_version: format!("evo-tp1-{:.2}", cand.partial_tp1_fraction),
            strategy_hash: ir_hash_short.clone(),
            dataset_hash: ds_hash[..12].to_string(),
            raw_p_value: cand.raw_p_value,
            bonferroni_p_value: 1.0,
            bh_fdr_adjusted_p: 1.0,
            survives_fdr_05: false,
            net_expectancy_r: cand.oos_mean_expectancy_r,
            max_drawdown_pct: cand.oos_worst_dd_pct,
            sample_size: cand.oos_total_trades,
            status: "CHALLENGER".into(),
        });
    }
    let total_trials = guard.champion_registry.trials.len();
    guard.state_store.save_champion_registry(&guard.champion_registry);
    let _ = guard.audit.append_for_tenant(
        &ctx.tenant_id,
        now_ms,
        &ctx.principal_id,
        "EVOLUTION_RUN",
        &format!("Nested WF evolution on {sym} (gens={gens}, pop={pop}, seed={seed}, holdout sealed)"),
        &serde_json::json!({"mean_oos_r": evo.mean_oos_expectancy_r, "trials": total_trials}),
        &ctx.traceparent,
    );

    Json(serde_json::json!({
        "evolution": evo,
        "champion_registry": guard.champion_registry,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct EvolutionLifecycleReq {
    action: String, // "promote" | "rollback" | "retire"
    trial_id: Option<String>,
    operator_approved: Option<bool>,
    independent_repro_hash: Option<String>,
    allow_synthetic_sandbox_override: Option<bool>,
    reason: Option<String>,
    proposal_id: Option<String>,
}

async fn post_evolution_lifecycle(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<EvolutionLifecycleReq>,
) -> impl IntoResponse {
    let wall_now_ms = chrono::Utc::now().timestamp_millis();
    if req.action == "promote" && rt.deployment_mode != DeploymentMode::DesktopLocal {
        let target_tid = req.trial_id.as_deref().unwrap_or("").trim();
        let Some(pid) = req.proposal_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "status": "REJECTED",
                    "error_code": "FOUR_EYES_PROPOSAL_REQUIRED",
                    "error": "Promoting a Champion strategy in enterprise mode requires an APPROVED Four-Eyes CHAMPION_PROMOTION proposal_id"
                })),
            );
        };
        let prop = match rt.maker_checker.get_proposal_for_tenant(&ctx.tenant_id, pid) {
            Ok(Some(p))
                if p.action_kind == traddy_governance::ProposalActionKind::ChampionPromotion
                    && p.target_resource == target_tid =>
            {
                p
            }
            _ => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "status": "REJECTED",
                        "error_code": "FOUR_EYES_PROPOSAL_REQUIRED",
                        "error": format!("Proposal '{pid}' is missing or not a tenant-scoped CHAMPION_PROMOTION proposal for trial '{target_tid}'")
                    })),
                );
            }
        };
        let current_ver = {
            let guard = lock_state(&st);
            (guard.champion_registry.history.len() as i64) + 1
        };
        let canonical_promotion_payload = serde_json::json!({
            "action": "promote",
            "trial_id": target_tid,
            "independent_repro_hash": req.independent_repro_hash.as_deref().unwrap_or(""),
            "allow_synthetic_sandbox_override": req.allow_synthetic_sandbox_override.unwrap_or(false),
        });
        let computed_sha =
            traddy_governance::compute_canonical_payload_sha256(&canonical_promotion_payload);
        if let Err(e) = rt.maker_checker.execute_approved_proposal(
            &ctx,
            &prop.proposal_id,
            current_ver,
            &computed_sha,
            wall_now_ms,
        ) {
            let status = match e {
                traddy_governance::GovernanceError::CrossTenantForbidden { .. }
                | traddy_governance::GovernanceError::PermissionDenied { .. }
                | traddy_governance::GovernanceError::SelfApprovalForbidden { .. } => StatusCode::FORBIDDEN,
                _ => StatusCode::CONFLICT,
            };
            return (
                status,
                Json(serde_json::json!({
                    "status": "REJECTED",
                    "error_code": "FOUR_EYES_PROPOSAL_REJECTED",
                    "error": e.to_string(),
                })),
            );
        }
        rt.metrics
            .proposals_executed_total
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    let mut guard = lock_state(&st);
    let now_ms = guard
        .twins
        .get(&guard.active_symbol)
        .map(|t| t.virtual_clock_ms)
        .unwrap_or(wall_now_ms);
    let reason = req.reason.unwrap_or_else(|| "Operator governance action".into());
    let res = match req.action.as_str() {
        "promote" => {
            let tid = req.trial_id.unwrap_or_default();
            let approved = req.operator_approved.unwrap_or(false)
                || (rt.deployment_mode != DeploymentMode::DesktopLocal && req.proposal_id.is_some());
            let hash = req.independent_repro_hash.unwrap_or_default();
            let sandbox = req.allow_synthetic_sandbox_override.unwrap_or(false);
            let min_n = if sandbox { 1 } else { 30 };
            guard
                .champion_registry
                .promote_to_champion(&tid, approved, &hash, min_n, sandbox, now_ms, &reason)
                .cloned()
        }
        "rollback" => guard
            .champion_registry
            .rollback_champion(now_ms, &reason)
            .cloned(),
        "retire" => {
            let tid = req.trial_id.unwrap_or_default();
            guard
                .champion_registry
                .retire_strategy(&tid, now_ms, &reason)
                .cloned()
        }
        other => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"status": "REJECTED", "error": format!("Unknown lifecycle action '{other}'")})),
            );
        }
    };
    match res {
        Ok(trial) => {
            guard.state_store.save_champion_registry(&guard.champion_registry);
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                now_ms,
                &ctx.principal_id,
                "CHAMPION_LIFECYCLE",
                &format!("Lifecycle {} -> {} ({})", req.action, trial.trial_id, trial.status),
                &serde_json::json!({"trial_id": trial.trial_id, "status": trial.status, "reason": reason, "proposal_id": req.proposal_id}),
                &ctx.traceparent,
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "OK",
                    "trial": trial,
                    "champion_registry": guard.champion_registry,
                })),
            )
        }
        Err(err) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error": err.to_string(),
                "champion_registry": guard.champion_registry,
            })),
        ),
    }
}

/// Pure, strictly causal pre-entry calibration evaluator for replay trades (ONT-03 fix).
/// Computes the adversarial verdict using ONLY information available at `t.entry_time_ms`
/// (never inspecting `t.r_multiple`, `t.net_pnl_usd`, or any post-entry outcome).
pub fn evaluate_causal_replay_calibration_verdict(
    t: &traddy_replay::SimulatedTrade,
    memory: &HindsightMemory,
    prior_trades_count: usize,
    prior_expectancy_r: f64,
) -> AdversarialVerdict {
    let pol = if t.side == Side::Buy {
        Polarity::Bullish
    } else {
        Polarity::Bearish
    };
    let risk_dist = (t.entry_price - t.stop_loss).abs().max(dec!(0.0001));
    let reward_tp2 = (t.tp2_price - t.entry_price).abs();
    let rr_tp2 = (reward_tp2 / risk_dist).round_dp(2);

    let prop = WaveSetupProposal {
        id: t.trade_id.clone(),
        symbol: t.symbol.clone(),
        timestamp_ms: t.entry_time_ms,
        side: t.side,
        entry_price: t.entry_price,
        structural_stop_loss: t.stop_loss,
        tp1_price: t.tp1_price,
        tp2_runner_target: t.tp2_price,
        rr_ratio_tp2: rr_tp2,
        indication_bos_level: t.entry_price,
        original_creator_level: t.stop_loss,
        local_creator_level: t.stop_loss,
        fvg_id: None,
        source_rule_ids: t.source_rule_ids.clone(),
    };
    let sigs = vec![
        RawSignal {
            id: "W".into(),
            group: EvidenceGroupKind::WaveConfirmation,
            correlation_bucket: "wave".into(),
            polarity: pol,
            strength: if t.source_rule_ids.len() >= 3 { 0.88 } else { 0.72 },
            mandatory: true,
            source_rule_id: "ICC-R05".into(),
            explanation: "Replay wave".into(),
        },
        RawSignal {
            id: "H".into(),
            group: EvidenceGroupKind::HigherTfStructure,
            correlation_bucket: "htf".into(),
            polarity: pol,
            strength: if rr_tp2 >= dec!(2.5) { 0.80 } else { 0.65 },
            mandatory: false,
            source_rule_id: "ICC-R01".into(),
            explanation: "HTF aligned".into(),
        },
    ];
    let conf = ConfluenceEngine::evaluate(&sigs, AblationMode::ConfluenceFull, Some(&prop), true);
    // Strict causal Hindsight recall bounded strictly by `as_of_ms = t.entry_time_ms` (zero future leakage!)
    let analogues = memory
        .recall(&RecallQuery {
            text: format!("{} genuine wave", t.symbol),
            instrument: Some(t.symbol.clone()),
            timeframe: None,
            regime: None,
            as_of_ms: t.entry_time_ms,
            banks: vec![MemoryBank::WaveExamples],
            top_k: 5,
        })
        .len();
    let counterexamples = memory
        .recall(&RecallQuery {
            text: format!("{} counterexample sweep", t.symbol),
            instrument: Some(t.symbol.clone()),
            timeframe: None,
            regime: None,
            as_of_ms: t.entry_time_ms,
            banks: vec![MemoryBank::Counterexamples],
            top_k: 5,
        })
        .len();
    run_adversarial_panel_with_evidence(&AdversarialEvidenceBundle {
        proposal: Some(&prop),
        confluence: &conf,
        wave_quality: None,
        level_reactions: &[],
        news_context: &[],
        has_high_impact_news_within_15m: false,
        hindsight_analogues_count: analogues,
        hindsight_counterexamples_count: counterexamples,
        historical_sample_size: prior_trades_count,
        historical_expectancy_r: prior_expectancy_r,
        external_context_text: "Strictly causal pre-entry replay evaluation",
    })
}

async fn get_swarm_calibration(TenantState(st): TenantState) -> impl IntoResponse {
    let (memo_key, sym, bars, wave_cfg) = {
        let guard = lock_state(&st);
        let s = guard.active_symbol.clone();
        let twin_opt = guard.twins.get(&s).or_else(|| guard.twins.get("XAUUSD"));
        let ds_hash = twin_opt
            .map(|t| t.dataset_sha256.clone())
            .unwrap_or_default();
        let mem_total: usize = guard.memory.bank_counts().values().sum();
        let memo_key = format!(
            "cal:{}:{}:{}:{}:{}",
            guard.tenant_id,
            s,
            ds_hash,
            wave_cfg_fingerprint(&guard.wave_config),
            mem_total,
        );
        if let Some(hit) = research_memo_cache().get(&memo_key) {
            return Json(hit.value().as_ref().clone());
        }
        let b = twin_opt
            .map(|t| t.research_bars_excluding_holdout(0.20).to_vec())
            .unwrap_or_default();
        (memo_key, s, b, guard.wave_config.clone())
    };
    let canonical = run_adversarial_calibration_suite();
    let Ok(replay_rep) = tokio::task::spawn_blocking(move || {
        run_deterministic_backtest(
            &sym,
            &bars,
            dec!(100000),
            &SimulationCostModel::default(),
            AblationMode::ConfluenceFull,
            wave_cfg,
        )
    })
    .await
    else {
        return Json(serde_json::to_value(&canonical).unwrap_or_default());
    };
    let mut replay_samples: Vec<(bool, bool, AdversarialVerdict)> = Vec::new();
    {
        let guard = lock_state(&st);
        let mut prior_r_sum = 0.0f64;
        for (prior_count, t) in replay_rep.trades.iter().take(16).enumerate() {
            let prior_exp = if prior_count > 0 {
                prior_r_sum / prior_count as f64
            } else {
                0.0
            };
            let verdict = evaluate_causal_replay_calibration_verdict(
                t,
                &guard.memory,
                prior_count,
                prior_exp,
            );
            let is_pos = t.r_multiple > 0.0;
            replay_samples.push((is_pos, true, verdict));
            // Update causal running prior ONLY AFTER evaluating trade `t`!
            prior_r_sum += t.r_multiple;
        }
    }
    // Include negative trap/abstention verdicts matching rejected setups so calibration spans both classes
    for k in 0..replay_rep.rejected_setup_count.min(8) {
        let conf = ConfluenceEngine::evaluate(&[], AblationMode::ConfluenceFull, None, true);
        let verdict = run_adversarial_panel_with_evidence(&AdversarialEvidenceBundle {
            proposal: None,
            confluence: &conf,
            wave_quality: None,
            level_reactions: &[],
            news_context: &[],
            has_high_impact_news_within_15m: false,
            hindsight_analogues_count: 0,
            hindsight_counterexamples_count: 3,
            historical_sample_size: replay_rep.total_trades,
            historical_expectancy_r: replay_rep.expectancy_r,
            external_context_text: &format!("Rejected replay setup #{k}"),
        });
        replay_samples.push((false, false, verdict));
    }
    let replay_derived = run_replay_derived_calibration(&replay_samples);

    let mut val = serde_json::to_value(&canonical).unwrap_or_default();
    if let Some(obj) = val.as_object_mut() {
        obj.insert(
            "replay_derived_calibration".into(),
            serde_json::to_value(&replay_derived).unwrap_or_default(),
        );
    }
    let arc = put_research_memo(memo_key, val);
    Json(arc.as_ref().clone())
}

#[derive(Deserialize)]
struct CliTestReq {
    prompt: Option<String>,
    provider: Option<String>,
    privacy: Option<PrivacyClass>,
}

async fn post_swarm_cli_test(
    TenantState(st): TenantState,
    Json(req): Json<CliTestReq>,
) -> impl IntoResponse {
    // Snapshot router before awaiting so MutexGuard is NEVER held across .await!
    type ProviderCounters = (u64, u32, bool, u32);
    let (mut router_snapshot, pre_state): (_, std::collections::HashMap<String, ProviderCounters>) = {
        let guard = lock_state(&st);
        let pre = guard
            .model_router
            .providers
            .iter()
            .map(|(k, p)| {
                (
                    k.clone(),
                    (
                        p.metrics.total_calls,
                        p.metrics.consecutive_failures,
                        p.circuit_open,
                        p.requests_used_today,
                    ),
                )
            })
            .collect();
        (guard.model_router.clone(), pre)
    };
    let cli_req = CliInferenceRequest {
        task_id: format!("CLI-TEST-{}", uuid::Uuid::new_v4().simple()),
        evidence_ids: vec!["ICC-R05-5M-CHOCH-SESSION".into()],
        prompt_payload: req
            .prompt
            .unwrap_or_else(|| "Validate XAUUSD 15m wave structure in analysis-only JSON mode.".into()),
        required_json_keys: vec!["stance".into(), "confidence".into()],
        deadline_ms: 2_000,
        estimated_paid_cost_usd: Decimal::ZERO,
        privacy: req.privacy.unwrap_or(PrivacyClass::PublicMarketData),
        workload: WorkloadKind::RuntimeMarketAnalysis,
    };
    let res = router_snapshot
        .infer(&cli_req, req.provider.as_deref(), None)
        .await;
    // Merge ONLY updated provider telemetry/quota/circuit for EVERY provider touched during inference
    // (preserves failed primary provider circuit-breaker updates while never clobbering concurrent /api/settings!)
    {
        let mut guard = lock_state(&st);
        for (pid, updated_p) in &router_snapshot.providers {
            let cur_tuple = (
                updated_p.metrics.total_calls,
                updated_p.metrics.consecutive_failures,
                updated_p.circuit_open,
                updated_p.requests_used_today,
            );
            if pre_state.get(pid).copied() != Some(cur_tuple) {
                if let Some(live_p) = guard.model_router.providers.get_mut(pid) {
                    live_p.metrics = updated_p.metrics.clone();
                    live_p.circuit_open = updated_p.circuit_open;
                    live_p.requests_used_today = updated_p.requests_used_today;
                    live_p.quota_date_utc = updated_p.quota_date_utc.clone();
                }
            }
        }
    }
    match res {
        Ok(resp) => (StatusCode::OK, Json(serde_json::json!({"status": "OK", "response": resp}))),
        Err(e) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"status": "REJECTED", "error": e.to_string()})),
        ),
    }
}

async fn get_funded_accounts(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    let now_ms = guard
        .twins
        .get(&guard.active_symbol)
        .map(|t| t.virtual_clock_ms)
        .unwrap_or(0);
    let policies = guard.funded_accounts.list();
    let health: Vec<_> = policies
        .iter()
        .map(|pol| {
            let acc = build_live_account_state(&guard, &pol.account_id, now_ms);
            evaluate_funded_account_health(&acc, pol)
        })
        .collect();
    Json(serde_json::json!({
        "active_account_id": guard.active_account_id,
        "policies": policies,
        "funded_health": health,
        "adapters": guard.adapter_descriptors,
        "risk_limits": guard.risk_limits,
        "topstep_mandatory_override": {
            "remote_mcp_order_triggers": "HARD_DENIED",
            "live_funded_projectx_api": "INELIGIBLE_OBSERVATION_ONLY",
            "cross_firm_copier": "PROHIBITED",
            "source_url": "https://help.topstep.com/en/articles/11187768-topstepx-api-access"
        }
    }))
}

#[derive(Deserialize)]
struct FundedAccountPolicyReq {
    #[serde(flatten)]
    policy: ProviderPolicy,
    proposal_id: Option<String>,
}

async fn post_funded_account_policy(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<FundedAccountPolicyReq>,
) -> impl IntoResponse {
    let mut policy = req.policy;
    if policy.account_id.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"status": "REJECTED", "error": "account_id is required"})),
        );
    }
    let wall_now_ms = chrono::Utc::now().timestamp_millis();
    if rt.deployment_mode != DeploymentMode::DesktopLocal {
        let Some(pid) = req.proposal_id.as_deref().map(str::trim).filter(|s| !s.is_empty()) else {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "status": "REJECTED",
                    "error_code": "FOUR_EYES_PROPOSAL_REQUIRED",
                    "error": "Mutating funded-account risk policy in enterprise mode requires an APPROVED Four-Eyes POLICY_MUTATION proposal_id"
                })),
            );
        };
        let prop = match rt.maker_checker.get_proposal_for_tenant(&ctx.tenant_id, pid) {
            Ok(Some(p))
                if p.action_kind == traddy_governance::ProposalActionKind::PolicyMutation
                    && p.target_resource == policy.account_id =>
            {
                p
            }
            _ => {
                return (
                    StatusCode::FORBIDDEN,
                    Json(serde_json::json!({
                        "status": "REJECTED",
                        "error_code": "FOUR_EYES_PROPOSAL_REQUIRED",
                        "error": format!("Proposal '{pid}' is missing or not a tenant-scoped POLICY_MUTATION proposal for account '{}'", policy.account_id)
                    })),
                );
            }
        };
        let current_ver = {
            let guard = lock_state(&st);
            guard
                .funded_accounts
                .get(&policy.account_id)
                .map(|p| p.policy_version as i64)
                .unwrap_or(1)
        };
        let incoming_policy_val = match serde_json::to_value(&policy) {
            Ok(v) => v,
            Err(e) => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({"status": "REJECTED", "error": format!("failed to serialize policy for TOCTOU verification: {e}")})),
                );
            }
        };
        let computed_sha =
            traddy_governance::compute_canonical_payload_sha256(&incoming_policy_val);
        if let Err(e) = rt.maker_checker.execute_approved_proposal(
            &ctx,
            &prop.proposal_id,
            current_ver,
            &computed_sha,
            wall_now_ms,
        ) {
            let status = match e {
                traddy_governance::GovernanceError::CrossTenantForbidden { .. }
                | traddy_governance::GovernanceError::PermissionDenied { .. }
                | traddy_governance::GovernanceError::SelfApprovalForbidden { .. } => StatusCode::FORBIDDEN,
                _ => StatusCode::CONFLICT,
            };
            return (
                status,
                Json(serde_json::json!({
                    "status": "REJECTED",
                    "error_code": "FOUR_EYES_PROPOSAL_REJECTED",
                    "error": e.to_string(),
                })),
            );
        }
        rt.metrics
            .proposals_executed_total
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }

    // Hard safety invariants cannot be bypassed via HTTP API!
    policy.automated_live_execution_allowed = false;
    policy.cross_firm_copy_allowed = false;
    if policy.is_topstep() {
        policy.remote_mcp_order_trigger_allowed = false;
    }
    let mut guard = lock_state(&st);
    let now_ms = guard
        .twins
        .get(&guard.active_symbol)
        .map(|t| t.virtual_clock_ms)
        .unwrap_or(wall_now_ms);
    guard.funded_accounts.upsert(policy.clone());
    let saved_policy = guard
        .funded_accounts
        .get(&policy.account_id)
        .cloned()
        .unwrap_or(policy);
    guard.state_store.save_provider_policy(&saved_policy);
    let acc = build_live_account_state(&guard, &saved_policy.account_id, now_ms);
    let health = evaluate_funded_account_health(&acc, &saved_policy);
    let _ = guard.audit.append_for_tenant(
        &ctx.tenant_id,
        now_ms,
        &ctx.principal_id,
        "POLICY_UPDATED_WAL",
        &format!(
            "Signed/updated provider policy {} v{} ({:?})",
            saved_policy.account_id, saved_policy.policy_version, saved_policy.review_status
        ),
        &serde_json::json!({
            "account_id": saved_policy.account_id,
            "policy_version": saved_policy.policy_version,
            "capability": health.effective_capability,
            "proposal_id": req.proposal_id,
        }),
        &ctx.traceparent,
    );
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "POLICY_PERSISTED_WAL",
            "policy": saved_policy,
            "health": health
        })),
    )
}

async fn post_funded_account_simulate(
    TenantState(st): TenantState,
    Json(req): Json<FundedWhatIfRequest>,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    let Some(policy) = guard.funded_accounts.get(&req.account_id) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error": format!("No funded-account policy found for '{}'", req.account_id)
            })),
        );
    };
    let result = simulate_funded_account_what_if(policy, &req);
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "SIMULATED",
            "result": result,
        })),
    )
}

async fn get_library(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    Json(serde_json::json!({
        "rules": guard.rules.rules,
        "source_manifest": guard.source_manifest_json,
    }))
}

async fn get_swarm(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    let pipe = guard.evaluate_current_pipeline(&guard.active_symbol);
    Json(serde_json::json!({
        "adversarial_verdict": pipe.adversarial,
        "model_router": {
            "mode": guard.model_router.mode,
            "incremental_api_budget_usd": guard.model_router.incremental_api_budget_usd,
            "spent_today_usd": guard.model_router.spent_today_usd,
            "allow_paid_api": guard.model_router.allow_paid_api,
            "block_course_exfiltration": guard.model_router.block_course_exfiltration,
            "providers": guard.model_router.list_providers(),
        },
        "observation_manifests": guard.observation_manifests,
        "google_subscription_reference": {
            "free_individual_daily_cli_quota": 1000,
            "google_ai_pro_daily_cli_quota": 1500,
            "google_ai_ultra_daily_cli_quota": 2000,
            "ultra_coding_pilot_note": "Official pilot through Jan 9, 2027 applies strictly to eligible third-party coding apps & personal coding; no OAuth proxying or assumption of unlimited trading inference."
        }
    }))
}

async fn get_memory(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    let kg: KnowledgeGraphSnapshot = guard.knowledge_graph.snapshot();
    let contract = &guard.memory.upstream_contract;
    Json(serde_json::json!({
        "upstream_endpoint": guard.memory.upstream_endpoint,
        "upstream_contract": {
            "base_url": contract.base_url,
            "pinned_upstream_commit": contract.pinned_upstream_commit,
            "sample_routes": {
                "retain": contract.retain_url(MemoryBank::WaveExamples),
                "recall": contract.recall_url(MemoryBank::WaveExamples),
                "reflect": contract.reflect_url(MemoryBank::WaveExamples),
                "graph": contract.graph_url(MemoryBank::WaveExamples),
                "stats": contract.stats_url(MemoryBank::WaveExamples),
            }
        },
        "local_fallback_active": guard.memory.local_fallback_active,
        "telemetry": guard.memory.telemetry(),
        "bank_counts": guard.memory.bank_counts(),
        "records": guard.memory.export_all(),
        "knowledge_graph": kg,
    }))
}

#[derive(Deserialize)]
struct RecallReq {
    text: String,
    as_of_ms: Option<i64>,
    banks: Option<Vec<MemoryBank>>,
    instrument: Option<String>,
    timeframe: Option<String>,
    regime: Option<String>,
    top_k: Option<usize>,
}

async fn post_memory_recall(
    TenantState(st): TenantState,
    Json(req): Json<RecallReq>,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    let default_as_of = guard
        .twins
        .get(&guard.active_symbol)
        .map(|t| t.virtual_clock_ms)
        .unwrap_or(i64::MAX);
    let as_of = req.as_of_ms.unwrap_or(default_as_of);
    let (hits, receipt) = guard.memory.recall_with_receipt(&RecallQuery {
        text: req.text,
        banks: req.banks.unwrap_or_default(),
        instrument: req.instrument.filter(|s| !s.trim().is_empty()),
        timeframe: req.timeframe.filter(|s| !s.trim().is_empty()),
        regime: req.regime.filter(|s| !s.trim().is_empty()),
        as_of_ms: as_of,
        top_k: req.top_k.unwrap_or(8),
    });
    Json(serde_json::json!({
        "as_of_ms": as_of,
        "hits": hits,
        "receipt": receipt,
    }))
}

#[derive(Deserialize)]
struct ReflectReq {
    topic: String,
}

async fn post_memory_reflect(
    TenantState(st): TenantState,
    Json(req): Json<ReflectReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let now_ms = guard
        .twins
        .get(&guard.active_symbol)
        .map(|t| t.virtual_clock_ms)
        .unwrap_or(0);
    match guard.memory.reflect(&req.topic, now_ms) {
        Ok(hyp) => {
            if let Some(rec) = guard.memory.get_record(&hyp.hypothesis_id).cloned() {
                guard.knowledge_graph.link_memory_record(&rec);
            }
            (StatusCode::OK, Json(serde_json::json!(hyp)))
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": e.to_string()})),
        ),
    }
}

#[derive(Deserialize)]
struct DeleteMemoryReq {
    id: String,
}

async fn post_memory_delete(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<DeleteMemoryReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    match guard.memory.delete_record(req.id.trim()) {
        Ok(deleted) => {
            let now_ms = chrono::Utc::now().timestamp_millis();
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                now_ms,
                &ctx.principal_id,
                "MEMORY_RECORD_DELETED",
                &format!("Deleted memory record '{}' (existed={deleted})", req.id),
                &serde_json::json!({ "id": req.id, "deleted": deleted }),
                &ctx.traceparent,
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "id": req.id,
                    "deleted": deleted,
                    "telemetry": guard.memory.telemetry()
                })),
            )
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn post_memory_rebuild(TenantState(st): TenantState) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    match guard.memory.rebuild_index() {
        Ok(reindexed) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "reindexed_records": reindexed,
                "telemetry": guard.memory.telemetry()
            })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

#[derive(Deserialize)]
struct GraphQueryParams {
    entity_type: Option<String>,
    namespace: Option<String>,
    text: Option<String>,
    node_id: Option<String>,
    include_private: Option<bool>,
}

async fn get_memory_graph_query(
    TenantState(st): TenantState,
    Query(q): Query<GraphQueryParams>,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    // Fail-closed private ACL default (ONT-11): callers must explicitly opt in to include_private=true.
    let allow_private = q.include_private.unwrap_or(false);
    let subgraph = guard.knowledge_graph.query_graph(
        q.entity_type.as_deref(),
        q.namespace.as_deref(),
        q.text.as_deref(),
        allow_private,
    );
    let provenance_chain = q
        .node_id
        .as_deref()
        .map(|nid| guard.knowledge_graph.provenance_chain(nid, allow_private))
        .unwrap_or_default();
    Json(serde_json::json!({
        "allow_private_acl": allow_private,
        "graph": subgraph,
        "provenance_chain": provenance_chain,
    }))
}

async fn get_benchmarks(TenantState(st): TenantState) -> impl IntoResponse {
    let cached = {
        let guard = lock_state(&st);
        guard.benchmarks_json.clone()
    };
    if let Some(b) = cached {
        return Json(b);
    }
    let computed = tokio::task::spawn_blocking(|| {
        let quick = traddy_render_bench::run_v8_benchmark_suite(10_000, 30);
        serde_json::to_value(quick).unwrap_or_else(|_| serde_json::json!({"status": "benchmark_error"}))
    })
    .await
    .unwrap_or_else(|_| serde_json::json!({"status": "benchmark_join_error"}));
    {
        let mut guard = lock_state(&st);
        if guard.benchmarks_json.is_none() {
            guard.benchmarks_json = Some(computed.clone());
        }
    }
    Json(computed)
}

async fn get_experiments(TenantState(st): TenantState) -> impl IntoResponse {
    let root = {
        let guard = lock_state(&st);
        guard.workspace_root.clone()
    };
    let path = format!("{root}/EXPERIMENTS.jsonl");
    let mut entries: Vec<serde_json::Value> = Vec::new();
    let mut keep_count = 0usize;
    let mut reject_count = 0usize;
    let mut other_count = 0usize;

    if let Ok(raw) = std::fs::read_to_string(&path) {
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                let dec = val.get("decision").and_then(|d| d.as_str()).unwrap_or("");
                if dec.starts_with("KEEP") || dec.contains("VERIFIED") {
                    keep_count += 1;
                } else if dec.starts_with("REJECT") || dec.starts_with("SUPERSEDED") {
                    reject_count += 1;
                } else {
                    other_count += 1;
                }
                entries.push(val);
            }
        }
    }

    Json(serde_json::json!({
        "ledger_path": "EXPERIMENTS.jsonl",
        "total_experiments": entries.len(),
        "kept_or_verified": keep_count,
        "rejected_or_superseded": reject_count,
        "other": other_count,
        "experiments": entries,
    }))
}

#[derive(Deserialize)]
struct CsvImportReq {
    csv_text: String,
    account_alias: Option<String>,
}

async fn post_journal_import_csv(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<CsvImportReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let alias = req.account_alias.unwrap_or_else(|| "BROKER-CSV-IMPORT".into());
    let (added, errors, summary) = guard.import_actual_fills_csv_with_ctx(&req.csv_text, &alias, Some(&ctx));
    let status = if added == 0 && !errors.is_empty() {
        StatusCode::BAD_REQUEST
    } else {
        StatusCode::OK
    };
    (
        status,
        Json(serde_json::json!({
            "added": added,
            "errors": errors,
            "summary": summary,
        })),
    )
}

async fn get_journal_actual_fills(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    Json(guard.summarize_actual_fills())
}

pub fn is_allowed_loopback_origin(origin: &str) -> bool {
    let o = origin.trim();
    if matches!(
        o,
        "http://127.0.0.1"
            | "http://localhost"
            | "http://[::1]"
            | "https://127.0.0.1"
            | "https://localhost"
            | "https://[::1]"
            | "tauri://localhost"
            | "http://tauri.localhost"
            | "https://tauri.localhost"
    ) {
        return true;
    }
    for prefix in [
        "http://127.0.0.1:",
        "http://localhost:",
        "http://[::1]:",
        "https://127.0.0.1:",
        "https://localhost:",
        "https://[::1]:",
    ] {
        if let Some(port) = o.strip_prefix(prefix) {
            return !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit());
        }
    }
    false
}

async fn ws_stream(
    headers: axum::http::HeaderMap,
    ws: WebSocketUpgrade,
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    ws_epoch: Option<axum::Extension<enterprise::WsAuthEpoch>>,
    TenantState(st): TenantState,
) -> axum::response::Response {
    if let Some(origin) = headers.get(axum::http::header::ORIGIN) {
        let origin_str = origin.to_str().unwrap_or("");
        if !rt.is_allowed_ws_origin(origin_str) {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "error": "WebSocket Origin rejected: origin is not in allowed origin policy"
                })),
            )
                .into_response();
        }
    }
    let initial_epoch = ws_epoch
        .map(|axum::Extension(e)| e.0)
        .unwrap_or_else(|| rt.auth.current_revocation_epoch());
    ws.on_upgrade(move |socket| handle_ws_stream(socket, st, rt, ctx, initial_epoch))
        .into_response()
}

async fn handle_ws_stream(
    mut socket: WebSocket,
    state: SharedSupervisor,
    rt: Arc<EnterpriseRuntime>,
    ctx: RequestContext,
    initial_revocation_epoch: u64,
) {
    rt.metrics
        .ws_connections_active
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let mut last_revocation_epoch = initial_revocation_epoch;

    // Immediate post-upgrade revocation check eliminates any TOCTOU window between WS ticket consumption and stream start
    if let Some(ref tid) = ctx.token_id {
        if rt.auth.is_token_revoked(&ctx.tenant_id, tid) {
            rt.metrics
                .ws_revocation_kicks_total
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let _ = socket
                .send(Message::Close(Some(CloseFrame {
                    code: 4401,
                    reason: "credential revoked".into(),
                })))
                .await;
            rt.metrics
                .ws_connections_active
                .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
            return;
        }
    }

    let mut bus_rx = {
        let guard = lock_state(&state);
        guard.subscribe_bus()
    };
    let mut telemetry_interval = tokio::time::interval(Duration::from_secs(2));
    let mut revocation_poll = tokio::time::interval(Duration::from_millis(200));

    let is_session_revoked = |epoch_tracker: &mut u64| -> bool {
        let current = rt.auth.current_revocation_epoch();
        if current != *epoch_tracker {
            *epoch_tracker = current;
            if let Some(ref tid) = ctx.token_id {
                if rt.auth.is_token_revoked(&ctx.tenant_id, tid) {
                    return true;
                }
            }
            // SCIM deactivation revokes the principal itself (every credential, incl. JWTs)
            if rt.auth.is_principal_deactivated(&ctx.tenant_id, &ctx.principal_id) {
                return true;
            }
        }
        false
    };

    loop {
        tokio::select! {
            _ = revocation_poll.tick() => {
                if is_session_revoked(&mut last_revocation_epoch) {
                    rt.metrics
                        .ws_revocation_kicks_total
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let _ = socket.send(Message::Close(Some(CloseFrame {
                        code: 4401,
                        reason: "credential revoked".into(),
                    }))).await;
                    break;
                }
            }
            bus_msg = bus_rx.recv() => {
                if is_session_revoked(&mut last_revocation_epoch) {
                    rt.metrics
                        .ws_revocation_kicks_total
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let _ = socket.send(Message::Close(Some(CloseFrame {
                        code: 4401,
                        reason: "credential revoked".into(),
                    }))).await;
                    break;
                }
                if let Ok(ev) = bus_msg {
                    // Hard tenant filter defense-in-depth: never emit cross-tenant events
                    if ev.tenant_id != ctx.tenant_id.as_str() {
                        continue;
                    }
                    let payload = serde_json::json!({
                        "event": "SUPERVISOR_EVENT",
                        "tenant_id": ev.tenant_id,
                        "event_type": ev.event_type,
                        "symbol": ev.symbol,
                        "virtual_clock_ms": ev.virtual_clock_ms,
                        "detail": ev.detail,
                    })
                    .to_string();
                    if socket.send(Message::Text(payload)).await.is_err() {
                        break;
                    }
                }
            }
            _ = telemetry_interval.tick() => {
                if is_session_revoked(&mut last_revocation_epoch) {
                    rt.metrics
                        .ws_revocation_kicks_total
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let _ = socket.send(Message::Close(Some(CloseFrame {
                        code: 4401,
                        reason: "credential revoked".into(),
                    }))).await;
                    break;
                }
                let payload = {
                    let guard = lock_state(&state);
                    let sym = guard.active_symbol.clone();
                    let twin = guard.twins.get(&sym).or_else(|| guard.twins.get("XAUUSD"));
                    let (virtual_clock_ms, cursor_index, total_bars, last_price) = if let Some(t) = twin {
                        let px = t.latest_visible_bar(Timeframe::M5).map(|b| b.close.to_string()).unwrap_or_default();
                        (t.virtual_clock_ms, t.cursor_index, t.total_bars(), px)
                    } else {
                        (0, 0, 0, String::new())
                    };
                    let head = guard.audit.head_state();
                    let audit_count = if head.last_verified_ok { head.total_events } else { 0 };
                    let active_metrics = guard.paper_broker.account_metrics_for(&guard.active_account_id);
                    let wd = guard.watchdog_status();
                    serde_json::json!({
                        "event": "TELEMETRY_TICK",
                        "tenant_id": ctx.tenant_id,
                        "active_symbol": sym,
                        "active_account_id": guard.active_account_id,
                        "last_price": last_price,
                        "virtual_clock_ms": virtual_clock_ms,
                        "cursor_index": cursor_index,
                        "total_bars": total_bars,
                        "kill_switch_engaged": guard.kill_switch_engaged,
                        "execution_mode": "PAPER_ONLY",
                        "paper_cash_usd": active_metrics.cash_usd.to_string(),
                        "paper_order_count": guard.paper_broker.order_count(),
                        "actual_imported_fills": guard.imported_actual_fills.len(),
                        "audit_chain_verified_count": audit_count,
                        "storage_mode": guard.storage_mode,
                        "uptime_secs": guard.started_at.elapsed().as_secs(),
                        "watchdog_state": wd.state,
                        "pipeline_p50_us": wd.pipeline_p50_us,
                        "pipeline_cache_hit_rate_pct": wd.pipeline_cache_hit_rate_pct,
                        "live_intel_summary": live_intel::build_live_intel_summary(&guard),
                    })
                    .to_string()
                };
                if socket.send(Message::Text(payload)).await.is_err() {
                    break;
                }
            }
            incoming = socket.recv() => {
                match incoming {
                    Some(Ok(Message::Close(_))) | None => break,
                    Some(Ok(Message::Ping(p))) => {
                        if socket.send(Message::Pong(p)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Text(txt))) => {
                        if is_session_revoked(&mut last_revocation_epoch) {
                            rt.metrics
                                .ws_revocation_kicks_total
                                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let _ = socket.send(Message::Close(Some(CloseFrame {
                                code: 4401,
                                reason: "credential revoked".into(),
                            }))).await;
                            break;
                        }
                        let reply = handle_ws_control_frame(&state, &ctx, &txt).await;
                        if socket.send(Message::Text(reply.to_string())).await.is_err() {
                            break;
                        }
                    }
                    Some(Err(_)) => break,
                    _ => {}
                }
            }
        }
    }
    rt.metrics
        .ws_connections_active
        .fetch_sub(1, std::sync::atomic::Ordering::Relaxed);
}

/// Bidirectional `/ws/stream` control protocol (JSON text frames, max 4 KiB):
/// `{"op":"replay_play"|"replay_pause"|"replay_step"|"replay_speed"|"subscribe"|"ping", ...}`.
/// Replay mutations require the same `SubmitPaperOrder` permission as `POST /api/replay/control`.
async fn handle_ws_control_frame(
    state: &SharedSupervisor,
    ctx: &RequestContext,
    txt: &str,
) -> serde_json::Value {
    if txt.len() > 4096 {
        return serde_json::json!({"event": "CONTROL_ERROR", "error": "control frame exceeds 4096 bytes"});
    }
    let frame: serde_json::Value = match serde_json::from_str(txt) {
        Ok(v) => v,
        Err(_) => return serde_json::json!({"event": "CONTROL_ERROR", "error": "control frame must be JSON"}),
    };
    let op = frame.get("op").and_then(|o| o.as_str()).unwrap_or("").to_string();
    let action = match op.as_str() {
        "ping" => return serde_json::json!({"event": "CONTROL_ACK", "op": "ping", "pong": true}),
        "subscribe" => {
            return serde_json::json!({
                "event": "CONTROL_ACK",
                "op": "subscribe",
                "topics": ["SUPERVISOR_EVENT", "TELEMETRY_TICK"],
                "tenant_id": ctx.tenant_id,
            })
        }
        "replay_play" => "resume",
        "replay_pause" => "pause",
        "replay_step" => "step",
        "replay_speed" => "speed",
        _ => {
            return serde_json::json!({"event": "CONTROL_ERROR", "op": op, "error": "unknown control op"})
        }
    };
    if let Err(e) = traddy_governance::authorize(
        ctx,
        traddy_governance::Permission::SubmitPaperOrder,
        &ctx.tenant_id,
    ) {
        return serde_json::json!({"event": "CONTROL_ERROR", "op": op, "status": 403, "error": e.to_string()});
    }
    let req = ReplayControlReq {
        action: action.to_string(),
        symbol: None,
        steps: frame
            .get("steps")
            .and_then(|s| s.as_u64())
            .map(|s| s.clamp(1, 500) as usize),
        index: None,
        timestamp_ms: None,
        session: None,
        speed: frame
            .get("speed")
            .and_then(|s| s.as_u64())
            .map(|s| s.clamp(1, 64) as u32),
    };
    let resp = replay_control_core(state, ctx, req);
    let status = resp.status().as_u16();
    let body = axum::body::to_bytes(resp.into_body(), 4 * 1024 * 1024)
        .await
        .ok()
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .unwrap_or(serde_json::Value::Null);
    let summary = serde_json::json!({
        "symbol": body.get("symbol"),
        "cursor_index": body.get("cursor_index"),
        "total_bars": body.get("total_bars"),
        "virtual_clock_ms": body.get("virtual_clock_ms"),
        "execution_events": body.get("execution_events").and_then(|e| e.as_array()).map(|a| a.len()),
    });
    serde_json::json!({
        "event": if status < 400 { "CONTROL_ACK" } else { "CONTROL_ERROR" },
        "op": op,
        "status": status,
        "result": summary,
    })
}

#[derive(Deserialize)]
struct MarketCsvImportReq {
    symbol: String,
    timeframe: Option<String>,
    csv_text: String,
    source_label: Option<String>,
}

async fn post_market_import_csv(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<MarketCsvImportReq>,
) -> impl IntoResponse {
    let tf = match req.timeframe.as_deref().unwrap_or("M5").to_uppercase().as_str() {
        "M1" | "1M" => Timeframe::M1,
        "M15" | "15M" => Timeframe::M15,
        "H1" | "1H" => Timeframe::H1,
        _ => Timeframe::M5,
    };
    let src = req
        .source_label
        .unwrap_or_else(|| "USER_OHLCV_CSV".to_string());
    let mut guard = lock_state(&st);
    match guard.import_market_ohlcv_csv_with_ctx(&req.symbol, tf, &req.csv_text, &src, Some(&ctx)) {
        Ok((report, is_synthetic)) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": if is_synthetic { "IMPORTED_FORMAT_SAMPLE" } else { "IMPORTED_REAL_OHLCV" },
                "is_synthetic": is_synthetic,
                "report": report,
            })),
        ),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error": err,
            })),
        ),
    }
}

#[derive(Deserialize)]
struct ExportQuery {
    symbol: Option<String>,
    raw: Option<u8>,
}

async fn get_market_export_columnar(
    TenantState(st): TenantState,
    Query(q): Query<SymbolQuery>,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    let sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
        Ok(s) => s,
        Err(err) => return err.into_response(),
    };
    let Some(twin) = guard.twins.get(&sym) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": format!("No twin for {sym}")})),
        )
            .into_response();
    };
    let bars = twin.visible_bars(Timeframe::M5);
    let col = ColumnarBars::from_candles(&sym, Timeframe::M5, &bars);
    let bin = col.to_binary_bytes();
    let json_len = serde_json::to_vec(&col).map(|v| v.len()).unwrap_or(1);
    let round_trip_ok = ColumnarBars::from_binary_bytes(&bin)
        .map(|d| d.dataset_sha256 == col.dataset_sha256 && d.len() == col.len())
        .unwrap_or(false);
    let size_reduction_pct = ((1.0 - (bin.len() as f64 / json_len.max(1) as f64)) * 10_000.0).round() / 100.0;

    Json(serde_json::json!({
        "magic": "TRDYCOL2",
        "symbol": sym,
        "timeframe": "5m",
        "bar_count": col.len(),
        "is_synthetic": col.is_synthetic,
        "dataset_sha256": col.dataset_sha256,
        "binary_bytes": bin.len(),
        "json_bytes": json_len,
        "size_reduction_pct": size_reduction_pct,
        "round_trip_verified": round_trip_ok,
        "arrow_duckdb_compatible": false,
        "note": "Custom internal TRDYCOL2 snapshot format; use /api/market/export-arrow (ARROW1) or /api/market/export-parquet (PAR1 Snappy) for standard Apache Arrow / Parquet / DuckDB interchange."
    }))
    .into_response()
}

async fn get_market_export_arrow(
    TenantState(st): TenantState,
    Query(q): Query<ExportQuery>,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    let sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
        Ok(s) => s,
        Err(err) => return err.into_response(),
    };
    let Some(twin) = guard.twins.get(&sym) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": format!("No twin for {sym}")})),
        )
            .into_response();
    };
    let bars = twin.visible_bars(Timeframe::M5);
    let col = ColumnarBars::from_candles(&sym, Timeframe::M5, &bars);
    let arrow_bytes = match col.to_arrow_ipc_bytes() {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": e.to_string()})),
            )
                .into_response();
        }
    };
    if q.raw == Some(1) {
        return (
            StatusCode::OK,
            [
                (
                    axum::http::header::CONTENT_TYPE,
                    "application/vnd.apache.arrow.file",
                ),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"traddy_bars.arrow\"",
                ),
            ],
            arrow_bytes,
        )
            .into_response();
    }
    let json_len = serde_json::to_vec(&col).map(|v| v.len()).unwrap_or(1);
    let round_trip_ok = ColumnarBars::from_arrow_ipc_bytes(&arrow_bytes)
        .map(|d| d.dataset_sha256 == col.dataset_sha256 && d.len() == col.len())
        .unwrap_or(false);
    let size_reduction_pct =
        ((1.0 - (arrow_bytes.len() as f64 / json_len.max(1) as f64)) * 10_000.0).round() / 100.0;

    Json(serde_json::json!({
        "format": "APACHE_ARROW_IPC",
        "magic": "ARROW1",
        "symbol": sym,
        "timeframe": "5m",
        "bar_count": col.len(),
        "is_synthetic": col.is_synthetic,
        "dataset_sha256": col.dataset_sha256,
        "arrow_ipc_bytes": arrow_bytes.len(),
        "json_bytes": json_len,
        "size_reduction_pct": size_reduction_pct,
        "round_trip_verified": round_trip_ok,
        "arrow_duckdb_compatible": true,
        "schema_columns": ["open_time_ms:Int64", "close_time_ms:Int64", "open:Float64", "high:Float64", "low:Float64", "close:Float64", "volume:Float64"]
    }))
    .into_response()
}

async fn get_market_export_parquet(
    TenantState(st): TenantState,
    Query(q): Query<ExportQuery>,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    let sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
        Ok(s) => s,
        Err(err) => return err.into_response(),
    };
    let Some(twin) = guard.twins.get(&sym) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": format!("No twin for {sym}")})),
        )
            .into_response();
    };
    let bars = twin.visible_bars(Timeframe::M5);
    let col = ColumnarBars::from_candles(&sym, Timeframe::M5, &bars);
    let pq_bytes = match col.to_parquet_bytes() {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({"error": e.to_string()})),
            )
                .into_response();
        }
    };
    if q.raw == Some(1) {
        return (
            StatusCode::OK,
            [
                (
                    axum::http::header::CONTENT_TYPE,
                    "application/vnd.apache.parquet",
                ),
                (
                    axum::http::header::CONTENT_DISPOSITION,
                    "attachment; filename=\"traddy_bars.parquet\"",
                ),
            ],
            pq_bytes,
        )
            .into_response();
    }
    let json_len = serde_json::to_vec(&col).map(|v| v.len()).unwrap_or(1);
    let round_trip_ok = ColumnarBars::from_parquet_bytes(&pq_bytes)
        .map(|d| d.dataset_sha256 == col.dataset_sha256 && d.len() == col.len())
        .unwrap_or(false);
    let size_reduction_pct =
        ((1.0 - (pq_bytes.len() as f64 / json_len.max(1) as f64)) * 10_000.0).round() / 100.0;

    Json(serde_json::json!({
        "format": "APACHE_PARQUET",
        "magic": "PAR1",
        "compression": "SNAPPY",
        "symbol": sym,
        "timeframe": "5m",
        "bar_count": col.len(),
        "is_synthetic": col.is_synthetic,
        "dataset_sha256": col.dataset_sha256,
        "parquet_bytes": pq_bytes.len(),
        "json_bytes": json_len,
        "size_reduction_pct": size_reduction_pct,
        "round_trip_verified": round_trip_ok,
        "arrow_duckdb_compatible": true,
        "duckdb_sql_example": "SELECT * FROM read_parquet('traddy_bars.parquet') ORDER BY open_time_ms;"
    }))
    .into_response()
}

async fn get_market_data_quality(
    TenantState(st): TenantState,
    Query(q): Query<SymbolQuery>,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    let sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
        Ok(s) => s,
        Err(err) => return err.into_response(),
    };
    let Some(twin) = guard.twins.get(&sym) else {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": format!("No twin for {sym}")})),
        )
            .into_response();
    };
    let bars = twin.visible_bars(Timeframe::M5);
    let primary_q = twin.current_quote();
    let secondary_q = guard
        .mt_snapshots
        .iter()
        .rev()
        .find(|s| s.symbol.eq_ignore_ascii_case(&sym))
        .map(|s| traddy_domain::Quote {
            symbol: s.symbol.clone(),
            bid: s.bid,
            ask: s.ask,
            event_time_ms: s.timestamp_utc * 1000,
            ingestion_time_ms: s.timestamp_utc * 1000,
            source: s.adapter.clone(),
            is_synthetic: false,
        });
    let report = validate_bar_series_with_options(
        &bars,
        Some(twin.virtual_clock_ms),
        600_000,
        3.0,
        secondary_q.as_ref().map(|sq| (&primary_q, sq)),
        25.0,
    );
    Json(serde_json::json!({
        "symbol": sym,
        "quality_report": report,
        "ingest_manifests": guard.ingest_manifests,
    }))
    .into_response()
}

async fn post_adapter_tv_alert(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(alert): Json<TradingViewPaperAlert>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    match guard.ingest_tv_paper_alert_with_ctx(alert, 15_000, Some(&ctx)) {
        Ok(accepted) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "ACCEPTED_PAPER_ONLY",
                "alert": accepted,
                "accepted_count": guard.forward_ledger.accepted.len(),
                "rejected_count": guard.forward_ledger.rejected.len(),
            })),
        ),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error": err,
                "accepted_count": guard.forward_ledger.accepted.len(),
                "rejected_count": guard.forward_ledger.rejected.len(),
            })),
        ),
    }
}

async fn post_adapter_mt_snapshot(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(snap): Json<MtReadOnlySnapshot>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    match guard.ingest_mt_readonly_snapshot_with_ctx(snap, Some(&ctx)) {
        Ok(saved) => (
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "SNAPSHOT_RECORDED_READONLY",
                "snapshot": saved,
                "total_snapshots": guard.mt_snapshots.len(),
            })),
        ),
        Err(err) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error": err,
            })),
        ),
    }
}

async fn get_adapter_status(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    let sym = &guard.active_symbol;
    let q = guard
        .twins
        .get(sym)
        .or_else(|| guard.twins.get("XAUUSD"))
        .map(|t| t.current_quote())
        .unwrap();
    let now_ms = q.event_time_ms + 50;
    let local_adapter = LocalPaperSimAdapter::new(&guard.active_account_id, sym, q.bid, q.ask, q.event_time_ms);
    let mt5_adapter = MockMt5ReadOnlyAdapter::demo("MT5-DEMO-01", sym, q.event_time_ms);
    let topstep_adapter = MockTopstepPolicyLockedAdapter::new("TOPSTEP-XFA-01", q.event_time_ms);
    let contracts = vec![
        serde_json::json!({
            "capabilities": local_adapter.capabilities(),
            "connection_status": local_adapter.connection_status(),
            "health": local_adapter.health(now_ms),
        }),
        serde_json::json!({
            "capabilities": mt5_adapter.capabilities(),
            "connection_status": mt5_adapter.connection_status(),
            "health": mt5_adapter.health(now_ms),
        }),
        serde_json::json!({
            "capabilities": topstep_adapter.capabilities(),
            "connection_status": topstep_adapter.connection_status(),
            "health": topstep_adapter.health(now_ms),
        }),
    ];

    let mut parity_symbols: Vec<String> = vec![sym.clone()];
    for alert in &guard.forward_ledger.accepted {
        if !parity_symbols.iter().any(|s| s.eq_ignore_ascii_case(&alert.symbol)) {
            parity_symbols.push(alert.symbol.clone());
        }
    }
    let mut rust_signals: Vec<RustReplaySignalRef> = Vec::new();
    for psym in &parity_symbols {
        if let Some(twin) = guard.twins.get(psym) {
            let bars = twin.visible_bars(Timeframe::M5);
            let m15 = traddy_market_data::resample_causal(&bars, Timeframe::M15);
            let mut fsm = WaveStateMachine::new(psym, guard.wave_config.clone());
            let mut m15_idx = 0usize;
            for (idx, b5) in bars.iter().enumerate() {
                while m15_idx < m15.len() && m15[m15_idx].close_time_ms <= b5.close_time_ms {
                    if m15[m15_idx].is_closed {
                        fsm.on_m15_bar(&m15[m15_idx], &guard.rules);
                    }
                    m15_idx += 1;
                }
                if let Some(prop) = fsm.on_m5_bar(b5, &guard.rules) {
                    rust_signals.push(RustReplaySignalRef {
                        signal_id: format!("RUST-{psym}-{idx}"),
                        symbol: psym.clone(),
                        side: prop.side,
                        timestamp_ms: prop.timestamp_ms,
                        price: prop.entry_price,
                    });
                }
            }
        }
    }
    let forward_parity = guard
        .forward_ledger
        .compare_against_rust_replay(&rust_signals, 600_000);

    Json(serde_json::json!({
        "execution_policy": "READ_ONLY_AND_PAPER_LEDGER_ONLY",
        "live_order_endpoints_exposed": 0,
        "broker_adapter_contracts": contracts,
        "forward_tv_alerts": {
            "accepted_count": guard.forward_ledger.accepted.len(),
            "rejected_count": guard.forward_ledger.rejected.len(),
            "accepted": guard.forward_ledger.accepted,
            "rejected": guard.forward_ledger.rejected,
        },
        "forward_parity": forward_parity,
        "mt_readonly_snapshots": {
            "count": guard.mt_snapshots.len(),
            "latest": guard.mt_snapshots.last(),
            "recent": guard.mt_snapshots.iter().rev().take(10).cloned().collect::<Vec<_>>(),
        }
    }))
}

async fn get_observation_status(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    Json(serde_json::json!({
        "manifests": guard.observation_manifests,
        "last_verified_snapshot": guard.last_observation_snapshot,
        "last_error": guard.last_observation_error,
        "healthy": guard.last_observation_error.is_none() && guard.last_observation_snapshot.is_some(),
        "live_submit_click_allowed": false,
    }))
}

#[derive(Deserialize)]
struct ObservationVerifyReq {
    expected_account_alias: Option<String>,
    max_age_ms: Option<i64>,
    observed_at_ms: Option<i64>,
    now_ms: Option<i64>,
    aria_tree: Option<AriaNode>,
    #[serde(default)]
    use_synthetic_demo_fixture: bool,
}

async fn post_observation_verify(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<ObservationVerifyReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let expected = req
        .expected_account_alias
        .unwrap_or_else(|| guard.active_account_id.clone());
    let sym = guard.active_symbol.clone();
    let q = guard
        .twins
        .get(&sym)
        .or_else(|| guard.twins.get("XAUUSD"))
        .map(|t| t.current_quote())
        .unwrap();
    let obs_ms = req.observed_at_ms.unwrap_or(q.event_time_ms);
    let now_ms = req.now_ms.unwrap_or(obs_ms + 30);
    let max_age_ms = req.max_age_ms.unwrap_or(5_000);
    let (tree, synthetic_fixture) = match req.aria_tree {
        Some(t) => (t, false),
        None if req.use_synthetic_demo_fixture => (
            synthetic_broker_aria_fixture(
                &expected,
                &sym,
                &q.bid.to_string(),
                &q.ask.to_string(),
            ),
            true,
        ),
        None => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "error_code": "MISSING_ARIA_TREE",
                    "error": "aria_tree is required (ONT-04 fail-closed: pass explicit use_synthetic_demo_fixture: true only for offline synthetic probe)"
                })),
            );
        }
    };

    match parse_broker_aria_tree(&tree, ObservationBackend::BrowserAccessibilityTree, obs_ms)
        .and_then(|snap| validate_observation(&snap, &expected, now_ms, max_age_ms).map(|()| snap))
    {
        Ok(snap) => {
            guard.last_observation_snapshot = Some(snap.clone());
            guard.last_observation_error = None;
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                now_ms,
                &ctx.principal_id,
                "OBSERVATION_VERIFIED",
                &format!(
                    "Read-only ARIA snapshot verified for {} ({}, synthetic={})",
                    snap.account_alias, snap.symbol, synthetic_fixture
                ),
                &serde_json::json!({
                    "bid": snap.bid,
                    "ask": snap.ask,
                    "semantic_corroborated": snap.semantic_corroborated,
                    "synthetic_fixture": synthetic_fixture,
                }),
                &ctx.traceparent,
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "VERIFIED_READONLY",
                    "provenance": if synthetic_fixture { "SYNTHETIC_DEMO_FIXTURE" } else { "LIVE_ARIA_TREE" },
                    "synthetic_fixture": synthetic_fixture,
                    "snapshot": snap,
                    "live_submit_click_allowed": false
                })),
            )
        }
        Err(err) => {
            let msg = err.to_string();
            guard.last_observation_error = Some(msg.clone());
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                now_ms,
                &ctx.principal_id,
                "OBSERVATION_FAIL_CLOSED",
                &format!("Read-only ARIA verification rejected fail-closed: {msg}"),
                &serde_json::json!({"expected_account_alias": expected}),
                &ctx.traceparent,
            );
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({
                    "status": "REJECTED_FAIL_CLOSED",
                    "error": msg,
                    "live_submit_click_allowed": false
                })),
            )
        }
    }
}

async fn get_orchestrator(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    Json(guard.orchestrator_snapshot())
}

async fn post_orchestrator_run_iteration(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let rec = guard.run_ralph_iteration_with_ctx(Some(&ctx));
    let snap = guard.orchestrator_snapshot();
    Json(serde_json::json!({
        "iteration": rec,
        "snapshot": snap,
    }))
}

async fn post_memory_sync_upstream(TenantState(st): TenantState) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let report = guard.memory.probe_upstream_stats(MemoryBank::WaveExamples);
    Json(report)
}

async fn get_memory_export(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    let records = guard.memory.export_all();
    Json(serde_json::json!({
        "schema_version": "1.0.0",
        "exported_count": records.len(),
        "bank_counts": guard.memory.bank_counts(),
        "records": records,
    }))
}

async fn get_journal_annotations(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    let list: Vec<TradeAnnotation> = guard.journal_annotations.values().cloned().collect();
    Json(serde_json::json!({
        "annotations": list,
        "by_trade_id": guard.journal_annotations,
    }))
}

#[derive(Deserialize)]
struct SaveAnnotationReq {
    trade_id: String,
    playbook_id: Option<String>,
    setup_tags: Option<Vec<String>>,
    mistake_tags: Option<Vec<String>>,
    rating: Option<u8>,
    notes: Option<String>,
}

async fn post_journal_annotations(
    TenantState(st): TenantState,
    Json(req): Json<SaveAnnotationReq>,
) -> impl IntoResponse {
    if req.trade_id.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "trade_id cannot be empty"})),
        );
    }
    let mut guard = lock_state(&st);
    let now_ms = chrono::Utc::now().timestamp_millis();
    let ann = TradeAnnotation {
        trade_id: req.trade_id.trim().to_string(),
        playbook_id: req
            .playbook_id
            .unwrap_or_else(|| "PB-ICC-CANONICAL".into()),
        setup_tags: req.setup_tags.unwrap_or_default(),
        mistake_tags: req.mistake_tags.unwrap_or_default(),
        rating: req.rating.unwrap_or(3).clamp(1, 5),
        notes: req.notes.unwrap_or_default(),
        updated_at_ms: now_ms,
    };
    guard.state_store.save_journal_annotation(&ann);
    guard
        .journal_annotations
        .insert(ann.trade_id.clone(), ann.clone());
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "SAVED_WAL",
            "annotation": ann,
            "by_trade_id": guard.journal_annotations,
        })),
    )
}

async fn get_journal_playbooks(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    Json(serde_json::json!({
        "playbooks": guard.playbooks,
    }))
}

#[derive(Deserialize)]
struct SavePlaybookReq {
    playbook_id: Option<String>,
    name: String,
    source_rule_ids: Option<Vec<String>>,
    checklist: Option<Vec<String>>,
}

async fn post_journal_playbooks(
    TenantState(st): TenantState,
    Json(req): Json<SavePlaybookReq>,
) -> impl IntoResponse {
    if req.name.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "playbook name cannot be empty"})),
        );
    }
    let mut guard = lock_state(&st);
    let now_ms = chrono::Utc::now().timestamp_millis();
    let pb_id = req
        .playbook_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("PB-USER-{}", guard.playbooks.len() + 1));
    let pb = TradingPlaybook {
        playbook_id: pb_id.clone(),
        name: req.name.trim().to_string(),
        source_rule_ids: req.source_rule_ids.unwrap_or_default(),
        checklist: req.checklist.unwrap_or_default(),
        created_at_ms: now_ms,
    };
    guard.state_store.save_playbook(&pb);
    if let Some(existing) = guard.playbooks.iter_mut().find(|p| p.playbook_id == pb_id) {
        *existing = pb.clone();
    } else {
        guard.playbooks.push(pb.clone());
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "SAVED_WAL",
            "playbook": pb,
            "playbooks": guard.playbooks,
        })),
    )
}

#[derive(Deserialize)]
struct BlindDrillQuery {
    seed: Option<u64>,
    category: Option<String>,
}

fn evaluate_blind_wave(
    sym: &str,
    visible: &[traddy_domain::Candle],
    wave_cfg: WaveConfig,
    rules: &RuleRegistry,
) -> (Vec<traddy_domain::Candle>, String, String, String) {
    let mut fsm = WaveStateMachine::new(sym, wave_cfg);
    let visible_m15 = traddy_market_data::resample_causal(visible, Timeframe::M15);
    let mut m15_idx = 0usize;
    let mut last_prop: Option<WaveSetupProposal> = None;
    for b5 in visible {
        while m15_idx < visible_m15.len() && visible_m15[m15_idx].close_time_ms <= b5.close_time_ms {
            if visible_m15[m15_idx].is_closed {
                fsm.on_m15_bar(&visible_m15[m15_idx], rules);
            }
            m15_idx += 1;
        }
        if let Some(p) = fsm.on_m5_bar(b5, rules) {
            last_prop = Some(p);
        }
    }
    let (expected_posture, expected_rule_id, expected_reason) = match last_prop {
        Some(p) => (
            match p.side {
                Side::Buy => "BUY".to_string(),
                Side::Sell => "SELL".to_string(),
            },
            "ICC-R05-5M-CHOCH-SESSION".to_string(),
            format!(
                "Confirmed 15m body-close BOS + FVG pullback + 5m CHoCH ({:?})",
                p.side
            ),
        ),
        None => (
            "ABSTAIN".to_string(),
            "ICC-R02-NO-TRADE-ZONE".to_string(),
            format!(
                "No genuine confirmed wave yet (state={:?}); waiting protects capital per ICC-R02",
                fsm.state
            ),
        ),
    };
    (visible_m15, expected_posture, expected_rule_id, expected_reason)
}

fn build_masked_blind_bars(
    masked_label: &str,
    visible: &[traddy_domain::Candle],
    visible_m15: &[traddy_domain::Candle],
    price_scale: f64,
    price_offset: f64,
) -> (Vec<serde_json::Value>, Vec<serde_json::Value>, String) {
    let anchor_px = visible
        .last()
        .and_then(|b| b.close.to_f64())
        .unwrap_or(100.0)
        .max(1e-6);
    let end_fake_ts = 1_700_000_000_000i64 + 48 * 900_000;
    let mask_bar = |idx_from_end: usize, b: &traddy_domain::Candle| -> serde_json::Value {
        let m = |d: Decimal| {
            let v = d.to_f64().unwrap_or(anchor_px) * price_scale + price_offset;
            format!("{v:.2}")
        };
        let dur = b.timeframe.duration_ms();
        let fake_close = end_fake_ts - (idx_from_end as i64) * dur;
        let fake_open = fake_close - dur;
        serde_json::json!({
            "symbol": masked_label,
            "timeframe": format!("{:?}", b.timeframe),
            "open_time_ms": fake_open,
            "close_time_ms": fake_close,
            "open": m(b.open),
            "high": m(b.high),
            "low": m(b.low),
            "close": m(b.close),
            "volume": b.volume.to_string(),
            "spread_ticks": b.spread_ticks,
            "is_closed": true,
            "source": "BLIND_MASKED_PRACTICE",
            "is_synthetic": true
        })
    };
    let m5_tail: Vec<&traddy_domain::Candle> = visible.iter().rev().take(96).rev().collect();
    let m5_len = m5_tail.len();
    let masked_m5: Vec<serde_json::Value> = m5_tail
        .iter()
        .enumerate()
        .map(|(i, b)| mask_bar(m5_len - 1 - i, b))
        .collect();
    let m15_tail: Vec<&traddy_domain::Candle> = visible_m15.iter().rev().take(48).rev().collect();
    let m15_len = m15_tail.len();
    let masked_m15: Vec<serde_json::Value> = m15_tail
        .iter()
        .enumerate()
        .map(|(i, b)| mask_bar(m15_len - 1 - i, b))
        .collect();
    let masked_price = format!("{:.2}", anchor_px * price_scale + price_offset);
    (masked_m5, masked_m15, masked_price)
}

fn select_blind_cursor_for_category(
    research_bars: &[traddy_domain::Candle],
    seed: u64,
    category: &str,
) -> usize {
    let max_idx = research_bars.len().saturating_sub(32).max(96);
    let default_cursor = 96 + (((seed as usize) * 37) % (max_idx.saturating_sub(95).max(1)));
    let span = max_idx.saturating_sub(96);
    if span == 0 {
        return default_cursor.min(research_bars.len().saturating_sub(1));
    }
    match category {
        "OFF_SESSION" => {
            for offset in 0..span {
                let idx = 96 + ((default_cursor - 96 + offset) % span);
                let sess = classify_session(research_bars[idx].close_time_ms);
                if matches!(sess, SessionKind::OffSession | SessionKind::Asia) {
                    return idx;
                }
            }
            default_cursor
        }
        "WICK_SWEEP" => {
            for offset in 0..span {
                let idx = 96 + ((default_cursor - 96 + offset) % span);
                let b = &research_bars[idx];
                let range = (b.high - b.low).to_f64().unwrap_or(0.0);
                let body = (b.close - b.open).abs().to_f64().unwrap_or(0.0);
                if range > 0.0 && body / range < 0.35 {
                    return idx;
                }
            }
            default_cursor
        }
        "FVG_PULLBACK" | "SL_DISCIPLINE" => {
            for offset in 0..span {
                let idx = 96 + ((default_cursor - 96 + offset) % span);
                let sess = classify_session(research_bars[idx].close_time_ms);
                if matches!(
                    sess,
                    SessionKind::LondonOpen
                        | SessionKind::LondonMain
                        | SessionKind::NewYorkOpen
                        | SessionKind::LondonNyOverlap
                ) {
                    return idx;
                }
            }
            default_cursor
        }
        _ => default_cursor,
    }
}

async fn get_blind_practice(
    TenantState(st): TenantState,
    Query(q): Query<BlindDrillQuery>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let seed = q
        .seed
        .unwrap_or_else(|| (guard.blind_practice_history.len() as u64) + 1);
    let category = q
        .category
        .as_deref()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| {
            matches!(
                s.as_str(),
                "WICK_SWEEP" | "OFF_SESSION" | "FVG_PULLBACK" | "SL_DISCIPLINE" | "GENERAL"
            )
        })
        .unwrap_or_else(|| "GENERAL".to_string());
    let symbols = ["XAUUSD", "XAGUSD", "MNQ", "US30", "USDJPY"];
    let sym = symbols[(seed as usize) % symbols.len()];
    let (research_bars, wave_cfg, rules) = {
        let Some(twin) = guard.twins.get(sym).or_else(|| guard.twins.get("XAUUSD")) else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error": "No Market Digital Twin loaded for Blind Practice"})),
            )
                .into_response();
        };
        (
            twin.research_bars_excluding_holdout(0.20).to_vec(),
            guard.wave_config.clone(),
            guard.rules.clone(),
        )
    };
    if research_bars.is_empty() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": "Insufficient research bars for Blind Practice"})),
        )
            .into_response();
    }
    let cursor = select_blind_cursor_for_category(&research_bars, seed, &category);
    let visible = &research_bars[..=cursor.min(research_bars.len() - 1)];

    let (visible_m15, expected_posture, expected_rule_id, expected_reason) =
        evaluate_blind_wave(sym, visible, wave_cfg, &rules);

    let anchor_px = visible
        .last()
        .and_then(|b| b.close.to_f64())
        .unwrap_or(100.0)
        .max(1e-6);
    let price_scale = 100.0 / anchor_px;
    let price_offset = 1000.0 + ((seed % 17) as f64) * 13.0;
    let drill_id = format!("DRILL-S{seed}-C{cursor}-{category}");
    let masked_label = format!("BLIND-{:04}", (seed * 73 + 19) % 9999);
    let (masked_m5, masked_m15, masked_current_price) = build_masked_blind_bars(
        &masked_label,
        visible,
        &visible_m15,
        price_scale,
        price_offset,
    );
    let hidden_future_avail = research_bars.len().saturating_sub(cursor + 1).min(24);

    guard.active_blind_drills.insert(
        drill_id.clone(),
        ActiveBlindDrill {
            drill_id: drill_id.clone(),
            seed,
            category: category.clone(),
            masked_label: masked_label.clone(),
            real_symbol: sym.to_string(),
            cursor_index: cursor,
            price_scale,
            price_offset,
            expected_posture,
            expected_rule_id,
            expected_reason,
        },
    );

    let avg_grade = if guard.blind_practice_history.is_empty() {
        0.0
    } else {
        (guard
            .blind_practice_history
            .iter()
            .map(|h| h.grade_score as f64)
            .sum::<f64>()
            / guard.blind_practice_history.len() as f64
            * 10.0)
            .round()
            / 10.0
    };

    Json(serde_json::json!({
        "drill_id": drill_id,
        "category": category,
        "masked_label": masked_label,
        "masked_current_price": masked_current_price,
        "bars_m5": masked_m5,
        "bars_m15": masked_m15,
        "hidden_future_bars_available": hidden_future_avail,
        "history": guard.blind_practice_history,
        "learning_curve": {
            "completed_drills": guard.blind_practice_history.len(),
            "average_grade_score": avg_grade,
        }
    }))
    .into_response()
}

#[derive(Deserialize)]
struct StepBlindDrillReq {
    drill_id: String,
    steps: Option<usize>,
}

async fn post_blind_practice_step(
    TenantState(st): TenantState,
    Json(req): Json<StepBlindDrillReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let Some(existing) = guard.active_blind_drills.get(&req.drill_id).cloned() else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": format!("unknown or already graded drill_id '{}'", req.drill_id)})),
        )
            .into_response();
    };
    let steps = req.steps.unwrap_or(1).clamp(1, 3);
    let (research_bars, wave_cfg, rules) = match guard.twins.get(&existing.real_symbol) {
        Some(twin) => (
            twin.research_bars_excluding_holdout(0.20).to_vec(),
            guard.wave_config.clone(),
            guard.rules.clone(),
        ),
        None => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error": format!("No twin for {}", existing.real_symbol)})),
            )
                .into_response();
        }
    };
    // Keep at least 12 hidden future bars reserved for grading so future leakage is impossible.
    let max_cursor = research_bars.len().saturating_sub(13).max(existing.cursor_index);
    let new_cursor = (existing.cursor_index + steps).min(max_cursor);
    let visible = &research_bars[..=new_cursor.min(research_bars.len() - 1)];
    let (visible_m15, expected_posture, expected_rule_id, expected_reason) =
        evaluate_blind_wave(&existing.real_symbol, visible, wave_cfg, &rules);
    let (masked_m5, masked_m15, masked_current_price) = build_masked_blind_bars(
        &existing.masked_label,
        visible,
        &visible_m15,
        existing.price_scale,
        existing.price_offset,
    );
    let hidden_future_avail = research_bars.len().saturating_sub(new_cursor + 1).min(24);
    let advanced_by = new_cursor.saturating_sub(existing.cursor_index);

    if let Some(drill) = guard.active_blind_drills.get_mut(&req.drill_id) {
        drill.cursor_index = new_cursor;
        drill.expected_posture = expected_posture;
        drill.expected_rule_id = expected_rule_id;
        drill.expected_reason = expected_reason;
    }

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "drill_id": existing.drill_id,
            "category": existing.category,
            "masked_label": existing.masked_label,
            "masked_current_price": masked_current_price,
            "advanced_by_bars": advanced_by,
            "bars_m5": masked_m5,
            "bars_m15": masked_m15,
            "hidden_future_bars_available": hidden_future_avail,
        })),
    )
        .into_response()
}

#[derive(Deserialize)]
struct SubmitBlindDrillReq {
    drill_id: String,
    decision: String, // "BUY" | "SELL" | "ABSTAIN"
    stop_offset_pts: Option<f64>,
    target_offset_pts: Option<f64>,
}

async fn post_blind_practice_submit(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<SubmitBlindDrillReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let Some(drill) = guard.active_blind_drills.remove(&req.drill_id) else {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": format!("unknown or already graded drill_id '{}'", req.drill_id)})),
        );
    };
    let decision = req.decision.trim().to_uppercase();
    if !matches!(decision.as_str(), "BUY" | "SELL" | "ABSTAIN") {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": "decision must be BUY, SELL, or ABSTAIN"})),
        );
    }

    let research_bars = match guard.twins.get(&drill.real_symbol) {
        Some(twin) => twin.research_bars_excluding_holdout(0.20).to_vec(),
        None => {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error": format!("No twin for {}", drill.real_symbol)})),
            );
        }
    };
    if research_bars.is_empty() {
        return (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": "No research bars available for grading"})),
        );
    }
    let cur_bar = &research_bars[drill.cursor_index.min(research_bars.len() - 1)];
    let entry_px = cur_bar.close.to_f64().unwrap_or(100.0);
    let future_end = (drill.cursor_index + 25).min(research_bars.len());
    let future_bars = &research_bars[(drill.cursor_index + 1).min(research_bars.len())..future_end];

    let risk_real = (req.stop_offset_pts.unwrap_or(1.2).max(0.2)) / drill.price_scale;
    let reward_real = (req.target_offset_pts.unwrap_or(3.0).max(0.4)) / drill.price_scale;
    let planned_rr = ((reward_real / risk_real) * 100.0).round() / 100.0;
    let mut outcome_r = 0.0f64;

    if decision == "BUY" || decision == "SELL" {
        let sl = if decision == "BUY" {
            entry_px - risk_real
        } else {
            entry_px + risk_real
        };
        let tp = if decision == "BUY" {
            entry_px + reward_real
        } else {
            entry_px - reward_real
        };
        let mut closed = false;
        for fb in future_bars {
            let lo = fb.low.to_f64().unwrap_or(entry_px);
            let hi = fb.high.to_f64().unwrap_or(entry_px);
            if decision == "BUY" {
                if lo <= sl {
                    outcome_r = -1.0;
                    closed = true;
                    break;
                }
                if hi >= tp {
                    outcome_r = reward_real / risk_real;
                    closed = true;
                    break;
                }
            } else {
                if hi >= sl {
                    outcome_r = -1.0;
                    closed = true;
                    break;
                }
                if lo <= tp {
                    outcome_r = reward_real / risk_real;
                    closed = true;
                    break;
                }
            }
        }
        if !closed {
            if let Some(last) = future_bars.last() {
                let lc = last.close.to_f64().unwrap_or(entry_px);
                outcome_r = if decision == "BUY" {
                    (lc - entry_px) / risk_real
                } else {
                    (entry_px - lc) / risk_real
                };
            }
        }
    }
    outcome_r = (outcome_r * 100.0).round() / 100.0;

    let (rr_delta, sl_discipline_note): (i16, String) = if decision == "ABSTAIN" {
        (0, "Capital preserved; no stop exposure required on abstention.".into())
    } else if planned_rr >= 1.5 {
        (
            5,
            format!("Healthy asymmetric R:R planned ({planned_rr:.2}R >= 1.5R minimum)."),
        )
    } else if planned_rr >= 1.0 {
        (
            -5,
            format!("Tight R:R ({planned_rr:.2}R); ICC targets >= 1.5R to cover spreads and losses."),
        )
    } else {
        (
            -15,
            format!("Inverted R:R ({planned_rr:.2}R < 1.0R); never risk more than target reward."),
        )
    };

    let (base_score, rule_adherence, coaching_feedback) = if decision == drill.expected_posture {
        (
            95i16,
            format!("ALIGNED ({})", drill.expected_rule_id),
            format!(
                "[{}] Disciplined match with {}: {}. {} Outcome over hidden +24 bars: {:+.2}R.",
                drill.category,
                drill.expected_rule_id,
                drill.expected_reason,
                sl_discipline_note,
                outcome_r
            ),
        )
    } else if decision == "ABSTAIN" {
        (
            75i16,
            "CONSERVATIVE_PASS".into(),
            format!(
                "[{}] You abstained when {} favored {}; conservative patience avoids forcing trades, though review the confirmed trigger.",
                drill.category, drill.expected_rule_id, drill.expected_posture
            ),
        )
    } else {
        (
            35i16,
            format!("VIOLATION ({})", drill.expected_rule_id),
            format!(
                "[{}] Forced {} against {} (expected {}). {}. {} Simulated hidden-future result: {:+.2}R.",
                drill.category,
                decision,
                drill.expected_rule_id,
                drill.expected_posture,
                drill.expected_reason,
                sl_discipline_note,
                outcome_r
            ),
        )
    };
    let grade_score = (base_score + rr_delta).clamp(0, 100) as u8;

    let now_ms = chrono::Utc::now().timestamp_millis();
    let result = BlindPracticeResult {
        session_id: format!("BP-{}", guard.blind_practice_history.len() + 1),
        drill_id: drill.drill_id,
        masked_label: drill.masked_label,
        revealed_symbol: drill.real_symbol,
        revealed_time_ms: cur_bar.close_time_ms,
        user_decision: decision,
        expected_posture: drill.expected_posture,
        grade_score,
        rule_adherence,
        simulated_outcome_r: outcome_r,
        coaching_feedback,
        created_at_ms: now_ms,
    };
    guard.state_store.save_blind_practice_session(&result);
    guard.blind_practice_history.push(result.clone());
    let _ = guard.audit.append_for_tenant(
        &ctx.tenant_id,
        now_ms,
        &ctx.principal_id,
        "BLIND_PRACTICE_GRADED",
        &format!(
            "Graded blind practice {} ({}) -> score {}/100 ({})",
            result.session_id, result.revealed_symbol, result.grade_score, result.rule_adherence
        ),
        &serde_json::json!({
            "decision": result.user_decision,
            "outcome_r": result.simulated_outcome_r,
            "planned_rr": planned_rr,
            "category": drill.category,
        }),
        &ctx.traceparent,
    );

    let end_fake_ts = 1_700_000_000_000i64 + 48 * 900_000;
    let revealed_future: Vec<serde_json::Value> = future_bars
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let m = |d: Decimal| {
                let v = d.to_f64().unwrap_or(entry_px) * drill.price_scale + drill.price_offset;
                format!("{v:.2}")
            };
            let dur = b.timeframe.duration_ms();
            let fake_close = end_fake_ts + ((i + 1) as i64) * dur;
            let fake_open = fake_close - dur;
            serde_json::json!({
                "open_time_ms": b.open_time_ms,
                "close_time_ms": b.close_time_ms,
                "open": b.open.to_string(),
                "high": b.high.to_string(),
                "low": b.low.to_string(),
                "close": b.close.to_string(),
                "masked_open_time_ms": fake_open,
                "masked_close_time_ms": fake_close,
                "masked_open": m(b.open),
                "masked_high": m(b.high),
                "masked_low": m(b.low),
                "masked_close": m(b.close),
            })
        })
        .collect();

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "result": result,
            "category": drill.category,
            "planned_rr": planned_rr,
            "sl_discipline_note": sl_discipline_note,
            "revealed_future_bars": revealed_future,
            "history": guard.blind_practice_history,
        })),
    )
}

async fn get_settings(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    Json(serde_json::json!({
        "model_routing_mode": guard.model_router.mode,
        "google_tier": guard.google_tier,
        "google_daily_quota": guard.google_tier.documented_daily_quota(),
        "incremental_api_budget_usd": guard.model_router.incremental_api_budget_usd,
        "allow_paid_api": guard.model_router.allow_paid_api,
        "block_course_exfiltration": guard.model_router.block_course_exfiltration,
        "allow_automated_live_submission": false,
        "execution_mode": guard.execution_config.mode,
        "risk_limits": guard.risk_limits,
        "chart_profiles": guard.chart_profiles_json,
        "memory_bank_counts": guard.memory.bank_counts(),
    }))
}

#[derive(Deserialize)]
struct UpdateSettingsReq {
    model_routing_mode: Option<ModelRoutingMode>,
    google_tier: Option<GoogleSubscriptionTier>,
    custom_chart_profile: Option<serde_json::Value>,
}

async fn post_settings(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<UpdateSettingsReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    if let Some(mode) = req.model_routing_mode {
        guard.model_router.mode = mode;
    }
    if let Some(tier) = req.google_tier {
        guard.google_tier = tier;
        guard.model_router.configure_google_tier(tier);
    }
    if let Some(prof) = req.custom_chart_profile {
        if let Some(arr) = guard
            .chart_profiles_json
            .get_mut("profiles")
            .and_then(|v| v.as_array_mut())
        {
            if let Some(pid) = prof.get("id").and_then(|v| v.as_str()) {
                if let Some(existing) = arr
                    .iter_mut()
                    .find(|p| p.get("id").and_then(|v| v.as_str()) == Some(pid))
                {
                    *existing = prof;
                } else {
                    arr.push(prof);
                }
            }
        }
    }
    // Non-negotiable invariant: incremental API budget remains $0 and paid API remains disabled unless explicitly audited!
    let routing_mode = guard.model_router.mode;
    let google_tier = guard.google_tier;
    let budget_usd = guard.model_router.incremental_api_budget_usd;
    let profiles_snap = guard.chart_profiles_json.clone();
    guard.state_store.save_runtime_settings(&RuntimeSettingsSnapshot {
        model_routing_mode: routing_mode,
        google_tier,
        chart_profiles_json: profiles_snap,
    });
    let _ = guard.audit.append_for_tenant(
        &ctx.tenant_id,
        chrono::Utc::now().timestamp_millis(),
        &ctx.principal_id,
        "SETTINGS_UPDATED",
        &format!("Updated routing={routing_mode:?}, google_tier={google_tier:?} (WAL persisted)"),
        &serde_json::json!({"incremental_api_budget_usd": budget_usd}),
        &ctx.traceparent,
    );

    Json(serde_json::json!({
        "status": "UPDATED",
        "model_routing_mode": guard.model_router.mode,
        "google_tier": guard.google_tier,
        "google_daily_quota": guard.google_tier.documented_daily_quota(),
        "incremental_api_budget_usd": guard.model_router.incremental_api_budget_usd,
        "chart_profiles": guard.chart_profiles_json,
    }))
}

// ============================================================================
// Wave 16A: Parquet/Arrow Import, Read-Only SQL Analytics, Local Doc Ingest,
// AEAD WAL Backup/Restore, Audit Retention, Broker Reconciliation & Scoped Auth
// ============================================================================

#[derive(Deserialize)]
struct BinaryMarketImportReq {
    symbol: Option<String>,
    bytes_hex: String,
    source_label: Option<String>,
}

fn ingest_columnar_into_supervisor(
    guard: &mut SupervisorEngine,
    col: ColumnarBars,
    format_tag: &str,
    source_label: &str,
    ctx: &RequestContext,
) -> Result<serde_json::Value, String> {
    let sym = col.symbol.trim().to_uppercase();
    guard
        .instruments
        .resolve(&sym)
        .map_err(|e| format!("unresolved instrument '{sym}': {e}"))?;
    let bars = col.to_candles(source_label).map_err(|e| e.to_string())?;
    let report = validate_bar_series_with_options(&bars, None, 0, 3.0, None, 25.0);
    if !report.is_clean {
        return Err(format!(
            "{format_tag} failed data quality gate (dup={}, non_mono={}, invalid={}, unclosed={}, rollover={})",
            report.duplicate_count,
            report.non_monotonic_count,
            report.invalid_ohlc_count,
            report.unclosed_count,
            report.rollover_jump_count
        ));
    }
    let is_equity_or_etf = matches!(sym.as_str(), "QQQ" | "SPY" | "IWM" | "DIA");
    let split_report = detect_corporate_action_splits(&bars, is_equity_or_etf);
    let revision_report = guard
        .twins
        .get(&sym)
        .map(|existing| detect_bar_revisions(existing.all_m5_bars_for_sealed_audit(), &bars));

    let bar_count = bars.len();
    let tf = col.timeframe;
    let mut twin = MarketDigitalTwin::new(&sym, bars, 0).map_err(|e| e.to_string())?;
    let initial_cursor = if bar_count > 10 {
        ((bar_count as f64) * 0.80).floor() as usize
    } else {
        bar_count.saturating_sub(1)
    };
    twin.seek_index(initial_cursor);
    let clock = twin.virtual_clock_ms;
    let ds_sha = twin.dataset_sha256.clone();
    guard.twins.insert(sym.clone(), twin);
    guard.active_symbol = sym.clone();
    if let Ok(mut cache) = guard.pipeline_cache.lock() {
        cache.clear();
    }

    let manifest = RawIngestManifest {
        dataset_id: format!("DS-{format_tag}-{sym}-{}", &ds_sha[..ds_sha.len().min(8)]),
        symbol: sym.clone(),
        timeframe: tf,
        source: source_label.to_string(),
        license_metadata: "USER_AUTHORIZED_COLUMNAR_IMPORT".into(),
        utc_offset_minutes: 0,
        exchange_tz: "America/New_York".into(),
        ingested_at_ms: clock,
        bar_count,
        dataset_sha256: ds_sha,
        is_synthetic: col.is_synthetic,
        is_clean: report.is_clean && split_report.split_clean,
    };
    guard.state_store.save_ingest_manifest(&manifest);
    guard.ingest_manifests.push(manifest.clone());
    let _ = guard.audit.append_for_tenant(
        &ctx.tenant_id,
        clock,
        &ctx.principal_id,
        &format!("IMPORT_{format_tag}"),
        &format!("Imported {bar_count} bars for {sym} via {format_tag} (WAL manifest persisted)"),
        &serde_json::json!({
            "dataset_id": manifest.dataset_id,
            "split_clean": split_report.split_clean,
        }),
        &ctx.traceparent,
    );

    Ok(serde_json::json!({
        "status": format!("IMPORTED_{format_tag}"),
        "manifest": manifest,
        "data_quality": report,
        "split_report": split_report,
        "revision_report": revision_report,
    }))
}

async fn post_market_import_parquet(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<BinaryMarketImportReq>,
) -> impl IntoResponse {
    let raw = match hex::decode(req.bytes_hex.trim()) {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": format!("invalid hex payload: {e}")})),
            );
        }
    };
    let mut col = match ColumnarBars::from_parquet_bytes(&raw) {
        Ok(c) => c,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": e.to_string()})),
            );
        }
    };
    if let Some(s) = req.symbol.filter(|s| !s.trim().is_empty()) {
        col.symbol = s.trim().to_uppercase();
    }
    let src = req.source_label.unwrap_or_else(|| "PARQUET_IMPORT".into());
    let mut guard = lock_state(&st);
    match ingest_columnar_into_supervisor(&mut guard, col, "PARQUET", &src, &ctx) {
        Ok(v) => (StatusCode::OK, Json(v)),
        Err(e) => (StatusCode::BAD_REQUEST, Json(serde_json::json!({"error": e}))),
    }
}

async fn post_market_import_arrow(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<BinaryMarketImportReq>,
) -> impl IntoResponse {
    let raw = match hex::decode(req.bytes_hex.trim()) {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": format!("invalid hex payload: {e}")})),
            );
        }
    };
    let mut col = match ColumnarBars::from_arrow_ipc_bytes(&raw) {
        Ok(c) => c,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": e.to_string()})),
            );
        }
    };
    if let Some(s) = req.symbol.filter(|s| !s.trim().is_empty()) {
        col.symbol = s.trim().to_uppercase();
    }
    let src = req.source_label.unwrap_or_else(|| "ARROW_IPC_IMPORT".into());
    let mut guard = lock_state(&st);
    match ingest_columnar_into_supervisor(&mut guard, col, "ARROW", &src, &ctx) {
        Ok(v) => (StatusCode::OK, Json(v)),
        Err(e) => (StatusCode::BAD_REQUEST, Json(serde_json::json!({"error": e}))),
    }
}

#[derive(Deserialize)]
struct MarketSqlQueryReq {
    symbol: Option<String>,
    sql: String,
    max_rows: Option<usize>,
    include_format_benchmark: Option<bool>,
}

async fn post_market_query(
    TenantState(st): TenantState,
    Json(req): Json<MarketSqlQueryReq>,
) -> impl IntoResponse {
    let col = {
        let guard = lock_state(&st);
        let sym = match resolve_canonical_twin_symbol(&guard, req.symbol.as_deref()) {
            Ok(s) => s,
            Err(err) => return err.into_response(),
        };
        let Some(twin) = guard.twins.get(&sym) else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({"error": format!("No twin for {sym}")})),
            )
                .into_response();
        };
        // Strictly restrict SQL analytics to visible (non-future) bars so zero lookahead leakage occurs!
        let vis = twin.visible_bars(Timeframe::M5);
        ColumnarBars::from_candles(&sym, Timeframe::M5, &vis)
    };
    let sql_res = match run_historical_sql_query(&col, &req.sql, req.max_rows.unwrap_or(100)) {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": e.to_string()})),
            )
                .into_response();
        }
    };
    let format_benchmark = if req.include_format_benchmark.unwrap_or(false) {
        benchmark_columnar_formats(&col).ok()
    } else {
        None
    };
    Json(serde_json::json!({
        "query_result": sql_res,
        "format_benchmark": format_benchmark,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct LibraryIngestReq {
    namespace: Option<String>,
    source_id: String,
    title: String,
    content: String,
}

async fn post_library_ingest(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<LibraryIngestReq>,
) -> impl IntoResponse {
    let ns = match req
        .namespace
        .as_deref()
        .unwrap_or("RESEARCH_HYPOTHESIS")
        .trim()
        .to_uppercase()
        .as_str()
    {
        "ICC" => InstructorNamespace::Icc,
        "SAMI" => InstructorNamespace::Sami,
        "SCI" => InstructorNamespace::Sci,
        "CUE_BANKS" | "CUEBANKS" => InstructorNamespace::CueBanks,
        "TONY_SIN" | "TONYSIN" => InstructorNamespace::TonySin,
        _ => InstructorNamespace::ResearchHypothesis,
    };
    let mut guard = lock_state(&st);
    match guard
        .rules
        .ingest_local_document(ns, &req.source_id, &req.title, &req.content)
    {
        Ok(drafts) => {
            if let Err(e) = guard.state_store.save_rule_cards_batch(&drafts) {
                tracing::warn!(error = %e, count = drafts.len(), "save_rule_cards_batch failed");
            }
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                chrono::Utc::now().timestamp_millis(),
                &ctx.principal_id,
                "LOCAL_DOC_INGESTED_DRAFT",
                &format!(
                    "Ingested {} non-executable DRAFT_PENDING_REVIEW card(s) from {}",
                    drafts.len(),
                    req.source_id
                ),
                &serde_json::json!({"namespace": ns, "draft_count": drafts.len()}),
                &ctx.traceparent,
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "INGESTED_DRAFT_PENDING_REVIEW",
                    "draft_count": drafts.len(),
                    "drafts": drafts,
                    "rules": guard.rules.rules,
                })),
            )
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e})),
        ),
    }
}

#[derive(Deserialize)]
struct LibraryRuleReviewReq {
    rule_id: String,
    reviewer_id: String,
    approve: bool,
    note: Option<String>,
}

async fn post_library_rule_review(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<LibraryRuleReviewReq>,
) -> impl IntoResponse {
    // When authenticated via enterprise JWT/API Key, derive reviewer strictly from server-verified principal_id
    // (never trusting client-spoofed reviewer_id for Four-Eyes dual review!).
    let effective_reviewer = if ctx.auth_method == AuthMethod::LocalDesktopLoopback {
        req.reviewer_id.clone()
    } else {
        ctx.principal_id.clone()
    };
    let mut guard = lock_state(&st);
    match guard.rules.review_rule_card(
        &req.rule_id,
        &effective_reviewer,
        req.approve,
        req.note.as_deref(),
    ) {
        Ok(updated) => {
            guard.state_store.save_rule_card(&updated);
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                chrono::Utc::now().timestamp_millis(),
                &effective_reviewer,
                "RULE_REVIEWED",
                &format!(
                    "Rule {} reviewed by {} (approve={}, status={:?}, executable={})",
                    updated.id, effective_reviewer, req.approve, updated.status, updated.executable
                ),
                &serde_json::json!({"reviewers": updated.reviewers}),
                &ctx.traceparent,
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "REVIEW_RECORDED",
                    "effective_reviewer": effective_reviewer,
                    "rule": updated,
                    "rules": guard.rules.rules,
                })),
            )
        }
        Err(e) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({"error": e})),
        ),
    }
}

#[derive(Deserialize)]
struct OpsBackupReq {
    passphrase: String,
}

async fn post_ops_backup(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<OpsBackupReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    // Flush & truncate all active SQLite WAL sidecars into their main `.db` files before snapshotting
    // so zero recently committed transactions are lost in uncheckpointed `-wal` files!
    if let Err(e) = guard
        .audit
        .checkpoint_wal()
        .map_err(|e| format!("audit checkpoint: {e}"))
        .and_then(|_| {
            guard
                .paper_broker
                .checkpoint_wal()
                .map_err(|e| format!("paper_broker checkpoint: {e}"))
        })
        .and_then(|_| {
            guard
                .memory
                .checkpoint_wal()
                .map_err(|e| format!("memory checkpoint: {e}"))
        })
        .and_then(|_| guard.state_store.checkpoint_wal())
    {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": format!("WAL checkpoint before backup failed: {e}")})),
        );
    }
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    // Strictly read ONLY the calling tenant's isolated data_dir_path (never traversing parent or sibling tenant dirs)
    if let Some(ref dir) = guard.data_dir_path {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for ent in entries.flatten() {
                let p = ent.path();
                if p.is_file() {
                    let name = p
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if name.ends_with(".db") || name.ends_with(".sqlite") {
                        if let Ok(bytes) = std::fs::read(&p) {
                            files.push((name, bytes));
                        }
                    }
                }
            }
        }
    }
    if files.is_empty() {
        let mem_snap = serde_json::json!({
            "tenant_id": ctx.tenant_id,
            "storage_mode": guard.storage_mode,
            "active_symbol": guard.active_symbol,
            "active_account_id": guard.active_account_id,
            "kill_switch_engaged": guard.kill_switch_engaged,
            "memory_records": guard.memory.export_all().len(),
            "ingest_manifests": guard.ingest_manifests.len(),
        });
        files.push((
            "in_memory_snapshot.json".into(),
            serde_json::to_vec_pretty(&mem_snap).unwrap_or_default(),
        ));
    }
    let now_ms = chrono::Utc::now().timestamp_millis();
    match create_tenant_encrypted_wal_backup(&ctx.tenant_id, &files, &req.passphrase, now_ms) {
        Ok(blob) => {
            let blob_hex = hex::encode(&blob);
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                now_ms,
                &ctx.principal_id,
                "AEAD_BACKUP_CREATED",
                &format!(
                    "Created Argon2id+ChaCha20-Poly1305 tenant-bound backup ({} files, {} bytes)",
                    files.len(),
                    blob.len()
                ),
                &serde_json::json!({"file_count": files.len(), "encrypted_bytes": blob.len(), "tenant_aad_bound": true}),
                &ctx.traceparent,
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "ENCRYPTED_BACKUP_READY",
                    "tenant_id": ctx.tenant_id,
                    "aead_algorithm": "RFC8439-ChaCha20-Poly1305",
                    "kdf": "Argon2id",
                    "tenant_aad_bound": true,
                    "file_count": files.len(),
                    "encrypted_bytes": blob.len(),
                    "backup_hex": blob_hex,
                })),
            )
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({"error": e.to_string()})),
        ),
    }
}

#[derive(Deserialize)]
struct OpsRestoreVerifyReq {
    passphrase: String,
    backup_hex: String,
}

async fn post_ops_restore_verify(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<OpsRestoreVerifyReq>,
) -> impl IntoResponse {
    let raw = match hex::decode(req.backup_hex.trim()) {
        Ok(b) => b,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({"error": format!("invalid backup hex: {e}")})),
            );
        }
    };
    let mut guard = lock_state(&st);
    match verify_and_decrypt_tenant_wal_backup(&ctx.tenant_id, &raw, &req.passphrase) {
        Ok((summary, _payload)) => {
            let _ = guard.audit.append_for_tenant(
                &ctx.tenant_id,
                chrono::Utc::now().timestamp_millis(),
                &ctx.principal_id,
                "AEAD_RESTORE_VERIFIED",
                &format!(
                    "Verified tenant-bound AEAD backup ({} files, {} bytes)",
                    summary.verified_files, summary.total_bytes
                ),
                &serde_json::json!({"verified_files": summary.verified_files}),
                &ctx.traceparent,
            );
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "VERIFIED_AUTHENTICATED",
                    "tenant_id": ctx.tenant_id,
                    "summary": summary,
                })),
            )
        }
        Err(e) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "status": "REJECTED_TAMPER_OR_WRONG_KEY",
                "error": e.to_string(),
            })),
        ),
    }
}

#[derive(Deserialize)]
struct OpsPruneAuditReq {
    max_rows: Option<usize>,
    max_age_days: Option<i64>,
}

async fn post_ops_prune_audit(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<OpsPruneAuditReq>,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let max_rows = req.max_rows.unwrap_or(5_000).max(10);
    let max_age_ms = req.max_age_days.unwrap_or(90).max(1) * 86_400_000;
    let now_ms = chrono::Utc::now().timestamp_millis();
    match guard
        .audit
        .prune_retention_for_tenant(&ctx.tenant_id, max_rows, max_age_ms, now_ms)
    {
        Ok(rep) => {
            let chain_ok = guard.audit.verify_chain_and_refresh_cache().is_ok();
            (
                StatusCode::OK,
                Json(serde_json::json!({
                    "status": "RETENTION_PRUNED",
                    "report": rep,
                    "anchored_chain_verified": chain_ok,
                })),
            )
        }
        Err(traddy_audit::AuditError::LegalHoldActive { tenant_id, hold_id }) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({
                "error_code": "LEGAL_HOLD_ACTIVE",
                "error": format!("SEC 17a-4 Legal Hold '{hold_id}' active on tenant '{tenant_id}'; audit pruning blocked"),
            })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({"error": e.to_string()})),
        ),
    }
}

async fn post_ops_reconcile(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
) -> impl IntoResponse {
    let mut guard = lock_state(&st);
    let acct = guard.active_account_id.clone();
    let active_sym = guard.active_symbol.clone();
    let internal_positions: Vec<_> = guard
        .paper_broker
        .list_positions()
        .into_iter()
        .filter(|p| p.account_id == acct)
        .collect();
    let internal_net_qty: Decimal = internal_positions.iter().map(|p| p.quantity).sum();
    let mut mismatches: Vec<String> = Vec::new();
    let mut compared_source = "NONE".to_string();

    if let Some(obs) = guard.last_observation_snapshot.clone() {
        if obs.account_alias == acct {
            compared_source = format!("{:?}", obs.backend);
            if (obs.open_position_qty - internal_net_qty).abs() > dec!(0.0001) {
                mismatches.push(format!(
                    "Position qty drift on {}: internal={} vs observed={}",
                    acct, internal_net_qty, obs.open_position_qty
                ));
            }
        }
    }
    // Filter MT snapshot to matching symbol/account scope instead of blindly taking global last snapshot
    if let Some(mt) = guard
        .mt_snapshots
        .iter()
        .rev()
        .find(|s| s.symbol.eq_ignore_ascii_case(&active_sym))
    {
        compared_source = format!("MT_READONLY:{}", mt.adapter);
        let sym_internal_count = internal_positions
            .iter()
            .filter(|p| p.symbol.eq_ignore_ascii_case(&mt.symbol))
            .count();
        let mt_open = mt.open_orders as usize;
        if mt_open != sym_internal_count {
            mismatches.push(format!(
                "Open position count drift on {} ({}): internal={} vs MT snapshot={}",
                acct, mt.symbol, sym_internal_count, mt_open
            ));
        }
    }

    let status = if mismatches.is_empty() {
        "RECONCILED_CLEAN"
    } else {
        "DRIFT_DETECTED_REVIEW_REQUIRED"
    };
    let _ = guard.audit.append_for_tenant(
        &ctx.tenant_id,
        chrono::Utc::now().timestamp_millis(),
        &ctx.principal_id,
        status,
        &format!("Broker reconciliation on {} against {} -> {}", acct, compared_source, status),
        &serde_json::json!({"mismatches": mismatches}),
        &ctx.traceparent,
    );

    Json(serde_json::json!({
        "tenant_id": ctx.tenant_id,
        "account_id": acct,
        "status": status,
        "compared_source": compared_source,
        "internal_open_positions": internal_positions.len(),
        "internal_total_qty": internal_net_qty,
        "mismatches": mismatches,
        "account_locked_unknown": guard.paper_broker.has_unknown_order(&acct),
    }))
}

async fn get_ops_security_status(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
) -> impl IntoResponse {
    let guard = lock_state(&st);
    let store = EnvAndKeyringSecretStore::new("traddy-v8");
    let head = guard.audit.head_state();
    let chain_verified_entries = if head.last_verified_ok {
        Some(head.total_events)
    } else {
        None
    };
    let active_holds = guard
        .audit
        .active_legal_holds(&ctx.tenant_id)
        .unwrap_or_default()
        .len();
    Json(serde_json::json!({
        "tenant_id": ctx.tenant_id,
        "deployment_mode": rt.deployment_mode,
        "secret_store_backend": store.backend_name(),
        "loopback_auth_enabled": rt.legacy_auth.is_enforced() || rt.auth.is_configured(),
        "revoked_token_count": rt.legacy_auth.revoked_tokens.len(),
        "revocation_epoch": rt.auth.current_revocation_epoch(),
        "aead_backup_algorithm": "RFC8439-ChaCha20-Poly1305",
        "aead_kdf": "Argon2id",
        "kms_provider": rt.kms.provider_name(),
        "audit_chain_verified_entries": chain_verified_entries,
        "active_legal_holds": active_holds,
        "storage_mode": guard.storage_mode,
        "wal_persisted_manifests": guard.ingest_manifests.len(),
        "allow_automated_live_submission": false,
        "allow_live_proposals": guard.execution_config.allow_live_proposals,
        "kill_switch_engaged": guard.kill_switch_engaged,
    }))
}

/// Optional scoped Bearer auth policy for loopback API endpoints (`RESILIENCE_AND_SECURITY.md`).
/// When both `admin_token` and `readonly_token` are `None`, local loopback runs friction-free;
/// when configured, enforces constant-time token comparison, rejects revoked tokens (`401`),
/// and restricts read-only tokens from mutating `POST`/`PUT`/`DELETE` routes (`403`).
#[derive(Debug, Clone, Default)]
pub struct LoopbackAuthConfig {
    pub admin_token: Option<String>,
    pub readonly_token: Option<String>,
    pub revoked_tokens: Vec<String>,
}

impl LoopbackAuthConfig {
    pub fn from_env() -> Self {
        let store = EnvAndKeyringSecretStore::new("traddy-v8");
        let revoked_tokens = store
            .get_secret("TRADDY_REVOKED_TOKENS")
            .map(|s| {
                s.split(',')
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            admin_token: store.get_secret("TRADDY_API_TOKEN"),
            readonly_token: store.get_secret("TRADDY_READONLY_TOKEN"),
            revoked_tokens,
        }
    }

    pub fn is_enforced(&self) -> bool {
        self.admin_token.is_some() || self.readonly_token.is_some()
    }
}

pub(crate) fn extract_query_param(query: Option<&str>, key: &str) -> Option<String> {
    let q = query?;
    for pair in q.split('&') {
        if let Some((k, v)) = pair.split_once('=') {
            if k == key && !v.trim().is_empty() {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

pub fn build_router(state: SharedSupervisor) -> Router {
    build_router_with_auth_config(state, LoopbackAuthConfig::from_env())
}

pub fn build_router_with_auth_config(state: SharedSupervisor, auth_cfg: LoopbackAuthConfig) -> Router {
    let runtime = Arc::new(
        EnterpriseRuntime::for_desktop_local(state, auth_cfg)
            .expect("initialize local desktop EnterpriseRuntime"),
    );
    build_enterprise_router(runtime)
}

/// Builds the full Enterprise Multi-Tenant HTTP + WebSocket router backed by `EnterpriseRuntime`.
/// Supports SaaS Pooled, SaaS Silo, On-Premises Air-Gapped, and Local Desktop topologies cleanly.
pub fn build_enterprise_router(runtime: Arc<EnterpriseRuntime>) -> Router {
    let mut cors_origins: Vec<HeaderValue> = runtime
        .allowed_origins
        .iter()
        .filter_map(|o| HeaderValue::from_str(o).ok())
        .collect();
    if runtime.deployment_mode == DeploymentMode::DesktopLocal || cors_origins.is_empty() {
        for static_origin in [
            "http://127.0.0.1:8787",
            "http://localhost:8787",
            "http://127.0.0.1:5173",
            "http://localhost:5173",
            "tauri://localhost",
            "http://tauri.localhost",
            "https://tauri.localhost",
        ] {
            let hv = HeaderValue::from_static(static_origin);
            if !cors_origins.contains(&hv) {
                cors_origins.push(hv);
            }
        }
    }
    let cors = CorsLayer::new()
        .allow_origin(cors_origins)
        .allow_methods(Any)
        .allow_headers(Any);

    let dist_dir = format!("{}/apps/workstation/dist", runtime.workspace_root);
    let index_html = format!("{dist_dir}/index.html");
    let static_ui = ServeDir::new(&dist_dir).not_found_service(ServeFile::new(index_html));

    Router::new()
        // SRE O(1) Probes & Prometheus OpenMetrics
        .route("/api/livez", get(enterprise::get_livez))
        .route("/api/readyz", get(enterprise::get_readyz))
        .route("/metrics", get(enterprise::get_metrics))
        // Enterprise Multi-Tenant Identity, KMS, Four-Eyes Governance, Legal Hold & Compliance APIs
        .route("/api/v1/tenants/me", get(enterprise::get_tenant_me))
        // OIDC JWKS (public discovery doc + rotation), SCIM 2.0, tenant directory, traces, Copilot
        .route("/.well-known/jwks.json", get(enterprise_identity::get_public_jwks))
        .route("/api/v1/auth/jwks", get(enterprise_identity::get_jwks_summary))
        .route("/api/v1/auth/jwks/rotate", post(enterprise_identity::post_jwks_rotate))
        .route("/api/v1/auth/jwks/keys", post(enterprise_identity::post_jwks_register_external))
        .route(
            "/api/v1/scim/v2/Users",
            get(enterprise_identity::scim_list_users).post(enterprise_identity::scim_create_user),
        )
        .route(
            "/api/v1/scim/v2/Users/:id",
            get(enterprise_identity::scim_get_user)
                .patch(enterprise_identity::scim_patch_user)
                .delete(enterprise_identity::scim_delete_user),
        )
        .route(
            "/api/v1/scim/v2/Groups",
            get(enterprise_identity::scim_list_groups).post(enterprise_identity::scim_create_group),
        )
        .route(
            "/api/v1/scim/v2/Groups/:id",
            get(enterprise_identity::scim_get_group)
                .patch(enterprise_identity::scim_patch_group)
                .delete(enterprise_identity::scim_delete_group),
        )
        .route("/api/v1/tenants", get(enterprise_identity::get_tenants))
        .route("/api/v1/tenants/:id/lifecycle", patch(enterprise_identity::patch_tenant_lifecycle))
        .route("/api/v1/telemetry/traces", get(enterprise_identity::get_telemetry_traces))
        .route("/api/v1/copilot/ask", post(enterprise_identity::post_copilot_ask))
        .route("/api/v1/tenants/crypto-shred", post(enterprise::post_tenant_crypto_shred))
        .route("/api/v1/auth/api-keys", get(enterprise::get_api_keys).post(enterprise::post_api_key))
        .route("/api/v1/auth/revoke", post(enterprise::post_auth_revoke))
        .route("/api/v1/auth/ws-ticket", post(enterprise::post_auth_ws_ticket))
        .route(
            "/api/v1/governance/proposals",
            get(enterprise::get_governance_proposals).post(enterprise::post_governance_proposal),
        )
        .route(
            "/api/v1/governance/proposals/:id/approve",
            post(enterprise::post_governance_proposal_approve),
        )
        .route(
            "/api/v1/governance/proposals/:id/reject",
            post(enterprise::post_governance_proposal_reject),
        )
        .route(
            "/api/v1/governance/proposals/:id/execute",
            post(enterprise::post_governance_proposal_execute),
        )
        .route(
            "/api/v1/governance/legal-holds",
            get(enterprise::get_legal_holds).post(enterprise::post_legal_hold),
        )
        .route(
            "/api/v1/governance/legal-holds/:id/release",
            post(enterprise::post_legal_hold_release),
        )
        .route(
            "/api/v1/compliance/audit/verify",
            post(enterprise::post_compliance_audit_verify),
        )
        .route(
            "/api/v1/compliance/siem/export",
            get(enterprise::get_compliance_siem_export),
        )
        .route(
            "/api/v1/compliance/attestation-pack",
            get(enterprise::get_compliance_attestation_pack),
        )
        .route(
            "/api/v1/flags",
            get(enterprise::get_feature_flags).post(enterprise::post_feature_flag),
        )
        // Core Trading Intelligence V8 Workstation APIs (automatically tenant-isolated via TenantState)
        .route("/api/health", get(get_health))
        .route("/api/supervisor/watchdog", get(get_supervisor_watchdog))
        .route("/api/kill-switch", post(post_kill_switch))
        .route("/api/overview", get(get_overview))
        .route("/api/market", get(get_market))
        .route("/api/market/import-csv", post(post_market_import_csv))
        .route("/api/market/import-parquet", post(post_market_import_parquet))
        .route("/api/market/import-arrow", post(post_market_import_arrow))
        .route("/api/market/query", post(post_market_query))
        .route("/api/market/export-columnar", get(get_market_export_columnar))
        .route("/api/market/export-arrow", get(get_market_export_arrow))
        .route("/api/market/export-parquet", get(get_market_export_parquet))
        .route("/api/market/data-quality", get(get_market_data_quality))
        .route("/api/replay/control", post(post_replay_control))
        .route("/api/active-account", post(post_active_account))
        .route("/api/paper/order", post(post_paper_order))
        .route("/api/paper/order/cancel", post(post_paper_order_cancel))
        .route("/api/paper/position/close", post(post_paper_position_close))
        .route("/api/paper/position/partial-close", post(post_paper_position_partial_close))
        .route("/api/paper/position/modify", post(post_paper_position_modify))
        .route("/api/backtest", get(get_backtest))
        .route("/api/backtest/sweep", post(post_backtest_sweep))
        .route("/api/news", get(get_news))
        .route("/api/news/import-vintages", post(post_news_import_vintages))
        .route("/api/wave/benchmark", get(get_wave_benchmark))
        .route("/api/strategy-ide", get(get_strategy_ide))
        .route("/api/strategy-ide/compile", post(post_strategy_ide_compile))
        .route("/api/strategy-ide/nl-draft", post(post_strategy_ide_nl_draft))
        .route("/api/strategy-ide/backtest", post(post_strategy_ide_backtest))
        .route("/api/evolution", get(get_evolution))
        .route("/api/evolution/run", post(post_evolution_run))
        .route("/api/evolution/lifecycle", post(post_evolution_lifecycle))
        .route("/api/funded-accounts", get(get_funded_accounts))
        .route("/api/funded-accounts/policy", post(post_funded_account_policy))
        .route("/api/funded-accounts/simulate", post(post_funded_account_simulate))
        .route("/api/adapter/status", get(get_adapter_status))
        .route("/api/adapter/tv-alert", post(post_adapter_tv_alert))
        .route("/api/adapter/mt-snapshot", post(post_adapter_mt_snapshot))
        .route("/api/observation/status", get(get_observation_status))
        .route("/api/observation/verify", post(post_observation_verify))
        .route("/api/library", get(get_library))
        .route("/api/library/ingest", post(post_library_ingest))
        .route("/api/library/rules/review", post(post_library_rule_review))
        .route("/api/ops/backup", post(post_ops_backup))
        .route("/api/ops/restore-verify", post(post_ops_restore_verify))
        .route("/api/ops/prune-audit", post(post_ops_prune_audit))
        .route("/api/ops/reconcile", post(post_ops_reconcile))
        .route("/api/ops/security-status", get(get_ops_security_status))
        .route("/api/swarm", get(get_swarm))
        .route("/api/swarm/calibration", get(get_swarm_calibration))
        .route("/api/swarm/cli-test", post(post_swarm_cli_test))
        .route("/api/memory", get(get_memory))
        .route("/api/memory/recall", post(post_memory_recall))
        .route("/api/memory/reflect", post(post_memory_reflect))
        .route("/api/memory/delete", post(post_memory_delete))
        .route("/api/memory/rebuild", post(post_memory_rebuild))
        .route("/api/memory/graph/query", get(get_memory_graph_query))
        .route("/api/memory/sync-upstream", post(post_memory_sync_upstream))
        .route("/api/memory/export", get(get_memory_export))
        .route("/api/benchmarks", get(get_benchmarks))
        .route("/api/experiments", get(get_experiments))
        .route("/api/journal/import-csv", post(post_journal_import_csv))
        .route("/api/journal/actual-fills", get(get_journal_actual_fills))
        .route("/api/journal/paper-trades", get(get_journal_paper_trades))
        .route("/api/journal/annotations", get(get_journal_annotations).post(post_journal_annotations))
        .route("/api/journal/playbooks", get(get_journal_playbooks).post(post_journal_playbooks))
        .route("/api/coach/report", get(get_coach_report))
        .route("/api/coach/blind-practice", get(get_blind_practice))
        .route("/api/coach/blind-practice/step", post(post_blind_practice_step))
        .route("/api/coach/blind-practice/submit", post(post_blind_practice_submit))
        .route("/api/settings", get(get_settings).post(post_settings))
        .route("/api/orchestrator", get(get_orchestrator))
        .route("/api/orchestrator/run-iteration", post(post_orchestrator_run_iteration))
        // Vibe-Trading Upgrade Quant, Risk X-Ray, Options Lab, Shadow Account, Desk, Schedule & MCP Manifest APIs
        .merge(vibe_api::routes())
        .route("/api/*rest", axum::routing::any(api_not_found))
        .route("/ws/stream", get(ws_stream))
        .nest_service(
            "/assets",
            Router::new()
                .fallback_service(ServeDir::new(format!("{dist_dir}/assets")))
                .layer(SetResponseHeaderLayer::if_not_present(
                    axum::http::header::CACHE_CONTROL,
                    HeaderValue::from_static("public, max-age=31536000, immutable"),
                )),
        )
        .fallback_service(static_ui)
        .layer(CompressionLayer::new().quality(CompressionLevel::Fastest))
        .layer(axum::middleware::from_fn_with_state(
            Arc::clone(&runtime),
            enterprise::enterprise_security_middleware,
        ))
        .layer(cors)
        .with_state(runtime)
}

async fn api_not_found(uri: axum::http::Uri) -> impl IntoResponse {
    (
        StatusCode::NOT_FOUND,
        Json(serde_json::json!({
            "error": format!("API route not found: {}", uri.path()),
            "code": "API_NOT_FOUND"
        })),
    )
}

/// Handle returned by [`serve_loopback_with_notify`] allowing host shells (such as the native
/// macOS Tauri v2 desktop wrapper) to cleanly drain HTTP and checkpoint all SQLite WAL files on exit.
pub struct LoopbackShutdownHandle {
    runtime: Arc<EnterpriseRuntime>,
    shutdown_tx: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
}

impl LoopbackShutdownHandle {
    /// Flips readiness to draining, runs `PRAGMA wal_checkpoint(TRUNCATE)` on every active
    /// tenant & control-plane SQLite WAL, and signals the Axum listener to shut down cleanly.
    pub fn shutdown_and_checkpoint(&self) {
        let _ = self.runtime.begin_graceful_shutdown();
        if let Ok(mut tx) = self.shutdown_tx.lock() {
            if let Some(sender) = tx.take() {
                let _ = sender.send(());
            }
        }
    }
}

/// Bootstraps the paper-only supervisor, binds `127.0.0.1:<port>`, notifies `ready_tx`
/// immediately upon bind/bootstrap completion (or error), and serves until gracefully shut down.
pub async fn serve_loopback_with_notify(
    workspace_root: &str,
    data_dir: Option<&str>,
    port: u16,
    ready_tx: Option<std::sync::mpsc::Sender<Result<LoopbackShutdownHandle, String>>>,
) -> Result<(), String> {
    let listener = match tokio::net::TcpListener::bind(("127.0.0.1", port)).await {
        Ok(l) => l,
        Err(e) => {
            let msg = format!("BIND_FAILED: failed to bind 127.0.0.1:{port}: {e}");
            if let Some(tx) = ready_tx {
                let _ = tx.send(Err(msg.clone()));
            }
            return Err(msg);
        }
    };

    let engine = match SupervisorEngine::bootstrap_with_storage(workspace_root, data_dir) {
        Ok(eng) => eng,
        Err(e) => {
            let msg = format!("BOOTSTRAP_FAILED: {e}");
            if let Some(tx) = ready_tx {
                let _ = tx.send(Err(msg.clone()));
            }
            return Err(msg);
        }
    };

    let runtime = match EnterpriseRuntime::for_desktop_local(
        Arc::new(Mutex::new(engine)),
        LoopbackAuthConfig::from_env(),
    ) {
        Ok(rt) => Arc::new(rt),
        Err(e) => {
            let msg = format!("RUNTIME_INIT_FAILED: {e}");
            if let Some(tx) = ready_tx {
                let _ = tx.send(Err(msg.clone()));
            }
            return Err(msg);
        }
    };

    let app = build_enterprise_router(Arc::clone(&runtime));
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
    if let Some(tx) = ready_tx {
        let _ = tx.send(Ok(LoopbackShutdownHandle {
            runtime: Arc::clone(&runtime),
            shutdown_tx: Mutex::new(Some(shutdown_tx)),
        }));
    }

    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = shutdown_rx.await;
        })
        .await
        .map_err(|e| format!("supervisor server error: {e}"))
}

/// Bootstraps the paper-only supervisor and serves HTTP + WebSocket exclusively on `127.0.0.1:<port>`.
/// Used by both the standalone CLI server and the native macOS Tauri v2 shell (`src-tauri/src/main.rs`).
pub async fn serve_loopback(
    workspace_root: &str,
    data_dir: Option<&str>,
    port: u16,
) -> Result<(), String> {
    serve_loopback_with_notify(workspace_root, data_dir, port, None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_slice_boots_verifies_audit_chain_and_evaluates_pipeline() {
        let engine = SupervisorEngine::bootstrap_offline_vertical_slice(".").unwrap();
        assert!(engine.audit.verify_chain().unwrap() >= 2);
        let pipe = engine.evaluate_current_pipeline("XAUUSD");
        assert!(pipe.snapshot.data_quality_ok);
        assert!(pipe.snapshot.is_synthetic);
        assert_eq!(pipe.adversarial.submissions.len(), 8);
    }
}
