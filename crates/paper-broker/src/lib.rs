//! Idempotent Paper Broker Order State Machine, SQLite WAL Persistence, Fill Reconciliation,
//! and Expiring Manually-Reviewed Live-Order Proposal Builder.
//!
//! Safety invariants:
//! - Order FSM: Proposed -> Validated -> Accepted -> Partial -> Filled | Canceled | Rejected | Unknown.
//! - ANY order in `Unknown` state locks the account until explicitly reconciled (`reconcile_unknown`).
//! - Duplicate idempotency keys are strictly rejected (zero duplicate simulated orders).
//! - Live proposals expire on quote drift or timeout and ALWAYS require manual submission in the broker UI.

use rusqlite::{params, Connection};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use thiserror::Error;
use traddy_domain::{Quote, Side};

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum PaperBrokerError {
    #[error("duplicate idempotency key '{0}': order already recorded")]
    DuplicateIdempotencyKey(String),
    #[error("account '{0}' is locked due to an order in UNKNOWN state; reconcile before placing new orders")]
    UnknownOrderLock(String),
    #[error("order '{0}' not found")]
    OrderNotFound(String),
    #[error("invalid state transition from {0:?} to {1:?}")]
    InvalidTransition(PaperOrderState, PaperOrderState),
    #[error("live proposal expired or quote changed; re-review required")]
    ProposalExpiredOrStale,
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
    pub account_id: String,
    pub symbol: String,
    pub side: Side,
    pub quantity: Decimal,
    pub avg_entry_price: Decimal,
    pub stop_loss: Decimal,
    pub take_profit: Decimal,
    pub unrealized_pnl_usd: Decimal,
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

pub struct PaperBroker {
    conn: Connection,
    orders: HashMap<String, PaperOrder>,
    idempotency_keys: HashSet<String>,
    pub cash_usd: Decimal,
    pub realized_pnl_usd: Decimal,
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
            );",
        )
        .map_err(|e| PaperBrokerError::Storage(e.to_string()))?;

        let mut orders = HashMap::new();
        let mut idempotency_keys = HashSet::new();
        let mut restored_cash = starting_cash_usd;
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
                    restored_cash -= ord.commission_usd + ord.slippage_usd;
                    idempotency_keys.insert(ord.idempotency_key.clone());
                    orders.insert(ord.order_id.clone(), ord);
                }
            }
        }

        Ok(Self {
            conn,
            orders,
            idempotency_keys,
            cash_usd: restored_cash,
            realized_pnl_usd: Decimal::ZERO,
        })
    }

    fn persist(&self, order: &PaperOrder) -> Result<(), PaperBrokerError> {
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

    pub fn has_unknown_order(&self, account_id: &str) -> bool {
        self.orders
            .values()
            .any(|o| o.account_id == account_id && o.state == PaperOrderState::Unknown)
    }

    /// Submits a RiskGate-validated paper order with strict idempotency and Unknown-order lock.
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
        if self.has_unknown_order(account_id) {
            return Err(PaperBrokerError::UnknownOrderLock(account_id.into()));
        }
        if !self.idempotency_keys.insert(idempotency_key.to_string()) {
            return Err(PaperBrokerError::DuplicateIdempotencyKey(idempotency_key.into()));
        }

        let order = PaperOrder {
            order_id: format!("PORD-{}", uuid::Uuid::new_v4().simple()),
            idempotency_key: idempotency_key.into(),
            account_id: account_id.into(),
            symbol: symbol.into(),
            side,
            order_type,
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
            note: "Validated by RiskGate -> Accepted into paper simulator".into(),
        };
        self.persist(&order)?;
        self.orders.insert(order.order_id.clone(), order.clone());
        Ok(order)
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
        let ord = self
            .orders
            .get_mut(order_id)
            .ok_or_else(|| PaperBrokerError::OrderNotFound(order_id.into()))?;
        if !matches!(ord.state, PaperOrderState::Accepted | PaperOrderState::Partial) {
            return Err(PaperBrokerError::InvalidTransition(ord.state, PaperOrderState::Filled));
        }

        let prev_val = ord.avg_fill_price.unwrap_or(Decimal::ZERO) * ord.filled_qty;
        let new_qty = (ord.filled_qty + fill_qty).min(ord.requested_qty);
        let new_avg = if new_qty > Decimal::ZERO {
            (prev_val + fill_price * fill_qty) / new_qty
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
        self.persist(&snapshot)?;
        Ok(snapshot)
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
        self.persist(&snap)?;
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
        self.persist(&snap)?;
        Ok(snap)
    }

    pub fn list_orders(&self) -> Vec<PaperOrder> {
        let mut out: Vec<_> = self.orders.values().cloned().collect();
        out.sort_by_key(|a| std::cmp::Reverse(a.created_at_ms));
        out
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
}
