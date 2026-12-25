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
use std::collections::{HashMap, HashSet};
use thiserror::Error;
use traddy_domain::{Candle, InstrumentRegistry, InstrumentSpec, Quote, Side};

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PaperExecutionEvent {
    pub timestamp_ms: i64,
    pub event_type: String, // "LIMIT_FILL" | "STOP_FILL" | "MARKET_FILL" | "PARTIAL_FILL" | "TP1_PARTIAL_BE" | "TP2_EXIT" | "STOP_EXIT" | "MANUAL_CLOSE"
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
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if m <= 2 { y + 1 } else { y };
    format!("{yr:04}-{m:02}-{d:02}")
}

pub struct PaperBroker {
    conn: Connection,
    orders: HashMap<String, PaperOrder>,
    positions: HashMap<String, PaperPosition>,
    idempotency_keys: HashSet<String>,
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

impl PaperBroker {
    pub fn open_in_memory(starting_cash_usd: Decimal) -> Result<Self, PaperBrokerError> {
        let conn = Connection::open_in_memory().map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Self::init(conn, starting_cash_usd)
    }

    pub fn open_sqlite_wal(path: &str, starting_cash_usd: Decimal) -> Result<Self, PaperBrokerError> {
        let conn = Connection::open(path).map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Self::init(conn, starting_cash_usd)
    }

    fn init(conn: Connection, starting_cash_usd: Decimal) -> Result<Self, PaperBrokerError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS paper_orders (
                order_id TEXT PRIMARY KEY,
                idempotency_key TEXT UNIQUE NOT NULL,
                account_id TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS paper_positions (
                position_id TEXT PRIMARY KEY,
                account_id TEXT NOT NULL,
                symbol TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS paper_account_metrics (
                singleton_id INTEGER PRIMARY KEY CHECK (singleton_id = 1),
                payload_json TEXT NOT NULL
            );",
        )
        .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;

        let mut orders = HashMap::new();
        let mut idempotency_keys = HashSet::new();
        let mut fallback_cash = starting_cash_usd;
        {
            let mut stmt = conn
                .prepare("SELECT payload_json FROM paper_orders ORDER BY updated_at_ms ASC")
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            for r in rows {
                let json = r.map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
                if let Ok(ord) = serde_json::from_str::<PaperOrder>(&json) {
                    fallback_cash -= ord.commission_usd + ord.slippage_usd;
                    idempotency_keys.insert(ord.idempotency_key.clone());
                    orders.insert(ord.order_id.clone(), ord);
                }
            }
        }

        let mut positions = HashMap::new();
        {
            let mut stmt = conn
                .prepare("SELECT payload_json FROM paper_positions ORDER BY updated_at_ms ASC")
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))
                .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
            for r in rows {
                let json = r.map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
                if let Ok(pos) = serde_json::from_str::<PaperPosition>(&json) {
                    positions.insert(pos.position_id.clone(), pos);
                }
            }
        }

