//! Canonical domain types for Neon Swarm V8.
//!
//! Safety invariants enforced at the type & validation boundary:
//! - Monetary prices and P&L use `rust_decimal::Decimal` or integer ticks, never raw `f64` money.
//! - Spot, CFD, Futures, and ETF instruments are strictly distinct; `NASDAQ_UNRESOLVED` fails closed.
//! - Unattended automated live order submission is rejected by configuration validation.
//! - Missing risk limits fail closed (`RiskLimits::is_complete() == false`).

use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use thiserror::Error;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum DomainError {
    #[error("unresolved instrument '{0}': must select canonical broker contract (e.g. MNQ, NQ, NAS100, QQQ)")]
    UnresolvedInstrument(String),
    #[error("unknown instrument '{0}' in canonical registry")]
    UnknownInstrument(String),
    #[error("automated live order submission is permanently disabled by safety policy")]
    AutomatedLiveSubmissionForbidden,
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    #[error("invalid candle/quote: {0}")]
    InvalidMarketEvent(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AssetClass {
    Spot,
    Cfd,
    Futures,
    Etf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Side {
    Buy,
    Sell,
}

impl Side {
    pub fn opposite(self) -> Self {
        match self {
            Side::Buy => Side::Sell,
            Side::Sell => Side::Buy,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Timeframe {
    M1,
    M5,
    M15,
    M30,
    H1,
    H4,
    D1,
}

impl Timeframe {
    pub fn duration_ms(self) -> i64 {
        match self {
            Timeframe::M1 => 60_000,
            Timeframe::M5 => 300_000,
            Timeframe::M15 => 900_000,
            Timeframe::M30 => 1_800_000,
            Timeframe::H1 => 3_600_000,
            Timeframe::H4 => 14_400_000,
            Timeframe::D1 => 86_400_000,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Timeframe::M1 => "1m",
            Timeframe::M5 => "5m",
            Timeframe::M15 => "15m",
            Timeframe::M30 => "30m",
            Timeframe::H1 => "1H",
            Timeframe::H4 => "4H",
            Timeframe::D1 => "1D",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SessionKind {
    Asia,
    LondonOpen,
    LondonMain,
    NewYorkOpen,
    LondonNyOverlap,
    NewYorkAfternoon,
    OffSession,
}

/// Returns true if the given UTC DateTime falls within US Daylight Saving Time (EDT, UTC-4).
/// US rule (Energy Policy Act of 2005): starts 2nd Sunday of March at 02:00 EST (07:00 UTC),
/// ends 1st Sunday of November at 02:00 EDT (06:00 UTC).
pub fn is_us_dst_utc(dt: chrono::DateTime<chrono::Utc>) -> bool {
    use chrono::{Datelike, NaiveDate, Timelike, Weekday};
    let year = dt.year();
    let month = dt.month();
    if !(3..=11).contains(&month) {
        return false;
    }
    if (4..=10).contains(&month) {
        return true;
    }
    let nth_sunday = |m: u32, n: u32| -> u32 {
        let first = NaiveDate::from_ymd_opt(year, m, 1).unwrap();
        let days_to_sun = (Weekday::Sun.num_days_from_monday() + 7
            - first.weekday().num_days_from_monday())
            % 7;
        1 + days_to_sun + (n - 1) * 7
    };
    let day = dt.day();
    let hour = dt.hour();
    if month == 3 {
        let start_day = nth_sunday(3, 2);
        day > start_day || (day == start_day && hour >= 7)
    } else {
        // month == 11
        let end_day = nth_sunday(11, 1);
        day < end_day || (day == end_day && hour < 6)
    }
}

/// Evaluates session windows using UTC timestamp with exact US EST/EDT offset awareness.
/// Matches ICC Operational Manual Section 3.1:
/// - London Open Window: ~08:00 EST (13:00 UTC in EST / 12:00 UTC in EDT)
/// - New York Open Window: ~09:30 EST (14:30 UTC in EST / 13:30 UTC in EDT)
pub fn classify_session(timestamp_ms: i64) -> SessionKind {
    let secs = timestamp_ms.div_euclid(1000);
    let dt = chrono::DateTime::<chrono::Utc>::from_timestamp(secs, 0)
        .unwrap_or_else(|| chrono::DateTime::<chrono::Utc>::from_timestamp(0, 0).unwrap());
    let est_offset_hours: i32 = if is_us_dst_utc(dt) { -4 } else { -5 };
    let utc_minutes = (chrono::Timelike::hour(&dt) as i32) * 60 + (chrono::Timelike::minute(&dt) as i32);
    let ny_minutes = (utc_minutes + est_offset_hours * 60).rem_euclid(1440);

    if (450..=525).contains(&ny_minutes) {
        // 07:30 - 08:45 ET (ICC Manual Sec 3.1 London/NY prep window around 08:00 ET)
        SessionKind::LondonOpen
    } else if (540..=660).contains(&ny_minutes) {
        // 09:00 - 11:00 ET (ICC Manual Sec 3.1 New York Open around 09:30 ET)
        SessionKind::NewYorkOpen
    } else if (660..=720).contains(&ny_minutes) {
        SessionKind::LondonNyOverlap
    } else if (180..450).contains(&ny_minutes) {
        SessionKind::LondonMain
    } else if (720..960).contains(&ny_minutes) {
        SessionKind::NewYorkAfternoon
    } else if (1140..1440).contains(&ny_minutes) || (0..180).contains(&ny_minutes) {
        SessionKind::Asia
    } else {
        SessionKind::OffSession
    }
}

pub fn is_icc_volume_window(session: SessionKind) -> bool {
    matches!(
        session,
        SessionKind::LondonOpen | SessionKind::NewYorkOpen | SessionKind::LondonNyOverlap
    )
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentSpec {
    pub symbol: String,
    pub display_name: String,
    pub asset_class: AssetClass,
    pub exchange: String,
    pub tick_size: Decimal,
    pub tick_value_usd: Decimal,
    pub contract_multiplier: Decimal,
    pub min_quantity: Decimal,
    pub quantity_step: Decimal,
    pub quote_currency: String,
    pub inverse_quote: bool,
    pub continuous_only: bool,
    pub contract_expiry: Option<String>,
    pub feed_provenance: String,
}

impl InstrumentSpec {
    /// Converts a decimal price delta into integer ticks, flooring conservatively.
    pub fn price_delta_to_ticks(&self, delta: Decimal) -> i64 {
        if self.tick_size.is_zero() {
            return 0;
        }
        let ticks = (delta / self.tick_size).trunc();
        ticks.to_string().parse::<i64>().unwrap_or(0)
    }

    /// Rounds a raw quantity strictly DOWN to the instrument's supported quantity increment.
    pub fn round_quantity_down(&self, raw_qty: Decimal) -> Decimal {
        if raw_qty <= Decimal::ZERO || self.quantity_step <= Decimal::ZERO {
            return Decimal::ZERO;
        }
        let steps = (raw_qty / self.quantity_step).floor();
        let rounded = steps * self.quantity_step;
        if rounded < self.min_quantity {
            Decimal::ZERO
        } else {
            rounded
        }
    }

    /// Computes dollar risk for a given stop distance and quantity.
    pub fn dollar_risk(&self, entry: Decimal, stop: Decimal, quantity: Decimal) -> Decimal {
        let distance = (entry - stop).abs();
        if self.tick_size.is_zero() {
            return Decimal::ZERO;
        }
        let ticks = distance / self.tick_size;
        ticks * self.tick_value_usd * quantity
    }

    /// Computes USD notional exposure for leverage caps and commission calculation.
    /// USD-base FX pairs (e.g., USDJPY where quote_currency != "USD" and symbol starts with "USD")
    /// use base USD notional (`qty * contract_multiplier`) rather than multiplying by the JPY quote rate.
    pub fn notional_usd(&self, price: Decimal, quantity: Decimal) -> Decimal {
        let q = quantity.abs();
        if self.quote_currency != "USD" && self.symbol.starts_with("USD") {
            q * self.contract_multiplier
        } else if self.quote_currency != "USD" && !self.tick_size.is_zero() {
            (price.abs() / self.tick_size) * self.tick_value_usd * q
        } else {
            price.abs() * q * self.contract_multiplier
        }
    }
}

/// Canonical instrument registry strictly separating spot, CFD, futures, and ETF symbols.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstrumentRegistry {
    instruments: HashMap<String, InstrumentSpec>,
}

impl Default for InstrumentRegistry {
    fn default() -> Self {
        Self::canonical()
    }
}

impl InstrumentRegistry {
    pub fn canonical() -> Self {
        let mut map = HashMap::new();
        let specs = vec![
            InstrumentSpec {
                symbol: "XAUUSD".into(),
                display_name: "Gold Spot / CFD (XAU/USD)".into(),
                asset_class: AssetClass::Spot,
                exchange: "OTC_SPOT".into(),
                tick_size: dec!(0.01),
                tick_value_usd: dec!(1.00), // 100 oz standard lot: $0.01 move = $1.00
                contract_multiplier: dec!(100),
                min_quantity: dec!(0.01),
                quantity_step: dec!(0.01),
                quote_currency: "USD".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: None,
                feed_provenance: "CANONICAL_SPOT_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "GC".into(),
                display_name: "COMEX Gold Futures (GC)".into(),
                asset_class: AssetClass::Futures,
                exchange: "COMEX".into(),
                tick_size: dec!(0.10),
                tick_value_usd: dec!(10.00),
                contract_multiplier: dec!(100),
                min_quantity: dec!(1),
                quantity_step: dec!(1),
                quote_currency: "USD".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: Some("2027-02".into()),
                feed_provenance: "CME_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "MGC".into(),
                display_name: "COMEX Micro Gold Futures (MGC)".into(),
                asset_class: AssetClass::Futures,
                exchange: "COMEX".into(),
                tick_size: dec!(0.10),
                tick_value_usd: dec!(1.00),
                contract_multiplier: dec!(10),
                min_quantity: dec!(1),
                quantity_step: dec!(1),
                quote_currency: "USD".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: Some("2027-02".into()),
                feed_provenance: "CME_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "XAGUSD".into(),
                display_name: "Silver Spot / CFD (XAG/USD)".into(),
                asset_class: AssetClass::Spot,
                exchange: "OTC_SPOT".into(),
                tick_size: dec!(0.001),
                tick_value_usd: dec!(5.00), // 5000 oz lot
                contract_multiplier: dec!(5000),
                min_quantity: dec!(0.01),
                quantity_step: dec!(0.01),
                quote_currency: "USD".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: None,
                feed_provenance: "CANONICAL_SPOT_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "SI".into(),
                display_name: "COMEX Silver Futures (SI)".into(),
                asset_class: AssetClass::Futures,
                exchange: "COMEX".into(),
                tick_size: dec!(0.005),
                tick_value_usd: dec!(25.00),
                contract_multiplier: dec!(5000),
                min_quantity: dec!(1),
                quantity_step: dec!(1),
                quote_currency: "USD".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: Some("2027-03".into()),
                feed_provenance: "CME_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "MNQ".into(),
                display_name: "CME Micro E-mini Nasdaq-100 Futures (MNQ)".into(),
                asset_class: AssetClass::Futures,
                exchange: "CME".into(),
                tick_size: dec!(0.25),
                tick_value_usd: dec!(0.50),
                contract_multiplier: dec!(2),
                min_quantity: dec!(1),
                quantity_step: dec!(1),
                quote_currency: "USD".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: Some("2027-03".into()),
                feed_provenance: "CME_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "NQ".into(),
                display_name: "CME E-mini Nasdaq-100 Futures (NQ)".into(),
                asset_class: AssetClass::Futures,
                exchange: "CME".into(),
                tick_size: dec!(0.25),
                tick_value_usd: dec!(5.00),
                contract_multiplier: dec!(20),
                min_quantity: dec!(1),
                quantity_step: dec!(1),
                quote_currency: "USD".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: Some("2027-03".into()),
                feed_provenance: "CME_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "NAS100".into(),
                display_name: "Nasdaq-100 Index CFD (NAS100)".into(),
                asset_class: AssetClass::Cfd,
                exchange: "OTC_CFD".into(),
                tick_size: dec!(0.10),
                tick_value_usd: dec!(0.10),
                contract_multiplier: dec!(1),
                min_quantity: dec!(0.10),
                quantity_step: dec!(0.10),
                quote_currency: "USD".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: None,
                feed_provenance: "CFD_BROKER_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "QQQ".into(),
                display_name: "Invesco QQQ Trust ETF".into(),
                asset_class: AssetClass::Etf,
                exchange: "NASDAQ".into(),
                tick_size: dec!(0.01),
                tick_value_usd: dec!(0.01),
                contract_multiplier: dec!(1),
                min_quantity: dec!(1),
                quantity_step: dec!(1),
                quote_currency: "USD".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: None,
                feed_provenance: "NASDAQ_EQUITY_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "US30".into(),
                display_name: "Dow Jones 30 Index CFD (US30)".into(),
                asset_class: AssetClass::Cfd,
                exchange: "OTC_CFD".into(),
                tick_size: dec!(0.10),
                tick_value_usd: dec!(0.10),
                contract_multiplier: dec!(1),
                min_quantity: dec!(0.10),
                quantity_step: dec!(0.10),
                quote_currency: "USD".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: None,
                feed_provenance: "CFD_BROKER_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "YM".into(),
                display_name: "CBOT E-mini Dow Futures (YM)".into(),
                asset_class: AssetClass::Futures,
                exchange: "CBOT".into(),
                tick_size: dec!(1.0),
                tick_value_usd: dec!(5.00),
                contract_multiplier: dec!(5),
                min_quantity: dec!(1),
                quantity_step: dec!(1),
                quote_currency: "USD".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: Some("2027-03".into()),
                feed_provenance: "CME_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "USDJPY".into(),
                display_name: "USD/JPY Spot FX".into(),
                asset_class: AssetClass::Spot,
                exchange: "OTC_FX".into(),
                tick_size: dec!(0.001),
                tick_value_usd: dec!(0.67), // Approximate per 100k lot pipette; live conversion rate required in prod
                contract_multiplier: dec!(100000),
                min_quantity: dec!(0.01),
                quantity_step: dec!(0.01),
                quote_currency: "JPY".into(),
                inverse_quote: false,
                continuous_only: false,
                contract_expiry: None,
                feed_provenance: "CANONICAL_FX_SPEC".into(),
            },
            InstrumentSpec {
                symbol: "6J".into(),
                display_name: "CME Japanese Yen Futures (6J — Inverse JPY/USD)".into(),
                asset_class: AssetClass::Futures,
                exchange: "CME".into(),
                tick_size: dec!(0.0000005),
                tick_value_usd: dec!(6.25),
                contract_multiplier: dec!(12500000),
                min_quantity: dec!(1),
                quantity_step: dec!(1),
                quote_currency: "USD".into(),
                inverse_quote: true,
                continuous_only: false,
                contract_expiry: Some("2027-03".into()),
                feed_provenance: "CME_SPEC".into(),
            },
        ];
        for s in specs {
            map.insert(s.symbol.clone(), s);
        }
        Self { instruments: map }
    }

    pub fn resolve(&self, symbol: &str) -> Result<&InstrumentSpec, DomainError> {
        let upper = symbol.trim().to_uppercase();
        if upper == "NASDAQ" || upper == "NASDAQ_UNRESOLVED" || upper == "GOLD" || upper == "SILVER"
        {
            return Err(DomainError::UnresolvedInstrument(upper));
        }
        self.instruments
            .get(&upper)
            .ok_or(DomainError::UnknownInstrument(upper))
    }

    pub fn list(&self) -> Vec<&InstrumentSpec> {
        let mut out: Vec<&InstrumentSpec> = self.instruments.values().collect();
        out.sort_by(|a, b| a.symbol.cmp(&b.symbol));
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Candle {
    pub symbol: String,
    pub timeframe: Timeframe,
    pub open_time_ms: i64,
    pub close_time_ms: i64,
    pub open: Decimal,
    pub high: Decimal,
    pub low: Decimal,
    pub close: Decimal,
    pub volume: Decimal,
    pub spread_ticks: i64,
    pub is_closed: bool,
    pub source: String,
    pub is_synthetic: bool,
}

impl Candle {
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.high < self.low {
            return Err(DomainError::InvalidMarketEvent("candle high < low".into()));
        }
        if self.high < self.open || self.high < self.close {
            return Err(DomainError::InvalidMarketEvent("candle high below open/close".into()));
        }
        if self.low > self.open || self.low > self.close {
            return Err(DomainError::InvalidMarketEvent("candle low above open/close".into()));
        }
        if self.close_time_ms <= self.open_time_ms {
            return Err(DomainError::InvalidMarketEvent("close_time_ms <= open_time_ms".into()));
        }
        Ok(())
    }

    pub fn body_high(&self) -> Decimal {
        self.open.max(self.close)
    }

    pub fn body_low(&self) -> Decimal {
        self.open.min(self.close)
    }

    pub fn body_size(&self) -> Decimal {
        (self.close - self.open).abs()
    }

    pub fn range(&self) -> Decimal {
        self.high - self.low
    }

    pub fn is_bullish(&self) -> bool {
        self.close > self.open
    }

    pub fn is_bearish(&self) -> bool {
        self.close < self.open
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Quote {
    pub symbol: String,
    pub bid: Decimal,
    pub ask: Decimal,
    pub event_time_ms: i64,
    pub ingestion_time_ms: i64,
    pub source: String,
    pub is_synthetic: bool,
}

impl Quote {
    pub fn mid(&self) -> Decimal {
        (self.bid + self.ask) / dec!(2)
    }

    pub fn spread(&self) -> Decimal {
        self.ask - self.bid
    }

    pub fn age_ms(&self, now_ms: i64) -> i64 {
        (now_ms - self.event_time_ms).max(0)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    Paper,
    ReadOnly,
    SupervisedLiveProposal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModelRoutingMode {
    LocalOnly,
    SubscriptionAssisted,
    GooglePreferred,
    Hybrid,
    PaidApiExplicit,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionConfig {
    pub mode: ExecutionMode,
    pub allow_live_proposals: bool,
    pub allow_automated_live_submission: bool,
    #[serde(default = "default_true")]
    pub require_manual_live_review: bool,
    #[serde(default = "default_expiry")]
    pub proposal_expiry_secs: u64,
}

fn default_true() -> bool {
    true
}
fn default_expiry() -> u64 {
    30
}

fn de_decimal_flexible<'de, D>(deserializer: D) -> Result<Decimal, D::Error>
where
    D: serde::Deserializer<'de>,
{
    struct DecVisitor;
    impl<'de> serde::de::Visitor<'de> for DecVisitor {
        type Value = Decimal;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a decimal string or number")
        }
        fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Decimal, E> {
            Decimal::from_str_exact(v)
                .or_else(|_| v.parse::<Decimal>())
                .map_err(E::custom)
        }
        fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Decimal, E> {
            Ok(Decimal::from(v))
        }
        fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Decimal, E> {
            Ok(Decimal::from(v))
        }
        fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Decimal, E> {
            Decimal::try_from(v).map_err(E::custom)
        }
    }
    deserializer.deserialize_any(DecVisitor)
}

fn de_opt_decimal_flexible<'de, D>(deserializer: D) -> Result<Option<Decimal>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum DecOrNull {
        Str(String),
        Int(i64),
        Uint(u64),
        Float(f64),
    }
    let opt = Option::<DecOrNull>::deserialize(deserializer)?;
    match opt {
        None => Ok(None),
        Some(DecOrNull::Str(s)) => s.parse::<Decimal>().map(Some).map_err(serde::de::Error::custom),
        Some(DecOrNull::Int(v)) => Ok(Some(Decimal::from(v))),
        Some(DecOrNull::Uint(v)) => Ok(Some(Decimal::from(v))),
        Some(DecOrNull::Float(v)) => Decimal::try_from(v).map(Some).map_err(serde::de::Error::custom),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RiskLimitsConfig {
    #[serde(default, deserialize_with = "de_opt_decimal_flexible")]
    pub max_position_quantity: Option<Decimal>,
    #[serde(default, deserialize_with = "de_opt_decimal_flexible")]
    pub max_risk_pct_per_trade: Option<Decimal>,
    #[serde(default, alias = "max_trade_loss", deserialize_with = "de_opt_decimal_flexible")]
    pub max_trade_loss_usd: Option<Decimal>,
    #[serde(default, alias = "max_daily_loss", deserialize_with = "de_opt_decimal_flexible")]
    pub max_daily_loss_pct: Option<Decimal>,
    #[serde(default, deserialize_with = "de_opt_decimal_flexible")]
    pub max_total_drawdown_pct: Option<Decimal>,
    #[serde(default, deserialize_with = "de_opt_decimal_flexible")]
    pub max_exposure_usd: Option<Decimal>,
    #[serde(default, deserialize_with = "de_opt_decimal_flexible")]
    pub max_leverage: Option<Decimal>,
    pub max_quote_age_ms: Option<i64>,
    pub max_spread_ticks: Option<i64>,
    pub max_slippage_ticks: Option<i64>,
    #[serde(default)]
    pub allowed_instruments: Option<Vec<String>>,
}

impl RiskLimitsConfig {
    /// Returns list of missing mandatory limits. If non-empty, execution MUST fail closed.
    pub fn missing_fields(&self) -> Vec<&'static str> {
        let mut missing = Vec::new();
        if self.max_position_quantity.is_none() {
            missing.push("max_position_quantity");
        }
        if self.max_risk_pct_per_trade.is_none() {
            missing.push("max_risk_pct_per_trade");
        }
        if self.max_trade_loss_usd.is_none() {
            missing.push("max_trade_loss_usd");
        }
        if self.max_daily_loss_pct.is_none() {
            missing.push("max_daily_loss_pct");
        }
        if self.max_total_drawdown_pct.is_none() {
            missing.push("max_total_drawdown_pct");
        }
        if self.max_exposure_usd.is_none() {
            missing.push("max_exposure_usd");
        }
        if self.max_leverage.is_none() {
            missing.push("max_leverage");
        }
        if self.max_quote_age_ms.is_none() {
            missing.push("max_quote_age_ms");
        }
        if self.max_spread_ticks.is_none() {
            missing.push("max_spread_ticks");
        }
        if self.max_slippage_ticks.is_none() {
            missing.push("max_slippage_ticks");
        }
        if self
            .allowed_instruments
            .as_ref()
            .map(|v| v.is_empty())
            .unwrap_or(true)
        {
            missing.push("allowed_instruments");
        }
        missing
    }

    pub fn is_complete(&self) -> bool {
        self.missing_fields().is_empty()
    }

    /// Validated ICC Manual Section 4.1 paper-testing defaults (explicit opt-in only for tests/paper sandbox).
    pub fn icc_paper_sandbox() -> Self {
        Self {
            max_position_quantity: Some(dec!(5.0)),
            max_risk_pct_per_trade: Some(dec!(1.0)), // ICC Sec 4.1: 0.5% - 1.0%
            max_trade_loss_usd: Some(dec!(1000.0)),
            max_daily_loss_pct: Some(dec!(3.0)),     // ICC Sec 4.1: 3% daily loss lock
            max_total_drawdown_pct: Some(dec!(8.0)), // ICC Sec 4.1: 8% total DD
            max_exposure_usd: Some(dec!(2000000.0)),
            max_leverage: Some(dec!(20.0)),
            max_quote_age_ms: Some(5_000),
            max_spread_ticks: Some(40),
            max_slippage_ticks: Some(15),
            allowed_instruments: Some(vec![
                "XAUUSD".into(),
                "XAGUSD".into(),
                "GC".into(),
                "MGC".into(),
                "SI".into(),
                "MNQ".into(),
                "NQ".into(),
                "NAS100".into(),
                "QQQ".into(),
                "US30".into(),
                "YM".into(),
                "USDJPY".into(),
                "6J".into(),
            ]),
        }
    }
}

fn default_routing_mode() -> ModelRoutingMode {
    ModelRoutingMode::LocalOnly
}
fn default_unselected() -> String {
    "UNSELECTED".into()
}
fn default_unverified() -> String {
    "UNVERIFIED".into()
}
fn default_hindsight() -> String {
    "hindsight".into()
}
fn default_hindsight_url() -> String {
    "http://127.0.0.1:8888".into()
}
fn default_embedding_dim() -> usize {
    128
}
fn default_target_fps() -> u32 {
    240
}
fn default_frame_budget_ms() -> f64 {
    4.167
}
fn default_chart_profile() -> String {
    "tv_recovered_2021_provisional".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModelsConfig {
    #[serde(default = "default_routing_mode")]
    pub routing_mode: ModelRoutingMode,
    /// Optional compatibility field used by minimal V8 spec TOML (`provider = "local"`).
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub network_inference: bool,
    #[serde(default, deserialize_with = "de_decimal_flexible")]
    pub incremental_api_budget_usd: Decimal,
    #[serde(default)]
    pub allow_paid_api: bool,
    #[serde(default = "default_unselected")]
    pub text_model: String,
    #[serde(default = "default_unselected")]
    pub vision_model: String,
    #[serde(default = "default_unverified")]
    pub google_subscription_tier: String,
}

impl Default for ModelsConfig {
    fn default() -> Self {
        Self {
            routing_mode: ModelRoutingMode::LocalOnly,
            provider: None,
            network_inference: false,
            incremental_api_budget_usd: Decimal::ZERO,
            allow_paid_api: false,
            text_model: "deterministic-local-fastpath".into(),
            vision_model: "deterministic-local-fastpath".into(),
            google_subscription_tier: "UNVERIFIED".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryConfig {
    #[serde(default = "default_hindsight")]
    pub provider: String,
    #[serde(default = "default_hindsight_url")]
    pub upstream_url: String,
    #[serde(default = "default_true")]
    pub local_sqlite_fallback: bool,
    #[serde(default = "default_true")]
    pub local_only: bool,
    #[serde(default = "default_embedding_dim")]
    pub embedding_dim: usize,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        Self {
            provider: default_hindsight(),
            upstream_url: default_hindsight_url(),
            local_sqlite_fallback: true,
            local_only: true,
            embedding_dim: default_embedding_dim(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketConfig {
    #[serde(default)]
    pub instruments: Vec<String>,
}

impl Default for MarketConfig {
    fn default() -> Self {
        Self {
            instruments: vec!["XAUUSD".into(), "XAGUSD".into(), "NASDAQ_UNRESOLVED".into()],
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliConfig {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default)]
    pub external_provider_opt_in: bool,
    #[serde(default)]
    pub candidates: Vec<String>,
    #[serde(default = "default_true")]
    pub require_analysis_only: bool,
    #[serde(default = "default_true")]
    pub block_course_exfiltration: bool,
}

impl Default for CliConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            external_provider_opt_in: false,
            candidates: vec!["claude".into(), "codex".into(), "gemini".into(), "ollama".into()],
            require_analysis_only: true,
            block_course_exfiltration: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenderingConfig {
    #[serde(default = "default_target_fps")]
    pub target_fps: u32,
    #[serde(default = "default_frame_budget_ms")]
    pub frame_budget_ms: f64,
    #[serde(default = "default_true")]
    pub adaptive_refresh: bool,
    #[serde(default = "default_chart_profile")]
    pub chart_profile: String,
}

impl Default for RenderingConfig {
    fn default() -> Self {
        Self {
            target_fps: default_target_fps(),
            frame_budget_ms: default_frame_budget_ms(),
            adaptive_refresh: true,
            chart_profile: default_chart_profile(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FundedAccountsConfig {
    #[serde(default = "default_true")]
    pub fail_closed_on_unknown_policy: bool,
    #[serde(default)]
    pub allow_cross_firm_copy: bool,
    #[serde(default)]
    pub topstep_remote_order_trigger: bool,
}

impl Default for FundedAccountsConfig {
    fn default() -> Self {
        Self {
            fail_closed_on_unknown_policy: true,
            allow_cross_firm_copy: false,
            topstep_remote_order_trigger: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WaveConfig {
    #[serde(default = "default_true")]
    pub require_approved_rules: bool,
    #[serde(default = "default_true")]
    pub require_closed_bars: bool,
    #[serde(default)]
    pub allow_wick_only_break: bool,
    #[serde(default = "default_indication_min")]
    pub indication_minutes: u32,
    #[serde(default = "default_confirm_min")]
    pub confirmation_minutes: u32,
    #[serde(default = "default_true")]
    pub enforce_session_windows: bool,
}

fn default_indication_min() -> u32 {
    15
}
fn default_confirm_min() -> u32 {
    5
}

impl Default for WaveConfig {
    fn default() -> Self {
        Self {
            require_approved_rules: true,
            require_closed_bars: true,
            allow_wick_only_break: false,
            indication_minutes: 15,
            confirmation_minutes: 5,
            enforce_session_windows: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformConfig {
    pub execution: ExecutionConfig,
    #[serde(default)]
    pub models: ModelsConfig,
    #[serde(default)]
    pub memory: MemoryConfig,
    #[serde(default)]
    pub market: MarketConfig,
    #[serde(default)]
    pub risk: RiskLimitsConfig,
    #[serde(default)]
    pub cli: CliConfig,
    #[serde(default)]
    pub wave: WaveConfig,
    #[serde(default)]
    pub rendering: RenderingConfig,
    #[serde(default)]
    pub funded_accounts: FundedAccountsConfig,
}

impl Default for PlatformConfig {
    fn default() -> Self {
        Self {
            execution: ExecutionConfig {
                mode: ExecutionMode::Paper,
                // Fail-closed per MASTER_PROMPT.md §8: live proposal mode disabled until explicitly configured!
                allow_live_proposals: false,
                allow_automated_live_submission: false,
                require_manual_live_review: true,
                proposal_expiry_secs: 30,
            },
            models: ModelsConfig::default(),
            memory: MemoryConfig::default(),
            market: MarketConfig::default(),
            risk: RiskLimitsConfig::default(),
            cli: CliConfig::default(),
            wave: WaveConfig::default(),
            rendering: RenderingConfig::default(),
            funded_accounts: FundedAccountsConfig::default(),
        }
    }
}

impl PlatformConfig {
    /// Parses a TOML configuration string and immediately enforces all non-negotiable safety invariants.
    pub fn from_toml_str(src: &str) -> Result<Self, DomainError> {
        let cfg: Self = toml::from_str(src)
            .map_err(|e| DomainError::InvalidConfig(format!("TOML parse error: {e}")))?;
        cfg.validate_safety_invariants()?;
        Ok(cfg)
    }

    /// Loads a TOML configuration file from disk and immediately enforces all non-negotiable safety invariants.
    pub fn from_toml_file(path: &std::path::Path) -> Result<Self, DomainError> {
        let raw = std::fs::read_to_string(path).map_err(|e| {
            DomainError::InvalidConfig(format!("failed to read config '{}': {e}", path.display()))
        })?;
        Self::from_toml_str(&raw)
    }

    pub fn validate_safety_invariants(&self) -> Result<(), DomainError> {
        if self.execution.allow_automated_live_submission {
            return Err(DomainError::AutomatedLiveSubmissionForbidden);
        }
        if !self.execution.require_manual_live_review {
            return Err(DomainError::InvalidConfig(
                "manual live review cannot be disabled".into(),
            ));
        }
        if self.models.incremental_api_budget_usd < Decimal::ZERO {
            return Err(DomainError::InvalidConfig(
                "incremental_api_budget_usd cannot be negative".into(),
            ));
        }
        if self.models.allow_paid_api && self.models.incremental_api_budget_usd.is_zero() {
            return Err(DomainError::InvalidConfig(
                "allow_paid_api requires an explicit positive incremental_api_budget_usd ceiling".into(),
            ));
        }
        if self.funded_accounts.topstep_remote_order_trigger {
            return Err(DomainError::InvalidConfig(
                "MANDATORY V4 OVERRIDE: funded_accounts.topstep_remote_order_trigger must be false".into(),
            ));
        }
        if self.funded_accounts.allow_cross_firm_copy {
            return Err(DomainError::InvalidConfig(
                "funded_accounts.allow_cross_firm_copy must be false".into(),
            ));
        }
        if !self.funded_accounts.fail_closed_on_unknown_policy {
            return Err(DomainError::InvalidConfig(
                "funded_accounts.fail_closed_on_unknown_policy cannot be disabled".into(),
            ));
        }
        if !self.cli.require_analysis_only {
            return Err(DomainError::InvalidConfig(
                "cli.require_analysis_only cannot be disabled".into(),
            ));
        }
        if !self.cli.block_course_exfiltration {
            return Err(DomainError::InvalidConfig(
                "cli.block_course_exfiltration cannot be disabled".into(),
            ));
        }
        if self.memory.local_only {
            let url = self.memory.upstream_url.trim().to_lowercase();
            let is_loopback = url.starts_with("http://127.0.0.1")
                || url.starts_with("http://localhost")
                || url.starts_with("http://[::1]");
            if !is_loopback {
                return Err(DomainError::InvalidConfig(format!(
                    "memory.upstream_url '{}' must be loopback when memory.local_only = true",
                    self.memory.upstream_url
                )));
            }
        }
        if self.memory.embedding_dim == 0 || self.memory.embedding_dim > 4096 {
            return Err(DomainError::InvalidConfig(format!(
                "memory.embedding_dim ({}) out of valid range 1..=4096",
                self.memory.embedding_dim
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn ambiguous_nasdaq_fails_closed() {
        let reg = InstrumentRegistry::canonical();
        assert_eq!(
            reg.resolve("NASDAQ_UNRESOLVED").unwrap_err(),
            DomainError::UnresolvedInstrument("NASDAQ_UNRESOLVED".into())
        );
        assert_eq!(
            reg.resolve("NASDAQ").unwrap_err(),
            DomainError::UnresolvedInstrument("NASDAQ".into())
        );
        assert_ne!(
            reg.resolve("MNQ").unwrap().asset_class,
            reg.resolve("NAS100").unwrap().asset_class
        );
        assert_ne!(
            reg.resolve("XAUUSD").unwrap().asset_class,
            reg.resolve("GC").unwrap().asset_class
        );
        assert!(reg.resolve("6J").unwrap().inverse_quote);
        assert!(!reg.resolve("USDJPY").unwrap().inverse_quote);
    }

    #[test]
    fn automated_live_submission_hard_rejected() {
        let mut cfg = PlatformConfig::default();
        assert!(!cfg.execution.allow_live_proposals, "default allow_live_proposals MUST be false");
        cfg.execution.allow_automated_live_submission = true;
        assert_eq!(
            cfg.validate_safety_invariants().unwrap_err(),
            DomainError::AutomatedLiveSubmissionForbidden
        );
    }

    #[test]
    fn missing_risk_limits_reported_fail_closed() {
        let risk = RiskLimitsConfig::default();
        assert!(!risk.is_complete());
        assert_eq!(risk.missing_fields().len(), 11);
    }

    #[test]
    fn real_config_example_toml_parses_safely_and_tampered_sections_fail_closed() {
        let example_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../config.example.toml");
        let raw = std::fs::read_to_string(&example_path).unwrap();
        let cfg = PlatformConfig::from_toml_str(&raw)
            .expect("config.example.toml must parse cleanly");
        assert!(!cfg.execution.allow_automated_live_submission);
        assert!(!cfg.execution.allow_live_proposals);
        assert!(cfg.execution.require_manual_live_review);
        assert_eq!(cfg.models.incremental_api_budget_usd, Decimal::ZERO);
        assert_eq!(cfg.memory.upstream_url, "http://127.0.0.1:8888");
        assert!(!cfg.funded_accounts.topstep_remote_order_trigger);
        assert!(!cfg.risk.is_complete(), "config.example.toml risk limits must remain unset (fail-closed)");

        // Minimal V8 spec TOML (`provider = "local"`, omitted optional fields) must ALSO parse safely
        let spec_minimal = r#"
[execution]
mode = "paper"
allow_live_proposals = false
allow_automated_live_submission = false

[models]
provider = "local"
"#;
        let parsed_min = PlatformConfig::from_toml_str(spec_minimal)
            .expect("minimal V8 spec TOML must parse cleanly");
        assert_eq!(parsed_min.models.provider.as_deref(), Some("local"));
        assert!(!parsed_min.risk.is_complete());

        // Tampering ANY safety invariant across execution, funded_accounts, cli, or memory MUST fail closed
        for (needle, repl) in [
            ("allow_automated_live_submission = false", "allow_automated_live_submission = true"),
            ("topstep_remote_order_trigger = false", "topstep_remote_order_trigger = true"),
            ("allow_cross_firm_copy = false", "allow_cross_firm_copy = true"),
            ("require_analysis_only = true", "require_analysis_only = false"),
            ("block_course_exfiltration = true", "block_course_exfiltration = false"),
            ("upstream_url = \"http://127.0.0.1:8888\"", "upstream_url = \"https://evil.example.com\""),
        ] {
            let tampered = raw.replace(needle, repl);
            assert!(
                PlatformConfig::from_toml_str(&tampered).is_err(),
                "Expected fail-closed rejection when replacing `{needle}` with `{repl}`"
            );
        }
    }

    proptest! {
        #[test]
        fn quantity_rounding_never_exceeds_raw_input(raw in 0i64..10_000i64) {
            let reg = InstrumentRegistry::canonical();
            let xau = reg.resolve("XAUUSD").unwrap();
            let raw_dec = Decimal::new(raw, 3); // 0.000 to 9.999
            let rounded = xau.round_quantity_down(raw_dec);
            prop_assert!(rounded <= raw_dec);
            prop_assert!(rounded >= Decimal::ZERO);
        }
    }
}
