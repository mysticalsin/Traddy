//! Idempotent Paper Broker Order State Machine, Live `PaperPosition` Ledger,
//! Bar-Step Order Book Matcher, SQLite WAL Crash Recovery, Fill Reconciliation,
//! and Expiring Manually-Reviewed Live-Order Proposal Builder.
//!
//! Safety invariants:
//! - Order FSM: Proposed -> Validated -> Accepted -> Partial -> Filled | Canceled | Rejected | Unknown.
//! - ANY order in `Unknown` state locks the account until explicitly reconciled (`reconcile_unknown`).
//! - Duplicate idempotency keys are strictly rejected (zero duplicate simulated orders).
//! - Live proposals expire on quote drift or timeout and ALWAYS require manual submission in the broker UI.
//! - Realized PnL, cash, open positions, EOD HWM, daily PnL, and winning days survive SQLite WAL restarts bit-for-bit.

use rusqlite::{params, Connection};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use thiserror::Error;
use traddy_domain::{
    Candle, InstrumentRegistry, InstrumentSpec, PositiveDecimal, Quote, Side, TenantId,
};
use traddy_tenancy::configure_sqlite_connection;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PaperBrokerError {
    #[error("duplicate idempotency key '{0}': order already recorded")]
    DuplicateIdempotencyKey(String),
    #[error("account '{0}' is locked due to an order in UNKNOWN state; reconcile before placing new orders")]
    UnknownOrderLock(String),
    #[error("order '{0}' not found")]
    OrderNotFound(String),
    #[error("position '{0}' not found")]
    PositionNotFound(String),
    #[error("invalid state transition from {0:?} to {1:?}")]
    InvalidTransition(PaperOrderState, PaperOrderState),
    #[error("live proposal expired or quote changed; re-review required")]
    ProposalExpiredOrStale,
    #[error("invalid order parameters: {0}")]
    InvalidOrder(String),
    #[error("storage error: {0}")]
    Storage(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PaperOrderState {
    Proposed,
    Validated,
    Accepted,
    Partial,
    Filled,
    Canceled,
    Rejected,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderType {
    Market,
    Limit,
    Stop,
}

/// Validated algebraic order specification making price-less Limit/Stop orders unrepresentable (ONT-05).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrderKind {
    Market,
    Limit { limit_price: PositiveDecimal },
    Stop { stop_price: PositiveDecimal },
}

impl OrderKind {
    pub fn from_parts(
        order_type: OrderType,
        price: Option<Decimal>,
    ) -> Result<Self, PaperBrokerError> {
        match order_type {
            OrderType::Market => Ok(OrderKind::Market),
            OrderType::Limit => {
                let raw = price.ok_or_else(|| {
                    PaperBrokerError::InvalidOrder("Limit order requires explicit positive price".into())
                })?;
                let p = PositiveDecimal::new(raw)
                    .map_err(|e| PaperBrokerError::InvalidOrder(e.to_string()))?;
                Ok(OrderKind::Limit { limit_price: p })
            }
            OrderType::Stop => {
                let raw = price.ok_or_else(|| {
                    PaperBrokerError::InvalidOrder("Stop order requires explicit positive price".into())
                })?;
                let p = PositiveDecimal::new(raw)
                    .map_err(|e| PaperBrokerError::InvalidOrder(e.to_string()))?;
                Ok(OrderKind::Stop { stop_price: p })
            }
        }
    }

    pub fn order_type(self) -> OrderType {
        match self {
            OrderKind::Market => OrderType::Market,
            OrderKind::Limit { .. } => OrderType::Limit,
            OrderKind::Stop { .. } => OrderType::Stop,
        }
    }

    pub fn price(self) -> Option<Decimal> {
        match self {
            OrderKind::Market => None,
            OrderKind::Limit { limit_price } => Some(limit_price.get()),
            OrderKind::Stop { stop_price } => Some(stop_price.get()),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderStateTransition {
    pub state: PaperOrderState,
    pub timestamp_ms: i64,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperOrder {
    pub order_id: String,
    pub idempotency_key: String,
    pub account_id: String,
    pub symbol: String,
    pub side: Side,
    pub order_type: OrderType,
    #[serde(default)]
    pub limit_or_stop_price: Option<Decimal>,
    pub requested_qty: Decimal,
    pub filled_qty: Decimal,
    pub avg_fill_price: Option<Decimal>,
    pub stop_loss: Decimal,
    pub take_profit: Decimal,
    pub commission_usd: Decimal,
    pub slippage_usd: Decimal,
    pub state: PaperOrderState,
    #[serde(default)]
    pub transitions: Vec<OrderStateTransition>,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub evidence_id: String,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperPosition {
    pub position_id: String,
    pub account_id: String,
    pub symbol: String,
    pub side: Side,
    pub initial_quantity: Decimal,
    pub quantity: Decimal,
    pub avg_entry_price: Decimal,
    pub initial_stop_loss: Decimal,
    pub stop_loss: Decimal,
    pub tp1_price: Decimal,
    pub take_profit: Decimal,
    pub tp1_hit: bool,
    pub mark_price: Decimal,
    pub realized_partial_pnl_usd: Decimal,
    pub unrealized_pnl_usd: Decimal,
    pub entry_time_ms: i64,
    pub updated_at_ms: i64,
    pub source_order_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperClosedTrade {
    pub trade_id: String,
    pub account_id: String,
    pub symbol: String,
    pub side: Side,
    pub quantity: Decimal,
    pub entry_price: Decimal,
    pub exit_price: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Decimal,
    pub gross_pnl_usd: Decimal,
    pub costs_usd: Decimal,
    pub net_pnl_usd: Decimal,
    pub r_multiple: f64,
    pub exit_reason: String,
    pub entry_time_ms: i64,
    pub exit_time_ms: i64,
    pub provenance: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperAccountMetrics {
    pub starting_cash_usd: Decimal,
    pub cash_usd: Decimal,
    pub realized_pnl_usd: Decimal,
    pub peak_equity_usd: Decimal,
    pub eod_high_water_mark_usd: Decimal,
    pub daily_realized_pnl_usd: Decimal,
    pub best_day_pnl_usd: Decimal,
    pub winning_days_count: u32,
    pub current_day_utc: String,
}

impl PaperAccountMetrics {
    pub fn fresh(starting_cash_usd: Decimal) -> Self {
        Self {
            starting_cash_usd,
            cash_usd: starting_cash_usd,
            realized_pnl_usd: Decimal::ZERO,
            peak_equity_usd: starting_cash_usd,
            eod_high_water_mark_usd: starting_cash_usd,
            daily_realized_pnl_usd: Decimal::ZERO,
            best_day_pnl_usd: Decimal::ZERO,
            winning_days_count: 0,
            current_day_utc: String::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperExecutionEvent {
    pub timestamp_ms: i64,
    pub event_type: String, // "LIMIT_FILL" | "STOP_FILL" | "MARKET_FILL" | "PARTIAL_FILL" | "TP1_PARTIAL_BE" | "TP2_EXIT" | "STOP_EXIT" | "MANUAL_CLOSE" | "MANUAL_PARTIAL_CLOSE" | "RECONCILED_FILL"
    pub symbol: String,
    pub account_id: String,
    pub order_or_position_id: String,
    pub quantity: Decimal,
    pub price: Decimal,
    pub realized_pnl_usd: Decimal,
    pub costs_usd: Decimal,
    pub gap_through_slippage: bool,
    pub detail: String,
}

/// Expiring manually-reviewed live order ticket. NEVER auto-submitted.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManualLiveProposal {
    pub proposal_id: String,
    pub account_alias: String,
    pub symbol: String,
    pub side: Side,
    pub order_type: OrderType,
    pub quantity: Decimal,
    pub limit_or_ref_price: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Decimal,
    pub estimated_cost_usd: Decimal,
    pub quote_bid_at_creation: Decimal,
    pub quote_ask_at_creation: Decimal,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    pub manual_submission_only: bool, // ALWAYS true
    pub instruction: String,
}

impl ManualLiveProposal {
    pub fn is_valid_for_review(&self, current_quote: &Quote, now_ms: i64) -> bool {
        self.manual_submission_only
            && now_ms <= self.expires_at_ms
            && current_quote.bid == self.quote_bid_at_creation
            && current_quote.ask == self.quote_ask_at_creation
    }
}

fn utc_date_from_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    chrono::DateTime::<chrono::Utc>::from_timestamp(secs, 0)
        .unwrap_or_else(|| chrono::DateTime::<chrono::Utc>::from_timestamp(0, 0).unwrap())
        .format("%Y-%m-%d")
        .to_string()
}

pub struct PaperBroker {
    conn: Connection,
    tenant_id: TenantId,
    orders: HashMap<String, PaperOrder>,
    positions: HashMap<String, PaperPosition>,
    accounts: HashMap<String, PaperAccountMetrics>,
    closed_trades: VecDeque<PaperClosedTrade>,
    idempotency_keys: HashSet<String>,
    unknown_orders_by_account: HashMap<String, usize>,
    primary_account_id: String,
    default_starting_cash_usd: Decimal,
    in_tx: bool,
}

impl PaperBroker {
    pub fn open_in_memory(starting_cash_usd: Decimal) -> Result<Self, PaperBrokerError> {
        Self::open_in_memory_for_tenant(TenantId::default_local(), starting_cash_usd)
    }

    pub fn open_in_memory_for_tenant(
        tenant_id: TenantId,
        starting_cash_usd: Decimal,
    ) -> Result<Self, PaperBrokerError> {
        let conn = Connection::open_in_memory().map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Self::init(conn, tenant_id, starting_cash_usd)
    }

    pub fn open_sqlite_wal(path: &str, starting_cash_usd: Decimal) -> Result<Self, PaperBrokerError> {
        Self::open_sqlite_wal_for_tenant(TenantId::default_local(), path, starting_cash_usd)
    }

    pub fn open_sqlite_wal_for_tenant(
        tenant_id: TenantId,
        path: &str,
        starting_cash_usd: Decimal,
    ) -> Result<Self, PaperBrokerError> {
        let conn = Connection::open(path).map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Self::init(conn, tenant_id, starting_cash_usd)
    }

    pub fn tenant_id(&self) -> &TenantId {
        &self.tenant_id
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Flushes and truncates the SQLite WAL sidecar into the main `.db` file prior to snapshotting/backup.
    pub fn checkpoint_wal(&self) -> Result<(), PaperBrokerError> {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                let _busy: i64 = r.get(0)?;
                Ok(())
            })
            .map_err(|e| PaperBrokerError::Storage(format!("wal_checkpoint failed: {e}")))
    }

    /// Executes `f` inside an atomic SQLite `BEGIN IMMEDIATE ... COMMIT` transaction (nesting-safe for `process_closed_bar`).
    fn with_atomic_tx<T, F>(&mut self, f: F) -> Result<T, PaperBrokerError>
    where
        F: FnOnce(&mut Self) -> Result<T, PaperBrokerError>,
    {
        if self.in_tx {
            return f(self);
        }
        self.conn
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        self.in_tx = true;
        let res = f(self);
        self.in_tx = false;
        match res {
            Ok(v) => {
                self.conn
                    .execute_batch("COMMIT;")
                    .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
                Ok(v)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    fn init(
        conn: Connection,
        tenant_id: TenantId,
        starting_cash_usd: Decimal,
    ) -> Result<Self, PaperBrokerError> {
        configure_sqlite_connection(&conn)
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS paper_orders (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                order_id TEXT NOT NULL,
                idempotency_key TEXT NOT NULL,
                account_id TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL,
                PRIMARY KEY (tenant_id, order_id),
                UNIQUE (tenant_id, account_id, idempotency_key)
            );
            CREATE TABLE IF NOT EXISTS paper_positions (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                position_id TEXT NOT NULL,
                account_id TEXT NOT NULL,
                symbol TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL,
                PRIMARY KEY (tenant_id, position_id)
            );
            CREATE TABLE IF NOT EXISTS paper_account_metrics_v2 (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                account_id TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                PRIMARY KEY (tenant_id, account_id)
            );
            CREATE TABLE IF NOT EXISTS paper_closed_trades (
                tenant_id TEXT NOT NULL DEFAULT 'default',
                trade_id TEXT NOT NULL,
                account_id TEXT NOT NULL,
                exit_time_ms INTEGER NOT NULL,
                payload_json TEXT NOT NULL,
                PRIMARY KEY (tenant_id, trade_id)
            );",
        )
        .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;

        // Smooth idempotent migration for pre-enterprise databases
        let _ = conn.execute(
            "ALTER TABLE paper_orders ADD COLUMN tenant_id TEXT NOT NULL DEFAULT 'default'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE paper_positions ADD COLUMN tenant_id TEXT NOT NULL DEFAULT 'default'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE paper_account_metrics_v2 ADD COLUMN tenant_id TEXT NOT NULL DEFAULT 'default'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE paper_closed_trades ADD COLUMN tenant_id TEXT NOT NULL DEFAULT 'default'",
            [],
        );

        // Migrate legacy single-column PK/UNIQUE schemas to composite tenant keys (ONT-05)
        let orders_ddl: Option<String> = conn
            .query_row(
                "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = 'paper_orders'",
                [],
                |r| r.get(0),
            )
            .ok();
        if let Some(ddl) = orders_ddl {
            if !ddl.contains("PRIMARY KEY (tenant_id, order_id)") {
                conn.execute_batch(
                    "BEGIN IMMEDIATE;
                     CREATE TABLE paper_orders_v2 (
                         tenant_id TEXT NOT NULL DEFAULT 'default',
                         order_id TEXT NOT NULL,
                         idempotency_key TEXT NOT NULL,
                         account_id TEXT NOT NULL,
                         payload_json TEXT NOT NULL,
                         updated_at_ms INTEGER NOT NULL,
                         PRIMARY KEY (tenant_id, order_id),
                         UNIQUE (tenant_id, account_id, idempotency_key)
                     );
                     INSERT OR IGNORE INTO paper_orders_v2 (tenant_id, order_id, idempotency_key, account_id, payload_json, updated_at_ms)
                     SELECT tenant_id, order_id, idempotency_key, account_id, payload_json, updated_at_ms FROM paper_orders;
                     DROP TABLE paper_orders;
                     ALTER TABLE paper_orders_v2 RENAME TO paper_orders;

                     CREATE TABLE paper_positions_v2 (
                         tenant_id TEXT NOT NULL DEFAULT 'default',
                         position_id TEXT NOT NULL,
                         account_id TEXT NOT NULL,
                         symbol TEXT NOT NULL,
                         payload_json TEXT NOT NULL,
                         updated_at_ms INTEGER NOT NULL,
                         PRIMARY KEY (tenant_id, position_id)
                     );
                     INSERT OR IGNORE INTO paper_positions_v2 (tenant_id, position_id, account_id, symbol, payload_json, updated_at_ms)
                     SELECT tenant_id, position_id, account_id, symbol, payload_json, updated_at_ms FROM paper_positions;
                     DROP TABLE paper_positions;
                     ALTER TABLE paper_positions_v2 RENAME TO paper_positions;

                     CREATE TABLE paper_account_metrics_v3 (
                         tenant_id TEXT NOT NULL DEFAULT 'default',
                         account_id TEXT NOT NULL,
                         payload_json TEXT NOT NULL,
                         PRIMARY KEY (tenant_id, account_id)
                     );
                     INSERT OR IGNORE INTO paper_account_metrics_v3 (tenant_id, account_id, payload_json)
                     SELECT tenant_id, account_id, payload_json FROM paper_account_metrics_v2;
                     DROP TABLE paper_account_metrics_v2;
                     ALTER TABLE paper_account_metrics_v3 RENAME TO paper_account_metrics_v2;

                     CREATE TABLE paper_closed_trades_v2 (
                         tenant_id TEXT NOT NULL DEFAULT 'default',
                         trade_id TEXT NOT NULL,
                         account_id TEXT NOT NULL,
                         exit_time_ms INTEGER NOT NULL,
                         payload_json TEXT NOT NULL,
                         PRIMARY KEY (tenant_id, trade_id)
                     );
                     INSERT OR IGNORE INTO paper_closed_trades_v2 (tenant_id, trade_id, account_id, exit_time_ms, payload_json)
                     SELECT tenant_id, trade_id, account_id, exit_time_ms, payload_json FROM paper_closed_trades;
                     DROP TABLE paper_closed_trades;
                     ALTER TABLE paper_closed_trades_v2 RENAME TO paper_closed_trades;
                     COMMIT;",
                )
                .map_err(|e| PaperBrokerError::Storage(format!("paper-broker tenant PK migration failed: {e}")))?;
            }
        }

        // Composite enterprise indexes eliminating full table scans & TEMP B-TREE sorts
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_paper_orders_tenant_updated
                ON paper_orders(tenant_id, updated_at_ms ASC);
             CREATE INDEX IF NOT EXISTS idx_paper_orders_tenant_acct_updated
                ON paper_orders(tenant_id, account_id, updated_at_ms DESC);
             CREATE INDEX IF NOT EXISTS idx_paper_positions_tenant_updated
                ON paper_positions(tenant_id, updated_at_ms ASC);
             CREATE INDEX IF NOT EXISTS idx_paper_positions_tenant_acct_sym
                ON paper_positions(tenant_id, account_id, symbol);
             CREATE INDEX IF NOT EXISTS idx_paper_metrics_tenant_acct
                ON paper_account_metrics_v2(tenant_id, account_id);
             CREATE INDEX IF NOT EXISTS idx_paper_closed_trades_tenant_exit
                ON paper_closed_trades(tenant_id, exit_time_ms DESC);
             CREATE INDEX IF NOT EXISTS idx_paper_closed_trades_tenant_acct_exit
                ON paper_closed_trades(tenant_id, account_id, exit_time_ms DESC);",
        )
        .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;

        let tid_str = tenant_id.as_str();
        let mut orders = HashMap::new();
        let mut idempotency_keys = HashSet::new();
        let mut unknown_orders_by_account: HashMap<String, usize> = HashMap::new();
        let mut fallback_cash_by_acct: HashMap<String, Decimal> = HashMap::new();
        {
            let mut stmt = conn
                .prepare_cached(
                    "SELECT payload_json FROM paper_orders WHERE tenant_id = ?1 ORDER BY updated_at_ms ASC",
                )
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![tid_str], |row| row.get::<_, String>(0))
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            for r in rows {
                let json = r.map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
                if let Ok(ord) = serde_json::from_str::<PaperOrder>(&json) {
                    let entry = fallback_cash_by_acct
                        .entry(ord.account_id.clone())
                        .or_insert(starting_cash_usd);
                    *entry -= ord.commission_usd + ord.slippage_usd;
                    if ord.state == PaperOrderState::Unknown {
                        *unknown_orders_by_account
                            .entry(ord.account_id.clone())
                            .or_insert(0) += 1;
                    }
                    idempotency_keys.insert(ord.idempotency_key.clone());
                    orders.insert(ord.order_id.clone(), ord);
                }
            }
        }

        let mut positions = HashMap::new();
        {
            let mut stmt = conn
                .prepare_cached(
                    "SELECT payload_json FROM paper_positions WHERE tenant_id = ?1 ORDER BY updated_at_ms ASC",
                )
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![tid_str], |row| row.get::<_, String>(0))
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            for r in rows {
                let json = r.map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
                if let Ok(pos) = serde_json::from_str::<PaperPosition>(&json) {
                    positions.insert(pos.position_id.clone(), pos);
                }
            }
        }

        let mut closed_trades = VecDeque::new();
        {
            let mut stmt = conn
                .prepare_cached(
                    "SELECT payload_json FROM paper_closed_trades WHERE tenant_id = ?1 ORDER BY exit_time_ms DESC",
                )
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![tid_str], |row| row.get::<_, String>(0))
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            for r in rows {
                let json = r.map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
                if let Ok(t) = serde_json::from_str::<PaperClosedTrade>(&json) {
                    closed_trades.push_back(t);
                }
            }
        }

        let mut accounts: HashMap<String, PaperAccountMetrics> = HashMap::new();
        {
            let mut stmt = conn
                .prepare_cached(
                    "SELECT account_id, payload_json FROM paper_account_metrics_v2 WHERE tenant_id = ?1",
                )
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![tid_str], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
                })
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            for r in rows {
                let (acct_id, json) = r.map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
                if let Ok(m) = serde_json::from_str::<PaperAccountMetrics>(&json) {
                    accounts.insert(acct_id, m);
                }
            }
        }
        if accounts.is_empty() {
            for (acct_id, cash) in fallback_cash_by_acct {
                let mut m = PaperAccountMetrics::fresh(starting_cash_usd);
                m.cash_usd = cash;
                m.peak_equity_usd = cash.max(starting_cash_usd);
                m.eod_high_water_mark_usd = cash.max(starting_cash_usd);
                accounts.insert(acct_id, m);
            }
        }

        let primary_account_id = if accounts.contains_key("LOCAL-PAPER-01") {
            "LOCAL-PAPER-01".to_string()
        } else {
            accounts
                .keys()
                .next()
                .cloned()
                .unwrap_or_else(|| "LOCAL-PAPER-01".to_string())
        };

        Ok(Self {
            conn,
            tenant_id,
            orders,
            positions,
            accounts,
            closed_trades,
            idempotency_keys,
            unknown_orders_by_account,
            primary_account_id,
            default_starting_cash_usd: starting_cash_usd,
            in_tx: false,
        })
    }

    fn ensure_account_mut(&mut self, account_id: &str) -> &mut PaperAccountMetrics {
        let start = self.default_starting_cash_usd;
        self.accounts
            .entry(account_id.to_string())
            .or_insert_with(|| PaperAccountMetrics::fresh(start))
    }

    fn persist_order(&self, order: &PaperOrder) -> Result<(), PaperBrokerError> {
        let json = serde_json::to_string(order).map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        let mut stmt = self
            .conn
            .prepare_cached(
                "INSERT INTO paper_orders (tenant_id, order_id, idempotency_key, account_id, payload_json, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(tenant_id, order_id) DO UPDATE SET payload_json = excluded.payload_json, updated_at_ms = excluded.updated_at_ms",
            )
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        stmt.execute(params![
            self.tenant_id.as_str(),
            order.order_id,
            order.idempotency_key,
            order.account_id,
            json,
            order.updated_at_ms
        ])
        .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Ok(())
    }

    fn persist_position(&self, pos: &PaperPosition) -> Result<(), PaperBrokerError> {
        let json = serde_json::to_string(pos).map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        let mut stmt = self
            .conn
            .prepare_cached(
                "INSERT INTO paper_positions (tenant_id, position_id, account_id, symbol, payload_json, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT(tenant_id, position_id) DO UPDATE SET payload_json = excluded.payload_json, updated_at_ms = excluded.updated_at_ms",
            )
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        stmt.execute(params![
            self.tenant_id.as_str(),
            pos.position_id,
            pos.account_id,
            pos.symbol,
            json,
            pos.updated_at_ms
        ])
        .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Ok(())
    }

    fn delete_position(&self, position_id: &str) -> Result<(), PaperBrokerError> {
        let mut stmt = self
            .conn
            .prepare_cached("DELETE FROM paper_positions WHERE tenant_id = ?1 AND position_id = ?2")
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        stmt.execute(params![self.tenant_id.as_str(), position_id])
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Ok(())
    }

    fn record_closed_trade(&mut self, trade: PaperClosedTrade) -> Result<(), PaperBrokerError> {
        let json = serde_json::to_string(&trade).map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        let mut stmt = self
            .conn
            .prepare_cached(
                "INSERT INTO paper_closed_trades (tenant_id, trade_id, account_id, exit_time_ms, payload_json)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(tenant_id, trade_id) DO UPDATE SET payload_json = excluded.payload_json",
            )
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        stmt.execute(params![
            self.tenant_id.as_str(),
            trade.trade_id,
            trade.account_id,
            trade.exit_time_ms,
            json
        ])
        .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        self.closed_trades.push_front(trade);
        Ok(())
    }

    fn persist_metrics_for(&mut self, account_id: &str) -> Result<(), PaperBrokerError> {
        if !self.accounts.contains_key(&self.primary_account_id) {
            self.primary_account_id = account_id.to_string();
        }
        let metrics = self.account_metrics_for(account_id);
        let json = serde_json::to_string(&metrics).map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        let mut stmt = self
            .conn
            .prepare_cached(
                "INSERT INTO paper_account_metrics_v2 (tenant_id, account_id, payload_json)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(tenant_id, account_id) DO UPDATE SET payload_json = excluded.payload_json",
            )
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        stmt.execute(params![self.tenant_id.as_str(), account_id, json])
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Ok(())
    }

    /// Returns strictly account-isolated metrics for `account_id` (zero cross-account bleed!).
    pub fn account_metrics_for(&self, account_id: &str) -> PaperAccountMetrics {
        let m = self
            .accounts
            .get(account_id)
            .cloned()
            .unwrap_or_else(|| PaperAccountMetrics::fresh(self.default_starting_cash_usd));
        PaperAccountMetrics {
            starting_cash_usd: m.starting_cash_usd,
            cash_usd: m.cash_usd.round_dp(2),
            realized_pnl_usd: m.realized_pnl_usd.round_dp(2),
            peak_equity_usd: m.peak_equity_usd.round_dp(2),
            eod_high_water_mark_usd: m.eod_high_water_mark_usd.round_dp(2),
            daily_realized_pnl_usd: m.daily_realized_pnl_usd.round_dp(2),
            best_day_pnl_usd: m.best_day_pnl_usd.round_dp(2),
            winning_days_count: m.winning_days_count,
            current_day_utc: m.current_day_utc,
        }
    }

    pub fn account_metrics(&self) -> PaperAccountMetrics {
        self.account_metrics_for(&self.primary_account_id)
    }

    /// O(1) order count (replaces `list_orders().len()` O(N log N) clone in WS hot paths).
    pub fn order_count(&self) -> usize {
        self.orders.len()
    }

    pub fn position_count(&self) -> usize {
        self.positions.len()
    }

    pub fn get_order(&self, order_id: &str) -> Option<&PaperOrder> {
        self.orders.get(order_id)
    }

    pub fn get_position(&self, position_id: &str) -> Option<&PaperPosition> {
        self.positions.get(position_id)
    }

    fn roll_day_if_needed(&mut self, account_id: &str, timestamp_ms: i64) {
        let day = utc_date_from_ms(timestamp_ms);
        let m = self.ensure_account_mut(account_id);
        if m.current_day_utc.is_empty() {
            m.current_day_utc = day;
            return;
        }
        if m.current_day_utc != day {
            // End-of-day rollover strictly isolated to `account_id`
            if m.daily_realized_pnl_usd > Decimal::ZERO {
                m.winning_days_count += 1;
                if m.daily_realized_pnl_usd > m.best_day_pnl_usd {
                    m.best_day_pnl_usd = m.daily_realized_pnl_usd;
                }
            }
            if m.cash_usd > m.eod_high_water_mark_usd {
                m.eod_high_water_mark_usd = m.cash_usd;
            }
            m.daily_realized_pnl_usd = Decimal::ZERO;
            m.current_day_utc = day;
        }
    }

    /// O(1) check for any order in `Unknown` state on `account_id`.
    pub fn has_unknown_order(&self, account_id: &str) -> bool {
        self.unknown_orders_by_account
            .get(account_id)
            .copied()
            .unwrap_or(0)
            > 0
    }

    /// Records a RiskGate-vetoed order with explicit `Proposed -> Rejected` FSM transition history.
    /// Preserves strict idempotency (never mutates duplicate idempotency keys — ONT-05).
    #[allow(clippy::too_many_arguments)]
    pub fn record_rejected_order(
        &mut self,
        idempotency_key: &str,
        account_id: &str,
        symbol: &str,
        side: Side,
        order_type: OrderType,
        limit_or_stop_price: Option<Decimal>,
        stop_loss: Decimal,
        take_profit: Decimal,
        reason: &str,
        now_ms: i64,
    ) -> Result<PaperOrder, PaperBrokerError> {
        if self.idempotency_keys.contains(idempotency_key) {
            return Err(PaperBrokerError::DuplicateIdempotencyKey(
                idempotency_key.into(),
            ));
        }
        let order = PaperOrder {
            order_id: format!("PORD-REJ-{}", uuid::Uuid::new_v4().simple()),
            idempotency_key: idempotency_key.to_string(),
            account_id: account_id.into(),
            symbol: symbol.trim().to_uppercase(),
            side,
            order_type,
            limit_or_stop_price,
            requested_qty: Decimal::ZERO,
            filled_qty: Decimal::ZERO,
            avg_fill_price: None,
            stop_loss,
            take_profit,
            commission_usd: Decimal::ZERO,
            slippage_usd: Decimal::ZERO,
            state: PaperOrderState::Rejected,
            transitions: vec![
                OrderStateTransition {
                    state: PaperOrderState::Proposed,
                    timestamp_ms: now_ms,
                    note: "Order proposed by operator/engine".into(),
                },
                OrderStateTransition {
                    state: PaperOrderState::Rejected,
                    timestamp_ms: now_ms,
                    note: format!("RiskGate veto: {reason}"),
                },
            ],
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            evidence_id: "RISK_GATE_VETO".into(),
            note: format!("Rejected by RiskGate: {reason}"),
        };
        self.persist_order(&order)?;
        self.idempotency_keys.insert(idempotency_key.to_string());
        self.orders.insert(order.order_id.clone(), order.clone());
        Ok(order)
    }

    /// Submits a RiskGate-validated paper order (Market, Limit, or Stop) with strict idempotency,
    /// positive price/quantity boundary validation (`OrderKind`), and `Proposed -> Validated -> Accepted` FSM history.
    #[allow(clippy::too_many_arguments)]
    pub fn submit_resting_order(
        &mut self,
        idempotency_key: &str,
        account_id: &str,
        symbol: &str,
        side: Side,
        order_type: OrderType,
        limit_or_stop_price: Option<Decimal>,
        qty: Decimal,
        stop_loss: Decimal,
        take_profit: Decimal,
        evidence_id: &str,
        now_ms: i64,
    ) -> Result<PaperOrder, PaperBrokerError> {
        if self.has_unknown_order(account_id) {
            return Err(PaperBrokerError::UnknownOrderLock(account_id.into()));
        }
        let validated_kind = OrderKind::from_parts(order_type, limit_or_stop_price)?;
        PositiveDecimal::new(qty)
            .map_err(|_| PaperBrokerError::InvalidOrder("order quantity must be > 0".into()))?;
        PositiveDecimal::new(stop_loss)
            .map_err(|_| PaperBrokerError::InvalidOrder("stop_loss must be > 0".into()))?;
        PositiveDecimal::new(take_profit)
            .map_err(|_| PaperBrokerError::InvalidOrder("take_profit must be > 0".into()))?;
        if self.idempotency_keys.contains(idempotency_key) {
            return Err(PaperBrokerError::DuplicateIdempotencyKey(idempotency_key.into()));
        }

        let accept_note = match validated_kind {
            OrderKind::Market => "Validated by RiskGate -> Accepted into paper simulator".into(),
            OrderKind::Limit { limit_price } => format!(
                "Working LIMIT order @ {} awaiting bar touch",
                limit_price.get()
            ),
            OrderKind::Stop { stop_price } => format!(
                "Working STOP order @ {} awaiting breakout trigger",
                stop_price.get()
            ),
        };
        let order = PaperOrder {
            order_id: format!("PORD-{}", uuid::Uuid::new_v4().simple()),
            idempotency_key: idempotency_key.into(),
            account_id: account_id.into(),
            symbol: symbol.trim().to_uppercase(),
            side,
            order_type: validated_kind.order_type(),
            limit_or_stop_price: validated_kind.price(),
            requested_qty: qty,
            filled_qty: Decimal::ZERO,
            avg_fill_price: None,
            stop_loss,
            take_profit,
            commission_usd: Decimal::ZERO,
            slippage_usd: Decimal::ZERO,
            state: PaperOrderState::Accepted,
            transitions: vec![
                OrderStateTransition {
                    state: PaperOrderState::Proposed,
                    timestamp_ms: now_ms,
                    note: format!("Proposed {order_type:?} {side:?} {qty} {}", symbol.trim().to_uppercase()),
                },
                OrderStateTransition {
                    state: PaperOrderState::Validated,
                    timestamp_ms: now_ms,
                    note: format!("RiskGate approved (evidence={evidence_id})"),
                },
                OrderStateTransition {
                    state: PaperOrderState::Accepted,
                    timestamp_ms: now_ms,
                    note: accept_note.clone(),
                },
            ],
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            evidence_id: evidence_id.into(),
            note: accept_note,
        };
        self.persist_order(&order)?;
        self.idempotency_keys.insert(idempotency_key.to_string());
        self.orders.insert(order.order_id.clone(), order.clone());
        Ok(order)
    }

    /// Backwards-compatible wrapper for submitting a RiskGate-validated paper order.
    #[allow(clippy::too_many_arguments)]
    pub fn submit_validated_paper_order(
        &mut self,
        idempotency_key: &str,
        account_id: &str,
        symbol: &str,
        side: Side,
        order_type: OrderType,
        qty: Decimal,
        stop_loss: Decimal,
        take_profit: Decimal,
        evidence_id: &str,
        now_ms: i64,
    ) -> Result<PaperOrder, PaperBrokerError> {
        self.submit_resting_order(
            idempotency_key,
            account_id,
            symbol,
            side,
            order_type,
            None,
            qty,
            stop_loss,
            take_profit,
            evidence_id,
            now_ms,
        )
    }

    /// Applies a simulated partial or complete fill atomically with explicit commission and slippage accounting.
    pub fn apply_fill(
        &mut self,
        order_id: &str,
        fill_qty: Decimal,
        fill_price: Decimal,
        commission_usd: Decimal,
        slippage_usd: Decimal,
        now_ms: i64,
    ) -> Result<PaperOrder, PaperBrokerError> {
        self.with_atomic_tx(|this| {
            let (account_id, was_unknown) = {
                let existing = this
                    .orders
                    .get(order_id)
                    .ok_or_else(|| PaperBrokerError::OrderNotFound(order_id.into()))?;
                (
                    existing.account_id.clone(),
                    existing.state == PaperOrderState::Unknown,
                )
            };
            this.roll_day_if_needed(&account_id, now_ms);
            let ord = this
                .orders
                .get_mut(order_id)
                .ok_or_else(|| PaperBrokerError::OrderNotFound(order_id.into()))?;
            if !matches!(
                ord.state,
                PaperOrderState::Accepted | PaperOrderState::Partial | PaperOrderState::Unknown
            ) {
                return Err(PaperBrokerError::InvalidTransition(
                    ord.state,
                    PaperOrderState::Filled,
                ));
            }

            let actual_fill = fill_qty.min((ord.requested_qty - ord.filled_qty).max(Decimal::ZERO));
            let prev_val = ord.avg_fill_price.unwrap_or(Decimal::ZERO) * ord.filled_qty;
            let new_qty = ord.filled_qty + actual_fill;
            let new_avg = if new_qty > Decimal::ZERO {
                (prev_val + fill_price * actual_fill) / new_qty
            } else {
                fill_price
            };
            ord.filled_qty = new_qty;
            ord.avg_fill_price = Some(new_avg.round_dp(4));
            ord.commission_usd += commission_usd;
            ord.slippage_usd += slippage_usd;
            ord.updated_at_ms = now_ms;
            ord.state = if ord.filled_qty >= ord.requested_qty {
                PaperOrderState::Filled
            } else {
                PaperOrderState::Partial
            };
            ord.transitions.push(OrderStateTransition {
                state: ord.state,
                timestamp_ms: now_ms,
                note: format!(
                    "Filled {actual_fill} @ {fill_price} (total {}/{})",
                    ord.filled_qty, ord.requested_qty
                ),
            });

            let snapshot = ord.clone();
            if was_unknown {
                if let Some(c) = this.unknown_orders_by_account.get_mut(&account_id) {
                    *c = c.saturating_sub(1);
                }
            }
            let m = this.ensure_account_mut(&account_id);
            m.cash_usd -= commission_usd + slippage_usd;
            m.daily_realized_pnl_usd -= commission_usd + slippage_usd;
            m.realized_pnl_usd -= commission_usd + slippage_usd;
            this.persist_order(&snapshot)?;
            this.persist_metrics_for(&account_id)?;
            Ok(snapshot)
        })
    }

    /// Atomically applies a fill AND opens/updates a live WAL-persisted `PaperPosition` with ICC TP1 (1.5R) & TP2 targets.
    pub fn apply_fill_and_open_position(
        &mut self,
        order_id: &str,
        fill_qty: Decimal,
        fill_price: Decimal,
        commission_usd: Decimal,
        slippage_usd: Decimal,
        now_ms: i64,
    ) -> Result<(PaperOrder, PaperPosition), PaperBrokerError> {
        self.with_atomic_tx(|this| {
            let filled = this.apply_fill(
                order_id,
                fill_qty,
                fill_price,
                commission_usd,
                slippage_usd,
                now_ms,
            )?;
            let pos_id = format!("POS-{}", filled.order_id);
            let risk_dist = (fill_price - filled.stop_loss).abs().max(dec!(0.01));
            let tp1_price = match filled.side {
                Side::Buy => (fill_price + risk_dist * dec!(1.5)).min(filled.take_profit),
                Side::Sell => (fill_price - risk_dist * dec!(1.5)).max(filled.take_profit),
            };

            let pos = if let Some(existing) = this.positions.get_mut(&pos_id) {
                let total_q = existing.quantity + fill_qty;
                let avg = if total_q > Decimal::ZERO {
                    ((existing.avg_entry_price * existing.quantity) + (fill_price * fill_qty))
                        / total_q
                } else {
                    fill_price
                };
                existing.initial_quantity += fill_qty;
                existing.quantity = total_q;
                existing.avg_entry_price = avg.round_dp(4);
                existing.mark_price = fill_price;
                existing.updated_at_ms = now_ms;
                existing.clone()
            } else {
                let p = PaperPosition {
                    position_id: pos_id.clone(),
                    account_id: filled.account_id.clone(),
                    symbol: filled.symbol.clone(),
                    side: filled.side,
                    initial_quantity: fill_qty,
                    quantity: fill_qty,
                    avg_entry_price: fill_price.round_dp(4),
                    initial_stop_loss: filled.stop_loss,
                    stop_loss: filled.stop_loss,
                    tp1_price: tp1_price.round_dp(4),
                    take_profit: filled.take_profit,
                    tp1_hit: false,
                    mark_price: fill_price,
                    realized_partial_pnl_usd: Decimal::ZERO,
                    unrealized_pnl_usd: Decimal::ZERO,
                    entry_time_ms: now_ms,
                    updated_at_ms: now_ms,
                    source_order_id: filled.order_id.clone(),
                };
                this.positions.insert(pos_id, p.clone());
                p
            };
            this.persist_position(&pos)?;
            Ok((filled, pos))
        })
    }

    /// Cancels a resting (`Accepted` / `Partial`) working order.
    pub fn cancel_order(&mut self, order_id: &str, now_ms: i64) -> Result<PaperOrder, PaperBrokerError> {
        let ord = self
            .orders
            .get_mut(order_id)
            .ok_or_else(|| PaperBrokerError::OrderNotFound(order_id.into()))?;
        if !matches!(ord.state, PaperOrderState::Accepted | PaperOrderState::Partial) {
            return Err(PaperBrokerError::InvalidTransition(ord.state, PaperOrderState::Canceled));
        }
        ord.state = PaperOrderState::Canceled;
        ord.note = "Canceled by operator".into();
        ord.updated_at_ms = now_ms;
        ord.transitions.push(OrderStateTransition {
            state: PaperOrderState::Canceled,
            timestamp_ms: now_ms,
            note: "Canceled by operator".into(),
        });
        let snap = ord.clone();
        self.persist_order(&snap)?;
        Ok(snap)
    }

    fn compute_r_multiple(pos: &PaperPosition, inst: &InstrumentSpec, qty: Decimal, net_pnl: Decimal) -> f64 {
        let risk_dist = (pos.avg_entry_price - pos.initial_stop_loss).abs();
        if risk_dist <= Decimal::ZERO || inst.tick_size.is_zero() || qty <= Decimal::ZERO {
            return 0.0;
        }
        let risk_usd = (risk_dist / inst.tick_size) * inst.tick_value_usd * qty;
        if risk_usd <= Decimal::ZERO {
            return 0.0;
        }
        let r = net_pnl / risk_usd;
        (r.to_string().parse::<f64>().unwrap_or(0.0) * 100.0).round() / 100.0
    }

    /// Modifies stop-loss and/or take-profit on an open `PaperPosition`.
    /// Enforces ICC Sec 4.3: operator may tighten stop (e.g., Break-Even / trail) but NEVER widen stop past initial_stop_loss!
    pub fn modify_position_stops(
        &mut self,
        position_id: &str,
        new_sl: Option<Decimal>,
        new_tp: Option<Decimal>,
        now_ms: i64,
    ) -> Result<PaperPosition, PaperBrokerError> {
        let pos = self
            .positions
            .get_mut(position_id)
            .ok_or_else(|| PaperBrokerError::PositionNotFound(position_id.into()))?;
        if let Some(sl) = new_sl {
            let widened = match pos.side {
                Side::Buy => sl < pos.initial_stop_loss,
                Side::Sell => sl > pos.initial_stop_loss,
            };
            if widened {
                return Err(PaperBrokerError::InvalidOrder(format!(
                    "ICC Sec 4.3 forbids widening stop loss ({sl}) beyond initial structural stop ({})",
                    pos.initial_stop_loss
                )));
            }
            let wrong_side = match pos.side {
                Side::Buy => sl >= pos.take_profit,
                Side::Sell => sl <= pos.take_profit,
            };
            if wrong_side {
                return Err(PaperBrokerError::InvalidOrder(
                    "New stop loss crosses take profit target".into(),
                ));
            }
            pos.stop_loss = sl.round_dp(4);
        }
        if let Some(tp) = new_tp {
            let wrong_side = match pos.side {
                Side::Buy => tp <= pos.stop_loss,
                Side::Sell => tp >= pos.stop_loss,
            };
            if wrong_side {
                return Err(PaperBrokerError::InvalidOrder(
                    "New take profit must be on favorable side of stop loss".into(),
                ));
            }
            pos.take_profit = tp.round_dp(4);
        }
        pos.updated_at_ms = now_ms;
        let snap = pos.clone();
        self.persist_position(&snap)?;
        Ok(snap)
    }

    /// Atomically partially closes an open paper position (e.g., 50% / 60% manual scale-out) with optional Break-Even stop shift.
    #[allow(clippy::too_many_arguments)]
    pub fn close_position_partial(
        &mut self,
        position_id: &str,
        close_fraction: Decimal,
        move_sl_to_be: bool,
        quote: &Quote,
        inst: &InstrumentSpec,
        commission_bps: Decimal,
        slippage_ticks: i64,
        now_ms: i64,
    ) -> Result<(PaperExecutionEvent, Option<PaperPosition>), PaperBrokerError> {
        self.with_atomic_tx(|this| {
            this.close_position_partial_inner(
                position_id,
                close_fraction,
                move_sl_to_be,
                quote,
                inst,
                commission_bps,
                slippage_ticks,
                now_ms,
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn close_position_partial_inner(
        &mut self,
        position_id: &str,
        close_fraction: Decimal,
        move_sl_to_be: bool,
        quote: &Quote,
        inst: &InstrumentSpec,
        commission_bps: Decimal,
        slippage_ticks: i64,
        now_ms: i64,
    ) -> Result<(PaperExecutionEvent, Option<PaperPosition>), PaperBrokerError> {
        if close_fraction <= Decimal::ZERO || close_fraction > Decimal::ONE {
            return Err(PaperBrokerError::InvalidOrder(
                "close_fraction must be in (0, 1]".into(),
            ));
        }
        let pos_orig = self
            .positions
            .get(position_id)
            .ok_or_else(|| PaperBrokerError::PositionNotFound(position_id.into()))?
            .clone();
        let close_qty = inst.round_quantity_down(pos_orig.quantity * close_fraction);
        if close_qty <= Decimal::ZERO || close_qty >= pos_orig.quantity {
            let ev = self.close_position_market(
                position_id,
                quote,
                inst,
                commission_bps,
                slippage_ticks,
                now_ms,
            )?;
            return Ok((ev, None));
        }

        let acct_id = pos_orig.account_id.clone();
        self.roll_day_if_needed(&acct_id, now_ms);
        let slip_px = Decimal::from(slippage_ticks.max(0)) * inst.tick_size;
        let exit_px = match pos_orig.side {
            Side::Buy => quote.bid - slip_px,
            Side::Sell => quote.ask + slip_px,
        };
        let ticks_pnl = match pos_orig.side {
            Side::Buy => (exit_px - pos_orig.avg_entry_price) / inst.tick_size,
            Side::Sell => (pos_orig.avg_entry_price - exit_px) / inst.tick_size,
        };
        let gross = ticks_pnl * inst.tick_value_usd * close_qty;
        let exit_comm = (inst.notional_usd(exit_px, close_qty) * commission_bps) / dec!(10000);
        let net = (gross - exit_comm).round_dp(2);

        let updated_pos = {
            let pos = self
                .positions
                .get_mut(position_id)
                .ok_or_else(|| PaperBrokerError::PositionNotFound(position_id.into()))?;
            pos.quantity -= close_qty;
            pos.realized_partial_pnl_usd += net;
            pos.tp1_hit = true;
            if move_sl_to_be {
                pos.stop_loss = pos.avg_entry_price;
            }
            pos.mark_price = exit_px.round_dp(4);
            pos.updated_at_ms = now_ms;
            pos.clone()
        };
        self.persist_position(&updated_pos)?;

        let unrealized = self.total_unrealized_pnl_usd(&acct_id);
        {
            let m = self.ensure_account_mut(&acct_id);
            m.cash_usd += net;
            m.realized_pnl_usd += net;
            m.daily_realized_pnl_usd += net;
            if m.daily_realized_pnl_usd > m.best_day_pnl_usd {
                m.best_day_pnl_usd = m.daily_realized_pnl_usd;
            }
            let mtm_eq = m.cash_usd + unrealized;
            if mtm_eq > m.peak_equity_usd {
                m.peak_equity_usd = mtm_eq;
            }
        }
        self.persist_metrics_for(&acct_id)?;

        let r_mult = Self::compute_r_multiple(&pos_orig, inst, close_qty, net);
        self.record_closed_trade(PaperClosedTrade {
            trade_id: format!("PTRD-{}-P{}", pos_orig.position_id, now_ms),
            account_id: acct_id.clone(),
            symbol: pos_orig.symbol.clone(),
            side: pos_orig.side,
            quantity: close_qty,
            entry_price: pos_orig.avg_entry_price,
            exit_price: exit_px.round_dp(4),
            stop_loss: pos_orig.initial_stop_loss,
            take_profit: pos_orig.take_profit,
            gross_pnl_usd: gross.round_dp(2),
            costs_usd: exit_comm.round_dp(2),
            net_pnl_usd: net,
            r_multiple: r_mult,
            exit_reason: if move_sl_to_be {
                "MANUAL_PARTIAL_BE".into()
            } else {
                "MANUAL_PARTIAL_CLOSE".into()
            },
            entry_time_ms: pos_orig.entry_time_ms,
            exit_time_ms: now_ms,
            provenance: "LOCAL_PAPER_BROKER".into(),
        })?;

        let ev = PaperExecutionEvent {
            timestamp_ms: now_ms,
            event_type: "MANUAL_PARTIAL_CLOSE".into(),
            symbol: pos_orig.symbol,
            account_id: acct_id,
            order_or_position_id: position_id.into(),
            quantity: close_qty,
            price: exit_px.round_dp(4),
            realized_pnl_usd: net,
            costs_usd: exit_comm.round_dp(2),
            gap_through_slippage: false,
            detail: format!(
                "Partial close {} ({}) @ {} (net ${:.2}; remaining {}{})",
                position_id,
                close_qty,
                exit_px.round_dp(4),
                net,
                updated_pos.quantity,
                if move_sl_to_be { ", SL->BE" } else { "" }
            ),
        };
        Ok((ev, Some(updated_pos)))
    }

    /// Atomically closes an open paper position at the current market quote with slippage & exit commission.
    #[allow(clippy::too_many_arguments)]
    pub fn close_position_market(
        &mut self,
        position_id: &str,
        quote: &Quote,
        inst: &InstrumentSpec,
        commission_bps: Decimal,
        slippage_ticks: i64,
        now_ms: i64,
    ) -> Result<PaperExecutionEvent, PaperBrokerError> {
        self.with_atomic_tx(|this| {
            this.close_position_market_inner(
                position_id,
                quote,
                inst,
                commission_bps,
                slippage_ticks,
                now_ms,
            )
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn close_position_market_inner(
        &mut self,
        position_id: &str,
        quote: &Quote,
        inst: &InstrumentSpec,
        commission_bps: Decimal,
        slippage_ticks: i64,
        now_ms: i64,
    ) -> Result<PaperExecutionEvent, PaperBrokerError> {
        let pos = self
            .positions
            .remove(position_id)
            .ok_or_else(|| PaperBrokerError::PositionNotFound(position_id.into()))?;
        let acct_id = pos.account_id.clone();
        self.roll_day_if_needed(&acct_id, now_ms);
        let slip_px = Decimal::from(slippage_ticks.max(0)) * inst.tick_size;
        let exit_px = match pos.side {
            Side::Buy => quote.bid - slip_px,
            Side::Sell => quote.ask + slip_px,
        };
        let ticks_pnl = match pos.side {
            Side::Buy => (exit_px - pos.avg_entry_price) / inst.tick_size,
            Side::Sell => (pos.avg_entry_price - exit_px) / inst.tick_size,
        };
        let gross = ticks_pnl * inst.tick_value_usd * pos.quantity;
        let exit_comm = (inst.notional_usd(exit_px, pos.quantity) * commission_bps) / dec!(10000);
        let net = (gross - exit_comm).round_dp(2);

        let unrealized = self.total_unrealized_pnl_usd(&acct_id);
        {
            let m = self.ensure_account_mut(&acct_id);
            m.cash_usd += net;
            m.realized_pnl_usd += net;
            m.daily_realized_pnl_usd += net;
            if m.daily_realized_pnl_usd > m.best_day_pnl_usd {
                m.best_day_pnl_usd = m.daily_realized_pnl_usd;
            }
            let mtm_eq = m.cash_usd + unrealized;
            if mtm_eq > m.peak_equity_usd {
                m.peak_equity_usd = mtm_eq;
            }
        }

        self.delete_position(position_id)?;
        self.persist_metrics_for(&acct_id)?;

        let r_mult = Self::compute_r_multiple(&pos, inst, pos.quantity, net);
        self.record_closed_trade(PaperClosedTrade {
            trade_id: format!("PTRD-{}-{}", pos.position_id, now_ms),
            account_id: acct_id.clone(),
            symbol: pos.symbol.clone(),
            side: pos.side,
            quantity: pos.quantity,
            entry_price: pos.avg_entry_price,
            exit_price: exit_px.round_dp(4),
            stop_loss: pos.initial_stop_loss,
            take_profit: pos.take_profit,
            gross_pnl_usd: gross.round_dp(2),
            costs_usd: exit_comm.round_dp(2),
            net_pnl_usd: net,
            r_multiple: r_mult,
            exit_reason: "MANUAL_CLOSE".into(),
            entry_time_ms: pos.entry_time_ms,
            exit_time_ms: now_ms,
            provenance: "LOCAL_PAPER_BROKER".into(),
        })?;

        Ok(PaperExecutionEvent {
            timestamp_ms: now_ms,
            event_type: "MANUAL_CLOSE".into(),
            symbol: pos.symbol,
            account_id: acct_id,
            order_or_position_id: position_id.into(),
            quantity: pos.quantity,
            price: exit_px.round_dp(4),
            realized_pnl_usd: net,
            costs_usd: exit_comm.round_dp(2),
            gap_through_slippage: false,
            detail: format!("Closed {} manually @ {} (net ${:.2})", position_id, exit_px, net),
        })
    }

    /// Atomically processes a newly revealed closed Digital Twin bar:
    /// 1. Matches resting `Limit` / `Stop` / `Market` orders (including limit non-fills, partial liquidity fills, and stop gap-through slippage).
    /// 2. Updates live MTM unrealized PnL on every open `PaperPosition` for `bar.symbol`.
    /// 3. Evaluates Stop-Loss (with gap-through slippage & conservative SL-before-TP tie-break), ICC TP1 60% partial close + Break-Even shift, and TP2 runner target.
    pub fn process_closed_bar(
        &mut self,
        bar: &Candle,
        inst: &InstrumentSpec,
        commission_bps: Decimal,
        slippage_ticks: i64,
        conservative_stop_first: bool,
    ) -> Result<Vec<PaperExecutionEvent>, PaperBrokerError> {
        self.with_atomic_tx(|this| {
            this.process_closed_bar_inner(
                bar,
                inst,
                commission_bps,
                slippage_ticks,
                conservative_stop_first,
            )
        })
    }

    fn process_closed_bar_inner(
        &mut self,
        bar: &Candle,
        inst: &InstrumentSpec,
        commission_bps: Decimal,
        slippage_ticks: i64,
        conservative_stop_first: bool,
    ) -> Result<Vec<PaperExecutionEvent>, PaperBrokerError> {
        if !bar.is_closed {
            return Ok(Vec::new());
        }
        let mut events = Vec::new();
        let mut touched_accounts: HashSet<String> = HashSet::new();
        let slip_px = Decimal::from(slippage_ticks.max(0)) * inst.tick_size;
        let half_spread = (Decimal::from(bar.spread_ticks.max(1)) * inst.tick_size) / dec!(2);

        // 1. Evaluate resting working orders for this symbol
        let working_ids: Vec<String> = self
            .orders
            .values()
            .filter(|o| {
                o.symbol == bar.symbol
                    && matches!(o.state, PaperOrderState::Accepted | PaperOrderState::Partial)
            })
            .map(|o| o.order_id.clone())
            .collect();

        for ord_id in working_ids {
            let ord = match self.orders.get(&ord_id) {
                Some(o) => o.clone(),
                None => continue,
            };
            let remaining = (ord.requested_qty - ord.filled_qty).max(Decimal::ZERO);
            if remaining <= Decimal::ZERO {
                continue;
            }

            let fill_decision: Option<(Decimal, bool, &'static str)> = match ord.order_type {
                OrderType::Market => {
                    let px = match ord.side {
                        Side::Buy => bar.open + half_spread + slip_px,
                        Side::Sell => bar.open - half_spread - slip_px,
                    };
                    Some((px, false, "MARKET_FILL"))
                }
                OrderType::Limit => {
                    let lim = ord.limit_or_stop_price.unwrap_or(bar.close);
                    match ord.side {
                        Side::Buy if bar.low <= lim => Some((bar.open.min(lim), false, "LIMIT_FILL")),
                        Side::Sell if bar.high >= lim => Some((bar.open.max(lim), false, "LIMIT_FILL")),
                        _ => None, // Genuine limit non-fill!
                    }
                }
                OrderType::Stop => {
                    let stp = ord.limit_or_stop_price.unwrap_or(bar.close);
                    match ord.side {
                        Side::Buy if bar.high >= stp => {
                            let gapped = bar.open > stp;
                            Some((bar.open.max(stp) + slip_px, gapped, "STOP_FILL"))
                        }
                        Side::Sell if bar.low <= stp => {
                            let gapped = bar.open < stp;
                            Some((bar.open.min(stp) - slip_px, gapped, "STOP_FILL"))
                        }
                        _ => None,
                    }
                }
            };

            if let Some((fill_px, gapped, kind)) = fill_decision {
                let max_bar_qty = if bar.volume > Decimal::ZERO && bar.volume < remaining * dec!(5) {
                    inst.round_quantity_down((bar.volume / dec!(5)).max(inst.min_quantity))
                        .min(remaining)
                } else {
                    remaining
                };
                let fill_qty = if max_bar_qty > Decimal::ZERO {
                    max_bar_qty
                } else {
                    remaining
                };
                let notional = inst.notional_usd(fill_px, fill_qty);
                let comm = ((notional * commission_bps) / dec!(10000)).round_dp(2);
                // NOTE: Market & Stop `fill_px` ALREADY embed exact adverse `+/- slip_px` above;
                // passing `Decimal::ZERO` here avoids double-charging slippage in cash & PnL.
                let (updated_ord, _pos) = self.apply_fill_and_open_position(
                    &ord_id,
                    fill_qty,
                    fill_px,
                    comm,
                    Decimal::ZERO,
                    bar.close_time_ms,
                )?;
                touched_accounts.insert(updated_ord.account_id.clone());
                let ev_type = if updated_ord.state == PaperOrderState::Partial {
                    "PARTIAL_FILL"
                } else {
                    kind
                };
                events.push(PaperExecutionEvent {
                    timestamp_ms: bar.close_time_ms,
                    event_type: ev_type.into(),
                    symbol: bar.symbol.clone(),
                    account_id: updated_ord.account_id.clone(),
                    order_or_position_id: updated_ord.order_id.clone(),
                    quantity: fill_qty,
                    price: fill_px.round_dp(4),
                    realized_pnl_usd: -comm,
                    costs_usd: comm,
                    gap_through_slippage: gapped,
                    detail: format!(
                        "{} {} {} @ {} (filled {}/{}{})",
                        ev_type,
                        fill_qty,
                        bar.symbol,
                        fill_px,
                        updated_ord.filled_qty,
                        updated_ord.requested_qty,
                        if matches!(ord.order_type, OrderType::Limit) || slippage_ticks <= 0 {
                            String::new()
                        } else {
                            format!(", incl {}t price slip", slippage_ticks)
                        }
                    ),
                });
            }
        }

        // 2. Manage open PaperPositions on this bar (MTM + SL / TP1+BE / TP2) strictly per account_id
        let open_ids: Vec<String> = self
            .positions
            .values()
            .filter(|p| p.symbol == bar.symbol)
            .map(|p| p.position_id.clone())
            .collect();

        for pos_id in open_ids {
            let mut pos = match self.positions.remove(&pos_id) {
                Some(p) => p,
                None => continue,
            };
            let acct_id = pos.account_id.clone();
            self.roll_day_if_needed(&acct_id, bar.close_time_ms);
            touched_accounts.insert(acct_id.clone());

            let sl_hit = match pos.side {
                Side::Buy => bar.low <= pos.stop_loss,
                Side::Sell => bar.high >= pos.stop_loss,
            };
            let tp1_hit_now = !pos.tp1_hit
                && match pos.side {
                    Side::Buy => bar.high >= pos.tp1_price,
                    Side::Sell => bar.low <= pos.tp1_price,
                };
            let tp2_hit_now = match pos.side {
                Side::Buy => bar.high >= pos.take_profit,
                Side::Sell => bar.low <= pos.take_profit,
            };

            if sl_hit && (conservative_stop_first || !tp2_hit_now) {
                let (exit_px, gapped) = match pos.side {
                    Side::Buy => {
                        let g = bar.open < pos.stop_loss;
                        (bar.open.min(pos.stop_loss) - slip_px, g)
                    }
                    Side::Sell => {
                        let g = bar.open > pos.stop_loss;
                        (bar.open.max(pos.stop_loss) + slip_px, g)
                    }
                };
                let ticks_pnl = match pos.side {
                    Side::Buy => (exit_px - pos.avg_entry_price) / inst.tick_size,
                    Side::Sell => (pos.avg_entry_price - exit_px) / inst.tick_size,
                };
                let gross = ticks_pnl * inst.tick_value_usd * pos.quantity;
                let exit_comm = (inst.notional_usd(exit_px, pos.quantity) * commission_bps) / dec!(10000);
                let net = (gross - exit_comm).round_dp(2);

                {
                    let m = self.ensure_account_mut(&acct_id);
                    m.cash_usd += net;
                    m.realized_pnl_usd += net;
                    m.daily_realized_pnl_usd += net;
                    if m.daily_realized_pnl_usd > m.best_day_pnl_usd {
                        m.best_day_pnl_usd = m.daily_realized_pnl_usd;
                    }
                }
                self.delete_position(&pos_id)?;
                let r_mult = Self::compute_r_multiple(&pos, inst, pos.quantity, net);
                let reason = if pos.tp1_hit {
                    "BREAK_EVEN_RUNNER_STOP"
                } else {
                    "STRUCTURAL_STOP_LOSS"
                };
                self.record_closed_trade(PaperClosedTrade {
                    trade_id: format!("PTRD-{}-{}", pos_id, bar.close_time_ms),
                    account_id: acct_id.clone(),
                    symbol: pos.symbol.clone(),
                    side: pos.side,
                    quantity: pos.quantity,
                    entry_price: pos.avg_entry_price,
                    exit_price: exit_px.round_dp(4),
                    stop_loss: pos.initial_stop_loss,
                    take_profit: pos.take_profit,
                    gross_pnl_usd: gross.round_dp(2),
                    costs_usd: exit_comm.round_dp(2),
                    net_pnl_usd: net,
                    r_multiple: r_mult,
                    exit_reason: reason.into(),
                    entry_time_ms: pos.entry_time_ms,
                    exit_time_ms: bar.close_time_ms,
                    provenance: "LOCAL_PAPER_BROKER".into(),
                })?;
                events.push(PaperExecutionEvent {
                    timestamp_ms: bar.close_time_ms,
                    event_type: "STOP_EXIT".into(),
                    symbol: pos.symbol.clone(),
                    account_id: acct_id,
                    order_or_position_id: pos_id,
                    quantity: pos.quantity,
                    price: exit_px.round_dp(4),
                    realized_pnl_usd: net,
                    costs_usd: exit_comm.round_dp(2),
                    gap_through_slippage: gapped,
                    detail: format!(
                        "{} @ {} (net ${:.2}{})",
                        if pos.tp1_hit { "BE runner stop" } else { "Structural SL" },
                        exit_px.round_dp(4),
                        net,
                        if gapped { ", gap-through slip" } else { "" }
                    ),
                });
            } else if tp2_hit_now {
                let exit_px = pos.take_profit;
                let ticks_pnl = match pos.side {
                    Side::Buy => (exit_px - pos.avg_entry_price) / inst.tick_size,
                    Side::Sell => (pos.avg_entry_price - exit_px) / inst.tick_size,
                };
                let gross = ticks_pnl * inst.tick_value_usd * pos.quantity;
                let exit_comm = (inst.notional_usd(exit_px, pos.quantity) * commission_bps) / dec!(10000);
                let net = (gross - exit_comm).round_dp(2);

                {
                    let m = self.ensure_account_mut(&acct_id);
                    m.cash_usd += net;
                    m.realized_pnl_usd += net;
                    m.daily_realized_pnl_usd += net;
                    if m.daily_realized_pnl_usd > m.best_day_pnl_usd {
                        m.best_day_pnl_usd = m.daily_realized_pnl_usd;
                    }
                }
                self.delete_position(&pos_id)?;
                let r_mult = Self::compute_r_multiple(&pos, inst, pos.quantity, net);
                self.record_closed_trade(PaperClosedTrade {
                    trade_id: format!("PTRD-{}-{}", pos_id, bar.close_time_ms),
                    account_id: acct_id.clone(),
                    symbol: pos.symbol.clone(),
                    side: pos.side,
                    quantity: pos.quantity,
                    entry_price: pos.avg_entry_price,
                    exit_price: exit_px.round_dp(4),
                    stop_loss: pos.initial_stop_loss,
                    take_profit: pos.take_profit,
                    gross_pnl_usd: gross.round_dp(2),
                    costs_usd: exit_comm.round_dp(2),
                    net_pnl_usd: net,
                    r_multiple: r_mult,
                    exit_reason: "TP2_RUNNER_TARGET".into(),
                    entry_time_ms: pos.entry_time_ms,
                    exit_time_ms: bar.close_time_ms,
                    provenance: "LOCAL_PAPER_BROKER".into(),
                })?;
                events.push(PaperExecutionEvent {
                    timestamp_ms: bar.close_time_ms,
                    event_type: "TP2_EXIT".into(),
                    symbol: pos.symbol.clone(),
                    account_id: acct_id,
                    order_or_position_id: pos_id,
                    quantity: pos.quantity,
                    price: exit_px.round_dp(4),
                    realized_pnl_usd: net,
                    costs_usd: exit_comm.round_dp(2),
                    gap_through_slippage: false,
                    detail: format!("TP2 runner target hit @ {} (net ${:.2})", exit_px.round_dp(4), net),
                });
            } else {
                if tp1_hit_now {
                    let close_qty = inst.round_quantity_down(pos.initial_quantity * dec!(0.60));
                    if close_qty > Decimal::ZERO && close_qty < pos.quantity {
                        let ticks_pnl = match pos.side {
                            Side::Buy => (pos.tp1_price - pos.avg_entry_price) / inst.tick_size,
                            Side::Sell => (pos.avg_entry_price - pos.tp1_price) / inst.tick_size,
                        };
                        let gross = ticks_pnl * inst.tick_value_usd * close_qty;
                        let exit_comm =
                            (inst.notional_usd(pos.tp1_price, close_qty) * commission_bps) / dec!(10000);
                        let net = (gross - exit_comm).round_dp(2);
                        pos.quantity -= close_qty;
                        pos.realized_partial_pnl_usd += net;
                        pos.tp1_hit = true;
                        pos.stop_loss = pos.avg_entry_price; // Break-Even protection!
                        {
                            let m = self.ensure_account_mut(&acct_id);
                            m.cash_usd += net;
                            m.realized_pnl_usd += net;
                            m.daily_realized_pnl_usd += net;
                            if m.daily_realized_pnl_usd > m.best_day_pnl_usd {
                                m.best_day_pnl_usd = m.daily_realized_pnl_usd;
                            }
                        }
                        let r_mult = Self::compute_r_multiple(&pos, inst, close_qty, net);
                        self.record_closed_trade(PaperClosedTrade {
                            trade_id: format!("PTRD-{}-TP1-{}", pos.position_id, bar.close_time_ms),
                            account_id: acct_id.clone(),
                            symbol: pos.symbol.clone(),
                            side: pos.side,
                            quantity: close_qty,
                            entry_price: pos.avg_entry_price,
                            exit_price: pos.tp1_price.round_dp(4),
                            stop_loss: pos.initial_stop_loss,
                            take_profit: pos.take_profit,
                            gross_pnl_usd: gross.round_dp(2),
                            costs_usd: exit_comm.round_dp(2),
                            net_pnl_usd: net,
                            r_multiple: r_mult,
                            exit_reason: "TP1_PARTIAL_BE".into(),
                            entry_time_ms: pos.entry_time_ms,
                            exit_time_ms: bar.close_time_ms,
                            provenance: "LOCAL_PAPER_BROKER".into(),
                        })?;
                        events.push(PaperExecutionEvent {
                            timestamp_ms: bar.close_time_ms,
                            event_type: "TP1_PARTIAL_BE".into(),
                            symbol: pos.symbol.clone(),
                            account_id: acct_id.clone(),
                            order_or_position_id: pos.position_id.clone(),
                            quantity: close_qty,
                            price: pos.tp1_price.round_dp(4),
                            realized_pnl_usd: net,
                            costs_usd: exit_comm.round_dp(2),
                            gap_through_slippage: false,
                            detail: format!(
                                "TP1 60% partial ({}) @ {} (net ${:.2}); SL moved to Break-Even {}",
                                close_qty, pos.tp1_price, net, pos.stop_loss
                            ),
                        });
                    }
                }
                let ticks_mtm = match pos.side {
                    Side::Buy => (bar.close - pos.avg_entry_price) / inst.tick_size,
                    Side::Sell => (pos.avg_entry_price - bar.close) / inst.tick_size,
                };
                pos.mark_price = bar.close;
                pos.unrealized_pnl_usd = (ticks_mtm * inst.tick_value_usd * pos.quantity).round_dp(2);
                pos.updated_at_ms = bar.close_time_ms;
                self.persist_position(&pos)?;
                self.positions.insert(pos_id, pos);
            }
        }

        // Update intraday MTM peak equity strictly per touched account
        for acct_id in touched_accounts {
            let total_unrl = self.total_unrealized_pnl_usd(&acct_id);
            {
                let m = self.ensure_account_mut(&acct_id);
                let mtm_eq = m.cash_usd + total_unrl;
                if mtm_eq > m.peak_equity_usd {
                    m.peak_equity_usd = mtm_eq;
                }
            }
            self.persist_metrics_for(&acct_id)?;
        }
        Ok(events)
    }

    /// Marks an order as UNKNOWN (e.g. simulated disconnect mid-flight), locking all further orders on that account.
    pub fn mark_unknown(&mut self, order_id: &str, reason: &str, now_ms: i64) -> Result<PaperOrder, PaperBrokerError> {
        let ord = self
            .orders
            .get_mut(order_id)
            .ok_or_else(|| PaperBrokerError::OrderNotFound(order_id.into()))?;
        let was_unknown = ord.state == PaperOrderState::Unknown;
        let acct_id = ord.account_id.clone();
        ord.state = PaperOrderState::Unknown;
        ord.note = format!("UNKNOWN_LOCK: {reason}");
        ord.updated_at_ms = now_ms;
        ord.transitions.push(OrderStateTransition {
            state: PaperOrderState::Unknown,
            timestamp_ms: now_ms,
            note: format!("UNKNOWN_LOCK: {reason}"),
        });
        let snap = ord.clone();
        self.persist_order(&snap)?;
        if !was_unknown {
            *self.unknown_orders_by_account.entry(acct_id).or_insert(0) += 1;
        }
        Ok(snap)
    }

    /// Explicit reconciliation resolving an UNKNOWN order to Canceled or Filled so normal paper trading may resume.
    /// When resolved to `Filled`, NEVER fabricates a synthetic `(stop_loss + take_profit) / 2` price (ONT-05):
    /// requires a verified `reconciled_fill_price`, `avg_fill_price`, or `limit_or_stop_price`.
    pub fn reconcile_unknown(
        &mut self,
        order_id: &str,
        resolved_state: PaperOrderState,
        note: &str,
        now_ms: i64,
    ) -> Result<PaperOrder, PaperBrokerError> {
        self.reconcile_unknown_with_price(order_id, resolved_state, None, note, now_ms)
    }

    /// Explicit atomic reconciliation allowing an operator/broker-verified `reconciled_fill_price`.
    pub fn reconcile_unknown_with_price(
        &mut self,
        order_id: &str,
        resolved_state: PaperOrderState,
        reconciled_fill_price: Option<Decimal>,
        note: &str,
        now_ms: i64,
    ) -> Result<PaperOrder, PaperBrokerError> {
        self.with_atomic_tx(|this| {
            let existing = this
                .orders
                .get(order_id)
                .ok_or_else(|| PaperBrokerError::OrderNotFound(order_id.into()))?
                .clone();
            if existing.state != PaperOrderState::Unknown {
                return Err(PaperBrokerError::InvalidTransition(
                    existing.state,
                    resolved_state,
                ));
            }
            if resolved_state == PaperOrderState::Unknown {
                return Err(PaperBrokerError::InvalidTransition(
                    existing.state,
                    resolved_state,
                ));
            }

            if resolved_state == PaperOrderState::Filled {
                let remaining = (existing.requested_qty - existing.filled_qty).max(Decimal::ZERO);
                if remaining > Decimal::ZERO {
                    let verified_px = reconciled_fill_price
                        .or(existing.avg_fill_price)
                        .or(existing.limit_or_stop_price)
                        .ok_or_else(|| {
                            PaperBrokerError::InvalidOrder(
                                "reconciling an UNKNOWN market order to Filled requires an explicit positive reconciled_fill_price (synthetic SL/TP midpoint forbidden)".into(),
                            )
                        })?;
                    PositiveDecimal::new(verified_px).map_err(|_| {
                        PaperBrokerError::InvalidOrder(
                            "reconciled_fill_price must be strictly positive".into(),
                        )
                    })?;
                    let (mut filled, _pos) = this.apply_fill_and_open_position(
                        order_id,
                        remaining,
                        verified_px,
                        Decimal::ZERO,
                        Decimal::ZERO,
                        now_ms,
                    )?;
                    filled.note = format!("RECONCILED_FILL: {note}");
                    this.persist_order(&filled)?;
                    this.orders.insert(filled.order_id.clone(), filled.clone());
                    return Ok(filled);
                }
            }

            let acct_id = existing.account_id.clone();
            let ord = this
                .orders
                .get_mut(order_id)
                .ok_or_else(|| PaperBrokerError::OrderNotFound(order_id.into()))?;
            ord.state = resolved_state;
            ord.note = format!("RECONCILED: {note}");
            ord.updated_at_ms = now_ms;
            ord.transitions.push(OrderStateTransition {
                state: resolved_state,
                timestamp_ms: now_ms,
                note: format!("RECONCILED: {note}"),
            });
            let snap = ord.clone();
            this.persist_order(&snap)?;
            if let Some(c) = this.unknown_orders_by_account.get_mut(&acct_id) {
                *c = c.saturating_sub(1);
            }
            Ok(snap)
        })
    }

    pub fn list_orders(&self) -> Vec<PaperOrder> {
        let mut out: Vec<_> = self.orders.values().cloned().collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.created_at_ms));
        out
    }

    pub fn list_positions(&self) -> Vec<PaperPosition> {
        let mut out: Vec<_> = self.positions.values().cloned().collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.entry_time_ms));
        out
    }

    pub fn list_closed_trades(&self) -> Vec<PaperClosedTrade> {
        self.closed_trades.iter().cloned().collect()
    }

    pub fn total_unrealized_pnl_usd(&self, account_id: &str) -> Decimal {
        self.positions
            .values()
            .filter(|p| p.account_id == account_id)
            .map(|p| p.unrealized_pnl_usd)
            .sum::<Decimal>()
            .round_dp(2)
    }

    /// Strict fail-closed notional exposure calculation rejecting unknown symbols (ONT-05: never falls back to unmultiplied `mark_price * qty`).
    pub fn open_exposure_usd_checked(
        &self,
        account_id: &str,
        instruments: &InstrumentRegistry,
    ) -> Result<Decimal, PaperBrokerError> {
        let mut total = Decimal::ZERO;
        for p in self.positions.values().filter(|p| p.account_id == account_id) {
            let inst = instruments.resolve(&p.symbol).map_err(|e| {
                PaperBrokerError::InvalidOrder(format!(
                    "cannot compute notional exposure for unknown symbol '{}': {e}",
                    p.symbol
                ))
            })?;
            total += inst.notional_usd(p.mark_price, p.quantity);
        }
        Ok(total.round_dp(2))
    }

    pub fn open_exposure_usd(&self, account_id: &str, instruments: &InstrumentRegistry) -> Decimal {
        self.open_exposure_usd_checked(account_id, instruments)
            .unwrap_or(Decimal::MAX)
    }

    /// Builds an expiring manually-reviewed live proposal ticket (NEVER auto-executes!).
    #[allow(clippy::too_many_arguments)]
    pub fn build_manual_live_proposal(
        account_alias: &str,
        symbol: &str,
        side: Side,
        order_type: OrderType,
        quantity: Decimal,
        stop_loss: Decimal,
        take_profit: Decimal,
        estimated_cost_usd: Decimal,
        quote: &Quote,
        now_ms: i64,
        expiry_secs: u64,
    ) -> ManualLiveProposal {
        let ref_px = match side {
            Side::Buy => quote.ask,
            Side::Sell => quote.bid,
        };
        ManualLiveProposal {
            proposal_id: format!("LIVE-PROP-{}", uuid::Uuid::new_v4().simple()),
            account_alias: account_alias.into(),
            symbol: symbol.into(),
            side,
            order_type,
            quantity,
            limit_or_ref_price: ref_px,
            stop_loss,
            take_profit,
            estimated_cost_usd,
            quote_bid_at_creation: quote.bid,
            quote_ask_at_creation: quote.ask,
            created_at_ms: now_ms,
            expires_at_ms: now_ms + (expiry_secs as i64) * 1000,
            manual_submission_only: true,
            instruction: "REVIEW ONLY — Submit manually inside your authorized broker terminal. Neon Swarm never clicks live submit.".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;
    use traddy_domain::Timeframe;

    #[test]
    fn duplicate_idempotency_key_rejected() {
        let mut broker = PaperBroker::open_in_memory(dec!(100000)).unwrap();
        broker
            .submit_validated_paper_order(
                "idem-001",
                "LOCAL-PAPER-01",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                dec!(0.50),
                dec!(2645),
                dec!(2665),
                "EV-1",
                1000,
            )
            .unwrap();
        let err = broker
            .submit_validated_paper_order(
                "idem-001",
                "LOCAL-PAPER-01",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                dec!(0.50),
                dec!(2645),
                dec!(2665),
                "EV-1",
                1001,
            )
            .unwrap_err();
        assert_eq!(err, PaperBrokerError::DuplicateIdempotencyKey("idem-001".into()));
    }

    #[test]
    fn unknown_state_blocks_new_orders_until_reconciled() {
        let mut broker = PaperBroker::open_in_memory(dec!(100000)).unwrap();
        let ord = broker
            .submit_validated_paper_order(
                "idem-100",
                "LOCAL-PAPER-01",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                dec!(0.50),
                dec!(2645),
                dec!(2665),
                "EV-1",
                1000,
            )
            .unwrap();
        broker.mark_unknown(&ord.order_id, "Simulated disconnect", 1005).unwrap();

        let blocked = broker.submit_validated_paper_order(
            "idem-101",
            "LOCAL-PAPER-01",
            "XAUUSD",
            Side::Buy,
            OrderType::Market,
            dec!(0.50),
            dec!(2645),
            dec!(2665),
            "EV-2",
            1010,
        );
        assert_eq!(
            blocked.unwrap_err(),
            PaperBrokerError::UnknownOrderLock("LOCAL-PAPER-01".into())
        );

        broker
            .reconcile_unknown(&ord.order_id, PaperOrderState::Canceled, "Verified no broker fill", 1020)
            .unwrap();
        assert!(broker
            .submit_validated_paper_order(
                "idem-102",
                "LOCAL-PAPER-01",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                dec!(0.50),
                dec!(2645),
                dec!(2665),
                "EV-3",
                1025,
            )
            .is_ok());
    }

    #[test]
    fn live_proposal_expires_on_quote_change_or_timeout() {
        let q = Quote {
            symbol: "XAUUSD".into(),
            bid: dec!(2650.00),
            ask: dec!(2650.10),
            event_time_ms: 10_000,
            ingestion_time_ms: 10_005,
            source: "SYNTHETIC".into(),
            is_synthetic: true,
        };
        let prop = PaperBroker::build_manual_live_proposal(
            "Personal-Manual",
            "XAUUSD",
            Side::Buy,
            OrderType::Limit,
            dec!(0.20),
            dec!(2645),
            dec!(2665),
            dec!(4.50),
            &q,
            10_000,
            30,
        );
        assert!(prop.manual_submission_only);
        assert!(prop.is_valid_for_review(&q, 20_000));
        assert!(!prop.is_valid_for_review(&q, 45_000)); // Expired!
        let mut moved = q.clone();
        moved.bid = dec!(2650.25);
        assert!(!prop.is_valid_for_review(&moved, 20_000)); // Quote changed!
    }

    #[test]
    fn limit_nonfill_then_fill_tp1_be_runner_and_wal_crash_recovery() {
        let dir = std::env::temp_dir().join(format!("traddy_pb_wal_{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("broker.sqlite");
        let db_str = db_path.to_str().unwrap();

        let reg = InstrumentRegistry::canonical();
        let xau = reg.resolve("XAUUSD").unwrap();

        let bar = |idx: i64, o: Decimal, h: Decimal, l: Decimal, c: Decimal| Candle {
            symbol: "XAUUSD".into(),
            timeframe: Timeframe::M5,
            open_time_ms: 1_793_620_800_000 + idx * 300_000,
            close_time_ms: 1_793_620_800_000 + (idx + 1) * 300_000,
            open: o,
            high: h,
            low: l,
            close: c,
            volume: dec!(500),
            spread_ticks: 10,
            is_closed: true,
            source: "TEST".into(),
            is_synthetic: true,
        };

        let saved_cash;
        let saved_realized;
        {
            let mut broker = PaperBroker::open_sqlite_wal(db_str, dec!(100000)).unwrap();
            let ord = broker
                .submit_resting_order(
                    "lim-1",
                    "LOCAL-PAPER-01",
                    "XAUUSD",
                    Side::Buy,
                    OrderType::Limit,
                    Some(dec!(2650.00)),
                    dec!(1.00),
                    dec!(2645.00),
                    dec!(2665.00),
                    "EV-LIM",
                    1_793_620_800_000,
                )
                .unwrap();

            // Bar 0 stays above limit 2650 -> MUST NOT FILL (genuine limit non-fill!)
            let ev0 = broker
                .process_closed_bar(&bar(0, dec!(2652), dec!(2654), dec!(2651), dec!(2653)), xau, dec!(1.5), 2, true)
                .unwrap();
            assert!(ev0.is_empty());
            assert!(broker.list_positions().is_empty());

            // Bar 1 dips to 2649.50 -> Limit fills @ 2650.00 and creates live PaperPosition!
            let ev1 = broker
                .process_closed_bar(&bar(1, dec!(2653), dec!(2654), dec!(2649.50), dec!(2652)), xau, dec!(1.5), 2, true)
                .unwrap();
            assert!(ev1.iter().any(|e| e.event_type == "LIMIT_FILL"));
            assert_eq!(broker.list_positions().len(), 1);
            assert_eq!(broker.list_positions()[0].avg_entry_price, dec!(2650.00));
            assert_eq!(broker.list_positions()[0].unrealized_pnl_usd, dec!(200.00)); // +$2 * 100oz

            // Bar 2 hits TP1 (2657.50 = 1.5R) -> 60% partial close (0.60 lots) + SL shifts to BE (2650.00)!
            let ev2 = broker
                .process_closed_bar(&bar(2, dec!(2652), dec!(2658.50), dec!(2651.50), dec!(2656.00)), xau, dec!(1.5), 2, true)
                .unwrap();
            assert!(ev2.iter().any(|e| e.event_type == "TP1_PARTIAL_BE"));
            let pos = &broker.list_positions()[0];
            assert!(pos.tp1_hit);
            assert_eq!(pos.quantity, dec!(0.40));
            assert_eq!(pos.stop_loss, dec!(2650.00)); // Break-Even shift verified!
            assert_eq!(ord.order_id, pos.source_order_id);

            saved_cash = broker.account_metrics().cash_usd;
            saved_realized = broker.account_metrics().realized_pnl_usd;
            // Gross TP1 (0.60 lots * 750 ticks * $1 = $450.00) - entry comm ($39.75) - TP1 exit comm ($23.92) = $386.33
            assert_eq!(saved_realized.round_dp(2), dec!(386.33));
        }

        // Simulate abrupt restart: reopen SQLite WAL and assert bit-identical cash, realized PnL & open runner position!
        {
            let mut reopened = PaperBroker::open_sqlite_wal(db_str, dec!(100000)).unwrap();
            assert_eq!(reopened.account_metrics().cash_usd.round_dp(2), saved_cash.round_dp(2));
            assert_eq!(reopened.account_metrics().realized_pnl_usd.round_dp(2), saved_realized.round_dp(2));
            assert_eq!(reopened.list_positions().len(), 1);
            assert_eq!(reopened.list_positions()[0].quantity, dec!(0.40));
            assert!(reopened.list_positions()[0].tp1_hit);

            // Bar 3 gaps down past BE stop (open 2648 < 2650) -> gap-through slippage modeled!
            let ev3 = reopened
                .process_closed_bar(&bar(3, dec!(2648.00), dec!(2649.00), dec!(2647.00), dec!(2648.50)), xau, dec!(1.5), 2, true)
                .unwrap();
            assert_eq!(ev3.len(), 1);
            assert_eq!(ev3[0].event_type, "STOP_EXIT");
            assert!(ev3[0].gap_through_slippage);
            assert_eq!(ev3[0].price, dec!(2647.98)); // bar.open 2648.00 - 2 ticks (0.02)
            assert!(reopened.list_positions().is_empty());
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn usdjpy_notional_and_lowercase_symbol_normalization_work() {
        let reg = InstrumentRegistry::canonical();
        let usdjpy = reg.resolve("USDJPY").unwrap();
        let mut broker = PaperBroker::open_in_memory(dec!(100000)).unwrap();

        // Submit with lowercase "usdjpy" -> must normalize to "USDJPY"
        let ord = broker
            .submit_resting_order(
                "idem-usdjpy-1",
                "ACC-1",
                "usdjpy",
                Side::Buy,
                OrderType::Limit,
                Some(dec!(155.00)),
                dec!(0.15),
                dec!(154.50),
                dec!(156.50),
                "EV-JPY",
                1_700_000_000_000,
            )
            .unwrap();
        assert_eq!(ord.symbol, "USDJPY");

        // Bar triggers fill on "USDJPY" (matching normalized symbol!)
        let bar = Candle {
            symbol: "USDJPY".into(),
            timeframe: Timeframe::M5,
            open_time_ms: 1_700_000_000_000,
            close_time_ms: 1_700_000_300_000,
            open: dec!(155.10),
            high: dec!(155.20),
            low: dec!(154.90),
            close: dec!(155.05),
            volume: dec!(500),
            spread_ticks: 2,
            is_closed: true,
            is_synthetic: true,
            source: "TEST_SYNTHETIC".into(),
        };
        let evs = broker
            .process_closed_bar(&bar, usdjpy, dec!(1.5), 2, true)
            .unwrap();
        assert!(evs.iter().any(|e| e.event_type == "LIMIT_FILL"));
        // 0.15 lots USDJPY = $15,000 USD base notional -> 1.5 bps entry comm = $2.25 (NOT ~$348.75!)
        assert_eq!(evs[0].costs_usd, dec!(2.25));
        // Open exposure must be $15,000.00 (NOT $2,325,750!)
        assert_eq!(broker.open_exposure_usd("ACC-1", &reg), dec!(15000.00));
    }

    #[test]
    fn multi_account_isolation_partial_exit_stop_modify_and_unknown_fill_reconciliation() {
        let dir = std::env::temp_dir().join(format!(
            "traddy_pb_multi_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("multi.sqlite");
        let db_str = db_path.to_str().unwrap();

        let reg = InstrumentRegistry::canonical();
        let xau = reg.resolve("XAUUSD").unwrap();

        let pos_a_id: String;
        let cash_a_after_partial: Decimal;
        let unk_order_id: String;
        {
            let mut broker = PaperBroker::open_sqlite_wal(db_str, dec!(100000)).unwrap();

            // 1. Record a RiskGate-vetoed order on ACC-A -> must have Proposed -> Rejected transitions and zero cash impact
            let rej = broker
                .record_rejected_order(
                    "rej-key-1",
                    "ACC-A",
                    "XAUUSD",
                    Side::Buy,
                    OrderType::Market,
                    None,
                    dec!(2640.00),
                    dec!(2680.00),
                    "KILL_SWITCH_ACTIVE",
                    1_793_620_000_000,
                )
                .unwrap();
            assert_eq!(rej.state, PaperOrderState::Rejected);
            assert_eq!(rej.transitions.len(), 2);
            assert_eq!(rej.transitions[0].state, PaperOrderState::Proposed);
            assert_eq!(rej.transitions[1].state, PaperOrderState::Rejected);
            assert_eq!(broker.account_metrics_for("ACC-A").cash_usd, dec!(100000.00));

            // 2. Fill order on ACC-A (cash changes ONLY on ACC-A; ACC-B remains untouched at $100,000.00!)
            let ord_a = broker
                .submit_validated_paper_order(
                    "acc-a-ord-1",
                    "ACC-A",
                    "XAUUSD",
                    Side::Buy,
                    OrderType::Market,
                    dec!(1.00),
                    dec!(2645.00),
                    dec!(2670.00),
                    "EV-A",
                    1_793_620_100_000,
                )
                .unwrap();
            assert_eq!(ord_a.transitions.len(), 3); // Proposed -> Validated -> Accepted
            let (_filled_a, pos_a) = broker
                .apply_fill_and_open_position(
                    &ord_a.order_id,
                    dec!(1.00),
                    dec!(2650.00),
                    dec!(20.00),
                    dec!(5.00),
                    1_793_620_105_000,
                )
                .unwrap();
            pos_a_id = pos_a.position_id.clone();

            assert_eq!(broker.account_metrics_for("ACC-A").cash_usd, dec!(99975.00));
            assert_eq!(
                broker.account_metrics_for("ACC-B").cash_usd,
                dec!(100000.00),
                "ACC-A activity must NEVER bleed into ACC-B metrics!"
            );

            // 3. ICC Sec 4.3 stop modification: widening SL past initial_stop_loss MUST fail; tightening SL succeeds!
            let widen_err = broker
                .modify_position_stops(&pos_a_id, Some(dec!(2644.00)), None, 1_793_620_110_000)
                .unwrap_err();
            assert!(matches!(widen_err, PaperBrokerError::InvalidOrder(_)));
            let tightened = broker
                .modify_position_stops(
                    &pos_a_id,
                    Some(dec!(2648.00)),
                    Some(dec!(2675.00)),
                    1_793_620_115_000,
                )
                .unwrap();
            assert_eq!(tightened.stop_loss, dec!(2648.00));
            assert_eq!(tightened.take_profit, dec!(2675.00));

            // 4. Partial 50% exit + SL->BE on ACC-A -> records PaperClosedTrade and updates ONLY ACC-A
            let q = Quote {
                symbol: "XAUUSD".into(),
                bid: dec!(2656.00),
                ask: dec!(2656.10),
                event_time_ms: 1_793_620_200_000,
                ingestion_time_ms: 1_793_620_205_000,
                source: "TEST".into(),
                is_synthetic: true,
            };
            let (ev, rem_pos) = broker
                .close_position_partial(
                    &pos_a_id,
                    dec!(0.50),
                    true,
                    &q,
                    xau,
                    dec!(1.5),
                    1,
                    1_793_620_205_000,
                )
                .unwrap();
            assert_eq!(ev.event_type, "MANUAL_PARTIAL_CLOSE");
            let rem = rem_pos.expect("50% runner remains open");
            assert_eq!(rem.quantity, dec!(0.50));
            assert_eq!(rem.stop_loss, dec!(2650.00)); // Shifted to Break-Even!
            assert_eq!(broker.list_closed_trades().len(), 1);
            assert_eq!(broker.list_closed_trades()[0].account_id, "ACC-A");
            assert_eq!(broker.list_closed_trades()[0].exit_reason, "MANUAL_PARTIAL_BE");
            cash_a_after_partial = broker.account_metrics_for("ACC-A").cash_usd;
            assert!(cash_a_after_partial > dec!(100200.00));
            assert_eq!(broker.account_metrics_for("ACC-B").cash_usd, dec!(100000.00));

            // 5. ACC-B order marked UNKNOWN and reconciled as Filled -> opens live position on ACC-B!
            let ord_b = broker
                .submit_resting_order(
                    "acc-b-unk-1",
                    "ACC-B",
                    "XAUUSD",
                    Side::Sell,
                    OrderType::Limit,
                    Some(dec!(2660.00)),
                    dec!(0.20),
                    dec!(2665.00),
                    dec!(2645.00),
                    "EV-B",
                    1_793_620_300_000,
                )
                .unwrap();
            unk_order_id = ord_b.order_id.clone();
            broker
                .mark_unknown(&unk_order_id, "Simulated drop", 1_793_620_305_000)
                .unwrap();
            let rec_b = broker
                .reconcile_unknown(
                    &unk_order_id,
                    PaperOrderState::Filled,
                    "Confirmed limit fill during reconnect",
                    1_793_620_310_000,
                )
                .unwrap();
            assert_eq!(rec_b.state, PaperOrderState::Filled);
            assert_eq!(rec_b.filled_qty, dec!(0.20));
            assert!(broker
                .list_positions()
                .iter()
                .any(|p| p.account_id == "ACC-B" && p.source_order_id == unk_order_id));
        }

        // Reopen WAL -> verify strict per-account metrics & closed trades survive crash/restart!
        {
            let reopened = PaperBroker::open_sqlite_wal(db_str, dec!(100000)).unwrap();
            assert_eq!(
                reopened.account_metrics_for("ACC-A").cash_usd,
                cash_a_after_partial
            );
            assert_eq!(reopened.account_metrics_for("ACC-B").cash_usd, dec!(100000.00));
            assert_eq!(reopened.list_closed_trades().len(), 1);
            assert_eq!(reopened.list_positions().len(), 2);
            let ord_b = reopened
                .list_orders()
                .into_iter()
                .find(|o| o.order_id == unk_order_id)
                .unwrap();
            assert_eq!(ord_b.state, PaperOrderState::Filled);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn market_and_stop_bar_fills_charge_slippage_once_not_twice() {
        let reg = InstrumentRegistry::canonical();
        let xau = reg.resolve("XAUUSD").unwrap(); // tick_size = 0.01, tick_value_usd = 1.00 per lot
        let mut broker = PaperBroker::open_in_memory(dec!(100000)).unwrap();

        // Resting Market BUY 1.00 lot XAUUSD with 0 commission, 2 ticks slippage, 0 spread
        broker
            .submit_resting_order(
                "slip-once-mkt-1",
                "SLIP-ACCT",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                None,
                dec!(1.00),
                dec!(2640.00),
                dec!(2680.00),
                "EV-SLIP-1",
                1_700_000_000_000,
            )
            .unwrap();

        let bar = Candle {
            symbol: "XAUUSD".into(),
            timeframe: Timeframe::M5,
            open_time_ms: 1_700_000_000_000,
            close_time_ms: 1_700_000_300_000,
            open: dec!(2650.00),
            high: dec!(2652.00),
            low: dec!(2649.00),
            close: dec!(2650.00),
            volume: dec!(1000),
            spread_ticks: 2, // half_spread = 1 tick ($0.01)
            is_closed: true,
            is_synthetic: true,
            source: "TEST".into(),
        };
        let evs = broker
            .process_closed_bar(&bar, xau, Decimal::ZERO, 2, true)
            .unwrap();
        assert_eq!(evs.len(), 1);
        assert_eq!(evs[0].event_type, "MARKET_FILL");
        // Fill price embeds 1-tick half_spread ($0.01) + 2-tick slippage ($0.02): 2650.03
        assert_eq!(evs[0].price, dec!(2650.03));
        // Cash MUST NOT be separately charged $2.00 on top of the slipped entry price!
        assert_eq!(evs[0].costs_usd, Decimal::ZERO);
        assert_eq!(broker.account_metrics_for("SLIP-ACCT").cash_usd, dec!(100000.00));

        // Close flat at unslipped 2650.00 with 0 exit slippage & 0 commission -> realized loss MUST be exactly -$3.00 (1x half_spread + 1x slip, NOT -$5.00!)
        let pos_id = broker.list_positions()[0].position_id.clone();
        let flat_quote = Quote {
            symbol: "XAUUSD".into(),
            bid: dec!(2650.00),
            ask: dec!(2650.00),
            event_time_ms: 1_700_000_310_000,
            ingestion_time_ms: 1_700_000_310_000,
            source: "TEST".into(),
            is_synthetic: true,
        };
        let close_ev = broker
            .close_position_market(&pos_id, &flat_quote, xau, Decimal::ZERO, 0, 1_700_000_310_000)
            .unwrap();
        assert_eq!(close_ev.realized_pnl_usd, dec!(-3.00));
        assert_eq!(broker.account_metrics_for("SLIP-ACCT").cash_usd, dec!(99997.00));

        // Now verify resting STOP BUY @ 2651.00 with 2 ticks slippage fills @ 2651.02 and loses exactly -$2.00 (1x, NOT -$4.00!) when closed @ 2651.00
        broker
            .submit_resting_order(
                "slip-once-stp-1",
                "SLIP-STP-ACCT",
                "XAUUSD",
                Side::Buy,
                OrderType::Stop,
                Some(dec!(2651.00)),
                dec!(1.00),
                dec!(2640.00),
                dec!(2680.00),
                "EV-SLIP-2",
                1_700_000_320_000,
            )
            .unwrap();
        let evs_stp = broker
            .process_closed_bar(&bar, xau, Decimal::ZERO, 2, true)
            .unwrap();
        assert_eq!(evs_stp.len(), 1);
        assert_eq!(evs_stp[0].event_type, "STOP_FILL");
        assert_eq!(evs_stp[0].price, dec!(2651.02));
        assert_eq!(evs_stp[0].costs_usd, Decimal::ZERO);
        assert_eq!(broker.account_metrics_for("SLIP-STP-ACCT").cash_usd, dec!(100000.00));
        let stp_pos_id = broker
            .list_positions()
            .into_iter()
            .find(|p| p.account_id == "SLIP-STP-ACCT")
            .unwrap()
            .position_id;
        let flat_stp_quote = Quote {
            symbol: "XAUUSD".into(),
            bid: dec!(2651.00),
            ask: dec!(2651.00),
            event_time_ms: 1_700_000_330_000,
            ingestion_time_ms: 1_700_000_330_000,
            source: "TEST".into(),
            is_synthetic: true,
        };
        let close_stp = broker
            .close_position_market(&stp_pos_id, &flat_stp_quote, xau, Decimal::ZERO, 0, 1_700_000_330_000)
            .unwrap();
        assert_eq!(close_stp.realized_pnl_usd, dec!(-2.00));
        assert_eq!(broker.account_metrics_for("SLIP-STP-ACCT").cash_usd, dec!(99998.00));
    }

    #[test]
    fn ont05_reconcile_requires_verified_price_and_reject_preserves_idempotency() {
        let mut broker = PaperBroker::open_in_memory(dec!(100000)).unwrap();
        let ord = broker
            .submit_validated_paper_order(
                "mkt-unk-key",
                "ACC-RECON",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                dec!(0.50),
                dec!(2640.00),
                dec!(2680.00),
                "EV-R",
                1_700_000_000_000,
            )
            .unwrap();
        broker
            .mark_unknown(&ord.order_id, "Drop", 1_700_000_001_000)
            .unwrap();
        assert!(broker.has_unknown_order("ACC-RECON"));

        // Reconciling an UNKNOWN Market order to Filled WITHOUT verified fill price MUST fail closed (no synthetic (SL+TP)/2!)
        assert!(matches!(
            broker.reconcile_unknown(&ord.order_id, PaperOrderState::Filled, "no price", 1_700_000_002_000),
            Err(PaperBrokerError::InvalidOrder(_))
        ));
        assert!(broker.has_unknown_order("ACC-RECON"));

        // Supplying an explicit verified fill price succeeds atomically & unlocks account!
        let filled = broker
            .reconcile_unknown_with_price(
                &ord.order_id,
                PaperOrderState::Filled,
                Some(dec!(2652.25)),
                "Broker fill ticket #991",
                1_700_000_003_000,
            )
            .unwrap();
        assert_eq!(filled.avg_fill_price, Some(dec!(2652.25)));
        assert!(!broker.has_unknown_order("ACC-RECON"));

        // Duplicate idempotency key on record_rejected_order MUST reject (never mutate with -rej-ts!)
        let err = broker
            .record_rejected_order(
                "mkt-unk-key",
                "ACC-RECON",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                None,
                dec!(2640),
                dec!(2680),
                "DUP",
                1_700_000_004_000,
            )
            .unwrap_err();
        assert!(matches!(err, PaperBrokerError::DuplicateIdempotencyKey(_)));
    }

    proptest::proptest! {
        #[test]
        fn idempotent_order_submission_never_duplicates_order(
            key in "[a-z0-9_-]{4,20}",
            qty_tenths in 1i64..20i64,
        ) {
            let mut broker = PaperBroker::open_in_memory(dec!(50_000)).unwrap();
            let qty = Decimal::new(qty_tenths, 1);
            let o1 = broker
                .submit_validated_paper_order(
                    &key,
                    "ACC-PROP",
                    "XAUUSD",
                    Side::Buy,
                    OrderType::Market,
                    qty,
                    dec!(2640),
                    dec!(2680),
                    "ev-prop",
                    10_000,
                )
                .unwrap();
            let o2 = broker.submit_validated_paper_order(
                &key,
                "ACC-PROP",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                qty,
                dec!(2640),
                dec!(2680),
                "ev-prop",
                10_100,
            );
            proptest::prop_assert!(!o1.order_id.is_empty());
            proptest::prop_assert!(matches!(o2, Err(PaperBrokerError::DuplicateIdempotencyKey(_))));
            proptest::prop_assert_eq!(broker.order_count(), 1);
        }

        #[test]
        fn unknown_order_always_blocks_new_submissions_until_reconciled(
            k1 in "[a-z0-9]{4,12}",
            k2 in "[a-z0-9]{4,12}",
        ) {
            proptest::prop_assume!(k1 != k2);
            let mut broker = PaperBroker::open_in_memory(dec!(50_000)).unwrap();
            let o1 = broker
                .submit_validated_paper_order(
                    &k1,
                    "ACC-LOCK",
                    "XAUUSD",
                    Side::Buy,
                    OrderType::Market,
                    dec!(1),
                    dec!(2640),
                    dec!(2680),
                    "ev-1",
                    10_000,
                )
                .unwrap();
            broker.mark_unknown(&o1.order_id, "disconnect", 10_100).unwrap();
            proptest::prop_assert!(broker.has_unknown_order("ACC-LOCK"));
            let blocked = broker.submit_validated_paper_order(
                &k2,
                "ACC-LOCK",
                "XAUUSD",
                Side::Buy,
                OrderType::Market,
                dec!(1),
                dec!(2640),
                dec!(2680),
                "ev-2",
                10_200,
            );
            proptest::prop_assert!(matches!(blocked, Err(PaperBrokerError::UnknownOrderLock(_))));
        }

        #[test]
        fn long_gap_through_stop_never_fills_better_than_bar_open(
            gap_below_sl in 1i64..40i64,
        ) {
            let reg = InstrumentRegistry::canonical();
            let xau = reg.resolve("XAUUSD").unwrap();
            let mut broker = PaperBroker::open_in_memory(dec!(100_000)).unwrap();
            let ord = broker
                .submit_validated_paper_order(
                    "gap-prop-1",
                    "ACC-GAP",
                    "XAUUSD",
                    Side::Buy,
                    OrderType::Market,
                    dec!(1),
                    dec!(2640),
                    dec!(2690),
                    "ev-gap",
                    10_000,
                )
                .unwrap();
            broker
                .apply_fill_and_open_position(&ord.order_id, dec!(1), dec!(2650), dec!(0), dec!(0), 10_100)
                .unwrap();
            let gap_open = dec!(2640) - Decimal::new(gap_below_sl, 0);
            let bar = Candle {
                symbol: "XAUUSD".into(),
                timeframe: Timeframe::M15,
                open_time_ms: 20_000,
                close_time_ms: 30_000,
                open: gap_open,
                high: gap_open + dec!(2),
                low: gap_open - dec!(5),
                close: gap_open - dec!(1),
                volume: dec!(100),
                spread_ticks: 10,
                is_closed: true,
                source: "TEST".into(),
                is_synthetic: true,
            };
            broker.process_closed_bar(&bar, xau, dec!(0), 0, true).unwrap();
            let closed = broker.list_closed_trades();
            proptest::prop_assert_eq!(closed.len(), 1);
            proptest::prop_assert!(closed[0].exit_price <= gap_open);
        }
    }
}