        let persisted_metrics: Option<PaperAccountMetrics> = conn
            .query_row(
                "SELECT payload_json FROM paper_account_metrics WHERE singleton_id = 1",
                [],
                |row| row.get::<_, String>(0),
            )
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok());

        let metrics = persisted_metrics.unwrap_or(PaperAccountMetrics {
            starting_cash_usd,
            cash_usd: fallback_cash,
            realized_pnl_usd: Decimal::ZERO,
            peak_equity_usd: fallback_cash.max(starting_cash_usd),
            eod_high_water_mark_usd: fallback_cash.max(starting_cash_usd),
            daily_realized_pnl_usd: Decimal::ZERO,
            best_day_pnl_usd: Decimal::ZERO,
            winning_days_count: 0,
            current_day_utc: String::new(),
        });

        Ok(Self {
            conn,
            orders,
            positions,
            idempotency_keys,
            starting_cash_usd: metrics.starting_cash_usd,
            cash_usd: metrics.cash_usd,
            realized_pnl_usd: metrics.realized_pnl_usd,
            peak_equity_usd: metrics.peak_equity_usd,
            eod_high_water_mark_usd: metrics.eod_high_water_mark_usd,
            daily_realized_pnl_usd: metrics.daily_realized_pnl_usd,
            best_day_pnl_usd: metrics.best_day_pnl_usd,
            winning_days_count: metrics.winning_days_count,
            current_day_utc: metrics.current_day_utc,
        })
    }

    fn persist_order(&self, order: &PaperOrder) -> Result<(), PaperBrokerError> {
        let json = serde_json::to_string(order).map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        self.conn
            .execute(
                "INSERT INTO paper_orders (order_id, idempotency_key, account_id, payload_json, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(order_id) DO UPDATE SET payload_json = excluded.payload_json, updated_at_ms = excluded.updated_at_ms",
                params![order.order_id, order.idempotency_key, order.account_id, json, order.updated_at_ms],
            )
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Ok(())
    }

    fn persist_position(&self, pos: &PaperPosition) -> Result<(), PaperBrokerError> {
        let json = serde_json::to_string(pos).map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        self.conn
            .execute(
                "INSERT INTO paper_positions (position_id, account_id, symbol, payload_json, updated_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(position_id) DO UPDATE SET payload_json = excluded.payload_json, updated_at_ms = excluded.updated_at_ms",
                params![pos.position_id, pos.account_id, pos.symbol, json, pos.updated_at_ms],
            )
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Ok(())
    }

    fn delete_position(&self, position_id: &str) -> Result<(), PaperBrokerError> {
        self.conn
            .execute("DELETE FROM paper_positions WHERE position_id = ?1", params![position_id])
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Ok(())
    }

    fn persist_metrics(&self) -> Result<(), PaperBrokerError> {
        let metrics = self.account_metrics();
        let json = serde_json::to_string(&metrics).map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        self.conn
            .execute(
                "INSERT INTO paper_account_metrics (singleton_id, payload_json)
                 VALUES (1, ?1)
                 ON CONFLICT(singleton_id) DO UPDATE SET payload_json = excluded.payload_json",
                params![json],
            )
            .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;
        Ok(())
    }

    pub fn account_metrics(&self) -> PaperAccountMetrics {
        PaperAccountMetrics {
            starting_cash_usd: self.starting_cash_usd,
            cash_usd: self.cash_usd.round_dp(2),
            realized_pnl_usd: self.realized_pnl_usd.round_dp(2),
            peak_equity_usd: self.peak_equity_usd.round_dp(2),
            eod_high_water_mark_usd: self.eod_high_water_mark_usd.round_dp(2),
            daily_realized_pnl_usd: self.daily_realized_pnl_usd.round_dp(2),
            best_day_pnl_usd: self.best_day_pnl_usd.round_dp(2),
            winning_days_count: self.winning_days_count,
            current_day_utc: self.current_day_utc.clone(),
        }
    }

    fn roll_day_if_needed(&mut self, timestamp_ms: i64) {
        let day = utc_date_from_ms(timestamp_ms);
        if self.current_day_utc.is_empty() {
            self.current_day_utc = day;
            return;
        }
        if self.current_day_utc != day {
            // End-of-day rollover: update winning days, best day, and EOD high-water mark!
            if self.daily_realized_pnl_usd > Decimal::ZERO {
                self.winning_days_count += 1;
                if self.daily_realized_pnl_usd > self.best_day_pnl_usd {
                    self.best_day_pnl_usd = self.daily_realized_pnl_usd;
                }
            }
            if self.cash_usd > self.eod_high_water_mark_usd {
                self.eod_high_water_mark_usd = self.cash_usd;
            }
            self.daily_realized_pnl_usd = Decimal::ZERO;
            self.current_day_utc = day;
        }
    }

    pub fn has_unknown_order(&self, account_id: &str) -> bool {
        self.orders
            .values()
            .any(|o| o.account_id == account_id && o.state == PaperOrderState::Unknown)
    }

    /// Submits a RiskGate-validated paper order (Market, Limit, or Stop) with strict idempotency.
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
        if matches!(order_type, OrderType::Limit | OrderType::Stop) && limit_or_stop_price.is_none() {
            return Err(PaperBrokerError::InvalidOrder(
                "Limit and Stop orders require an explicit limit_or_stop_price".into(),
            ));
        }
        if !self.idempotency_keys.insert(idempotency_key.to_string()) {
            return Err(PaperBrokerError::DuplicateIdempotencyKey(idempotency_key.into()));
        }

        let order = PaperOrder {
            order_id: format!("PORD-{}", uuid::Uuid::new_v4().simple()),
            idempotency_key: idempotency_key.into(),
            account_id: account_id.into(),
            symbol: symbol.trim().to_uppercase(),
            side,
            order_type,
            limit_or_stop_price,
            requested_qty: qty,
            filled_qty: Decimal::ZERO,
            avg_fill_price: None,
            stop_loss,
            take_profit,
            commission_usd: Decimal::ZERO,
            slippage_usd: Decimal::ZERO,
            state: PaperOrderState::Accepted,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            evidence_id: evidence_id.into(),
            note: match order_type {
                OrderType::Market => "Validated by RiskGate -> Accepted into paper simulator".into(),
                OrderType::Limit => format!(
                    "Working LIMIT order @ {} awaiting bar touch",
                    limit_or_stop_price.unwrap_or_default()
                ),
                OrderType::Stop => format!(
                    "Working STOP order @ {} awaiting breakout trigger",
                    limit_or_stop_price.unwrap_or_default()
                ),
            },
        };
        self.persist_order(&order)?;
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

    /// Applies a simulated partial or complete fill with explicit commission and slippage accounting.
    pub fn apply_fill(
        &mut self,
        order_id: &str,
        fill_qty: Decimal,
        fill_price: Decimal,
        commission_usd: Decimal,
        slippage_usd: Decimal,
        now_ms: i64,
    ) -> Result<PaperOrder, PaperBrokerError> {
        self.roll_day_if_needed(now_ms);
        let ord = self
            .orders
            .get_mut(order_id)
            .ok_or_else(|| PaperBrokerError::OrderNotFound(order_id.into()))?;
        if !matches!(ord.state, PaperOrderState::Accepted | PaperOrderState::Partial) {
            return Err(PaperBrokerError::InvalidTransition(ord.state, PaperOrderState::Filled));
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

        let snapshot = ord.clone();
        self.cash_usd -= commission_usd + slippage_usd;
        self.daily_realized_pnl_usd -= commission_usd + slippage_usd;
        self.realized_pnl_usd -= commission_usd + slippage_usd;
        self.persist_order(&snapshot)?;
        self.persist_metrics()?;
        Ok(snapshot)
    }

    /// Applies a fill AND opens/updates a live WAL-persisted `PaperPosition` with ICC TP1 (1.5R) & TP2 targets.
    pub fn apply_fill_and_open_position(
        &mut self,
        order_id: &str,
        fill_qty: Decimal,
        fill_price: Decimal,
        commission_usd: Decimal,
        slippage_usd: Decimal,
        now_ms: i64,
    ) -> Result<(PaperOrder, PaperPosition), PaperBrokerError> {
        let filled = self.apply_fill(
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

        let pos = if let Some(existing) = self.positions.get_mut(&pos_id) {
            let total_q = existing.quantity + fill_qty;
            let avg = if total_q > Decimal::ZERO {
                ((existing.avg_entry_price * existing.quantity) + (fill_price * fill_qty)) / total_q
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
            self.positions.insert(pos_id, p.clone());
            p
        };
        self.persist_position(&pos)?;
        Ok((filled, pos))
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
        let snap = ord.clone();
        self.persist_order(&snap)?;
        Ok(snap)
    }

    /// Closes an open paper position at the current market quote with slippage & exit commission.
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
        self.roll_day_if_needed(now_ms);
        let pos = self
            .positions
            .remove(position_id)
            .ok_or_else(|| PaperBrokerError::PositionNotFound(position_id.into()))?;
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

        self.cash_usd += net;
        self.realized_pnl_usd += net;
        self.daily_realized_pnl_usd += net;
        if self.daily_realized_pnl_usd > self.best_day_pnl_usd {
            self.best_day_pnl_usd = self.daily_realized_pnl_usd;
        }
        let mtm_eq = self.cash_usd + self.total_unrealized_pnl_usd(&pos.account_id);
        if mtm_eq > self.peak_equity_usd {
            self.peak_equity_usd = mtm_eq;
        }

        self.delete_position(position_id)?;
        self.persist_metrics()?;

        Ok(PaperExecutionEvent {
            timestamp_ms: now_ms,
            event_type: "MANUAL_CLOSE".into(),
            symbol: pos.symbol,
            account_id: pos.account_id,
            order_or_position_id: position_id.into(),
            quantity: pos.quantity,
            price: exit_px.round_dp(4),
            realized_pnl_usd: net,
            costs_usd: exit_comm.round_dp(2),
            gap_through_slippage: false,
            detail: format!("Closed {} manually @ {} (net ${:.2})", position_id, exit_px, net),
        })
    }

    /// Processes a newly revealed closed Digital Twin bar:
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
        if !bar.is_closed {
            return Ok(Vec::new());
        }
        self.roll_day_if_needed(bar.close_time_ms);
        let mut events = Vec::new();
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
                // Realistic partial liquidity simulation when bar volume is tiny (< 5 * remaining)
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
                let slip_cost = if matches!(ord.order_type, OrderType::Limit) {
                    Decimal::ZERO
                } else {
                    (Decimal::from(slippage_ticks.max(0)) * inst.tick_value_usd * fill_qty).round_dp(2)
                };
                let (updated_ord, _pos) = self.apply_fill_and_open_position(
                    &ord_id,
                    fill_qty,
                    fill_px,
                    comm,
                    slip_cost,
                    bar.close_time_ms,
                )?;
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
                    realized_pnl_usd: -(comm + slip_cost),
                    costs_usd: comm + slip_cost,
                    gap_through_slippage: gapped,
                    detail: format!(
                        "{} {} {} @ {} (filled {}/{})",
                        ev_type, fill_qty, bar.symbol, fill_px, updated_ord.filled_qty, updated_ord.requested_qty
                    ),
                });
            }
        }

        // 2. Manage open PaperPositions on this bar (MTM + SL / TP1+BE / TP2)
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
                // Model realistic gap-through stop slippage!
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

                self.cash_usd += net;
                self.realized_pnl_usd += net;
                self.daily_realized_pnl_usd += net;
                if self.daily_realized_pnl_usd > self.best_day_pnl_usd {
                    self.best_day_pnl_usd = self.daily_realized_pnl_usd;
                }
                self.delete_position(&pos_id)?;
                events.push(PaperExecutionEvent {
                    timestamp_ms: bar.close_time_ms,
                    event_type: "STOP_EXIT".into(),
                    symbol: pos.symbol.clone(),
                    account_id: pos.account_id.clone(),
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

                self.cash_usd += net;
                self.realized_pnl_usd += net;
                self.daily_realized_pnl_usd += net;
                if self.daily_realized_pnl_usd > self.best_day_pnl_usd {
                    self.best_day_pnl_usd = self.daily_realized_pnl_usd;
                }
                self.delete_position(&pos_id)?;
                events.push(PaperExecutionEvent {
                    timestamp_ms: bar.close_time_ms,
                    event_type: "TP2_EXIT".into(),
                    symbol: pos.symbol.clone(),
                    account_id: pos.account_id.clone(),
                    order_or_position_id: pos_id,
                    quantity: pos.quantity,
                    price: exit_px.round_dp(4),
                    realized_pnl_usd: net,
                    costs_usd: exit_comm.round_dp(2),
                    gap_through_slippage: false,
                    detail: format!("TP2 runner target hit @ {} (net ${:.2})", exit_px.round_dp(4), net),
                });
            } else {
                // Check ICC Section 4.2 TP1 60% partial exit + Break-Even stop shift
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
                        self.cash_usd += net;
                        self.realized_pnl_usd += net;
                        self.daily_realized_pnl_usd += net;
                        if self.daily_realized_pnl_usd > self.best_day_pnl_usd {
                            self.best_day_pnl_usd = self.daily_realized_pnl_usd;
                        }
                        events.push(PaperExecutionEvent {
                            timestamp_ms: bar.close_time_ms,
                            event_type: "TP1_PARTIAL_BE".into(),
                            symbol: pos.symbol.clone(),
                            account_id: pos.account_id.clone(),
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
                // Update mark-to-market unrealized PnL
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

        // Update intraday MTM peak equity across all open positions
        let total_unrl: Decimal = self.positions.values().map(|p| p.unrealized_pnl_usd).sum();
        let mtm_eq = self.cash_usd + total_unrl;
        if mtm_eq > self.peak_equity_usd {
            self.peak_equity_usd = mtm_eq;
        }
        self.persist_metrics()?;
        Ok(events)
    }

    /// Marks an order as UNKNOWN (e.g. simulated disconnect mid-flight), locking all further orders on that account.
    pub fn mark_unknown(&mut self, order_id: &str, reason: &str, now_ms: i64) -> Result<PaperOrder, PaperBrokerError> {
        let ord = self
            .orders
            .get_mut(order_id)
            .ok_or_else(|| PaperBrokerError::OrderNotFound(order_id.into()))?;
        ord.state = PaperOrderState::Unknown;
        ord.note = format!("UNKNOWN_LOCK: {reason}");
        ord.updated_at_ms = now_ms;
        let snap = ord.clone();
        self.persist_order(&snap)?;
        Ok(snap)
    }

    /// Explicit reconciliation resolving an UNKNOWN order to Canceled or Filled so normal paper trading may resume.
    pub fn reconcile_unknown(
        &mut self,
        order_id: &str,
        resolved_state: PaperOrderState,
        note: &str,
        now_ms: i64,
    ) -> Result<PaperOrder, PaperBrokerError> {
        let ord = self
            .orders
            .get_mut(order_id)
            .ok_or_else(|| PaperBrokerError::OrderNotFound(order_id.into()))?;
        if ord.state != PaperOrderState::Unknown {
            return Err(PaperBrokerError::InvalidTransition(ord.state, resolved_state));
        }
        if resolved_state == PaperOrderState::Unknown {
            return Err(PaperBrokerError::InvalidTransition(ord.state, resolved_state));
        }
        ord.state = resolved_state;
        ord.note = format!("RECONCILED: {note}");
        ord.updated_at_ms = now_ms;
        let snap = ord.clone();
        self.persist_order(&snap)?;
        Ok(snap)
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

    pub fn total_unrealized_pnl_usd(&self, account_id: &str) -> Decimal {
        self.positions
            .values()
            .filter(|p| p.account_id == account_id)
            .map(|p| p.unrealized_pnl_usd)
            .sum::<Decimal>()
            .round_dp(2)
    }

    pub fn open_exposure_usd(&self, account_id: &str, instruments: &InstrumentRegistry) -> Decimal {
        self.positions
            .values()
            .filter(|p| p.account_id == account_id)
            .map(|p| {
                instruments
                    .resolve(&p.symbol)
                    .map(|i| i.notional_usd(p.mark_price, p.quantity))
                    .unwrap_or(p.mark_price * p.quantity)
            })
            .sum::<Decimal>()
            .round_dp(2)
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

            saved_cash = broker.cash_usd;
            saved_realized = broker.realized_pnl_usd;
            // Gross TP1 (0.60 lots * 750 ticks * $1 = $450.00) - entry comm ($39.75) - TP1 exit comm ($23.92) = $386.33
            assert_eq!(saved_realized.round_dp(2), dec!(386.33));
        }

        // Simulate abrupt restart: reopen SQLite WAL and assert bit-identical cash, realized PnL & open runner position!
        {
            let mut reopened = PaperBroker::open_sqlite_wal(db_str, dec!(100000)).unwrap();
            assert_eq!(reopened.cash_usd.round_dp(2), saved_cash.round_dp(2));
            assert_eq!(reopened.realized_pnl_usd.round_dp(2), saved_realized.round_dp(2));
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
}
