use crate::{Ms, Zone};

dto_enum! {
    #[serde(rename_all = "snake_case")]
    pub enum InstrumentKind { Cfd, Spot, Future, Etf }
}

dto! {
    pub struct NotEquivalent {
        pub instrument_id: String,
        pub why: String,
    }

    /// When the market trades. Times are minutes after midnight on the zone's own clock.
    pub struct TradingHours {
        pub zone: Zone,
        /// Sunday open.
        pub week_open_min: u32,
        /// Friday close.
        pub week_close_min: u32,
        /// Daily maintenance break, start and end, when there is one.
        pub break_start_min: Option<u32>,
        pub break_end_min: Option<u32>,
    }

    /// What one instrument is and what one tick of it is worth. Broker specifications differ, so the built-in
    /// values stay unverified until the trader confirms them against their own broker.
    pub struct Instrument {
        pub id: String,
        pub symbol: String,
        pub name: String,
        pub kind: InstrumentKind,
        /// Same for every way of trading the same thing: gold, silver, us30, nasdaq100, usdjpy.
        pub underlying: String,
        pub quote_ccy: String,
        pub tick_size: f64,
        pub price_decimals: u8,
        /// lots, contracts or shares
        pub qty_label: String,
        pub qty_step: f64,
        pub min_qty: f64,
        pub max_qty: f64,
        /// Value of one tick for one `qty_step`, in micros of the quote currency.
        pub tick_value_micros: i64,
        /// True when profit is earned in the quote currency and converted by dividing by the price (USDJPY).
        pub convert_by_price: bool,
        /// Per side, per `qty_step`, in account micros.
        pub commission_micros: i64,
        pub typical_spread_ticks: i64,
        /// Margin as a share of notional, for exposure and leverage checks.
        pub hours: TradingHours,
        pub aliases: Vec<String>,
        pub not_equivalent: Vec<NotEquivalent>,
        pub verified_at: Option<Ms>,
        pub note: Option<String>,
    }

    pub struct InstrumentMatch {
        pub query: String,
        /// `ok` means exactly one match. `ambiguous` needs the trader to choose. `unknown` found nothing.
        pub status: String,
        pub matches: Vec<Instrument>,
        pub explanation: String,
    }
}

impl Instrument {
    /// Nearest integer tick.
    pub fn to_ticks(&self, price: f64) -> i64 {
        (price / self.tick_size).round() as i64
    }
    pub fn to_price(&self, ticks: i64) -> f64 {
        self.round_price(ticks as f64 * self.tick_size)
    }
    /// Rounds away binary noise so prices print cleanly.
    pub fn round_price(&self, price: f64) -> f64 {
        let k = 10f64.powi(self.price_decimals as i32);
        (price * k).round() / k
    }
    /// Whole quantity steps, rounded DOWN so a size never exceeds what was allowed.
    pub fn to_steps(&self, qty: f64) -> i64 {
        (qty / self.qty_step + 1e-6).floor() as i64
    }
    pub fn to_qty(&self, steps: i64) -> f64 {
        let decimals = (-crate::math::log10(self.qty_step)).ceil().max(0.0) as i32;
        let k = 10f64.powi(decimals);
        (steps as f64 * self.qty_step * k).round() / k
    }
    /// Profit in account micros for a move of `ticks` on `steps`, converting at `at_price` when needed.
    pub fn pnl_micros(&self, ticks: i64, steps: i64, at_price: f64) -> i64 {
        let quote = ticks as i128 * steps as i128 * self.tick_value_micros as i128;
        if self.convert_by_price && at_price > 0.0 {
            (quote as f64 / at_price).round() as i64
        } else {
            quote as i64
        }
    }
    /// Face value of a position in account micros.
    pub fn notional_micros(&self, price: f64, steps: i64) -> i64 {
        self.pnl_micros(self.to_ticks(price), steps, price).abs()
    }
}
