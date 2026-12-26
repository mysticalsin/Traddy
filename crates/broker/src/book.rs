//! The integer truth behind the public orders and positions, and the arithmetic on it.
use serde::{Deserialize, Serialize};
use traddy_domain::*;

/// Larger prices and sizes are refused, so products of the two always fit in 64 bits.
pub const MAX_TICKS: i64 = 10_000_000_000;
pub const MAX_STEPS: i64 = 100_000_000;
/// Beyond any sensible balance (a billion billion micros), and still safe to add a few of.
const MAX_MICROS: i128 = 1_000_000_000_000_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LastBar {
    pub bar: Bar,
    pub spread: i64,
    pub close_at: Ms,
}

/// An entry or close order that can still fill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Work {
    pub order: usize,
    pub price: Option<i64>,
    pub steps: i64,
    pub filled: i64,
    /// Sum of price times steps over the fills.
    pub cost: i64,
    pub created: Ms,
    /// Bars still to wait because of latency.
    pub skip: u32,
    /// Bars in which it could have filled.
    pub seen: u32,
    /// A stop entry that was touched is a market order from then on.
    pub triggered: bool,
    pub reason: ExitReason,
    pub position: Option<String>,
    pub done: bool,
}

/// One protective order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Leg {
    pub order: usize,
    pub price: i64,
    pub filled: i64,
    pub cost: i64,
    pub triggered: bool,
}

/// How a position's quantity came in during the current bar.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fresh {
    /// Market fill at the open: the whole bar happened after it.
    MarketAtOpen,
    /// Another fill at the open: the whole bar happened after it, but a target is not credited.
    AtOpen,
    /// A stop entry touched inside the bar: the favourable extreme certainly came later. Holds the price the
    /// position could be closed at in that moment, which is one spread away from its trigger.
    Touched(i64),
    /// A limit reached inside the bar: only the close certainly came later. Holds the same price.
    Inside(i64),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Book {
    pub id: String,
    pub entry_order: usize,
    pub dir: Direction,
    pub opened_at: Ms,
    /// Open quantity and the sum of entry price times steps for it.
    pub steps: i64,
    pub cost: i64,
    pub entered: i64,
    pub entered_cost: i64,
    pub exited: i64,
    pub exit_sum: i64,
    pub gross: i64,
    pub commission: i64,
    pub original_stop: Option<i64>,
    pub risk: Option<i64>,
    pub stop: Option<Leg>,
    pub target: Option<Leg>,
    /// Lowest and highest result seen, before commission. Never above and never below zero respectively.
    pub worst: i64,
    pub best: i64,
    #[serde(skip)]
    pub fresh: Option<Fresh>,
}

/// Account micros for a sum of ticks times steps. Clamped, so absurd inputs cannot wrap around.
pub fn money(inst: &Instrument, tick_steps: i64, at_ticks: i64) -> i64 {
    let quote = tick_steps as i128 * inst.tick_value_micros as i128;
    if quote.abs() > MAX_MICROS {
        return if quote > 0 { MAX_MICROS as i64 } else { -(MAX_MICROS as i64) };
    }
    inst.pnl_micros(tick_steps, 1, inst.to_price(at_ticks))
}

/// The part of the entry cost that belongs to `q` of `steps`. The last part takes the remainder, so the parts
/// always add up to the whole.
pub fn cost_share(cost: i64, q: i64, steps: i64) -> i64 {
    if q >= steps || steps <= 0 { cost } else { (cost as i128 * q as i128 / steps as i128) as i64 }
}

/// Keeps few enough decimals that a value survives JSON unchanged.
pub fn tidy(x: f64) -> f64 {
    let y = (x * 1e6).round() / 1e6;
    if y.is_finite() { y } else { 0.0 }
}

/// Average price with four more decimals than the instrument prints.
pub fn average_price(inst: &Instrument, cost: i64, steps: i64) -> f64 {
    if steps <= 0 {
        return 0.0;
    }
    if cost % steps == 0 {
        return inst.to_price(cost / steps);
    }
    let k = 10f64.powi(inst.price_decimals as i32 + 4);
    (cost as f64 / steps as f64 * inst.tick_size * k).round() / k
}

impl Book {
    /// Result before commission if everything still open were closed at `px`.
    pub fn gross_at(&self, inst: &Instrument, px: i64) -> i64 {
        self.gross.saturating_add(self.open_at(inst, px))
    }
    pub fn open_at(&self, inst: &Instrument, px: i64) -> i64 {
        money(inst, self.dir.sign() * (px * self.steps - self.cost), px)
    }
    pub fn touch(&mut self, inst: &Instrument, px: i64) {
        let g = self.gross_at(inst, px);
        self.worst = self.worst.min(g);
        self.best = self.best.max(g);
    }
    /// The worse of two prices to close at.
    pub fn worse(&self, a: i64, b: i64) -> i64 {
        if self.dir == Direction::Long { a.min(b) } else { a.max(b) }
    }
    pub fn better(&self, a: i64, b: i64) -> i64 {
        if self.dir == Direction::Long { a.max(b) } else { a.min(b) }
    }
}
