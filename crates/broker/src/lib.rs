//! Simulated execution: orders, fills, positions and reconciliation. There is no real broker behind this.
//!
//! The rules, all of which make results worse and never better than the raw bars:
//!
//! **Prices.** Bar prices are BID; ask is bid plus spread. The spread is `config.spread_ticks`, else the bar's
//! own spread when above 0, else the instrument's typical spread. Arithmetic is in integer ticks and quantity
//! steps, money in integer micros through [`Instrument::pnl_micros`].
//!
//! **Timing.** An order submitted at the close of bar k can fill from bar k+1 on. `latency_bars` 0 and 1 mean the
//! same; 2 waits one more bar. Closing orders wait just as long. A bar that opened before an order existed never
//! fills it. `expires_bars` counts the bars in which the order could have filled. Fills at the open carry the
//! bar's open time; fills inside a bar carry the bar's last millisecond, because the exact moment is unknown.
//!
//! **Entries.** Market orders fill at the next open: buys at ask plus slippage, sells at bid minus slippage. Stop
//! entries trigger on touch and fill at the worse of trigger and open, plus slippage. Limits need the price to
//! trade THROUGH the limit by at least one tick and fill at the limit, never better.
//!
//! **Protection.** Stops of longs trigger on bid, of shorts on ask, and fill at the worse of stop and open, plus
//! slippage. Targets behave as limits. When one bar reaches both, `ambiguous_bar` decides and the fill reason says
//! so; a bar that OPENS beyond the stop is not ambiguous and always stops out. On the entry bar a stop can be hit;
//! a target is credited only for market entries at the open, and only if the stop was not touched. A stop order
//! cannot be cancelled, only moved, so a position never loses its protection by accident.
//!
//! **Volume.** `volume_share` limits how much of a bar's volume one order can take, protective orders included; the
//! rest stays Partial. A triggered stop that did not fill completely continues as a market order at the next open.
//! A bar without volume (0 means the source has none) cannot be shared out and sets no limit.
//!
//! **Positions.** Each entry order opens its own position (hedging). Partial fills average into it. Protective
//! orders always cover exactly the open quantity. Closing any part of a position cancels the unfilled rest of its
//! entry. One trade is reported when the whole position is closed.
//!
//! **R.** `risk_micros` is the loss at the ORIGINAL stop with slippage and both commissions, so an ordinary stop-out
//! is exactly -1 R. Moving the stop later never changes it. No original stop, or an entry already past it: no R.
//!
//! **MAE and MFE** are non-negative sizes, before commission: the worst and best result the position could have
//! shown, on the side of the spread where it would be closed, including parts already closed. Inside the entry and
//! exit bars only prices that can have occurred while the position was open count. When the entry bar also reaches the
//! target, nobody knows which came first: the target is not credited, and the best result stops at it.
//!
//! **Account.** Marked at each close (long at bid, short at ask). `open_risk_micros` is what would be lost from the
//! current equity if every open stop were hit now; positions without a stop cannot be counted there. Day values
//! reset at the trading day.
//!
//! **Safety.** The fill ledger is replayed after every bar and before every order. When it disagrees with the
//! account or the positions, resting entries become Unknown, new orders are refused and a `Halted` event is sent.
//! Closing keeps working. Orders are accepted again only when the two agree again.
use traddy_domain::*;

mod account;
mod book;
mod checks;
mod engine;
mod exits;
mod ledger;
mod manage;
mod protect;
mod submit;

use book::{Book, LastBar, Work};
use ledger::Ledger;
use std::collections::BTreeMap;

#[derive(Debug, Clone, PartialEq)]
pub enum BrokerEvent {
    Order(Order),
    Fill(Fill),
    Opened(Position),
    /// Facts only; the caller adds session, regime, wave and news context.
    Closed(Box<Trade>),
    /// Ledger and position disagree. New orders are refused until reconciled.
    Halted(String),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PaperBroker {
    inst: Instrument,
    config: BrokerConfig,
    account: AccountState,
    /// Every order ever, in the order of submission. Never shortened, so an index stays valid.
    orders: Vec<Order>,
    fills: Vec<Fill>,
    /// What the outside sees of `books`, in the same order.
    positions: Vec<Position>,
    books: Vec<Book>,
    /// Entry and close orders that can still fill.
    work: Vec<Work>,
    /// First order and content hash per client key.
    keys: BTreeMap<String, (usize, String)>,
    last: Option<LastBar>,
    /// Trading day of the last bar, start and end.
    day: Option<(Ms, Ms)>,
    ledger: Ledger,
    halted: Option<String>,
    halt_announced: bool,
    next_position: u64,
    entries_submitted: u32,
    entries_filled: u32,
}

impl PaperBroker {
    /// Settings that make no sense are replaced by the nearest harmless value (see [`PaperBroker::config`]).
    pub fn new(instrument: Instrument, config: BrokerConfig, starting_balance_micros: i64) -> Self {
        Self {
            config: checks::sane_config(config),
            account: account::opening(&instrument, starting_balance_micros),
            inst: instrument,
            orders: Vec::new(),
            fills: Vec::new(),
            positions: Vec::new(),
            books: Vec::new(),
            work: Vec::new(),
            keys: BTreeMap::new(),
            last: None,
            day: None,
            ledger: Ledger::default(),
            halted: None,
            halt_announced: false,
            next_position: 1,
            entries_submitted: 0,
            entries_filled: 0,
        }
    }
    pub fn account(&self) -> &AccountState {
        &self.account
    }
    /// Open positions only.
    pub fn positions(&self) -> &[Position] {
        &self.positions
    }
    pub fn orders(&self) -> &[Order] {
        &self.orders
    }
    /// Entry orders that can still fill, oldest first, however many orders came after them.
    pub fn waiting(&self) -> impl Iterator<Item = &Order> {
        self.work.iter().map(|w| &self.orders[w.order]).filter(|o| o.role == OrderRole::Entry)
    }
    pub fn fills(&self) -> &[Fill] {
        &self.fills
    }
    pub fn config(&self) -> &BrokerConfig {
        &self.config
    }
    pub fn instrument(&self) -> &Instrument {
        &self.inst
    }
    /// Why new orders are refused, when they are.
    pub fn halted(&self) -> Option<&str> {
        self.halted.as_deref()
    }
    /// Entry orders submitted and entry orders that filled, for the fill rate. A partly filled order counts as
    /// filled; a rejected one was never submitted.
    pub fn entry_counts(&self) -> (u32, u32) {
        (self.entries_submitted, self.entries_filled)
    }
}
