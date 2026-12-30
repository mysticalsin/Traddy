//! SSRF-Proof Live Google Drive 5-Source News, ForexLive `/Orders` Extractor
//! & Multi-Timeframe Public OHLCV Client (`traddy-market-data`).
//!
//! Safety & Causal Invariants:
//! - Strict HTTPS-only (`port 443`, zero credentials, zero IP literals) host allowlist enforced
//!   on initial requests AND on every HTTP redirect hop (`MAX_REDIRECT_HOPS = 4`).
//! - Enterprise egress policy enforced BEFORE any socket creation (`OnPremAirGapped` always blocked;
//!   `SaasPooled`/`SaasSilo` require explicit `Some(true)` opt-in; `DesktopLocal` defaults allowed
//!   unless explicitly opted out with `Some(false)`).
//! - Streaming `2 MiB` body cap aborts oversized responses before UTF-8 decoding.
//! - Empty / unreleased macro actuals (`""`, `"&nbsp;"`, `"-"`, `"N/A"`) parse as `None`
//!   (never `0.0`), preventing fabricated negative surprise shocks.
//! - Strict symbol separation (`NQ ≠ NAS100`, `GC ≠ XAUUSD`, `SI ≠ XAGUSD`, `YM ≠ US30`).
//! - Strictly causal closed-bar filtering (`close_time_ms <= now_ms`) across Yahoo Finance v8
//!   `5m/5d`, `60m/60d`, and `1d/1y` series plus derived `M15`, `M30`, and `H4` candles.

use crate::resample_causal;
use chrono::{DateTime, NaiveDateTime, Utc};
use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;
use regex::Regex;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::error::Error as StdError;
use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::Semaphore;
use traddy_domain::{Candle, DeploymentMode, InstrumentRegistry, Timeframe};

/// Strict public HTTPS host allowlist for Vesper live intelligence feeds (official documented APIs/RSS only; zero unauthorized scraping).
pub const ALLOWED_PUBLIC_FEED_HOSTS: &[&str] = &[
    "nfs.faireconomy.media",
    "www.myfxbook.com",
    "myfxbook.com",
    "www.forexlive.com",
    "forexlive.com",
    "www.investinglive.com",
    "investinglive.com",
    "www.federalreserve.gov",
    "www.ecb.europa.eu",
    "www.bankofengland.co.uk",
    "bankofengland.co.uk",
    "www.boj.or.jp",
    "boj.or.jp",
    "www.whitehouse.gov",
    "whitehouse.gov",
    "www.federalregister.gov",
    "federalregister.gov",
    "search.cnbc.com",
    "api.x.com",
    "api.twitter.com",
    "query1.finance.yahoo.com",
];

/// Hard streaming body ceiling (`2 MiB`) enforced prior to UTF-8 decoding.
pub const MAX_FEED_BODY_BYTES: usize = 2 * 1024 * 1024;

/// Maximum permitted HTTP redirect hops across allowlisted HTTPS hosts.
pub const MAX_REDIRECT_HOPS: usize = 4;

/// Per-request TCP/TLS connect timeout (`3s`).
pub const FEED_CONNECT_TIMEOUT_SECS: u64 = 3;

/// Per-request total response timeout (`6s`).
pub const FEED_TOTAL_TIMEOUT_SECS: u64 = 6;

/// Bounded upstream fan-out concurrency for fast-edge multi-platform polling.
const MAX_CONCURRENT_NEWS_FETCHES: usize = 8;

/// Futures rollover price-jump warning threshold (`> 8.0%` bar-to-bar gap).
const ROLLOVER_JUMP_WARNING_PCT: f64 = 8.0;

/// Explicit paper-only User-Agent sent on public market-intelligence fetches.
pub const VESPER_FEED_USER_AGENT: &str = "Vesper-MarketIntel/0.8 (+paper-only)";

/// Canonical direct live public symbols mapped to Yahoo Finance v8 chart tickers.
pub const LIVE_PUBLIC_YAHOO_SYMBOLS: &[(&str, &str)] = &[
    ("EURUSD", "EURUSD=X"),
    ("GBPUSD", "GBPUSD=X"),
    ("USDJPY", "USDJPY=X"),
    ("GC", "GC=F"),
    ("SI", "SI=F"),
    ("NQ", "NQ=F"),
    ("YM", "YM=F"),
    ("US30", "^DJI"),
    ("NAS100", "^NDX"),
];

/// Canonical upstream Google Drive 5-source + Presidential (White House & Federal Register) + G4 Central Bank + CNBC endpoints.
pub const PUBLIC_DRIVE_NEWS_ENDPOINTS: &[(&str, &str, &str)] = &[
    (
        "forexfactory_calendar",
        "CALENDAR_JSON",
        "https://nfs.faireconomy.media/ff_calendar_thisweek.json",
    ),
    (
        "myfxbook_calendar",
        "CALENDAR_RSS",
        "https://www.myfxbook.com/rss/forex-economic-calendar-events",
    ),
    (
        "myfxbook_news",
        "FOREX_NEWS",
        "https://www.myfxbook.com/rss/latest-forex-news",
    ),
    (
        "investinglive_breaking",
        "BREAKING_WIRE",
        "https://investinglive.com/feed",
    ),
    (
        "forexlive_orders",
        "ORDERS",
        "https://www.forexlive.com/feed/orders",
    ),
    (
        "forexlive_sessionwraps",
        "SESSION_WRAPS",
        "https://www.forexlive.com/feed/sessionwraps",
    ),
    (
        "forexlive_technicalanalysis",
        "TECHNICAL_ANALYSIS",
        "https://www.forexlive.com/feed/technicalanalysis",
    ),
    (
        "forexlive_centralbank",
        "CENTRAL_BANK",
        "https://www.forexlive.com/feed/centralbank",
    ),
    (
        "whitehouse_presidential",
        "PRESIDENTIAL",
        "https://www.whitehouse.gov/news/feed/",
    ),
    (
        "federal_register_presidential",
        "PRESIDENTIAL_JSON",
        "https://www.federalregister.gov/api/v1/documents.json?per_page=10&order=newest&conditions%5Btype%5D%5B%5D=PRESDOCU",
    ),
    (
        "fed_press_monetary",
        "CENTRAL_BANK",
        "https://www.federalreserve.gov/feeds/press_monetary.xml",
    ),
    (
        "ecb_press",
        "CENTRAL_BANK",
        "https://www.ecb.europa.eu/rss/press.html",
    ),
    (
        "boe_news",
        "CENTRAL_BANK",
        "https://www.bankofengland.co.uk/rss/news",
    ),
    (
        "boj_whatsnew",
        "CENTRAL_BANK",
        "https://www.boj.or.jp/en/rss/whatsnew.xml",
    ),
    (
        "cnbc_markets",
        "MARKETS_WIRE",
        "https://search.cnbc.com/rs/search/combinedcms/view.xml?partnerId=wrss01&id=10000664",
    ),
];

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum FeedError {
    #[error("external network egress is blocked in on_prem_air_gapped mode")]
    AirgapBlocked,
    #[error("external public feed egress is disabled by enterprise deployment policy")]
    EnterprisePolicyDisabled,
    #[error("disallowed URL scheme '{0}': only 'https' is permitted")]
    DisallowedScheme(String),
    #[error("disallowed or non-allowlisted public feed host '{0}'")]
    DisallowedHost(String),
    #[error("disallowed URL userinfo or non-443 port in '{0}'")]
    DisallowedAuthority(String),
    #[error("redirect chain exceeded maximum {max_hops} hops (at hop {hop})")]
    TooManyRedirects { hop: usize, max_hops: usize },
    #[error("feed response exceeded maximum size cap of {max_bytes} bytes")]
    ResponseTooLarge { max_bytes: usize },
    #[error("no direct public spot/micro feed for '{symbol}'; switch explicitly to proxy '{proxy_symbol}'")]
    NoDirectPublicSpotFeed {
        symbol: String,
        proxy_symbol: String,
    },
    #[error("unsupported or unresolved symbol '{0}' for live public chart feed")]
    UnsupportedSymbol(String),
    #[error("invalid feed URL '{0}'")]
    InvalidUrl(String),
    #[error("HTTP transport error for '{url}': {reason}")]
    HttpTransport { url: String, reason: String },
    #[error("HTTP status {status} from '{url}'")]
    HttpStatus { url: String, status: u16 },
    #[error("feed parse error ({source_id}): {reason}")]
    Parse { source_id: String, reason: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CalendarImpact {
    High,
    Medium,
    Low,
    Holiday,
    Unknown,
}

impl CalendarImpact {
    pub fn as_str(self) -> &'static str {
        match self {
            CalendarImpact::High => "HIGH",
            CalendarImpact::Medium => "MEDIUM",
            CalendarImpact::Low => "LOW",
            CalendarImpact::Holiday => "HOLIDAY",
            CalendarImpact::Unknown => "UNKNOWN",
        }
    }

    pub fn parse_flexible(raw: &str) -> Self {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.contains("high") || lower.contains("red") || lower == "3" {
            CalendarImpact::High
        } else if lower.contains("medium")
            || lower.contains("med")
            || lower.contains("moderate")
            || lower.contains("orange")
            || lower == "2"
        {
            CalendarImpact::Medium
        } else if lower.contains("low") || lower.contains("yellow") || lower == "1" {
            CalendarImpact::Low
        } else if lower.contains("holiday") || lower.contains("non-economic") || lower.contains("bank")
        {
            CalendarImpact::Holiday
        } else {
            CalendarImpact::Unknown
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawCalendarItem {
    pub source_id: String,
    pub event_id: String,
    pub title: String,
    pub country: String,
    pub release_time_ms: i64,
    pub fetched_at_ms: i64,
    pub impact: CalendarImpact,
    pub impact_raw: String,
    pub actual_raw: String,
    pub forecast_raw: String,
    pub previous_raw: String,
    pub actual_value: Option<f64>,
    pub forecast_value: Option<f64>,
    pub previous_value: Option<f64>,
    pub unit: String,
    pub actual_unit: String,
    pub forecast_unit: String,
    pub previous_unit: String,
    pub url: Option<String>,
}

impl RawCalendarItem {
    /// Computes unit-normalized Sami *La Tempête* (`Actual - Forecast`), returning `None` if unreleased.
    pub fn surprise_vs_forecast(&self) -> Option<(f64, String)> {
        compute_macro_surprise(
            self.actual_value,
            &self.actual_unit,
            self.forecast_value,
            &self.forecast_unit,
        )
    }

    /// Computes unit-normalized Sami *Le Calme* (`Actual - Previous`), returning `None` if unreleased.
    pub fn surprise_vs_previous(&self) -> Option<(f64, String)> {
        compute_macro_surprise(
            self.actual_value,
            &self.actual_unit,
            self.previous_value,
            &self.previous_unit,
        )
    }

    pub fn is_high_impact(&self) -> bool {
        matches!(self.impact, CalendarImpact::High)
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveNewsHeadline {
    pub headline_id: String,
    pub source_id: String,
    pub category: String,
    pub title: String,
    pub summary: String,
    pub link: String,
    pub published_at_ms: i64,
    pub fetched_at_ms: i64,
    #[serde(default)]
    pub platform_brand: String,
    #[serde(default)]
    pub shock_tier: String,
    #[serde(default)]
    pub affected_symbols: Vec<String>,
    #[serde(default)]
    pub fast_edge_priority: u8,
}

/// Maps an internal `source_id` to its canonical UI logo brand identifier.
pub fn platform_brand_for_source(source_id: &str) -> &'static str {
    let lower = source_id.to_ascii_lowercase();
    if lower.starts_with("forexfactory") {
        "FOREXFACTORY"
    } else if lower.starts_with("myfxbook") {
        "MYFXBOOK"
    } else if lower.starts_with("forexlive") || lower.starts_with("investinglive") {
        "FOREXLIVE"
    } else if lower.starts_with("whitehouse") {
        "WHITE_HOUSE"
    } else if lower.starts_with("federal_register") {
        "FEDERAL_REGISTER"
    } else if lower.starts_with("x_") || lower == "x_official" {
        "X_OFFICIAL"
    } else if lower.starts_with("fed_") {
        "FED"
    } else if lower.starts_with("ecb_") {
        "ECB"
    } else if lower.starts_with("boe_") {
        "BOE"
    } else if lower.starts_with("boj_") {
        "BOJ"
    } else if lower.starts_with("cnbc") {
        "CNBC"
    } else {
        "WIRE"
    }
}

/// Classifies a headline's institutional shock tier, affected trading symbols, and `0..=100` fast-edge urgency score.
pub fn classify_headline_fast_edge(
    source_id: &str,
    category: &str,
    title: &str,
    summary: &str,
) -> (String, Vec<String>, u8) {
    let brand = platform_brand_for_source(source_id);
    let text = format!("{title} {summary}").to_ascii_lowercase();
    let is_exec_tariff = text.contains("tariff")
        || text.contains("executive order")
        || text.contains("sanction")
        || text.contains("trade war")
        || text.contains("import duty")
        || text.contains("reciprocal")
        || text.contains("embargo")
        || ((brand == "WHITE_HOUSE" || brand == "FEDERAL_REGISTER" || brand == "X_OFFICIAL")
            && (text.contains("trade")
                || text.contains("china")
                || text.contains("dollar")
                || text.contains("gold")
                || text.contains("tax")
                || text.contains("federal reserve")
                || text.contains(" fed ")
                || text.contains("fomc")));

    let is_cb_shock = category == "CENTRAL_BANK"
        || matches!(brand, "FED" | "ECB" | "BOE" | "BOJ")
        || text.contains("rate decision")
        || text.contains("fomc")
        || text.contains("powell")
        || text.contains("lagarde")
        || text.contains("rate cut")
        || text.contains("rate hike")
        || text.contains("emergency");

    let is_orderflow = category == "ORDERS"
        || text.contains("resting bid")
        || text.contains("resting offer")
        || text.contains("option expir")
        || text.contains("ny cut")
        || text.contains("stop cluster");

    let (shock_tier, mut priority) = if is_exec_tariff {
        ("EXECUTIVE_TARIFF_SHOCK".to_string(), 96u8)
    } else if is_cb_shock {
        ("CENTRAL_BANK_SHOCK".to_string(), 92u8)
    } else if is_orderflow {
        ("INSTITUTIONAL_FLOW".to_string(), 85u8)
    } else if text.contains("cpi")
        || text.contains("nfp")
        || text.contains("non-farm")
        || text.contains("payroll")
        || text.contains("pmi")
        || text.contains("gdp")
        || text.contains("pce")
    {
        ("MACRO_DATA_WIRE".to_string(), 82u8)
    } else {
        ("MARKET_COMMENTARY".to_string(), 55u8)
    };

    if matches!(brand, "WHITE_HOUSE" | "FEDERAL_REGISTER" | "X_OFFICIAL") {
        priority = priority.max(88);
    }

    let mut syms: Vec<String> = Vec::new();
    let mut push_sym = |s: &str| {
        if !syms.iter().any(|x| x == s) {
            syms.push(s.to_string());
        }
    };

    if text.contains("gold") || text.contains("xau") || text.contains("bullion") || is_exec_tariff {
        push_sym("XAUUSD");
        push_sym("GC");
    }
    if text.contains("silver") || text.contains("xag") {
        push_sym("XAGUSD");
        push_sym("SI");
    }
    if text.contains("eur/usd")
        || text.contains("eurusd")
        || text.contains("ecb")
        || text.contains("euro")
        || brand == "ECB"
    {
        push_sym("EURUSD");
    }
    if text.contains("gbp/usd")
        || text.contains("gbpusd")
        || text.contains("boe")
        || text.contains("sterling")
        || brand == "BOE"
    {
        push_sym("GBPUSD");
    }
    if text.contains("usd/jpy")
        || text.contains("usdjpy")
        || text.contains("boj")
        || text.contains("yen")
        || brand == "BOJ"
    {
        push_sym("USDJPY");
    }
    if text.contains("nasdaq")
        || text.contains("nq")
        || text.contains("semiconductor")
        || text.contains("tech")
        || is_exec_tariff
        || brand == "FED"
    {
        push_sym("NAS100");
        push_sym("NQ");
    }
    if text.contains("dow")
        || text.contains("us30")
        || text.contains("equit")
        || text.contains("steel")
        || is_exec_tariff
        || brand == "FED"
    {
        push_sym("US30");
        push_sym("YM");
    }

    (shock_tier, syms, priority)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OrderFlowLevelKind {
    RestingBid,
    RestingOffer,
    StopCluster,
    NyCutOptionExpiry,
}

impl OrderFlowLevelKind {
    pub fn as_str(self) -> &'static str {
        match self {
            OrderFlowLevelKind::RestingBid => "RESTING_BID",
            OrderFlowLevelKind::RestingOffer => "RESTING_OFFER",
            OrderFlowLevelKind::StopCluster => "STOP_CLUSTER",
            OrderFlowLevelKind::NyCutOptionExpiry => "NY_CUT_OPTION_EXPIRY",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct InstitutionalOrderLevel {
    pub level_id: String,
    pub symbol: String,
    pub kind: OrderFlowLevelKind,
    pub price: f64,
    pub price_decimal: Decimal,
    pub size_text: Option<String>,
    pub note: String,
    pub source_id: String,
    pub source_url: String,
    pub headline_id: String,
    pub published_at_ms: i64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedSourceHealth {
    pub source_id: String,
    #[serde(default)]
    pub platform_brand: String,
    pub url: String,
    pub ok: bool,
    pub http_status: Option<u16>,
    pub items_parsed: usize,
    pub latency_ms: u64,
    #[serde(default)]
    pub cache_hit_304: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriveNewsBundle {
    pub forexfactory_items: Vec<RawCalendarItem>,
    pub myfxbook_items: Vec<RawCalendarItem>,
    pub headlines: Vec<LiveNewsHeadline>,
    pub orderflow_levels: Vec<InstitutionalOrderLevel>,
    pub source_health: Vec<FeedSourceHealth>,
    pub fetched_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedLiveSeries {
    pub canonical_symbol: String,
    pub upstream_ticker: String,
    pub exchange_timezone: Option<String>,
    pub timeframe: Timeframe,
    pub candles: Vec<Candle>,
    pub dropped_incomplete_bars: usize,
    pub dropped_null_or_invalid_bars: usize,
    pub rollover_jump_warning: bool,
    pub rollover_jump_indices: Vec<usize>,
    pub max_bar_to_bar_jump_pct: f64,
    pub evaluated_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveSymbolMtfBundle {
    pub symbol: String,
    pub upstream_ticker: String,
    pub m5_bars: Vec<Candle>,
    pub m15_bars: Vec<Candle>,
    pub m30_bars: Vec<Candle>,
    pub h1_bars: Vec<Candle>,
    pub h4_bars: Vec<Candle>,
    pub d1_bars: Vec<Candle>,
    pub rollover_jump_warning: bool,
    pub fetched_at_ms: i64,
}

pub type BoxFeedFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, FeedError>> + Send + 'a>>;

/// Object-safe (`dyn MarketFeedAdapter`) adapter trait enabling live HTTP execution in production
/// and deterministic offline mock injection in integration tests.
pub trait MarketFeedAdapter: Send + Sync {
    fn fetch_all_drive_news<'a>(
        &'a self,
        mode: DeploymentMode,
        egress_opt_in: Option<bool>,
    ) -> BoxFeedFuture<'a, DriveNewsBundle>;

    fn fetch_live_mtf_bars<'a>(
        &'a self,
        symbol: &'a str,
        mode: DeploymentMode,
        egress_opt_in: Option<bool>,
    ) -> BoxFeedFuture<'a, LiveSymbolMtfBundle>;
}

pub struct OrderFlowExtractor;

impl OrderFlowExtractor {
    pub fn extract(headlines: &[LiveNewsHeadline]) -> Vec<InstitutionalOrderLevel> {
        extract_institutional_orderflow_levels(headlines)
    }
}

pub struct PublicChartFeedAdapter;

impl PublicChartFeedAdapter {
    pub fn resolve_ticker(symbol: &str) -> Result<&'static str, FeedError> {
        resolve_yahoo_chart_ticker(symbol)
    }

    pub fn build_yahoo_chart_url(
        ticker: &str,
        interval: &str,
        range: &str,
    ) -> Result<url::Url, FeedError> {
        build_yahoo_v8_url(ticker, interval, range)
    }
}

/// Enforces SSRF-proof HTTPS host allowlisting, rejecting non-HTTPS schemes, IPv4/IPv6 literals,
/// loopback/private domains, non-allowlisted hosts, URL userinfo credentials, and non-443 ports.
pub fn validate_public_feed_url(url: &url::Url) -> Result<(), FeedError> {
    if !url.scheme().eq_ignore_ascii_case("https") {
        return Err(FeedError::DisallowedScheme(url.scheme().to_string()));
    }

    match url.host() {
        None => return Err(FeedError::DisallowedHost("<empty>".into())),
        Some(url::Host::Ipv4(ip)) => return Err(FeedError::DisallowedHost(ip.to_string())),
        Some(url::Host::Ipv6(ip)) => return Err(FeedError::DisallowedHost(ip.to_string())),
        Some(url::Host::Domain(domain)) => {
            if domain.parse::<IpAddr>().is_ok() {
                return Err(FeedError::DisallowedHost(domain.to_string()));
            }
            let allowed = ALLOWED_PUBLIC_FEED_HOSTS
                .iter()
                .any(|candidate| domain.eq_ignore_ascii_case(candidate));
            if !allowed {
                return Err(FeedError::DisallowedHost(domain.to_string()));
            }
        }
    }

    if !url.username().is_empty() || url.password().is_some() {
        return Err(FeedError::DisallowedAuthority(
            "URL userinfo credentials are forbidden".into(),
        ));
    }

    if url.port_or_known_default() != Some(443) {
        return Err(FeedError::DisallowedAuthority(format!(
            "non-443 HTTPS port {:?} is forbidden",
            url.port()
        )));
    }

    Ok(())
}

/// Pure deterministic redirect-hop validator invoked inside `reqwest::redirect::Policy::custom`.
pub fn check_redirect_hop(hop_count: usize, target: &url::Url) -> Result<(), FeedError> {
    validate_public_feed_url(target)?;
    if hop_count > MAX_REDIRECT_HOPS {
        return Err(FeedError::TooManyRedirects {
            hop: hop_count,
            max_hops: MAX_REDIRECT_HOPS,
        });
    }
    Ok(())
}

/// Enforces enterprise network egress policy BEFORE any socket or HTTP request is created.
pub fn enforce_egress_policy(
    mode: DeploymentMode,
    env_opt_in: Option<bool>,
) -> Result<(), FeedError> {
    match mode {
        DeploymentMode::OnPremAirGapped => Err(FeedError::AirgapBlocked),
        DeploymentMode::SaasPooled | DeploymentMode::SaasSilo => {
            if env_opt_in == Some(true) {
                Ok(())
            } else {
                Err(FeedError::EnterprisePolicyDisabled)
            }
        }
        DeploymentMode::DesktopLocal => {
            if env_opt_in == Some(false) {
                Err(FeedError::EnterprisePolicyDisabled)
            } else {
                Ok(())
            }
        }
    }
}

/// Decodes HTML character & named entities into plain UTF-8 characters.
fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') && !input.contains('\u{00a0}') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            let max_end = (i + 14).min(bytes.len());
            if let Some(rel_semi) = bytes[i + 1..max_end].iter().position(|&b| b == b';') {
                let ent = &input[i + 1..i + 1 + rel_semi];
                if let Some(decoded) = resolve_entity_token(ent) {
                    out.push_str(&decoded);
                    i += rel_semi + 2;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().unwrap_or(' ');
        if ch == '\u{00a0}' {
            out.push(' ');
        } else {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out
}

fn resolve_entity_token(ent: &str) -> Option<String> {
    if let Some(hex_code) = ent.strip_prefix("#x").or_else(|| ent.strip_prefix("#X")) {
        let cp = u32::from_str_radix(hex_code, 16).ok()?;
        let ch = char::from_u32(cp)?;
        return Some(if ch == '\u{00a0}' {
            " ".to_string()
        } else {
            ch.to_string()
        });
    }
    if let Some(dec_code) = ent.strip_prefix('#') {
        let cp = dec_code.parse::<u32>().ok()?;
        let ch = char::from_u32(cp)?;
        return Some(if ch == '\u{00a0}' {
            " ".to_string()
        } else {
            ch.to_string()
        });
    }
    match ent {
        "lt" | "LT" => Some("<".into()),
        "gt" | "GT" => Some(">".into()),
        "amp" | "AMP" => Some("&".into()),
        "quot" | "QUOT" => Some("\"".into()),
        "apos" | "APOS" => Some("'".into()),
        "nbsp" | "NBSP" => Some(" ".into()),
        "ndash" => Some("-".into()),
        "mdash" => Some("-".into()),
        "minus" => Some("-".into()),
        "euro" => Some("EUR ".into()),
        "pound" => Some("GBP ".into()),
        "yen" => Some("JPY ".into()),
        _ => None,
    }
}

/// Strips HTML tags while preserving block/list line breaks and `alt`/`title` fallbacks when needed.
fn html_to_plain_text(raw_html: &str, preserve_newlines: bool) -> String {
    let decoded_once = decode_html_entities(raw_html);
    let mut buf = String::with_capacity(decoded_once.len());
    let chars: Vec<char> = decoded_once.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] == '<' {
            let start = i + 1;
            let mut end = start;
            while end < chars.len() && chars[end] != '>' {
                end += 1;
            }
            if end < chars.len() {
                let tag_body: String = chars[start..end].iter().collect();
                let tag_lower = tag_body.trim().to_ascii_lowercase();
                if preserve_newlines
                    && (tag_lower.starts_with("br")
                        || tag_lower.starts_with("/p")
                        || tag_lower.starts_with("/div")
                        || tag_lower.starts_with("/li")
                        || tag_lower.starts_with("li")
                        || tag_lower.starts_with("/tr"))
                {
                    buf.push('\n');
                } else {
                    buf.push(' ');
                }
                i = end + 1;
                continue;
            }
        }
        buf.push(chars[i]);
        i += 1;
    }
    let decoded_twice = decode_html_entities(&buf);
    if preserve_newlines {
        decoded_twice
            .lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|line| !line.is_empty())
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        decoded_twice
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn strip_ascii_prefix_ignore_case<'a>(s: &'a str, ascii_prefix: &str) -> Option<&'a str> {
    if s.len() >= ascii_prefix.len()
        && s.as_bytes()[..ascii_prefix.len()].eq_ignore_ascii_case(ascii_prefix.as_bytes())
    {
        Some(&s[ascii_prefix.len()..])
    } else {
        None
    }
}

fn strip_ascii_suffix_ignore_case<'a>(s: &'a str, ascii_suffix: &str) -> Option<&'a str> {
    if s.len() >= ascii_suffix.len() {
        let split_at = s.len() - ascii_suffix.len();
        if s.as_bytes()[split_at..].eq_ignore_ascii_case(ascii_suffix.as_bytes()) {
            return Some(&s[..split_at]);
        }
    }
    None
}

/// Parses a macro numeric value and trailing unit (`%`, `K`, `M`, `B`, `T`, `bps`).
///
/// Empty or unreleased tokens (`""`, `"&nbsp;"`, `"-"`, `"N/A"`, `"Tentative"`) ALWAYS return
/// `(None, "")` and **never** `Some(0.0)`.
pub fn parse_macro_number_with_unit(raw: &str) -> (Option<f64>, String) {
    let decoded = html_to_plain_text(raw, false);
    let trimmed = decoded.trim();
    if trimmed.is_empty() {
        return (None, String::new());
    }
    let lower = trimmed.to_ascii_lowercase();
    if matches!(
        lower.as_str(),
        "-" | "--" | "—" | "–" | "n/a" | "na" | "null" | "none" | "tentative" | "tba" | "pending"
    ) {
        return (None, String::new());
    }

    let mut working = trimmed.to_string();
    let mut is_paren_neg = false;
    if let Some(inner) = working
        .strip_prefix('(')
        .and_then(|s| s.strip_suffix(')'))
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        is_paren_neg = true;
        working = inner.to_string();
    }

    // Strip currency symbols, thousands separators, spaces, and explicit leading '+'
    let mut cleaned = String::with_capacity(working.len());
    for ch in working.chars() {
        match ch {
            '$' | '€' | '£' | '¥' | ',' | ' ' | '\t' | '+' => {}
            '–' | '—' | '−' => cleaned.push('-'),
            other => cleaned.push(other),
        }
    }
    for prefix in ["USD", "EUR", "GBP", "JPY", "CAD", "AUD", "CHF", "NZD"] {
        if let Some(rest) =
            strip_ascii_prefix_ignore_case(&cleaned, prefix).filter(|r| !r.is_empty())
        {
            cleaned = rest.to_string();
            break;
        }
    }

    if cleaned.is_empty() || cleaned == "-" || cleaned == "." {
        return (None, String::new());
    }

    let (num_slice, canonical_unit) = if let Some(stripped) =
        strip_ascii_suffix_ignore_case(&cleaned, "bps").filter(|r| !r.is_empty())
    {
        (stripped, "bps")
    } else if let Some(stripped) =
        strip_ascii_suffix_ignore_case(&cleaned, "bp").filter(|r| !r.is_empty())
    {
        (stripped, "bps")
    } else if let Some(stripped) = cleaned.strip_suffix('%') {
        (stripped, "%")
    } else if let Some(stripped) = cleaned
        .strip_suffix('K')
        .or_else(|| cleaned.strip_suffix('k'))
    {
        (stripped, "K")
    } else if let Some(stripped) = cleaned
        .strip_suffix('M')
        .or_else(|| cleaned.strip_suffix('m'))
    {
        (stripped, "M")
    } else if let Some(stripped) = cleaned
        .strip_suffix('B')
        .or_else(|| cleaned.strip_suffix('b'))
    {
        (stripped, "B")
    } else if let Some(stripped) = cleaned
        .strip_suffix('T')
        .or_else(|| cleaned.strip_suffix('t'))
    {
        (stripped, "T")
    } else {
        (cleaned.as_str(), "")
    };

    match num_slice.trim().parse::<f64>() {
        Ok(mut val) if val.is_finite() => {
            if is_paren_neg && val > 0.0 {
                val = -val;
            }
            (Some(val), canonical_unit.to_string())
        }
        _ => (None, String::new()),
    }
}

fn magnitude_multiplier(unit: &str) -> Option<f64> {
    match unit {
        "" => Some(1.0),
        "K" => Some(1_000.0),
        "M" => Some(1_000_000.0),
        "B" => Some(1_000_000_000.0),
        "T" => Some(1_000_000_000_000.0),
        _ => None,
    }
}

/// Computes `Actual - Reference` on a consistent unit scale, normalizing cross-magnitude suffixes
/// (`K`/`M`/`B`/`T`) and returning `None` whenever `actual_val` or `reference_val` is `None` or
/// units are incompatible (`%` vs `K`).
pub fn compute_macro_surprise(
    actual_val: Option<f64>,
    actual_unit: &str,
    reference_val: Option<f64>,
    reference_unit: &str,
) -> Option<(f64, String)> {
    let act = actual_val?;
    let r = reference_val?;
    if !act.is_finite() || !r.is_finite() {
        return None;
    }
    if actual_unit == reference_unit {
        return Some((act - r, reference_unit.to_string()));
    }
    if actual_unit.is_empty() && matches!(reference_unit, "%" | "bps") {
        return Some((act - r, reference_unit.to_string()));
    }
    if reference_unit.is_empty() && matches!(actual_unit, "%" | "bps") {
        return Some((act - r, actual_unit.to_string()));
    }
    let act_mult = magnitude_multiplier(actual_unit)?;
    let ref_mult = magnitude_multiplier(reference_unit)?;
    let (target_unit, target_mult) = if !reference_unit.is_empty() {
        (reference_unit, ref_mult)
    } else {
        (actual_unit, act_mult)
    };
    let act_scaled = act * (act_mult / target_mult);
    let ref_scaled = r * (ref_mult / target_mult);
    let delta = act_scaled - ref_scaled;
    if delta.is_finite() {
        Some((delta, target_unit.to_string()))
    } else {
        None
    }
}

fn parse_feed_datetime_ms(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(trimmed) {
        return Some(dt.timestamp_millis());
    }
    if let Ok(dt) = DateTime::parse_from_rfc2822(trimmed) {
        return Some(dt.timestamp_millis());
    }
    // Normalize common non-numeric trailing timezone tokens in RSS feeds ("UTC", "GMT")
    let normalized = if let Some(prefix) = trimmed.strip_suffix(" UTC") {
        format!("{prefix} +0000")
    } else if let Some(prefix) = trimmed.strip_suffix(" GMT") {
        format!("{prefix} +0000")
    } else if let Some(prefix) = trimmed.strip_suffix(" EST") {
        format!("{prefix} -0500")
    } else if let Some(prefix) = trimmed.strip_suffix(" EDT") {
        format!("{prefix} -0400")
    } else {
        trimmed.to_string()
    };
    if let Ok(dt) = DateTime::parse_from_rfc2822(&normalized) {
        return Some(dt.timestamp_millis());
    }
    for fmt in [
        "%a, %d %b %Y %H:%M:%S %z",
        "%d %b %Y %H:%M:%S %z",
        "%Y-%m-%dT%H:%M:%S%z",
        "%Y-%m-%d %H:%M:%S%z",
    ] {
        if let Ok(dt) = DateTime::parse_from_str(&normalized, fmt) {
            return Some(dt.timestamp_millis());
        }
    }
    for naive_fmt in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%d %H:%M:%S"] {
        if let Ok(ndt) = NaiveDateTime::parse_from_str(trimmed, naive_fmt) {
            return Some(ndt.and_utc().timestamp_millis());
        }
    }
    if let Ok(nd) = chrono::NaiveDate::parse_from_str(trimmed, "%Y-%m-%d") {
        if let Some(ndt) = nd.and_hms_opt(0, 0, 0) {
            return Some(ndt.and_utc().timestamp_millis());
        }
    }
    None
}

fn slugify_token(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_sep = false;
    for ch in s.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            prev_sep = false;
        } else if !prev_sep && !out.is_empty() {
            out.push('-');
            prev_sep = true;
        }
    }
    out.trim_matches('-').to_string()
}

fn deterministic_short_hash(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for (idx, part) in parts.iter().enumerate() {
        if idx > 0 {
            hasher.update(b"|");
        }
        hasher.update(part.as_bytes());
    }
    let hex_full = hex::encode(hasher.finalize());
    hex_full.get(..20).unwrap_or(&hex_full).to_string()
}

#[derive(Debug, Deserialize)]
struct ForexFactoryRawRow {
    #[serde(default)]
    title: String,
    #[serde(default)]
    country: String,
    #[serde(default)]
    date: String,
    #[serde(default)]
    impact: String,
    #[serde(default, deserialize_with = "de_string_or_scalar")]
    forecast: String,
    #[serde(default, deserialize_with = "de_string_or_scalar")]
    previous: String,
    #[serde(default, deserialize_with = "de_string_or_scalar")]
    actual: String,
    #[serde(default)]
    url: Option<String>,
}

fn de_string_or_scalar<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match val {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(s)) => s,
        Some(serde_json::Value::Number(n)) => n.to_string(),
        Some(serde_json::Value::Bool(b)) => b.to_string(),
        Some(_) => String::new(),
    })
}

/// Parses ForexFactory weekly economic calendar JSON (`ff_calendar_thisweek.json`).
pub fn parse_forexfactory_calendar_json(
    body: &str,
    fetched_at_ms: i64,
) -> Result<Vec<RawCalendarItem>, FeedError> {
    let rows: Vec<ForexFactoryRawRow> =
        serde_json::from_str(body).map_err(|e| FeedError::Parse {
            source_id: "forexfactory_calendar".into(),
            reason: format!("invalid ForexFactory JSON array: {e}"),
        })?;

    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let title = html_to_plain_text(&row.title, false);
        if title.is_empty() {
            continue;
        }
        let release_time_ms = match parse_feed_datetime_ms(&row.date) {
            Some(ts) => ts,
            None => continue,
        };
        let country_clean = html_to_plain_text(&row.country, false).to_ascii_uppercase();
        let country = if country_clean.is_empty() {
            "ALL".to_string()
        } else {
            country_clean
        };
        let impact_raw = html_to_plain_text(&row.impact, false);
        let impact = CalendarImpact::parse_flexible(&impact_raw);

        let actual_clean = clean_raw_macro_cell(&row.actual);
        let forecast_clean = clean_raw_macro_cell(&row.forecast);
        let previous_clean = clean_raw_macro_cell(&row.previous);

        let (actual_value, actual_unit) = parse_macro_number_with_unit(&row.actual);
        let (forecast_value, forecast_unit) = parse_macro_number_with_unit(&row.forecast);
        let (previous_value, previous_unit) = parse_macro_number_with_unit(&row.previous);

        let unit = pick_primary_unit(&actual_unit, &forecast_unit, &previous_unit);
        let slug = slugify_token(&title);
        let ts_str = release_time_ms.to_string();
        let event_id = format!(
            "ff:{}:{}:{}",
            country.to_ascii_lowercase(),
            slug,
            deterministic_short_hash(&["ff", &country, &slug, &ts_str])
        );

        out.push(RawCalendarItem {
            source_id: "forexfactory".into(),
            event_id,
            title,
            country,
            release_time_ms,
            fetched_at_ms,
            impact,
            impact_raw,
            actual_raw: actual_clean,
            forecast_raw: forecast_clean,
            previous_raw: previous_clean,
            actual_value,
            forecast_value,
            previous_value,
            unit,
            actual_unit,
            forecast_unit,
            previous_unit,
            url: row.url.filter(|u| !u.trim().is_empty()),
        });
    }
    Ok(out)
}

fn clean_raw_macro_cell(raw: &str) -> String {
    let plain = html_to_plain_text(raw, false);
    let trimmed = plain.trim();
    if matches!(
        trimmed.to_ascii_lowercase().as_str(),
        "" | "-" | "--" | "—" | "–" | "n/a" | "na"
    ) {
        String::new()
    } else {
        trimmed.to_string()
    }
}

fn pick_primary_unit(actual_u: &str, forecast_u: &str, previous_u: &str) -> String {
    if !actual_u.is_empty() {
        actual_u.to_string()
    } else if !forecast_u.is_empty() {
        forecast_u.to_string()
    } else {
        previous_u.to_string()
    }
}

#[derive(Default)]
struct RawXmlFeedEntry {
    title: String,
    title_locked: bool,
    link: String,
    link_locked: bool,
    alt_link: String,
    guid: String,
    guid_locked: bool,
    pub_date: String,
    pub_date_locked: bool,
    updated_date: String,
    updated_date_locked: bool,
    description: String,
    description_locked: bool,
    content_encoded: String,
    content_locked: bool,
    category: String,
}

fn has_ignored_xml_prefix(e: &BytesStart<'_>) -> bool {
    let qname = e.name();
    let bytes = qname.as_ref();
    if let Some(colon_pos) = bytes.iter().position(|&b| b == b':') {
        let prefix = &bytes[..colon_pos];
        prefix.eq_ignore_ascii_case(b"media")
            || prefix.eq_ignore_ascii_case(b"itunes")
            || prefix.eq_ignore_ascii_case(b"slash")
    } else {
        false
    }
}

fn extract_attr_value(e: &BytesStart<'_>, target_local_name: &[u8]) -> Option<String> {
    for attr in e.attributes().flatten() {
        if attr
            .key
            .local_name()
            .as_ref()
            .eq_ignore_ascii_case(target_local_name)
        {
            let raw = String::from_utf8_lossy(attr.value.as_ref());
            let decoded = decode_html_entities(raw.trim());
            if !decoded.is_empty() {
                return Some(decoded);
            }
        }
    }
    None
}

/// Streaming RSS 2.0 / Atom 1.0 / RDF 1.0 XML entry extractor handling `quick-xml` 0.37
/// `Event::Text` (with XML/HTML entity decoding) and `Event::CData` blocks uniformly,
/// tracking `entry_depth == 1` so nested `<source><title>` and `media:*` tags never collide,
/// and preferring `<published>`/`<pubDate>`/`<dc:date>` over `<updated>` without concatenating dates.
fn parse_xml_feed_entries(
    xml: &str,
    source_id: &str,
) -> Result<Vec<RawXmlFeedEntry>, FeedError> {
    let trimmed = xml.trim();
    if trimmed.is_empty() {
        return Err(FeedError::Parse {
            source_id: source_id.into(),
            reason: "empty XML payload".into(),
        });
    }

    let mut reader = Reader::from_str(trimmed);
    reader.config_mut().trim_text(false);

    let mut saw_feed_root = false;
    let mut in_entry = false;
    let mut entry_depth: usize = 0;
    let mut current_field: Option<&'static str> = None;
    let mut current_entry = RawXmlFeedEntry::default();
    let mut entries = Vec::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(e)) => {
                let local = e.local_name();
                let local_bytes = local.as_ref();
                if !saw_feed_root
                    && (local_bytes.eq_ignore_ascii_case(b"rss")
                        || local_bytes.eq_ignore_ascii_case(b"feed")
                        || local_bytes.eq_ignore_ascii_case(b"RDF"))
                {
                    saw_feed_root = true;
                }

                if !in_entry
                    && (local_bytes.eq_ignore_ascii_case(b"item")
                        || local_bytes.eq_ignore_ascii_case(b"entry"))
                {
                    in_entry = true;
                    entry_depth = 0;
                    current_entry = RawXmlFeedEntry::default();
                    if let Some(about) = extract_attr_value(&e, b"about") {
                        if !about.is_empty() {
                            current_entry.guid = about;
                            current_entry.guid_locked = true;
                        }
                    }
                    current_field = None;
                } else if in_entry {
                    entry_depth += 1;
                    if entry_depth == 1 && !has_ignored_xml_prefix(&e) {
                        if local_bytes.eq_ignore_ascii_case(b"title")
                            && !current_entry.title_locked
                        {
                            current_field = Some("title");
                        } else if local_bytes.eq_ignore_ascii_case(b"link") {
                            if let Some(href) = extract_attr_value(&e, b"href") {
                                let rel = extract_attr_value(&e, b"rel").unwrap_or_default();
                                if rel.is_empty() || rel.eq_ignore_ascii_case("alternate") {
                                    current_entry.link = href;
                                    current_entry.link_locked = true;
                                } else if current_entry.alt_link.is_empty() {
                                    current_entry.alt_link = href;
                                }
                            } else if !current_entry.link_locked {
                                current_field = Some("link");
                            }
                        } else if (local_bytes.eq_ignore_ascii_case(b"id")
                            || local_bytes.eq_ignore_ascii_case(b"guid"))
                            && !current_entry.guid_locked
                        {
                            current_field = Some("guid");
                        } else if (local_bytes.eq_ignore_ascii_case(b"pubDate")
                            || local_bytes.eq_ignore_ascii_case(b"date")
                            || local_bytes.eq_ignore_ascii_case(b"published"))
                            && !current_entry.pub_date_locked
                        {
                            current_field = Some("pub_date");
                        } else if local_bytes.eq_ignore_ascii_case(b"updated")
                            && !current_entry.updated_date_locked
                        {
                            current_field = Some("updated_date");
                        } else if (local_bytes.eq_ignore_ascii_case(b"description")
                            || local_bytes.eq_ignore_ascii_case(b"summary"))
                            && !current_entry.description_locked
                        {
                            current_field = Some("description");
                        } else if (local_bytes.eq_ignore_ascii_case(b"encoded")
                            || local_bytes.eq_ignore_ascii_case(b"content"))
                            && !current_entry.content_locked
                        {
                            current_field = Some("content");
                        } else if local_bytes.eq_ignore_ascii_case(b"category") {
                            if let Some(term) = extract_attr_value(&e, b"term") {
                                if current_entry.category.is_empty() {
                                    current_entry.category = term;
                                }
                            }
                            current_field = Some("category");
                        } else {
                            current_field = None;
                        }
                    } else if entry_depth > 1 {
                        // Ignore nested elements (such as <source><title> or inline HTML inside unescaped content) unless collecting rich content
                        if !matches!(current_field, Some("description") | Some("content")) {
                            current_field = None;
                        }
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                let local = e.local_name();
                let local_bytes = local.as_ref();
                if in_entry
                    && entry_depth == 0
                    && !has_ignored_xml_prefix(&e)
                    && local_bytes.eq_ignore_ascii_case(b"link")
                {
                    if let Some(href) = extract_attr_value(&e, b"href") {
                        let rel = extract_attr_value(&e, b"rel").unwrap_or_default();
                        if rel.is_empty()
                            || rel.eq_ignore_ascii_case("alternate")
                            || current_entry.link.is_empty()
                        {
                            current_entry.link = href;
                            current_entry.link_locked = true;
                        } else if current_entry.alt_link.is_empty() {
                            current_entry.alt_link = href;
                        }
                    }
                } else if in_entry
                    && entry_depth == 0
                    && !has_ignored_xml_prefix(&e)
                    && local_bytes.eq_ignore_ascii_case(b"category")
                {
                    if let Some(term) = extract_attr_value(&e, b"term") {
                        if current_entry.category.is_empty() {
                            current_entry.category = term;
                        }
                    }
                }
            }
            Ok(Event::Text(t)) => {
                if in_entry && entry_depth >= 1 {
                    if let Some(field) = current_field {
                        let raw = String::from_utf8_lossy(t.as_ref());
                        let decoded = decode_html_entities(&raw);
                        append_entry_field(&mut current_entry, field, &decoded);
                    }
                }
            }
            Ok(Event::CData(c)) => {
                if in_entry && entry_depth >= 1 {
                    if let Some(field) = current_field {
                        let s = String::from_utf8_lossy(c.as_ref());
                        append_entry_field(&mut current_entry, field, &s);
                    }
                }
            }
            Ok(Event::End(e)) => {
                let local = e.local_name();
                let local_bytes = local.as_ref();
                if in_entry
                    && entry_depth == 0
                    && (local_bytes.eq_ignore_ascii_case(b"item")
                        || local_bytes.eq_ignore_ascii_case(b"entry"))
                {
                    if current_entry.pub_date.trim().is_empty()
                        && !current_entry.updated_date.trim().is_empty()
                    {
                        current_entry.pub_date = current_entry.updated_date.trim().to_string();
                    }
                    if current_entry.link.trim().is_empty() {
                        if !current_entry.alt_link.trim().is_empty() {
                            current_entry.link = current_entry.alt_link.trim().to_string();
                        } else if current_entry.guid.trim().starts_with("http") {
                            current_entry.link = current_entry.guid.trim().to_string();
                        }
                    }
                    entries.push(std::mem::take(&mut current_entry));
                    in_entry = false;
                    current_field = None;
                } else if in_entry {
                    if entry_depth == 1 {
                        if !current_entry.title.trim().is_empty() {
                            current_entry.title_locked = true;
                        }
                        if !current_entry.link.trim().is_empty() {
                            current_entry.link_locked = true;
                        }
                        if !current_entry.guid.trim().is_empty() {
                            current_entry.guid_locked = true;
                        }
                        if !current_entry.pub_date.trim().is_empty() {
                            current_entry.pub_date_locked = true;
                        }
                        if !current_entry.updated_date.trim().is_empty() {
                            current_entry.updated_date_locked = true;
                        }
                        if !current_entry.description.trim().is_empty() {
                            current_entry.description_locked = true;
                        }
                        if !current_entry.content_encoded.trim().is_empty() {
                            current_entry.content_locked = true;
                        }
                        current_field = None;
                    }
                    entry_depth = entry_depth.saturating_sub(1);
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(FeedError::Parse {
                    source_id: source_id.into(),
                    reason: format!("XML parse failure: {e}"),
                });
            }
            _ => {}
        }
    }

    if !saw_feed_root {
        return Err(FeedError::Parse {
            source_id: source_id.into(),
            reason: "XML document missing <rss>, <feed>, or <rdf:RDF> root element".into(),
        });
    }

    Ok(entries)
}

fn append_entry_field(entry: &mut RawXmlFeedEntry, field: &str, text: &str) {
    match field {
        "title" if !entry.title_locked => entry.title.push_str(text),
        "link" if !entry.link_locked => entry.link.push_str(text),
        "guid" if !entry.guid_locked => entry.guid.push_str(text),
        "pub_date" if !entry.pub_date_locked => entry.pub_date.push_str(text),
        "updated_date" if !entry.updated_date_locked => entry.updated_date.push_str(text),
        "description" if !entry.description_locked => entry.description.push_str(text),
        "content" if !entry.content_locked => entry.content_encoded.push_str(text),
        "category" if entry.category.is_empty() => {
            entry.category.push_str(text);
        }
        _ => {}
    }
}

const KNOWN_CURRENCY_CODES: &[&str] = &[
    "USD", "EUR", "GBP", "JPY", "CAD", "AUD", "NZD", "CHF", "CNY", "CNH", "HKD", "SGD", "SEK",
    "NOK", "MXN", "ZAR", "BRL", "INR", "KRW",
];

fn extract_myfxbook_title_and_country(
    raw_title: &str,
    raw_category: &str,
    raw_link: &str,
) -> (String, String) {
    let mut title = html_to_plain_text(raw_title, false);
    let mut detected_ccy: Option<String> = None;

    // 1. Trailing "(USD)" or "[USD]" in title -> extract currency and clean title for FF deduplication
    if title.ends_with(')') || title.ends_with(']') {
        let open_ch = if title.ends_with(')') { '(' } else { '[' };
        if let Some(open_idx) = title.rfind(open_ch) {
            let candidate = title[open_idx + 1..title.len() - 1]
                .trim()
                .to_ascii_uppercase();
            if KNOWN_CURRENCY_CODES.contains(&candidate.as_str()) {
                detected_ccy = Some(candidate);
                title = title[..open_idx].trim().to_string();
            }
        }
    }

    // 2. Leading "[USD] " or "USD - " or "USD: " (strictly UTF-8 boundary safe via ASCII byte prefix matching)
    if detected_ccy.is_none() {
        for &ccy in KNOWN_CURRENCY_CODES {
            for prefix in [format!("[{ccy}]"), format!("{ccy} -"), format!("{ccy}:")] {
                if let Some(rest) =
                    strip_ascii_prefix_ignore_case(&title, &prefix).map(str::trim).filter(|r| !r.is_empty())
                {
                    detected_ccy = Some(ccy.to_string());
                    title = rest.to_string();
                    break;
                }
            }
            if detected_ccy.is_some() {
                break;
            }
        }
    }

    // 3. Explicit <category> tag
    if detected_ccy.is_none() {
        let cat_up = html_to_plain_text(raw_category, false).to_ascii_uppercase();
        if KNOWN_CURRENCY_CODES.contains(&cat_up.as_str()) {
            detected_ccy = Some(cat_up);
        }
    }

    // 4. Country slug in Myfxbook calendar URL
    if detected_ccy.is_none() {
        let link_lower = raw_link.to_ascii_lowercase();
        let slug_map: &[(&str, &str)] = &[
            ("/united-states/", "USD"),
            ("/euro-area/", "EUR"),
            ("/eurozone/", "EUR"),
            ("/european-union/", "EUR"),
            ("/germany/", "EUR"),
            ("/france/", "EUR"),
            ("/italy/", "EUR"),
            ("/spain/", "EUR"),
            ("/united-kingdom/", "GBP"),
            ("/japan/", "JPY"),
            ("/canada/", "CAD"),
            ("/australia/", "AUD"),
            ("/new-zealand/", "NZD"),
            ("/switzerland/", "CHF"),
            ("/china/", "CNY"),
        ];
        for &(needle, ccy) in slug_map {
            if link_lower.contains(needle) {
                detected_ccy = Some(ccy.to_string());
                break;
            }
        }
    }

    (title, detected_ccy.unwrap_or_else(|| "ALL".to_string()))
}

struct MyfxbookTableFields {
    impact_raw: String,
    previous_raw: String,
    consensus_raw: String,
    actual_raw: String,
}

struct HtmlTablePatterns {
    tr_re: Regex,
    td_re: Regex,
    alt_re: Regex,
}

fn html_table_patterns() -> Option<&'static HtmlTablePatterns> {
    static PATS: OnceLock<Option<HtmlTablePatterns>> = OnceLock::new();
    PATS.get_or_init(|| {
        Some(HtmlTablePatterns {
            tr_re: Regex::new(r"(?is)<tr\b[^>]*>(.*?)</tr>").ok()?,
            td_re: Regex::new(r"(?is)<t[dh]\b[^>]*>(.*?)</t[dh]>").ok()?,
            alt_re: Regex::new(r#"(?i)\b(?:alt|title)\s*=\s*["']([^"']+)["']"#).ok()?,
        })
    })
    .as_ref()
}

fn extract_myfxbook_table_fields(raw_desc: &str) -> MyfxbookTableFields {
    let html = decode_html_entities(raw_desc);
    let mut rows: Vec<Vec<String>> = Vec::new();

    if let Some(pats) = html_table_patterns() {
        for tr_cap in pats.tr_re.captures_iter(&html) {
            let row_html = tr_cap.get(1).map(|m| m.as_str()).unwrap_or("");
            let mut cells = Vec::new();
            for td_cap in pats.td_re.captures_iter(row_html) {
                let cell_html = td_cap.get(1).map(|m| m.as_str()).unwrap_or("");
                let mut cell_text = html_to_plain_text(cell_html, false);
                if cell_text.is_empty() {
                    if let Some(alt_cap) = pats.alt_re.captures(cell_html) {
                        if let Some(alt_val) = alt_cap.get(1) {
                            cell_text = html_to_plain_text(alt_val.as_str(), false);
                        }
                    }
                }
                cells.push(cell_text);
            }
            if !cells.is_empty() {
                rows.push(cells);
            }
        }
    }

    if rows.len() >= 2 {
        let headers: Vec<String> = rows[0].iter().map(|h| h.to_ascii_lowercase()).collect();
        let values = &rows[1];
        let mut impact_idx = None;
        let mut prev_idx = None;
        let mut cons_idx = None;
        let mut act_idx = None;
        for (idx, h) in headers.iter().enumerate() {
            if h.contains("impact") || h.contains("importance") {
                impact_idx = Some(idx);
            } else if h.contains("previous") || h == "prev" {
                prev_idx = Some(idx);
            } else if h.contains("consensus") || h.contains("forecast") || h.contains("expected") {
                cons_idx = Some(idx);
            } else if h.contains("actual") {
                act_idx = Some(idx);
            }
        }

        if impact_idx.is_some() || prev_idx.is_some() || cons_idx.is_some() || act_idx.is_some() {
            let get_cell = |opt: Option<usize>| -> String {
                opt.and_then(|i| values.get(i)).cloned().unwrap_or_default()
            };
            return MyfxbookTableFields {
                impact_raw: get_cell(impact_idx),
                previous_raw: get_cell(prev_idx),
                consensus_raw: get_cell(cons_idx),
                actual_raw: get_cell(act_idx),
            };
        }

        if values.len() >= 5 {
            return MyfxbookTableFields {
                impact_raw: values[1].clone(),
                previous_raw: values[2].clone(),
                consensus_raw: values[3].clone(),
                actual_raw: values[4].clone(),
            };
        } else if values.len() == 4 {
            return MyfxbookTableFields {
                impact_raw: values[0].clone(),
                previous_raw: values[1].clone(),
                consensus_raw: values[2].clone(),
                actual_raw: values[3].clone(),
            };
        }
    }

    // Fallback plain key:value extraction if feed emits non-table summary
    let plain = html_to_plain_text(&html, true);
    let mut fields = MyfxbookTableFields {
        impact_raw: String::new(),
        previous_raw: String::new(),
        consensus_raw: String::new(),
        actual_raw: String::new(),
    };
    for line in plain.lines() {
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let vt = v.trim().to_string();
            if kl.contains("impact") {
                fields.impact_raw = vt;
            } else if kl.contains("previous") {
                fields.previous_raw = vt;
            } else if kl.contains("consensus") || kl.contains("forecast") {
                fields.consensus_raw = vt;
            } else if kl.contains("actual") {
                fields.actual_raw = vt;
            }
        }
    }
    fields
}

/// Parses Myfxbook Economic Calendar RSS 2.0 (`forex-economic-calendar-events`),
/// handling both `<![CDATA[<table>...</table>]]>` and HTML-entity-escaped `&lt;td&gt;` tables.
pub fn parse_myfxbook_calendar_rss(
    xml: &str,
    fetched_at_ms: i64,
) -> Result<Vec<RawCalendarItem>, FeedError> {
    let entries = parse_xml_feed_entries(xml, "myfxbook_calendar")?;
    let mut out = Vec::with_capacity(entries.len());

    for entry in entries {
        let link_clean = entry.link.trim().to_string();
        let (title, country) =
            extract_myfxbook_title_and_country(&entry.title, &entry.category, &link_clean);
        if title.is_empty() {
            continue;
        }
        let release_time_ms = parse_feed_datetime_ms(&entry.pub_date).unwrap_or(fetched_at_ms);
        let desc_source = if !entry.description.trim().is_empty() {
            &entry.description
        } else {
            &entry.content_encoded
        };
        let table = extract_myfxbook_table_fields(desc_source);
        let impact = CalendarImpact::parse_flexible(&table.impact_raw);

        let actual_clean = clean_raw_macro_cell(&table.actual_raw);
        let forecast_clean = clean_raw_macro_cell(&table.consensus_raw);
        let previous_clean = clean_raw_macro_cell(&table.previous_raw);

        let (actual_value, actual_unit) = parse_macro_number_with_unit(&table.actual_raw);
        let (forecast_value, forecast_unit) = parse_macro_number_with_unit(&table.consensus_raw);
        let (previous_value, previous_unit) = parse_macro_number_with_unit(&table.previous_raw);
        let unit = pick_primary_unit(&actual_unit, &forecast_unit, &previous_unit);

        let slug = slugify_token(&title);
        let ts_str = release_time_ms.to_string();
        let event_id = format!(
            "mfx:{}:{}:{}",
            country.to_ascii_lowercase(),
            slug,
            deterministic_short_hash(&["mfx", &country, &slug, &ts_str])
        );

        out.push(RawCalendarItem {
            source_id: "myfxbook".into(),
            event_id,
            title,
            country,
            release_time_ms,
            fetched_at_ms,
            impact,
            impact_raw: table.impact_raw,
            actual_raw: actual_clean,
            forecast_raw: forecast_clean,
            previous_raw: previous_clean,
            actual_value,
            forecast_value,
            previous_value,
            unit,
            actual_unit,
            forecast_unit,
            previous_unit,
            url: if link_clean.is_empty() {
                None
            } else {
                Some(link_clean)
            },
        });
    }

    Ok(out)
}

fn strip_feed_nav_boilerplate(raw: &str) -> String {
    let mut s = raw.trim();
    if let Some(idx) = s.find("Search Select Category") {
        s = s[..idx].trim();
    }
    if let Some(idx) = s.find("All News Briefings & Statements") {
        s = s[..idx].trim();
    }
    s.to_string()
}

#[allow(clippy::too_many_arguments)]
fn build_enriched_headline(
    headline_id: String,
    source_id: &str,
    category: &str,
    title: String,
    summary: String,
    link: String,
    published_at_ms: i64,
    fetched_at_ms: i64,
) -> LiveNewsHeadline {
    let clean_summary = strip_feed_nav_boilerplate(&summary);
    let platform_brand = platform_brand_for_source(source_id).to_string();
    let (shock_tier, affected_symbols, fast_edge_priority) =
        classify_headline_fast_edge(source_id, category, &title, &clean_summary);
    LiveNewsHeadline {
        headline_id,
        source_id: source_id.to_string(),
        category: category.to_string(),
        title,
        summary: clean_summary,
        link,
        published_at_ms,
        fetched_at_ms,
        platform_brand,
        shock_tier,
        affected_symbols,
        fast_edge_priority,
    }
}

/// Parses RSS 2.0 (`<item>`), RDF 1.0 (`<rdf:RDF><item><dc:date>`), and Atom 1.0 (`<feed><entry>`)
/// news, White House Presidential, and central-bank feeds into canonical `LiveNewsHeadline` rows.
pub fn parse_rss_headlines(
    xml: &str,
    source_id: &str,
    category: &str,
    fetched_at_ms: i64,
) -> Result<Vec<LiveNewsHeadline>, FeedError> {
    let entries = parse_xml_feed_entries(xml, source_id)?;
    let mut out = Vec::with_capacity(entries.len());

    for entry in entries {
        let title = html_to_plain_text(&entry.title, false);
        if title.is_empty() {
            continue;
        }
        let link = entry.link.trim().to_string();
        let published_at_ms = parse_feed_datetime_ms(&entry.pub_date).unwrap_or(fetched_at_ms);
        let raw_body = if !entry.content_encoded.trim().is_empty()
            && entry.content_encoded.len() > entry.description.len()
        {
            &entry.content_encoded
        } else {
            &entry.description
        };
        let mut summary = html_to_plain_text(raw_body, true);
        if summary.chars().count() > 4000 {
            summary = summary.chars().take(4000).collect();
        }
        let id_anchor = if !entry.guid.trim().is_empty() {
            entry.guid.trim()
        } else if !link.is_empty() {
            link.as_str()
        } else {
            title.as_str()
        };
        let ts_str = published_at_ms.to_string();
        let headline_id = format!(
            "hl:{}:{}",
            source_id,
            deterministic_short_hash(&[source_id, id_anchor, &title, &ts_str])
        );

        out.push(build_enriched_headline(
            headline_id,
            source_id,
            category,
            title,
            summary,
            link,
            published_at_ms,
            fetched_at_ms,
        ));
    }

    Ok(out)
}

#[derive(Debug, Deserialize)]
struct FederalRegisterEnvelope {
    #[serde(default)]
    results: Vec<FederalRegisterDoc>,
}

#[derive(Debug, Deserialize)]
struct FederalRegisterDoc {
    #[serde(default)]
    title: String,
    #[serde(default, rename = "type")]
    doc_type: String,
    #[serde(default, rename = "abstract")]
    abstract_text: Option<String>,
    #[serde(default)]
    document_number: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    public_inspection_pdf_url: Option<String>,
    #[serde(default)]
    publication_date: String,
}

/// Parses the official US Federal Register JSON API (`conditions[type][]=PRESDOCU`) for Presidential
/// Executive Orders, Proclamations, Tariff Schedules, and Determinations (`HTTP 200`, zero auth required).
pub fn parse_federal_register_presidential_json(
    body: &str,
    fetched_at_ms: i64,
) -> Result<Vec<LiveNewsHeadline>, FeedError> {
    let env: FederalRegisterEnvelope =
        serde_json::from_str(body).map_err(|e| FeedError::Parse {
            source_id: "federal_register_presidential".into(),
            reason: format!("invalid Federal Register JSON: {e}"),
        })?;
    let mut out = Vec::with_capacity(env.results.len());
    for doc in env.results {
        let title = doc.title.trim().to_string();
        if title.is_empty() {
            continue;
        }
        // Extract exact Unix epoch seconds from `public_inspection_pdf_url` query (`?...1797437708`) when available,
        // otherwise parse `publication_date` (`YYYY-MM-DD`).
        let inspection_ms = doc
            .public_inspection_pdf_url
            .as_deref()
            .and_then(|u| u.rsplit_once('?').map(|(_, q)| q))
            .and_then(|q| q.parse::<i64>().ok())
            .filter(|&secs| secs > 1_000_000_000)
            .map(|secs| secs.saturating_mul(1000));
        let date_ms = chrono::NaiveDate::parse_from_str(doc.publication_date.trim(), "%Y-%m-%d")
            .ok()
            .and_then(|d| d.and_hms_opt(13, 30, 0))
            .map(|dt| dt.and_utc().timestamp_millis());
        let published_at_ms = inspection_ms.or(date_ms).unwrap_or(fetched_at_ms);

        let summary = doc
            .abstract_text
            .unwrap_or_else(|| format!("{} ({})", doc.doc_type, doc.document_number))
            .trim()
            .to_string();
        let link = doc.html_url.trim().to_string();
        let anchor = if !doc.document_number.trim().is_empty() {
            doc.document_number.trim()
        } else {
            title.as_str()
        };
        let ts_str = published_at_ms.to_string();
        let headline_id = format!(
            "hl:federal_register_presidential:{}",
            deterministic_short_hash(&["federal_register_presidential", anchor, &ts_str])
        );
        out.push(build_enriched_headline(
            headline_id,
            "federal_register_presidential",
            "PRESIDENTIAL",
            title,
            summary,
            link,
            published_at_ms,
            fetched_at_ms,
        ));
    }
    Ok(out)
}

#[derive(Debug, Deserialize)]
struct OfficialXV2Envelope {
    #[serde(default)]
    data: Vec<OfficialXV2Tweet>,
}

#[derive(Debug, Deserialize)]
struct OfficialXV2Tweet {
    #[serde(default)]
    id: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    created_at: Option<String>,
}

/// Parses Official X API v2 (`https://api.x.com/2/...`) JSON responses for Presidential / Central Bank
/// accounts (`@POTUS`, `@WhiteHouse`, `@realDonaldTrump`, `@federalreserve`) when authenticated with an
/// official `X_BEARER_TOKEN` (strictly sanctioned API only; zero web scraping or auth-wall bypass).
pub fn parse_official_x_v2_tweets_json(
    body: &str,
    default_handle: &str,
    fetched_at_ms: i64,
) -> Result<Vec<LiveNewsHeadline>, FeedError> {
    let env: OfficialXV2Envelope = serde_json::from_str(body).map_err(|e| FeedError::Parse {
        source_id: "x_official_presidential".into(),
        reason: format!("invalid Official X API v2 JSON: {e}"),
    })?;
    let mut out = Vec::with_capacity(env.data.len());
    for tw in env.data {
        let clean_text = html_to_plain_text(&tw.text, false);
        if clean_text.is_empty() {
            continue;
        }
        let published_at_ms = tw
            .created_at
            .as_deref()
            .and_then(parse_feed_datetime_ms)
            .unwrap_or(fetched_at_ms);
        let title_chars: String = clean_text.chars().take(140).collect();
        let title = format!("@{default_handle}: {title_chars}");
        let link = if tw.id.trim().is_empty() {
            String::new()
        } else {
            format!("https://x.com/{default_handle}/status/{}", tw.id.trim())
        };
        let ts_str = published_at_ms.to_string();
        let headline_id = format!(
            "hl:x_official:{}",
            deterministic_short_hash(&["x_official", tw.id.trim(), &clean_text, &ts_str])
        );
        out.push(build_enriched_headline(
            headline_id,
            "x_official_presidential",
            "PRESIDENTIAL_X",
            title,
            clean_text,
            link,
            published_at_ms,
            fetched_at_ms,
        ));
    }
    Ok(out)
}

struct OrderFlowPatterns {
    symbol_re: Regex,
    keyword_re: Regex,
    paren_size_re: Regex,
    inline_size_re: Regex,
    price_re: Regex,
    non_price_mask_re: Regex,
}

fn orderflow_patterns() -> Option<&'static OrderFlowPatterns> {
    static PATS: OnceLock<Option<OrderFlowPatterns>> = OnceLock::new();
    PATS.get_or_init(|| {
        // Order longest / multi-word symbol phrases before short tickers; keep strict NQ != NAS100 and GC != XAUUSD.
        let symbol_re = Regex::new(
            r"(?i)\b(EUR\s*/\s*USD|EURUSD|GBP\s*/\s*USD|GBPUSD|USD\s*/\s*JPY|USDJPY|XAU\s*/\s*USD|XAUUSD|spot\s+gold|gold\s+futures|GC|XAG\s*/\s*USD|XAGUSD|spot\s+silver|silver\s+futures|NAS100|NASDAQ[\s-]*100|NASDAQ|NDX|NQ|US30|DOW\s+JONES|DOW\s+30|DOW|YM)\b",
        )
        .ok()?;
        let keyword_re = Regex::new(
            r"(?i)\b(ny\s+cut|10\s*am\s+(?:ny\s+)?cut|10:00\s*(?:et\s+)?cut|option\s+expir(?:y|ies)|expiries|stop[\s-]*loss(?:es)?|stop\s+clusters?|buy\s+stops?|sell\s+stops?|stops|resting\s+bids?|sovereign\s+bids?|kampo\s+bids?|buy\s+orders?|bids?|demand|resting\s+offers?|kampo\s+offers?|touted\s+offers?|sell\s+orders?|offers?|supply)\b",
        )
        .ok()?;
        let paren_size_re = Regex::new(
            r"(?i)\(\s*((?:(?:EUR|USD|GBP|JPY|AUD|CAD|CHF|NZD)\s*|\$|€|£|¥)?\d{1,3}(?:,\d{3})*(?:[.,]\d+)?\s*(?:bn|bln|billion|m|mln|mm|million|k|yard|yards)|(?:(?:EUR|USD|GBP|JPY|AUD|CAD|CHF|NZD)\s*|\$|€|£|¥)?\d+(?:[.,]\d+)?\s*(?:bn|bln|billion|m|mln|mm|million|k|yard|yards))\s*\)",
        )
        .ok()?;
        let inline_size_re = Regex::new(
            r"(?i)(?:^|[\s(])((?:(?:EUR|USD|GBP|JPY|AUD|CAD|CHF|NZD)\s+|\$|€|£|¥)\d+(?:,\d{3})*(?:[.,]\d+)?\s*(?:bn|bln|billion|m|mln|mm|million|k)|\d+(?:,\d{3})*(?:[.,]\d+)?\s*(?:bn|bln|billion|mln|million|yards?))\b",
        )
        .ok()?;
        let non_price_mask_re = Regex::new(
            r"(?i)(?:\(\s*(?:(?:EUR|USD|GBP|JPY|AUD|CAD|CHF|NZD)\s*|\$|€|£|¥)?\d+(?:,\d{3})*(?:[.,]\d+)?\s*(?:bn|bln|billion|m|mln|mm|million|k|yard|yards)\s*\)|(?:(?:EUR|USD|GBP|JPY|AUD|CAD|CHF|NZD)\s*|\$|€|£|¥)?\d+(?:,\d{3})*(?:[.,]\d+)?\s*(?:bn|bln|billion|m|mln|mm|million|k|%|bps|pips?|pts?)\b|\b\d{1,2}:\d{2}\b|\b\d{1,2}\s*(?:am|pm)\b)",
        )
        .ok()?;
        let price_re = Regex::new(r"\b(\d{1,6}(?:,\d{3})*(?:\.\d{1,6})?)\b").ok()?;
        Some(OrderFlowPatterns {
            symbol_re,
            keyword_re,
            paren_size_re,
            inline_size_re,
            price_re,
            non_price_mask_re,
        })
    })
    .as_ref()
}

fn map_canonical_orderflow_symbol(matched_token: &str) -> Option<&'static str> {
    let collapsed = matched_token
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_uppercase();
    let stripped_slash = collapsed.replace(['/', ' ', '-'], "");
    match stripped_slash.as_str() {
        "EURUSD" => Some("EURUSD"),
        "GBPUSD" => Some("GBPUSD"),
        "USDJPY" => Some("USDJPY"),
        "XAUUSD" | "SPOTGOLD" => Some("XAUUSD"),
        "GC" | "GOLDFUTURES" => Some("GC"),
        "XAGUSD" | "SPOTSILVER" => Some("XAGUSD"),
        "SILVERFUTURES" => Some("SI"),
        "NQ" => Some("NQ"),
        "NAS100" | "NASDAQ100" | "NASDAQ" | "NDX" => Some("NAS100"),
        "YM" => Some("YM"),
        "US30" | "DOW" | "DOW30" | "DOWJONES" => Some("US30"),
        _ => None,
    }
}

fn classify_orderflow_keyword(matched_kw: &str) -> OrderFlowLevelKind {
    let lower = matched_kw.to_ascii_lowercase();
    if lower.contains("cut") || lower.contains("expir") {
        OrderFlowLevelKind::NyCutOptionExpiry
    } else if lower.contains("stop") {
        OrderFlowLevelKind::StopCluster
    } else if lower.contains("offer") || lower.contains("sell") || lower.contains("supply") {
        OrderFlowLevelKind::RestingOffer
    } else {
        OrderFlowLevelKind::RestingBid
    }
}

fn is_plausible_price_for_symbol(symbol: &str, price: f64) -> bool {
    if !price.is_finite() || price <= 0.0 {
        return false;
    }
    match symbol {
        "EURUSD" => (0.50..=2.50).contains(&price),
        "GBPUSD" => (0.50..=3.00).contains(&price),
        "USDJPY" => (50.0..=300.0).contains(&price),
        "XAUUSD" | "GC" => (500.0..=15_000.0).contains(&price),
        "XAGUSD" | "SI" => (5.0..=500.0).contains(&price),
        "NQ" | "NAS100" => (2_000.0..=100_000.0).contains(&price),
        "YM" | "US30" => (5_000.0..=200_000.0).contains(&price),
        _ => false,
    }
}

fn extract_size_from_slice(pats: &OrderFlowPatterns, slice: &str) -> Option<String> {
    pats.paren_size_re
        .captures(slice)
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().trim().to_string())
        .or_else(|| {
            pats.inline_size_re
                .captures(slice)
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().trim().to_string())
        })
}

/// Extracts all plausible price levels (including thousands-comma prices like `2,635.50` and `21,450.00`,
/// as well as comma/slash/`and`-separated price lists like `1.0480 (EUR 500m), 1.0450 and 1.0420/1.0400`)
/// directly from `subspan` without splitting on raw `','`.
fn extract_all_prices_and_sizes_from_subspan(
    pats: &OrderFlowPatterns,
    symbol: &str,
    subspan: &str,
) -> Vec<(f64, Option<String>)> {
    // Mask non-price tokens (sizes, percentages, clock times) with length-preserving ASCII spaces
    // so byte indices in `masked_str` correspond 1:1 to `subspan`.
    let mut masked_bytes = subspan.as_bytes().to_vec();
    for m in pats.non_price_mask_re.find_iter(subspan) {
        for b in &mut masked_bytes[m.start()..m.end()] {
            *b = b' ';
        }
    }
    let masked_str = match std::str::from_utf8(&masked_bytes) {
        Ok(s) => s,
        Err(_) => return Vec::new(),
    };

    let mut raw_prices: Vec<(f64, usize, usize)> = Vec::new();
    for cap in pats.price_re.captures_iter(masked_str) {
        if let Some(m) = cap.get(1) {
            let clean_num = m.as_str().replace(',', "");
            if let Ok(price) = clean_num.parse::<f64>() {
                if is_plausible_price_for_symbol(symbol, price) {
                    raw_prices.push((price, m.start(), m.end()));
                }
            }
        }
    }

    let mut results = Vec::with_capacity(raw_prices.len());
    for (idx, &(price, p_start, p_end)) in raw_prices.iter().enumerate() {
        let next_start = raw_prices
            .get(idx + 1)
            .map(|n| n.1)
            .unwrap_or(subspan.len());
        let trailing_slice = subspan.get(p_end..next_start).unwrap_or("");
        let mut size_text = extract_size_from_slice(pats, trailing_slice);
        if size_text.is_none() && idx == 0 {
            let leading_slice = subspan.get(..p_start).unwrap_or("");
            size_text = extract_size_from_slice(pats, leading_slice);
        }
        results.push((price, size_text));
    }
    results
}

fn split_orderflow_clauses(text: &str) -> Vec<String> {
    let mut clauses = Vec::new();
    for line in text.lines() {
        for semi_part in line.split(';') {
            let trimmed = semi_part.trim();
            if !trimmed.is_empty() {
                clauses.push(trimmed.to_string());
            }
        }
    }
    clauses
}

/// Extracts institutional `RestingBid`, `RestingOffer`, `StopCluster`, and `NyCutOptionExpiry`
/// price levels from live news/orderboard headlines while enforcing strict symbol boundaries
/// (`NQ ≠ NAS100`, `GC ≠ XAUUSD`, `YM ≠ US30`) and preserving thousands-comma prices.
pub fn extract_institutional_orderflow_levels(
    headlines: &[LiveNewsHeadline],
) -> Vec<InstitutionalOrderLevel> {
    let pats = match orderflow_patterns() {
        Some(p) => p,
        None => return Vec::new(),
    };

    let mut out: Vec<InstitutionalOrderLevel> = Vec::new();
    let mut seen_keys: HashSet<String> = HashSet::new();

    for h in headlines {
        let combined = format!("{}\n{}", h.title, h.summary);
        let lower_all = combined.to_ascii_lowercase();
        let is_option_expiry_post = lower_all.contains("option expir")
            || lower_all.contains("ny cut")
            || lower_all.contains("10am cut");

        for clause in split_orderflow_clauses(&combined) {
            let mut raw_mentions: Vec<(&'static str, usize, usize)> = Vec::new();
            for m in pats.symbol_re.find_iter(&clause) {
                if let Some(sym) = map_canonical_orderflow_symbol(m.as_str()) {
                    if let Some(prev) = raw_mentions.last_mut() {
                        let between = clause[prev.2..m.start()].trim();
                        if prev.0 == sym
                            && (between.is_empty()
                                || between == "("
                                || between == "/"
                                || between == "-")
                        {
                            prev.2 = m.end();
                            continue;
                        }
                    }
                    raw_mentions.push((sym, m.start(), m.end()));
                }
            }

            if raw_mentions.is_empty() {
                continue;
            }

            for (idx, &(symbol, sym_start, sym_end)) in raw_mentions.iter().enumerate() {
                let next_sym_start = raw_mentions
                    .get(idx + 1)
                    .map(|n| n.1)
                    .unwrap_or(clause.len());
                let prefix_slice = if idx == 0 && sym_start > 0 {
                    &clause[..sym_start]
                } else {
                    ""
                };
                let body_slice = &clause[sym_end..next_sym_start];
                let span = if prefix_slice.is_empty() {
                    body_slice.to_string()
                } else {
                    format!("{prefix_slice} {body_slice}")
                };

                let kw_matches: Vec<(OrderFlowLevelKind, usize)> = pats
                    .keyword_re
                    .find_iter(&span)
                    .map(|m| (classify_orderflow_keyword(m.as_str()), m.start()))
                    .collect();

                if !kw_matches.is_empty() {
                    for (k_idx, &(kind, kw_pos)) in kw_matches.iter().enumerate() {
                        let sub_end = kw_matches
                            .get(k_idx + 1)
                            .map(|n| n.1)
                            .unwrap_or(span.len());
                        let subspan = &span[kw_pos..sub_end];
                        for (price, size_text) in
                            extract_all_prices_and_sizes_from_subspan(pats, symbol, subspan)
                        {
                            push_orderflow_level(
                                &mut out,
                                &mut seen_keys,
                                h,
                                symbol,
                                kind,
                                price,
                                size_text,
                                subspan.trim(),
                            );
                        }
                    }
                } else if is_option_expiry_post {
                    for (price, size_text) in
                        extract_all_prices_and_sizes_from_subspan(pats, symbol, &span)
                    {
                        push_orderflow_level(
                            &mut out,
                            &mut seen_keys,
                            h,
                            symbol,
                            OrderFlowLevelKind::NyCutOptionExpiry,
                            price,
                            size_text,
                            span.trim(),
                        );
                    }
                }
            }
        }
    }

    out
}

#[allow(clippy::too_many_arguments)]
fn push_orderflow_level(
    out: &mut Vec<InstitutionalOrderLevel>,
    seen_keys: &mut HashSet<String>,
    headline: &LiveNewsHeadline,
    symbol: &str,
    kind: OrderFlowLevelKind,
    price: f64,
    size_text: Option<String>,
    raw_snippet: &str,
) {
    let price_dec = match Decimal::from_f64_retain(price) {
        Some(d) => d.round_dp(5).normalize(),
        None => return,
    };
    let dedup_key = format!("{}:{}:{}", symbol, kind.as_str(), price_dec);
    if !seen_keys.insert(dedup_key.clone()) {
        if size_text.is_some() {
            if let Some(existing) = out.iter_mut().find(|l| {
                l.symbol == symbol && l.kind == kind && l.price_decimal == price_dec
            }) {
                if existing.size_text.is_none() {
                    existing.size_text = size_text;
                }
            }
        }
        return;
    }

    let level_id = format!(
        "of:{}:{}",
        symbol.to_ascii_lowercase(),
        deterministic_short_hash(&[&dedup_key, &headline.headline_id])
    );
    let note = match &size_text {
        Some(sz) => format!("{} {} @ {} ({})", symbol, kind.as_str(), price_dec, sz),
        None => {
            let clean_snip: String = raw_snippet.chars().take(120).collect();
            if clean_snip.is_empty() {
                format!("{} {} @ {}", symbol, kind.as_str(), price_dec)
            } else {
                clean_snip
            }
        }
    };

    out.push(InstitutionalOrderLevel {
        level_id,
        symbol: symbol.to_string(),
        kind,
        price,
        price_decimal: price_dec,
        size_text,
        note,
        source_id: headline.source_id.clone(),
        source_url: headline.link.clone(),
        headline_id: headline.headline_id.clone(),
        published_at_ms: headline.published_at_ms,
    });
}

/// Resolves a Vesper canonical symbol to its direct Yahoo Finance v8 public chart ticker,
/// returning `Err(FeedError::NoDirectPublicSpotFeed { symbol, proxy_symbol })` for `XAUUSD`,
/// `XAGUSD`, `MNQ`, and `MGC` so spot/micro and full futures prices are never silently conflated.
pub fn resolve_yahoo_chart_ticker(symbol: &str) -> Result<&'static str, FeedError> {
    let upper = symbol.trim().to_ascii_uppercase();
    for &(canon, yahoo_ticker) in LIVE_PUBLIC_YAHOO_SYMBOLS {
        if upper == canon {
            return Ok(yahoo_ticker);
        }
    }
    match upper.as_str() {
        "XAUUSD" => Err(FeedError::NoDirectPublicSpotFeed {
            symbol: "XAUUSD".into(),
            proxy_symbol: "GC".into(),
        }),
        "XAGUSD" => Err(FeedError::NoDirectPublicSpotFeed {
            symbol: "XAGUSD".into(),
            proxy_symbol: "SI".into(),
        }),
        "MNQ" => Err(FeedError::NoDirectPublicSpotFeed {
            symbol: "MNQ".into(),
            proxy_symbol: "NQ".into(),
        }),
        "MGC" => Err(FeedError::NoDirectPublicSpotFeed {
            symbol: "MGC".into(),
            proxy_symbol: "GC".into(),
        }),
        _ => Err(FeedError::UnsupportedSymbol(upper)),
    }
}

fn build_yahoo_v8_url(ticker: &str, interval: &str, range: &str) -> Result<url::Url, FeedError> {
    let mut u = url::Url::parse("https://query1.finance.yahoo.com/v8/finance/chart")
        .map_err(|e| FeedError::InvalidUrl(e.to_string()))?;
    u.path_segments_mut()
        .map_err(|_| FeedError::InvalidUrl("cannot append path segments to Yahoo URL".into()))?
        .push(ticker);
    u.query_pairs_mut()
        .append_pair("interval", interval)
        .append_pair("range", range)
        .append_pair("includePrePost", "false");
    validate_public_feed_url(&u)?;
    Ok(u)
}

#[derive(Debug, Deserialize)]
struct YahooChartEnvelope {
    chart: Option<YahooChartBody>,
}

#[derive(Debug, Deserialize)]
struct YahooChartBody {
    result: Option<Vec<YahooChartResult>>,
    error: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct YahooChartResult {
    #[serde(default)]
    meta: YahooChartMeta,
    #[serde(default)]
    timestamp: Option<Vec<Option<i64>>>,
    #[serde(default)]
    indicators: YahooIndicators,
}

#[derive(Debug, Default, Deserialize)]
struct YahooChartMeta {
    #[serde(default)]
    symbol: String,
    #[serde(default, rename = "exchangeTimezoneName")]
    exchange_timezone_name: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
struct YahooIndicators {
    #[serde(default)]
    quote: Vec<YahooQuoteColumns>,
}

#[derive(Debug, Default, Deserialize)]
struct YahooQuoteColumns {
    #[serde(default)]
    open: Vec<Option<f64>>,
    #[serde(default)]
    high: Vec<Option<f64>>,
    #[serde(default)]
    low: Vec<Option<f64>>,
    #[serde(default)]
    close: Vec<Option<f64>>,
    #[serde(default)]
    volume: Vec<Option<f64>>,
}

/// Parses a Yahoo Finance v8 chart JSON payload into strictly closed causal `Candle`s,
/// dropping incomplete bars (`close_time_ms > now_ms`) and null/invalid OHLC rows, and flagging
/// `rollover_jump_warning: true` on `> 8%` bar-to-bar futures rollover gaps without panicking.
pub fn parse_yahoo_v8_chart_json(
    body: &str,
    canonical_symbol: &str,
    timeframe: Timeframe,
    now_ms: i64,
) -> Result<ParsedLiveSeries, FeedError> {
    let canon = canonical_symbol.trim().to_ascii_uppercase();
    let _ = InstrumentRegistry::canonical()
        .resolve(&canon)
        .map_err(|_| FeedError::UnsupportedSymbol(canon.clone()))?;

    let envelope: YahooChartEnvelope =
        serde_json::from_str(body).map_err(|e| FeedError::Parse {
            source_id: "yahoo_v8_chart".into(),
            reason: format!("invalid Yahoo v8 JSON: {e}"),
        })?;

    let chart = envelope.chart.ok_or_else(|| FeedError::Parse {
        source_id: "yahoo_v8_chart".into(),
        reason: "missing 'chart' root object".into(),
    })?;

    if let Some(err_val) = chart.error.filter(|v| !v.is_null()) {
        return Err(FeedError::Parse {
            source_id: "yahoo_v8_chart".into(),
            reason: format!("Yahoo v8 API returned error: {err_val}"),
        });
    }

    let result = chart
        .result
        .and_then(|mut v| if v.is_empty() { None } else { Some(v.swap_remove(0)) })
        .ok_or_else(|| FeedError::Parse {
            source_id: "yahoo_v8_chart".into(),
            reason: "Yahoo v8 chart.result is empty".into(),
        })?;

    let upstream_ticker = if result.meta.symbol.trim().is_empty() {
        resolve_yahoo_chart_ticker(&canon)
            .unwrap_or(canon.as_str())
            .to_string()
    } else {
        result.meta.symbol.trim().to_string()
    };
    let source_tag = format!("YAHOO_V8_PUBLIC_DELAYED:{upstream_ticker}");
    let timestamps = result.timestamp.unwrap_or_default();
    let quote = result.indicators.quote.into_iter().next().unwrap_or_default();
    let tf_ms = timeframe.duration_ms();

    let mut dropped_incomplete_bars = 0usize;
    let mut dropped_null_or_invalid_bars = 0usize;
    let mut by_open_time: BTreeMap<i64, Candle> = BTreeMap::new();

    for (i, ts_opt) in timestamps.iter().enumerate() {
        let ts_sec = match ts_opt {
            Some(s) if *s > 0 => *s,
            _ => {
                dropped_null_or_invalid_bars += 1;
                continue;
            }
        };
        let open_time_ms = match ts_sec.checked_mul(1000) {
            Some(ms) => ms,
            None => {
                dropped_null_or_invalid_bars += 1;
                continue;
            }
        };
        let close_time_ms = match open_time_ms.checked_add(tf_ms) {
            Some(ms) => ms,
            None => {
                dropped_null_or_invalid_bars += 1;
                continue;
            }
        };

        // Drop incomplete right-edge or future bars strictly causally before admitting to twin/WAL
        if close_time_ms > now_ms {
            dropped_incomplete_bars += 1;
            continue;
        }

        let o = quote.open.get(i).and_then(|v| *v);
        let h = quote.high.get(i).and_then(|v| *v);
        let l = quote.low.get(i).and_then(|v| *v);
        let c = quote.close.get(i).and_then(|v| *v);
        let (o, h, l, c) = match (o, h, l, c) {
            (Some(o), Some(h), Some(l), Some(c))
                if o.is_finite()
                    && h.is_finite()
                    && l.is_finite()
                    && c.is_finite()
                    && o > 0.0
                    && h > 0.0
                    && l > 0.0
                    && c > 0.0 =>
            {
                (o, h, l, c)
            }
            _ => {
                dropped_null_or_invalid_bars += 1;
                continue;
            }
        };

        let vol_f64 = quote
            .volume
            .get(i)
            .and_then(|v| *v)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(0.0);

        let to_dec = |v: f64| Decimal::from_f64_retain(v).map(|d| d.round_dp(6));
        let (Some(open), Some(high_raw), Some(low_raw), Some(close), Some(volume)) = (
            to_dec(o),
            to_dec(h),
            to_dec(l),
            to_dec(c),
            to_dec(vol_f64),
        ) else {
            dropped_null_or_invalid_bars += 1;
            continue;
        };

        if high_raw < low_raw {
            dropped_null_or_invalid_bars += 1;
            continue;
        }
        // Absorb sub-pip IEEE-754 float rounding jitter on valid bars while rejecting genuine inversions
        let high = high_raw.max(open).max(close);
        let low = low_raw.min(open).min(close);

        let candle = Candle {
            symbol: canon.clone(),
            timeframe,
            open_time_ms,
            close_time_ms,
            open,
            high,
            low,
            close,
            volume,
            spread_ticks: 4,
            is_closed: true,
            source: source_tag.clone(),
            is_synthetic: false,
        };
        if candle.validate().is_err() {
            dropped_null_or_invalid_bars += 1;
            continue;
        }
        by_open_time.insert(open_time_ms, candle);
    }

    let candles: Vec<Candle> = by_open_time.into_values().collect();
    let mut rollover_jump_indices = Vec::new();
    let mut max_bar_to_bar_jump_pct = 0.0f64;

    for idx in 1..candles.len() {
        let prev_close = candles[idx - 1].close.to_f64().unwrap_or(0.0);
        let curr_open = candles[idx].open.to_f64().unwrap_or(0.0);
        let curr_close = candles[idx].close.to_f64().unwrap_or(0.0);
        if prev_close > 0.0 {
            let open_jump_pct = ((curr_open - prev_close).abs() / prev_close) * 100.0;
            let close_jump_pct = ((curr_close - prev_close).abs() / prev_close) * 100.0;
            let jump_pct = open_jump_pct.max(close_jump_pct);
            if jump_pct.is_finite() {
                if jump_pct > max_bar_to_bar_jump_pct {
                    max_bar_to_bar_jump_pct = jump_pct;
                }
                if jump_pct > ROLLOVER_JUMP_WARNING_PCT {
                    rollover_jump_indices.push(idx);
                }
            }
        }
    }

    Ok(ParsedLiveSeries {
        canonical_symbol: canon,
        upstream_ticker,
        exchange_timezone: result.meta.exchange_timezone_name,
        timeframe,
        candles,
        dropped_incomplete_bars,
        dropped_null_or_invalid_bars,
        rollover_jump_warning: !rollover_jump_indices.is_empty(),
        rollover_jump_indices,
        max_bar_to_bar_jump_pct,
        evaluated_at_ms: now_ms,
    })
}

/// Combines native `5m/5d`, `60m/60d`, and `1d/1y` parsed Yahoo v8 series with strictly causal
/// closed-only `M15`, `M30` (derived from `5m`) and `H4` (derived from `60m`) bars.
pub fn build_live_mtf_bundle_from_series(
    symbol: &str,
    m5: ParsedLiveSeries,
    h1: ParsedLiveSeries,
    d1: ParsedLiveSeries,
    fetched_at_ms: i64,
) -> LiveSymbolMtfBundle {
    let m15_bars: Vec<Candle> = resample_causal(&m5.candles, Timeframe::M15)
        .into_iter()
        .filter(|b| b.is_closed && b.close_time_ms <= fetched_at_ms)
        .collect();
    let m30_bars: Vec<Candle> = resample_causal(&m5.candles, Timeframe::M30)
        .into_iter()
        .filter(|b| b.is_closed && b.close_time_ms <= fetched_at_ms)
        .collect();
    let h4_bars: Vec<Candle> = resample_causal(&h1.candles, Timeframe::H4)
        .into_iter()
        .filter(|b| b.is_closed && b.close_time_ms <= fetched_at_ms)
        .collect();

    let rollover_jump_warning =
        m5.rollover_jump_warning || h1.rollover_jump_warning || d1.rollover_jump_warning;

    LiveSymbolMtfBundle {
        symbol: symbol.trim().to_ascii_uppercase(),
        upstream_ticker: m5.upstream_ticker,
        m5_bars: m5.candles,
        m15_bars,
        m30_bars,
        h1_bars: h1.candles,
        h4_bars,
        d1_bars: d1.candles,
        rollover_jump_warning,
        fetched_at_ms,
    }
}

/// Enforces `max_bytes` (`2 MiB`) across `Content-Length` and incremental byte chunks BEFORE
/// performing UTF-8 validation/decoding.
pub fn decode_capped_utf8_chunks<I>(
    content_length: Option<u64>,
    chunks: I,
    max_bytes: usize,
) -> Result<String, FeedError>
where
    I: IntoIterator,
    I::Item: AsRef<[u8]>,
{
    if let Some(len) = content_length {
        if len > max_bytes as u64 {
            return Err(FeedError::ResponseTooLarge { max_bytes });
        }
    }
    let initial_cap = content_length
        .and_then(|l| usize::try_from(l).ok())
        .map(|l| l.min(max_bytes))
        .unwrap_or(16 * 1024);
    let mut buf = Vec::with_capacity(initial_cap);
    for chunk in chunks {
        let slice = chunk.as_ref();
        if buf.len().saturating_add(slice.len()) > max_bytes {
            return Err(FeedError::ResponseTooLarge { max_bytes });
        }
        buf.extend_from_slice(slice);
    }
    String::from_utf8(buf).map_err(|e| FeedError::Parse {
        source_id: "http_body_utf8".into(),
        reason: format!("invalid UTF-8 feed payload: {e}"),
    })
}

fn extract_embedded_feed_error(err: &reqwest::Error) -> Option<FeedError> {
    let mut current: Option<&(dyn StdError + 'static)> = err.source();
    while let Some(src) = current {
        if let Some(fe) = src.downcast_ref::<FeedError>() {
            return Some(fe.clone());
        }
        current = src.source();
    }
    None
}

#[derive(Debug, Clone)]
struct ConditionalCacheEntry {
    etag: Option<String>,
    last_modified: Option<String>,
    body: String,
}

/// SSRF-hardened, `rustls-tls` HTTPS public feed client with per-redirect-hop allowlist validation,
/// RFC 9110 `ETag` / `Last-Modified` (`304 Not Modified`) fast-edge conditional caching,
/// `3s` connect / `6s` total timeouts, and `2 MiB` streaming body ceiling.
#[derive(Clone)]
pub struct LivePublicFeedClient {
    http: reqwest::Client,
    conditional_cache: Arc<std::sync::Mutex<BTreeMap<String, ConditionalCacheEntry>>>,
}

impl LivePublicFeedClient {
    pub fn new() -> Result<Self, FeedError> {
        let redirect_policy = reqwest::redirect::Policy::custom(|attempt| {
            let hop_count = attempt.previous().len();
            match check_redirect_hop(hop_count, attempt.url()) {
                Ok(()) => attempt.follow(),
                Err(feed_err) => attempt.error(feed_err),
            }
        });

        let http = reqwest::Client::builder()
            .https_only(true)
            .user_agent(VESPER_FEED_USER_AGENT)
            .connect_timeout(Duration::from_secs(FEED_CONNECT_TIMEOUT_SECS))
            .timeout(Duration::from_secs(FEED_TOTAL_TIMEOUT_SECS))
            .redirect(redirect_policy)
            .build()
            .map_err(|e| FeedError::HttpTransport {
                url: "client_init".into(),
                reason: e.to_string(),
            })?;

        Ok(Self {
            http,
            conditional_cache: Arc::new(std::sync::Mutex::new(BTreeMap::new())),
        })
    }

    async fn fetch_validated_utf8_with_optional_bearer(
        &self,
        raw_url: String,
        bearer_token: Option<String>,
    ) -> Result<(u16, String), FeedError> {
        let parsed =
            url::Url::parse(&raw_url).map_err(|_| FeedError::InvalidUrl(raw_url.clone()))?;
        validate_public_feed_url(&parsed)?;

        let cached_validators = self
            .conditional_cache
            .lock()
            .ok()
            .and_then(|g| g.get(&raw_url).cloned());

        let mut req = self.http.get(parsed);
        if let Some(tok) = bearer_token.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            req = req.bearer_auth(tok);
        }
        if let Some(entry) = &cached_validators {
            if let Some(etag) = &entry.etag {
                req = req.header(reqwest::header::IF_NONE_MATCH, etag);
            }
            if let Some(lm) = &entry.last_modified {
                req = req.header(reqwest::header::IF_MODIFIED_SINCE, lm);
            }
        }

        let mut resp = req.send().await.map_err(|e| {
            if let Some(inner) = extract_embedded_feed_error(&e) {
                inner
            } else {
                FeedError::HttpTransport {
                    url: raw_url.clone(),
                    reason: e.to_string(),
                }
            }
        })?;

        // Defence in depth: verify final post-redirect URL as well
        validate_public_feed_url(resp.url())?;

        let status = resp.status().as_u16();
        if status == 304 {
            if let Some(entry) = cached_validators {
                return Ok((304, entry.body));
            }
        }
        if !resp.status().is_success() {
            return Err(FeedError::HttpStatus {
                url: raw_url,
                status,
            });
        }

        let new_etag = resp
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let new_last_mod = resp
            .headers()
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        let content_len = resp.content_length();
        if let Some(len) = content_len {
            if len > MAX_FEED_BODY_BYTES as u64 {
                return Err(FeedError::ResponseTooLarge {
                    max_bytes: MAX_FEED_BODY_BYTES,
                });
            }
        }

        let cap = content_len
            .and_then(|l| usize::try_from(l).ok())
            .map(|l| l.min(MAX_FEED_BODY_BYTES))
            .unwrap_or(32 * 1024);
        let mut buf = Vec::with_capacity(cap);
        while let Some(chunk) = resp.chunk().await.map_err(|e| FeedError::HttpTransport {
            url: raw_url.clone(),
            reason: format!("body stream read failed: {e}"),
        })? {
            if buf.len().saturating_add(chunk.len()) > MAX_FEED_BODY_BYTES {
                return Err(FeedError::ResponseTooLarge {
                    max_bytes: MAX_FEED_BODY_BYTES,
                });
            }
            buf.extend_from_slice(&chunk);
        }

        let text = String::from_utf8(buf).map_err(|e| FeedError::Parse {
            source_id: raw_url.clone(),
            reason: format!("invalid UTF-8 response body: {e}"),
        })?;

        if (new_etag.is_some() || new_last_mod.is_some()) && text.len() <= 768 * 1024 {
            if let Ok(mut guard) = self.conditional_cache.lock() {
                if guard.len() >= 64 && !guard.contains_key(&raw_url) {
                    guard.clear();
                }
                guard.insert(
                    raw_url,
                    ConditionalCacheEntry {
                        etag: new_etag,
                        last_modified: new_last_mod,
                        body: text.clone(),
                    },
                );
            }
        }

        Ok((status, text))
    }

    async fn fetch_validated_utf8(&self, raw_url: String) -> Result<(u16, String), FeedError> {
        self.fetch_validated_utf8_with_optional_bearer(raw_url, None)
            .await
    }

    /// Concurrently polls all Google Drive news/calendar sources (`ForexFactory`, `Myfxbook Calendar`,
    /// `Myfxbook News`, `ForexLive / InvestingLive` breaking, `/orders`, `/sessionwraps`,
    /// `/technicalanalysis`, `/centralbank`), White House & US Federal Register Presidential feeds,
    /// G4 Central Banks (`Fed`, `ECB`, `BoE`, `BoJ`), `CNBC Markets`, and optional Official X API v2
    /// (`@POTUS` / `@WhiteHouse` / `@realDonaldTrump` / `@federalreserve` via `X_BEARER_TOKEN`).
    pub async fn fetch_all_drive_news(
        &self,
        mode: DeploymentMode,
        egress_opt_in: Option<bool>,
    ) -> Result<DriveNewsBundle, FeedError> {
        let now_ms = Utc::now().timestamp_millis();
        let this = self.clone();
        let mut bundle = self
            .fetch_all_drive_news_with_transport(mode, egress_opt_in, now_ms, move |url| {
                let client = this.clone();
                async move { client.fetch_validated_utf8(url).await }
            })
            .await?;

        let x_token = std::env::var("TRADDY_X_BEARER_TOKEN")
            .ok()
            .or_else(|| std::env::var("X_BEARER_TOKEN").ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        let x_api_url = "https://api.x.com/2/tweets/search/recent?query=(from%3APOTUS%20OR%20from%3AWhiteHouse%20OR%20from%3ArealDonaldTrump%20OR%20from%3Afederalreserve)%20-is%3Aretweet&max_results=10&tweet.fields=created_at,text".to_string();
        if let Some(token) = x_token {
            let t0 = Instant::now();
            match self
                .fetch_validated_utf8_with_optional_bearer(x_api_url.clone(), Some(token))
                .await
            {
                Ok((status, body)) => match parse_official_x_v2_tweets_json(&body, "POTUS", now_ms)
                {
                    Ok(items) => {
                        let count = items.len();
                        bundle.headlines.extend(items);
                        bundle.headlines.sort_by(|a, b| {
                            b.published_at_ms
                                .cmp(&a.published_at_ms)
                                .then_with(|| a.headline_id.cmp(&b.headline_id))
                        });
                        bundle.source_health.push(FeedSourceHealth {
                            source_id: "x_official_presidential".into(),
                            platform_brand: "X_OFFICIAL".into(),
                            url: "https://api.x.com/2/tweets/search/recent".into(),
                            ok: true,
                            http_status: Some(status),
                            items_parsed: count,
                            latency_ms: t0.elapsed().as_millis() as u64,
                            cache_hit_304: status == 304,
                            error: None,
                        });
                    }
                    Err(err) => {
                        bundle.source_health.push(FeedSourceHealth {
                            source_id: "x_official_presidential".into(),
                            platform_brand: "X_OFFICIAL".into(),
                            url: "https://api.x.com/2/tweets/search/recent".into(),
                            ok: false,
                            http_status: Some(status),
                            items_parsed: 0,
                            latency_ms: t0.elapsed().as_millis() as u64,
                            cache_hit_304: false,
                            error: Some(err.to_string()),
                        });
                    }
                },
                Err(err) => {
                    let http_status = match &err {
                        FeedError::HttpStatus { status, .. } => Some(*status),
                        _ => None,
                    };
                    bundle.source_health.push(FeedSourceHealth {
                        source_id: "x_official_presidential".into(),
                        platform_brand: "X_OFFICIAL".into(),
                        url: "https://api.x.com/2/tweets/search/recent".into(),
                        ok: false,
                        http_status,
                        items_parsed: 0,
                        latency_ms: t0.elapsed().as_millis() as u64,
                        cache_hit_304: false,
                        error: Some(err.to_string()),
                    });
                }
            }
        } else {
            bundle.source_health.push(FeedSourceHealth {
                source_id: "x_official_presidential".into(),
                platform_brand: "X_OFFICIAL".into(),
                url: "https://api.x.com/2/tweets/search/recent".into(),
                ok: true,
                http_status: None,
                items_parsed: 0,
                latency_ms: 0,
                cache_hit_304: false,
                error: Some(
                    "OPTIONAL_OFFICIAL_X_TOKEN_UNSET: Set X_BEARER_TOKEN for Official X API v2; White House & Federal Register Presidential feeds active live".into(),
                ),
            });
        }

        Ok(bundle)
    }

    pub(crate) async fn fetch_all_drive_news_with_transport<F, Fut>(
        &self,
        mode: DeploymentMode,
        egress_opt_in: Option<bool>,
        fetched_at_ms: i64,
        transport: F,
    ) -> Result<DriveNewsBundle, FeedError>
    where
        F: Fn(String) -> Fut + Send + Sync,
        Fut: Future<Output = Result<(u16, String), FeedError>> + Send,
    {
        enforce_egress_policy(mode, egress_opt_in)?;

        let sem = Arc::new(Semaphore::new(MAX_CONCURRENT_NEWS_FETCHES));
        let transport_ref = &transport;

        let tasks = PUBLIC_DRIVE_NEWS_ENDPOINTS
            .iter()
            .map(|&(source_id, category, url_str)| {
                let sem = Arc::clone(&sem);
                async move {
                    let brand = platform_brand_for_source(source_id).to_string();
                    let url_owned = url_str.to_string();
                    let parsed_url = match url::Url::parse(url_str) {
                        Ok(u) => u,
                        Err(_) => {
                            return (
                                source_id,
                                category,
                                Err(FeedError::InvalidUrl(url_owned.clone())),
                                FeedSourceHealth {
                                    source_id: source_id.into(),
                                    platform_brand: brand,
                                    url: url_owned,
                                    ok: false,
                                    http_status: None,
                                    items_parsed: 0,
                                    latency_ms: 0,
                                    cache_hit_304: false,
                                    error: Some("invalid static endpoint URL".into()),
                                },
                            );
                        }
                    };
                    if let Err(err) = validate_public_feed_url(&parsed_url) {
                        return (
                            source_id,
                            category,
                            Err(err.clone()),
                            FeedSourceHealth {
                                source_id: source_id.into(),
                                platform_brand: brand,
                                url: url_owned,
                                ok: false,
                                http_status: None,
                                items_parsed: 0,
                                latency_ms: 0,
                                cache_hit_304: false,
                                error: Some(err.to_string()),
                            },
                        );
                    }

                    let _permit = sem.acquire().await.ok();
                    let t0 = Instant::now();
                    let res = transport_ref(url_owned.clone()).await;
                    let latency_ms = t0.elapsed().as_millis() as u64;
                    match res {
                        Ok((status, body)) => (
                            source_id,
                            category,
                            Ok((status, body)),
                            FeedSourceHealth {
                                source_id: source_id.into(),
                                platform_brand: brand,
                                url: url_owned,
                                ok: true,
                                http_status: Some(status),
                                items_parsed: 0,
                                latency_ms,
                                cache_hit_304: status == 304,
                                error: None,
                            },
                        ),
                        Err(err) => {
                            let http_status = match &err {
                                FeedError::HttpStatus { status, .. } => Some(*status),
                                _ => None,
                            };
                            (
                                source_id,
                                category,
                                Err(err.clone()),
                                FeedSourceHealth {
                                    source_id: source_id.into(),
                                    platform_brand: brand,
                                    url: url_owned,
                                    ok: false,
                                    http_status,
                                    items_parsed: 0,
                                    latency_ms,
                                    cache_hit_304: false,
                                    error: Some(err.to_string()),
                                },
                            )
                        }
                    }
                }
            });

        let outcomes = futures_join_all(tasks).await;

        let mut forexfactory_items = Vec::new();
        let mut myfxbook_items = Vec::new();
        let mut headlines = Vec::new();
        let mut source_health = Vec::with_capacity(outcomes.len() + 1);

        for (source_id, category, res, mut health) in outcomes {
            if let Ok((_status, body)) = res {
                match category {
                    "CALENDAR_JSON" => {
                        match parse_forexfactory_calendar_json(&body, fetched_at_ms) {
                            Ok(items) => {
                                health.items_parsed = items.len();
                                forexfactory_items = items;
                            }
                            Err(parse_err) => {
                                health.ok = false;
                                health.error = Some(parse_err.to_string());
                            }
                        }
                    }
                    "CALENDAR_RSS" => match parse_myfxbook_calendar_rss(&body, fetched_at_ms) {
                        Ok(items) => {
                            health.items_parsed = items.len();
                            myfxbook_items = items;
                        }
                        Err(parse_err) => {
                            health.ok = false;
                            health.error = Some(parse_err.to_string());
                        }
                    },
                    "PRESIDENTIAL_JSON" => {
                        match parse_federal_register_presidential_json(&body, fetched_at_ms) {
                            Ok(items) => {
                                health.items_parsed = items.len();
                                headlines.extend(items);
                            }
                            Err(parse_err) => {
                                health.ok = false;
                                health.error = Some(parse_err.to_string());
                            }
                        }
                    }
                    _ => match parse_rss_headlines(&body, source_id, category, fetched_at_ms) {
                        Ok(items) => {
                            health.items_parsed = items.len();
                            headlines.extend(items);
                        }
                        Err(parse_err) => {
                            health.ok = false;
                            health.error = Some(parse_err.to_string());
                        }
                    },
                }
            }
            source_health.push(health);
        }

        headlines.sort_by(|a, b| {
            b.published_at_ms
                .cmp(&a.published_at_ms)
                .then_with(|| a.headline_id.cmp(&b.headline_id))
        });

        let orderflow_levels = extract_institutional_orderflow_levels(&headlines);

        Ok(DriveNewsBundle {
            forexfactory_items,
            myfxbook_items,
            headlines,
            orderflow_levels,
            source_health,
            fetched_at_ms,
        })
    }

    /// Fetches 3 compact native Yahoo Finance v8 chart series (`5m/5d`, `60m/60d`, `1d/1y`) for a
    /// canonical live symbol and derives strictly causal closed-only `M15`, `M30`, and `H4` bars.
    pub async fn fetch_live_mtf_bars(
        &self,
        symbol: &str,
        mode: DeploymentMode,
        egress_opt_in: Option<bool>,
    ) -> Result<LiveSymbolMtfBundle, FeedError> {
        enforce_egress_policy(mode, egress_opt_in)?;
        let canon = symbol.trim().to_ascii_uppercase();
        let ticker = resolve_yahoo_chart_ticker(&canon)?;

        let url_m5 = build_yahoo_v8_url(ticker, "5m", "5d")?.to_string();
        let url_h1 = build_yahoo_v8_url(ticker, "60m", "60d")?.to_string();
        let url_d1 = build_yahoo_v8_url(ticker, "1d", "1y")?.to_string();

        let (res_m5, res_h1, res_d1) = tokio::join!(
            self.fetch_validated_utf8(url_m5),
            self.fetch_validated_utf8(url_h1),
            self.fetch_validated_utf8(url_d1),
        );

        let (_, body_m5) = res_m5?;
        let (_, body_h1) = res_h1?;
        let (_, body_d1) = res_d1?;

        let now_ms = Utc::now().timestamp_millis();
        let parsed_m5 = parse_yahoo_v8_chart_json(&body_m5, &canon, Timeframe::M5, now_ms)?;
        let parsed_h1 = parse_yahoo_v8_chart_json(&body_h1, &canon, Timeframe::H1, now_ms)?;
        let parsed_d1 = parse_yahoo_v8_chart_json(&body_d1, &canon, Timeframe::D1, now_ms)?;

        Ok(build_live_mtf_bundle_from_series(
            &canon, parsed_m5, parsed_h1, parsed_d1, now_ms,
        ))
    }
}

/// Evaluates an iterator of futures concurrently on the current task while preserving exact input order
/// (without requiring ` 'static ` bounds from `tokio::spawn` or pulling in `futures-util` directly).
async fn futures_join_all<I, Fut, T>(iter: I) -> Vec<T>
where
    I: IntoIterator<Item = Fut>,
    Fut: Future<Output = T>,
{
    let mut pinned: Vec<Pin<Box<Fut>>> = iter.into_iter().map(Box::pin).collect();
    let n = pinned.len();
    let mut results: Vec<Option<T>> = (0..n).map(|_| None).collect();
    let mut remaining = n;

    std::future::poll_fn(|cx| {
        for (idx, fut) in pinned.iter_mut().enumerate() {
            if results[idx].is_none() {
                if let std::task::Poll::Ready(val) = fut.as_mut().poll(cx) {
                    results[idx] = Some(val);
                    remaining -= 1;
                }
            }
        }
        if remaining == 0 {
            std::task::Poll::Ready(())
        } else {
            std::task::Poll::Pending
        }
    })
    .await;

    results.into_iter().flatten().collect()
}

impl MarketFeedAdapter for LivePublicFeedClient {
    fn fetch_all_drive_news<'a>(
        &'a self,
        mode: DeploymentMode,
        egress_opt_in: Option<bool>,
    ) -> BoxFeedFuture<'a, DriveNewsBundle> {
        Box::pin(Self::fetch_all_drive_news(self, mode, egress_opt_in))
    }

    fn fetch_live_mtf_bars<'a>(
        &'a self,
        symbol: &'a str,
        mode: DeploymentMode,
        egress_opt_in: Option<bool>,
    ) -> BoxFeedFuture<'a, LiveSymbolMtfBundle> {
        Box::pin(Self::fetch_live_mtf_bars(self, symbol, mode, egress_opt_in))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MarketDigitalTwin;
    use rust_decimal_macros::dec;
    use std::sync::Arc;

    const FF_WEEKLY_FIXTURE: &str = r#"[
      {
        "title": "ISM Manufacturing PMI",
        "country": "USD",
        "date": "2026-12-01T10:00:00-05:00",
        "impact": "High",
        "forecast": "47.7",
        "previous": "46.5",
        "actual": ""
      },
      {
        "title": "Core CPI m/m",
        "country": "USD",
        "date": "2026-12-10T08:30:00-05:00",
        "impact": "High",
        "forecast": "-0.1%",
        "previous": "0.2%",
        "actual": "-0.3%"
      },
      {
        "title": "Bank Holiday",
        "country": "EUR",
        "date": "2026-12-25T00:00:00+00:00",
        "impact": "Holiday",
        "forecast": "",
        "previous": ""
      }
    ]"#;

    const MYFXBOOK_CALENDAR_FIXTURE: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
    <rss version="2.0">
      <channel>
        <title>Myfxbook Forex Economic Calendar</title>
        <item>
          <title>Non-Farm Payrolls (USD)</title>
          <link>https://www.myfxbook.com/forex-economic-calendar/united-states/non-farm-payrolls</link>
          <pubDate>Fri, 04 Dec 2026 13:30:00 GMT</pubDate>
          <description><![CDATA[
            <table>
              <tr><td>Time left</td><td>Impact</td><td>Previous</td><td>Consensus</td><td>Actual</td></tr>
              <tr><td>0 min</td><td>High</td><td>227K</td><td>200K</td><td>254K</td></tr>
            </table>
          ]]></description>
        </item>
        <item>
          <title>ECB Interest Rate Decision (EUR)</title>
          <link>https://www.myfxbook.com/forex-economic-calendar/euro-area/interest-rate-decision</link>
          <pubDate>Thu, 17 Dec 2026 13:15:00 GMT</pubDate>
          <description>&lt;table&gt;&lt;tr&gt;&lt;td&gt;Time left&lt;/td&gt;&lt;td&gt;Impact&lt;/td&gt;&lt;td&gt;Previous&lt;/td&gt;&lt;td&gt;Consensus&lt;/td&gt;&lt;td&gt;Actual&lt;/td&gt;&lt;/tr&gt;&lt;tr&gt;&lt;td&gt;2h 10m&lt;/td&gt;&lt;td&gt;&lt;span class=&quot;high&quot;&gt;High&lt;/span&gt;&lt;/td&gt;&lt;td&gt;3.25%&lt;/td&gt;&lt;td&gt;3.00%&lt;/td&gt;&lt;td&gt;&amp;nbsp;&lt;/td&gt;&lt;/tr&gt;&lt;/table&gt;</description>
        </item>
      </channel>
    </rss>"#;

    #[tokio::test]
    async fn egress_policy_blocks_airgap_and_unopted_saas_while_allowing_desktop_default() {
        // OnPremAirGapped always blocks regardless of opt-in
        assert_eq!(
            enforce_egress_policy(DeploymentMode::OnPremAirGapped, None),
            Err(FeedError::AirgapBlocked)
        );
        assert_eq!(
            enforce_egress_policy(DeploymentMode::OnPremAirGapped, Some(true)),
            Err(FeedError::AirgapBlocked)
        );

        // SaasPooled & SaasSilo require explicit Some(true)
        assert_eq!(
            enforce_egress_policy(DeploymentMode::SaasPooled, None),
            Err(FeedError::EnterprisePolicyDisabled)
        );
        assert_eq!(
            enforce_egress_policy(DeploymentMode::SaasPooled, Some(false)),
            Err(FeedError::EnterprisePolicyDisabled)
        );
        assert_eq!(
            enforce_egress_policy(DeploymentMode::SaasSilo, None),
            Err(FeedError::EnterprisePolicyDisabled)
        );
        assert_eq!(
            enforce_egress_policy(DeploymentMode::SaasPooled, Some(true)),
            Ok(())
        );
        assert_eq!(
            enforce_egress_policy(DeploymentMode::SaasSilo, Some(true)),
            Ok(())
        );

        // DesktopLocal allows None or Some(true), blocks Some(false)
        assert_eq!(
            enforce_egress_policy(DeploymentMode::DesktopLocal, None),
            Ok(())
        );
        assert_eq!(
            enforce_egress_policy(DeploymentMode::DesktopLocal, Some(true)),
            Ok(())
        );
        assert_eq!(
            enforce_egress_policy(DeploymentMode::DesktopLocal, Some(false)),
            Err(FeedError::EnterprisePolicyDisabled)
        );

        // Client async calls must fail closed BEFORE opening any network socket
        let client = LivePublicFeedClient::new().unwrap();
        assert_eq!(
            client
                .fetch_all_drive_news(DeploymentMode::OnPremAirGapped, Some(true))
                .await,
            Err(FeedError::AirgapBlocked)
        );
        assert_eq!(
            client
                .fetch_all_drive_news(DeploymentMode::SaasPooled, None)
                .await,
            Err(FeedError::EnterprisePolicyDisabled)
        );
        assert_eq!(
            client
                .fetch_live_mtf_bars("GC", DeploymentMode::OnPremAirGapped, Some(true))
                .await,
            Err(FeedError::AirgapBlocked)
        );
        assert_eq!(
            client
                .fetch_live_mtf_bars("GC", DeploymentMode::SaasSilo, Some(false))
                .await,
            Err(FeedError::EnterprisePolicyDisabled)
        );
    }

    #[test]
    fn redirect_to_disallowed_or_loopback_host_is_blocked_while_investinglive_is_allowed() {
        // Every allowlisted host passes on HTTPS 443
        for host in ALLOWED_PUBLIC_FEED_HOSTS {
            let u = url::Url::parse(&format!("https://{host}/feed/test")).unwrap();
            assert_eq!(validate_public_feed_url(&u), Ok(()), "host {host} must pass");
        }

        // Legitimate ForexLive -> InvestingLive redirect hop succeeds (case-insensitive host)
        let investing_live =
            url::Url::parse("https://WWW.InvestingLive.com/feed/orders").unwrap();
        assert_eq!(check_redirect_hop(1, &investing_live), Ok(()));
        assert_eq!(check_redirect_hop(4, &investing_live), Ok(()));

        // Exceeding 4 redirect hops fails closed
        assert!(matches!(
            check_redirect_hop(5, &investing_live),
            Err(FeedError::TooManyRedirects {
                hop: 5,
                max_hops: 4
            })
        ));

        // Redirects to loopback, RFC1918, cloud IMDS, IPv6, localhost, or evil domains fail with DisallowedHost
        for blocked in [
            "https://127.0.0.1:8787/admin",
            "https://127.0.0.1/feed",
            "https://[::1]/feed",
            "https://169.254.169.254/latest/meta-data/",
            "https://10.0.0.8/internal",
            "https://192.168.1.1/router",
            "https://localhost/admin",
            "https://evil.example.com/rss",
            "https://www.forexlive.com.evil.example.com/feed/orders",
            "https://sub.forexlive.com/feed/orders",
        ] {
            let u = url::Url::parse(blocked).unwrap();
            assert!(
                matches!(check_redirect_hop(1, &u), Err(FeedError::DisallowedHost(_))),
                "expected DisallowedHost for {blocked}, got {:?}",
                check_redirect_hop(1, &u)
            );
        }

        // Scheme downgrade to http:// is rejected even on an allowlisted host
        let http_downgrade =
            url::Url::parse("http://www.investinglive.com/feed/orders").unwrap();
        assert!(matches!(
            check_redirect_hop(1, &http_downgrade),
            Err(FeedError::DisallowedScheme(_))
        ));

        // Non-443 port or userinfo credentials on an allowlisted host are rejected
        let non_443 = url::Url::parse("https://www.forexlive.com:8443/feed/orders").unwrap();
        assert!(matches!(
            validate_public_feed_url(&non_443),
            Err(FeedError::DisallowedAuthority(_))
        ));
        let with_userinfo =
            url::Url::parse("https://user:pass@www.forexlive.com/feed/orders").unwrap();
        assert!(matches!(
            validate_public_feed_url(&with_userinfo),
            Err(FeedError::DisallowedAuthority(_))
        ));
    }

    #[test]
    fn unreleased_actual_never_coerces_to_zero_surprise_and_suffixed_numbers_parse() {
        // Empty, entity-nbsp, dash, N/A MUST return (None, "") and NEVER Some(0.0)
        for empty_like in ["", "   ", "&nbsp;", "\u{00a0}", "-", "--", "N/A", "n/a", "Tentative"] {
            let (val, unit) = parse_macro_number_with_unit(empty_like);
            assert_eq!(
                val, None,
                "unreleased token '{empty_like}' must NEVER coerce to Some(0.0)"
            );
            assert_eq!(unit, "");
        }

        // Suffixed numbers preserve scale & unit
        assert_eq!(
            parse_macro_number_with_unit("254K"),
            (Some(254.0), "K".to_string())
        );
        assert_eq!(
            parse_macro_number_with_unit("+200k"),
            (Some(200.0), "K".to_string())
        );
        assert_eq!(
            parse_macro_number_with_unit("-0.3%"),
            (Some(-0.3), "%".to_string())
        );
        assert_eq!(
            parse_macro_number_with_unit("$1,250.5B"),
            (Some(1250.5), "B".to_string())
        );

        // Cross-unit K/M/B surprise normalization: 1.2M actual vs 950K forecast -> +250.0 in "K"
        let (cross_delta, cross_unit) =
            compute_macro_surprise(Some(1.2), "M", Some(950.0), "K").unwrap();
        assert!((cross_delta - 250.0).abs() < 1e-9);
        assert_eq!(cross_unit, "K");
        assert_eq!(compute_macro_surprise(None, "", Some(200.0), "K"), None);

        // ForexFactory JSON golden fixture: item 0 has actual: "" (unreleased)
        let ff = parse_forexfactory_calendar_json(FF_WEEKLY_FIXTURE, 1_796_130_000_000).unwrap();
        assert_eq!(ff.len(), 3);
        assert_eq!(ff[0].title, "ISM Manufacturing PMI");
        assert_eq!(ff[0].country, "USD");
        assert_eq!(ff[0].impact, CalendarImpact::High);
        assert_eq!(ff[0].actual_value, None);
        assert_eq!(ff[0].forecast_value, Some(47.7));
        assert_eq!(ff[0].previous_value, Some(46.5));
        assert_eq!(ff[0].surprise_vs_forecast(), None);
        // 2026-12-01T10:00:00-05:00 == 2026-12-01T15:00:00Z
        assert_eq!(ff[0].release_time_ms, 1_796_137_200_000);

        // Item 1: Core CPI m/m with negative percentages (-0.3% vs -0.1% -> -0.2%)
        assert_eq!(ff[1].actual_value, Some(-0.3));
        assert_eq!(ff[1].unit, "%");
        let (cpi_surprise, cpi_unit) = ff[1].surprise_vs_forecast().unwrap();
        assert!((cpi_surprise - (-0.2)).abs() < 1e-9);
        assert_eq!(cpi_unit, "%");

        // Myfxbook Calendar RSS golden fixture: CDATA NFP (254K vs 200K -> +54K) + HTML-escaped ECB (&nbsp; actual -> None)
        let mfx =
            parse_myfxbook_calendar_rss(MYFXBOOK_CALENDAR_FIXTURE, 1_796_391_000_000).unwrap();
        assert_eq!(mfx.len(), 2);
        assert_eq!(mfx[0].country, "USD");
        assert_eq!(mfx[0].title, "Non-Farm Payrolls");
        assert_eq!(mfx[0].impact, CalendarImpact::High);
        assert_eq!(mfx[0].previous_value, Some(227.0));
        assert_eq!(mfx[0].forecast_value, Some(200.0));
        assert_eq!(mfx[0].actual_value, Some(254.0));
        assert_eq!(mfx[0].unit, "K");
        let (nfp_surprise, nfp_unit) = mfx[0].surprise_vs_forecast().unwrap();
        assert!((nfp_surprise - 54.0).abs() < 1e-9);
        assert_eq!(nfp_unit, "K");

        assert_eq!(mfx[1].country, "EUR");
        assert_eq!(mfx[1].title, "ECB Interest Rate Decision");
        assert_eq!(mfx[1].impact, CalendarImpact::High);
        assert_eq!(mfx[1].forecast_value, Some(3.0));
        assert_eq!(mfx[1].actual_value, None);
        assert_eq!(mfx[1].surprise_vs_forecast(), None);
    }

    #[test]
    fn rss_and_atom_rdf_headlines_parse_across_all_drive_fed_and_ecb_formats() {
        let rss_v2 = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0">
          <channel>
            <item>
              <title><![CDATA[ForexLive NY FX wrap: EUR/USD bids hold 1.0480]]></title>
              <link>https://www.investinglive.com/news/ny-fx-wrap-20261229/</link>
              <pubDate>Tue, 29 Dec 2026 12:00:00 GMT</pubDate>
              <description><![CDATA[<p>Dollar steady ahead of NY cut.</p><li>EUR/USD bids at 1.0480 (EUR 500m)</li>]]></description>
            </item>
          </channel>
        </rss>"#;

        let fed_atom = r#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <title>Federal Reserve Monetary Policy</title>
          <entry>
            <id>https://www.federalreserve.gov/newsevents/pressreleases/monetary20261216a.htm</id>
            <title>Federal Reserve issues FOMC statement</title>
            <link rel="alternate" href="https://www.federalreserve.gov/newsevents/pressreleases/monetary20261216a.htm"/>
            <updated>2026-12-16T19:00:00Z</updated>
            <summary>Committee decides to maintain the target range for the federal funds rate.</summary>
          </entry>
        </feed>"#;

        let ecb_rdf = r#"<?xml version="1.0" encoding="utf-8"?>
        <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/">
          <channel rdf:about="https://www.ecb.europa.eu/rss/press.html">
            <title>ECB Press Releases</title>
          </channel>
          <item rdf:about="https://www.ecb.europa.eu/press/pr/date/2026/html/ecb.mp261217.en.html">
            <title>Monetary policy decisions</title>
            <link>https://www.ecb.europa.eu/press/pr/date/2026/html/ecb.mp261217.en.html</link>
            <description>The Governing Council today decided to keep key ECB interest rates unchanged.</description>
            <dc:date>2026-12-17T13:15:00+01:00</dc:date>
          </item>
        </rdf:RDF>"#;

        let h_rss =
            parse_rss_headlines(rss_v2, "forexlive_sessionwraps", "SESSION_WRAPS", 1_798_546_000_000)
                .unwrap();
        assert_eq!(h_rss.len(), 1);
        assert_eq!(
            h_rss[0].title,
            "ForexLive NY FX wrap: EUR/USD bids hold 1.0480"
        );
        assert_eq!(
            h_rss[0].link,
            "https://www.investinglive.com/news/ny-fx-wrap-20261229/"
        );
        assert!(h_rss[0].summary.contains("EUR/USD bids at 1.0480"));

        let h_atom =
            parse_rss_headlines(fed_atom, "fed_press_monetary", "CENTRAL_BANK", 1_798_546_000_000)
                .unwrap();
        assert_eq!(h_atom.len(), 1);
        assert_eq!(h_atom[0].title, "Federal Reserve issues FOMC statement");
        assert_eq!(
            h_atom[0].link,
            "https://www.federalreserve.gov/newsevents/pressreleases/monetary20261216a.htm"
        );
        assert_eq!(h_atom[0].published_at_ms, 1_797_447_600_000);

        let h_rdf =
            parse_rss_headlines(ecb_rdf, "ecb_press", "CENTRAL_BANK", 1_798_546_000_000).unwrap();
        assert_eq!(h_rdf.len(), 1);
        assert_eq!(h_rdf[0].title, "Monetary policy decisions");
        assert_eq!(
            h_rdf[0].link,
            "https://www.ecb.europa.eu/press/pr/date/2026/html/ecb.mp261217.en.html"
        );
        assert_eq!(h_rdf[0].published_at_ms, 1_797_509_700_000);

        // Non-XML or non-feed XML must fail closed
        assert!(parse_rss_headlines("not valid xml <<<", "bad", "NEWS", 1000).is_err());
        assert!(parse_rss_headlines("<html><body>403</body></html>", "bad", "NEWS", 1000).is_err());
    }

    #[test]
    fn orderflow_extractor_maps_exact_symbols_and_separates_nq_nas100_and_gc_xauusd() {
        let headlines = vec![
            LiveNewsHeadline {
                headline_id: "h1".into(),
                source_id: "forexlive_orders".into(),
                category: "ORDERS".into(),
                title: "EUR/USD orderboard: resting bids at 1.0480 (EUR 500m), heavy offers at 1.0550, stops below 1.0460".into(),
                summary: "GBP/USD bids seen at 1.2580; USD/JPY Kampo offers at 157.50 ($800m)".into(),
                link: "https://www.investinglive.com/orders/1".into(),
                published_at_ms: 1_798_540_000_000,
                fetched_at_ms: 1_798_540_100_000,
                ..Default::default()
            },
            LiveNewsHeadline {
                headline_id: "h2".into(),
                source_id: "forexlive_orders".into(),
                category: "ORDERS".into(),
                title: "FX option expiries for 29 December 10am NY cut".into(),
                summary: "EUR/USD: 1.0500 (EUR 1.4bn)\nUSD/JPY: 157.00 ($1.1bn)".into(),
                link: "https://www.investinglive.com/orders/2".into(),
                published_at_ms: 1_798_541_000_000,
                fetched_at_ms: 1_798_541_100_000,
                ..Default::default()
            },
            LiveNewsHeadline {
                headline_id: "h3".into(),
                source_id: "forexlive_technicalanalysis".into(),
                category: "TECHNICAL_ANALYSIS".into(),
                title: "Metals & indices orderflow: Spot gold bids at 2635.50 vs GC gold futures offers at 2658.20".into(),
                summary: "NQ resting bids at 21450.00 with stops below 21380.00; Nasdaq 100 (NAS100) offers at 21420.50; YM bids at 43250 vs Dow US30 offers at 43400".into(),
                link: "https://www.investinglive.com/technicalanalysis/3".into(),
                published_at_ms: 1_798_542_000_000,
                fetched_at_ms: 1_798_542_100_000,
                ..Default::default()
            },
        ];

        let levels = extract_institutional_orderflow_levels(&headlines);
        let find = |sym: &str, kind: OrderFlowLevelKind, price: f64| {
            levels.iter().find(|l| {
                l.symbol == sym && l.kind == kind && (l.price - price).abs() < 1e-4
            })
        };

        let eur_bid = find("EURUSD", OrderFlowLevelKind::RestingBid, 1.0480)
            .expect("EURUSD resting bid 1.0480");
        assert_eq!(eur_bid.size_text.as_deref(), Some("EUR 500m"));
        assert!(find("EURUSD", OrderFlowLevelKind::RestingOffer, 1.0550).is_some());
        assert!(find("EURUSD", OrderFlowLevelKind::StopCluster, 1.0460).is_some());
        assert!(find("GBPUSD", OrderFlowLevelKind::RestingBid, 1.2580).is_some());
        let jpy_offer = find("USDJPY", OrderFlowLevelKind::RestingOffer, 157.50)
            .expect("USDJPY offer 157.50");
        assert_eq!(jpy_offer.size_text.as_deref(), Some("$800m"));

        // NY-cut option expiries preserve strike & size without treating "1.4bn" or "29" as prices
        let eur_opt = find("EURUSD", OrderFlowLevelKind::NyCutOptionExpiry, 1.0500)
            .expect("EURUSD NY cut 1.0500");
        assert_eq!(eur_opt.size_text.as_deref(), Some("EUR 1.4bn"));
        let jpy_opt = find("USDJPY", OrderFlowLevelKind::NyCutOptionExpiry, 157.00)
            .expect("USDJPY NY cut 157.00");
        assert_eq!(jpy_opt.size_text.as_deref(), Some("$1.1bn"));

        // Strict basis & contract separation: XAUUSD != GC, NQ != NAS100, YM != US30
        assert!(find("XAUUSD", OrderFlowLevelKind::RestingBid, 2635.50).is_some());
        assert!(find("GC", OrderFlowLevelKind::RestingBid, 2635.50).is_none());
        assert!(find("GC", OrderFlowLevelKind::RestingOffer, 2658.20).is_some());
        assert!(find("XAUUSD", OrderFlowLevelKind::RestingOffer, 2658.20).is_none());

        assert!(find("NQ", OrderFlowLevelKind::RestingBid, 21450.00).is_some());
        assert!(find("NQ", OrderFlowLevelKind::StopCluster, 21380.00).is_some());
        assert!(find("NAS100", OrderFlowLevelKind::RestingBid, 21450.00).is_none());
        assert!(find("NAS100", OrderFlowLevelKind::RestingOffer, 21420.50).is_some());
        assert!(find("NQ", OrderFlowLevelKind::RestingOffer, 21420.50).is_none());
        // Must never extract "100" from "Nasdaq 100" as a NAS100 price
        assert!(levels.iter().all(|l| !(l.symbol == "NAS100" && l.price < 1000.0)));

        assert!(find("YM", OrderFlowLevelKind::RestingBid, 43250.0).is_some());
        assert!(find("US30", OrderFlowLevelKind::RestingOffer, 43400.0).is_some());
    }

    #[test]
    fn yahoo_v8_chart_parser_drops_incomplete_and_null_bars_flags_rollover_and_derives_causal_mtf() {
        // Build 8 closed M5 bars (40 minutes: 13:00..13:40 -> 2 complete M15 buckets [13:00..13:15, 13:15..13:30]
        // plus 2 closed M5 bars in [13:30..13:40] whose M15 bucket 13:30..13:45 is NOT yet closed at 13:41!),
        // 1 null-OHLC bar, and 1 incomplete right-edge M5 bar opening at 13:40 (closes at 13:45 > now_ms 13:41).
        let base_sec: i64 = 1_798_549_200; // 2026-12-29T13:00:00Z (divisible by 900 & 1800)
        let now_ms: i64 = (base_sec + 41 * 60) * 1000; // 13:41:00Z

        let m5_json = serde_json::json!({
            "chart": {
                "result": [{
                    "meta": {
                        "symbol": "GC=F",
                        "exchangeTimezoneName": "America/New_York",
                        "dataGranularity": "5m"
                    },
                    "timestamp": [
                        base_sec,
                        base_sec + 300,
                        base_sec + 600,
                        base_sec + 900,
                        base_sec + 1200,
                        base_sec + 1500,
                        base_sec + 1800,
                        base_sec + 1950, // null bar slot
                        base_sec + 2100,
                        base_sec + 2400  // opens 13:40 -> closes 13:45 > now_ms (13:41) -> MUST BE DROPPED
                    ],
                    "indicators": {
                        "quote": [{
                            "open":   [2640.0, 2641.0, 2642.0, 2643.0, 2644.0, 2645.0, 2890.0, null, 2892.0, 2895.0],
                            "high":   [2642.0, 2643.0, 2644.0, 2645.0, 2646.0, 2647.0, 2895.0, null, 2896.0, 2999.0],
                            "low":    [2639.5, 2640.5, 2641.5, 2642.5, 2643.5, 2644.5, 2888.0, null, 2890.0, 2890.0],
                            "close":  [2641.0, 2642.0, 2643.0, 2644.0, 2645.0, 2646.0, 2892.0, null, 2894.0, 2998.0],
                            "volume": [100,    110,    120,    130,    140,    150,    300,    null, 210,    50]
                        }]
                    }
                }],
                "error": null
            }
        })
        .to_string();

        let parsed_m5 =
            parse_yahoo_v8_chart_json(&m5_json, "GC", Timeframe::M5, now_ms).unwrap();
        assert_eq!(parsed_m5.canonical_symbol, "GC");
        assert_eq!(parsed_m5.upstream_ticker, "GC=F");
        assert_eq!(parsed_m5.candles.len(), 8);
        assert_eq!(parsed_m5.dropped_null_or_invalid_bars, 1);
        assert_eq!(parsed_m5.dropped_incomplete_bars, 1);
        // 2646.0 -> 2890.0 is +9.22% > 8% contract rollover jump: flagged without panicking!
        assert!(parsed_m5.rollover_jump_warning);
        assert!(parsed_m5.max_bar_to_bar_jump_pct > 8.0);
        assert!(parsed_m5
            .candles
            .iter()
            .all(|c| c.is_closed && !c.is_synthetic && c.close_time_ms <= now_ms && c.symbol == "GC"));

        // 8 H1 bars (spanning 2 complete H4 buckets) with null FX-style volumes -> volume defaults to 0
        let h1_base_sec: i64 = 1_798_502_400; // aligned to 4h (14400s)
        let h1_ts: Vec<i64> = (0..8).map(|i| h1_base_sec + i * 3600).collect();
        let h1_json = serde_json::json!({
            "chart": {
                "result": [{
                    "meta": { "symbol": "GC=F", "dataGranularity": "60m" },
                    "timestamp": h1_ts,
                    "indicators": {
                        "quote": [{
                            "open":   [2630.0, 2631.0, 2632.0, 2633.0, 2634.0, 2635.0, 2636.0, 2637.0],
                            "high":   [2632.0, 2633.0, 2634.0, 2635.0, 2636.0, 2637.0, 2638.0, 2639.0],
                            "low":    [2629.0, 2630.0, 2631.0, 2632.0, 2633.0, 2634.0, 2635.0, 2636.0],
                            "close":  [2631.0, 2632.0, 2633.0, 2634.0, 2635.0, 2636.0, 2637.0, 2638.0],
                            "volume": [null, null, null, null, null, null, null, null]
                        }]
                    }
                }],
                "error": null
            }
        })
        .to_string();
        let parsed_h1 =
            parse_yahoo_v8_chart_json(&h1_json, "GC", Timeframe::H1, now_ms).unwrap();
        assert_eq!(parsed_h1.candles.len(), 8);
        assert!(parsed_h1.candles.iter().all(|c| c.volume == dec!(0)));

        // 30 D1 bars (much deeper history than 5d M5!)
        let d1_base_sec: i64 = base_sec - 35 * 86_400;
        let d1_ts: Vec<i64> = (0..30).map(|i| d1_base_sec + i * 86_400).collect();
        let d1_vals: Vec<f64> = (0..30).map(|i| 2580.0 + i as f64 * 2.0).collect();
        let d1_highs: Vec<f64> = d1_vals.iter().map(|v| v + 8.0).collect();
        let d1_lows: Vec<f64> = d1_vals.iter().map(|v| v - 6.0).collect();
        let d1_closes: Vec<f64> = d1_vals.iter().map(|v| v + 1.5).collect();
        let d1_vols: Vec<i64> = vec![12_000; 30];
        let d1_json = serde_json::json!({
            "chart": {
                "result": [{
                    "meta": { "symbol": "GC=F", "dataGranularity": "1d" },
                    "timestamp": d1_ts,
                    "indicators": {
                        "quote": [{
                            "open": d1_vals,
                            "high": d1_highs,
                            "low": d1_lows,
                            "close": d1_closes,
                            "volume": d1_vols
                        }]
                    }
                }],
                "error": null
            }
        })
        .to_string();
        let parsed_d1 =
            parse_yahoo_v8_chart_json(&d1_json, "GC", Timeframe::D1, now_ms).unwrap();
        assert_eq!(parsed_d1.candles.len(), 30);

        let bundle =
            build_live_mtf_bundle_from_series("GC", parsed_m5, parsed_h1, parsed_d1, now_ms);
        // Only the 2 complete M15 buckets (13:00..13:15 and 13:15..13:30) and 1 complete M30 bucket (13:00..13:30) may be emitted!
        assert_eq!(bundle.m15_bars.len(), 2);
        assert_eq!(bundle.m30_bars.len(), 1);
        assert_eq!(bundle.h4_bars.len(), 2);
        assert_eq!(bundle.d1_bars.len(), 30);
        assert!(bundle.rollover_jump_warning);
        assert!(bundle
            .m15_bars
            .iter()
            .chain(bundle.m30_bars.iter())
            .chain(bundle.h4_bars.iter())
            .all(|c| c.is_closed && c.close_time_ms <= now_ms));

        // Hydrating a MarketDigitalTwin preserves all 30 D1 bars & positions clock at latest closed M5 bar!
        let twin = MarketDigitalTwin::from_live_mtf_bundle(&bundle, 0).unwrap();
        assert_eq!(twin.visible_bars(Timeframe::D1).len(), 30);
        assert_eq!(twin.visible_bars(Timeframe::H4).len(), 2);
        assert_eq!(twin.visible_bars(Timeframe::M5).len(), 8);
    }

    #[tokio::test]
    async fn spot_vs_futures_ticker_resolution_and_streaming_body_cap_and_partial_feed_resilience() {
        // Direct Yahoo tickers for the 9 live symbols
        assert_eq!(resolve_yahoo_chart_ticker("EURUSD"), Ok("EURUSD=X"));
        assert_eq!(resolve_yahoo_chart_ticker("GBPUSD"), Ok("GBPUSD=X"));
        assert_eq!(resolve_yahoo_chart_ticker("USDJPY"), Ok("USDJPY=X"));
        assert_eq!(resolve_yahoo_chart_ticker("GC"), Ok("GC=F"));
        assert_eq!(resolve_yahoo_chart_ticker("SI"), Ok("SI=F"));
        assert_eq!(resolve_yahoo_chart_ticker("NQ"), Ok("NQ=F"));
        assert_eq!(resolve_yahoo_chart_ticker("YM"), Ok("YM=F"));
        assert_eq!(resolve_yahoo_chart_ticker("US30"), Ok("^DJI"));
        assert_eq!(resolve_yahoo_chart_ticker("NAS100"), Ok("^NDX"));

        // Spot / micro symbols without a direct public spot feed fail closed with proxy_symbol
        assert_eq!(
            resolve_yahoo_chart_ticker("XAUUSD"),
            Err(FeedError::NoDirectPublicSpotFeed {
                symbol: "XAUUSD".into(),
                proxy_symbol: "GC".into(),
            })
        );
        assert_eq!(
            resolve_yahoo_chart_ticker("XAGUSD"),
            Err(FeedError::NoDirectPublicSpotFeed {
                symbol: "XAGUSD".into(),
                proxy_symbol: "SI".into(),
            })
        );
        assert_eq!(
            resolve_yahoo_chart_ticker("MNQ"),
            Err(FeedError::NoDirectPublicSpotFeed {
                symbol: "MNQ".into(),
                proxy_symbol: "NQ".into(),
            })
        );

        let client = LivePublicFeedClient::new().unwrap();
        // Verify dyn MarketFeedAdapter object safety
        let dyn_adapter: Arc<dyn MarketFeedAdapter> = Arc::new(client.clone());
        assert_eq!(
            dyn_adapter
                .fetch_live_mtf_bars("XAUUSD", DeploymentMode::DesktopLocal, Some(true))
                .await,
            Err(FeedError::NoDirectPublicSpotFeed {
                symbol: "XAUUSD".into(),
                proxy_symbol: "GC".into(),
            })
        );

        // 2 MiB streaming body cap aborts before UTF-8 decoding
        let ok_text = decode_capped_utf8_chunks(
            Some(11),
            [b"hello ".as_slice(), b"world".as_slice()],
            MAX_FEED_BODY_BYTES,
        )
        .unwrap();
        assert_eq!(ok_text, "hello world");

        let oversized_header = decode_capped_utf8_chunks(
            Some((MAX_FEED_BODY_BYTES as u64) + 1),
            [b"tiny".as_slice()],
            MAX_FEED_BODY_BYTES,
        );
        assert_eq!(
            oversized_header,
            Err(FeedError::ResponseTooLarge {
                max_bytes: MAX_FEED_BODY_BYTES
            })
        );

        let chunk_1mb = vec![b'a'; 1024 * 1024 + 512];
        // Include invalid UTF-8 in the chunk that exceeds 2 MiB to prove abort occurs BEFORE UTF-8 decoding
        let mut chunk_overflow = vec![b'b'; 1024 * 1024];
        chunk_overflow.push(0xFF);
        let oversized_stream = decode_capped_utf8_chunks(
            None,
            [chunk_1mb.as_slice(), chunk_overflow.as_slice()],
            MAX_FEED_BODY_BYTES,
        );
        assert_eq!(
            oversized_stream,
            Err(FeedError::ResponseTooLarge {
                max_bytes: MAX_FEED_BODY_BYTES
            })
        );

        // Graceful partial-source resilience across all Drive + Fed/ECB endpoints:
        // Simulate ECB returning HTTP 503 while ForexFactory, Myfxbook, ForexLive, and Fed succeed!
        let bundle = client
            .fetch_all_drive_news_with_transport(
                DeploymentMode::DesktopLocal,
                Some(true),
                1_798_546_000_000,
                |url| async move {
                    if url.contains("ff_calendar_thisweek.json") {
                        Ok((200, FF_WEEKLY_FIXTURE.to_string()))
                    } else if url.contains("forex-economic-calendar-events") {
                        Ok((200, MYFXBOOK_CALENDAR_FIXTURE.to_string()))
                    } else if url.contains("federalregister.gov") {
                        Ok((200, r#"{"count":0,"results":[]}"#.to_string()))
                    } else if url.contains("ecb.europa.eu") {
                        Err(FeedError::HttpStatus {
                            url,
                            status: 503,
                        })
                    } else {
                        let rss = r#"<?xml version="1.0" encoding="UTF-8"?>
                        <rss version="2.0"><channel><item>
                          <title>EUR/USD resting bids at 1.0490 (EUR 600m)</title>
                          <link>https://www.investinglive.com/orders/live</link>
                          <pubDate>Tue, 29 Dec 2026 12:30:00 GMT</pubDate>
                          <description>Orderboard update</description>
                        </item></channel></rss>"#;
                        Ok((200, rss.to_string()))
                    }
                },
            )
            .await
            .unwrap();

        assert_eq!(bundle.forexfactory_items.len(), 3);
        assert_eq!(bundle.myfxbook_items.len(), 2);
        assert!(!bundle.headlines.is_empty());
        assert!(!bundle.orderflow_levels.is_empty());
        let ecb_health = bundle
            .source_health
            .iter()
            .find(|h| h.url.contains("ecb.europa.eu"))
            .expect("ecb source health entry");
        assert!(!ecb_health.ok);
        assert_eq!(ecb_health.http_status, Some(503));
        assert!(bundle.source_health.iter().filter(|h| h.ok).count() >= 10);
    }

    #[test]
    fn yahoo_url_encoding_malformed_payloads_incompatible_units_and_zero_prod_unwraps() {
        // Caret index tickers (^DJI, ^NDX) build valid allowlisted HTTPS URLs
        for (sym, ticker) in LIVE_PUBLIC_YAHOO_SYMBOLS {
            assert_eq!(PublicChartFeedAdapter::resolve_ticker(sym), Ok(*ticker));
            let u = PublicChartFeedAdapter::build_yahoo_chart_url(ticker, "5m", "5d").unwrap();
            assert_eq!(validate_public_feed_url(&u), Ok(()));
            assert_eq!(u.host_str(), Some("query1.finance.yahoo.com"));
        }

        // Incompatible units (% vs K) never produce nonsensical subtraction
        assert_eq!(compute_macro_surprise(Some(3.0), "%", Some(200.0), "K"), None);

        // Malformed ForexFactory JSON and Yahoo v8 API errors fail closed cleanly
        assert!(parse_forexfactory_calendar_json("{not_an_array: true}", 1000).is_err());
        let yahoo_err = r#"{"chart":{"result":null,"error":{"code":"Not Found","description":"No data"}}}"#;
        assert!(parse_yahoo_v8_chart_json(yahoo_err, "GC", Timeframe::M5, 1_798_549_200_000).is_err());
        assert_eq!(
            parse_yahoo_v8_chart_json(yahoo_err, "NASDAQ_UNRESOLVED", Timeframe::M5, 1_798_549_200_000),
            Err(FeedError::UnsupportedSymbol("NASDAQ_UNRESOLVED".into()))
        );

        // Enforce zero .unwrap() and zero .expect() in non-test production code of live_feeds.rs
        let src = include_str!("live_feeds.rs");
        let prod_src = src.split("#[cfg(test)]").next().unwrap_or("");
        for (idx, line) in prod_src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            assert!(
                !code.contains(".unwrap(") && !code.contains(".expect("),
                "forbidden .unwrap()/.expect() in production live_feeds.rs line {}: {}",
                idx + 1,
                line.trim()
            );
        }
    }

    #[test]
    fn fix_round1_utf8_char_boundaries_never_panic_in_macro_numbers_or_myfxbook_titles() {
        // Multi-byte UTF-8 straddling byte index 3, 4, or 5 must never panic!
        assert_eq!(parse_macro_number_with_unit("Prév."), (None, String::new()));
        assert_eq!(parse_macro_number_with_unit("1.5‰"), (None, String::new()));
        assert_eq!(parse_macro_number_with_unit("€"), (None, String::new()));
        assert_eq!(
            parse_macro_number_with_unit("€250K"),
            (Some(250.0), "K".to_string())
        );
        assert_eq!(
            parse_macro_number_with_unit("USD 45.2M"),
            (Some(45.2), "M".to_string())
        );
        assert_eq!(
            parse_macro_number_with_unit("+25bps"),
            (Some(25.0), "bps".to_string())
        );
        assert_eq!(
            parse_macro_number_with_unit("-50BP"),
            (Some(-50.0), "bps".to_string())
        );

        let multibyte_mfx_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0">
          <channel>
            <item>
              <title>10€ Bond Auction</title>
              <link>https://www.myfxbook.com/forex-economic-calendar/euro-area/bond-auction</link>
              <pubDate>Thu, 17 Dec 2026 10:00:00 GMT</pubDate>
              <description><![CDATA[
                <table>
                  <tr><td>Time left</td><td>Impact</td><td>Previous</td><td>Consensus</td><td>Actual</td></tr>
                  <tr><td>0m</td><td>Low</td><td>Prév.</td><td>1.5‰</td><td>2.45%</td></tr>
                </table>
              ]]></description>
            </item>
            <item>
              <title>日本銀行 Policy Rate</title>
              <link>https://www.myfxbook.com/forex-economic-calendar/japan/boj-policy-rate</link>
              <pubDate>Fri, 18 Dec 2026 03:00:00 GMT</pubDate>
              <description><![CDATA[
                <table>
                  <tr><td>Time left</td><td>Impact</td><td>Previous</td><td>Consensus</td><td>Actual</td></tr>
                  <tr><td>1h</td><td>High</td><td>0.25%</td><td>0.50%</td><td></td></tr>
                </table>
              ]]></description>
            </item>
          </channel>
        </rss>"#;

        let items = parse_myfxbook_calendar_rss(multibyte_mfx_xml, 1_798_546_000_000).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "10€ Bond Auction");
        assert_eq!(items[0].country, "EUR");
        assert_eq!(items[0].previous_value, None);
        assert_eq!(items[0].forecast_value, None);
        assert_eq!(items[0].actual_value, Some(2.45));
        assert_eq!(items[1].title, "日本銀行 Policy Rate");
        assert_eq!(items[1].country, "JPY");
        assert_eq!(items[1].actual_value, None);
    }

    #[test]
    fn fix_round1_orderflow_extractor_preserves_thousands_commas_and_multi_level_lists() {
        let headlines = vec![
            LiveNewsHeadline {
                headline_id: "comma_1".into(),
                source_id: "forexlive_orders".into(),
                category: "ORDERS".into(),
                title: "Spot gold bids at 2,635.50 vs GC gold futures offers at 2,750.00".into(),
                summary: "NQ resting bids at 21,450.00 (USD 1,500m) with stops below 21,380.00; US30 offers at 43,400".into(),
                link: "https://www.investinglive.com/orders/comma-1".into(),
                published_at_ms: 1_798_543_000_000,
                fetched_at_ms: 1_798_543_100_000,
                ..Default::default()
            },
            LiveNewsHeadline {
                headline_id: "comma_2".into(),
                source_id: "forexlive_orders".into(),
                category: "ORDERS".into(),
                title: "EUR/USD resting bids at 1.0480 (EUR 500m), 1.0450 and 1.0420/1.0400".into(),
                summary: "FX option expiries for 10am NY cut: EUR/USD 1.0500 (EUR 1,250m), 1.0550 (EUR 850m)".into(),
                link: "https://www.investinglive.com/orders/comma-2".into(),
                published_at_ms: 1_798_544_000_000,
                fetched_at_ms: 1_798_544_100_000,
                ..Default::default()
            },
        ];

        let levels = extract_institutional_orderflow_levels(&headlines);
        let find = |sym: &str, kind: OrderFlowLevelKind, price: f64| {
            levels
                .iter()
                .find(|l| l.symbol == sym && l.kind == kind && (l.price - price).abs() < 1e-4)
        };

        // Must preserve 2,635.50 and 2,750.00 (NEVER corrupt to 635.50 or 750.00!)
        assert!(find("XAUUSD", OrderFlowLevelKind::RestingBid, 2635.50).is_some());
        assert!(find("XAUUSD", OrderFlowLevelKind::RestingBid, 635.50).is_none());
        assert!(find("GC", OrderFlowLevelKind::RestingOffer, 2750.00).is_some());
        assert!(find("GC", OrderFlowLevelKind::RestingOffer, 750.00).is_none());

        // Must preserve 21,450.00 (with comma-grouped size "USD 1,500m"), 21,380.00, and 43,400
        let nq_bid = find("NQ", OrderFlowLevelKind::RestingBid, 21450.00)
            .expect("NQ resting bid 21,450.00");
        assert_eq!(nq_bid.size_text.as_deref(), Some("USD 1,500m"));
        assert!(find("NQ", OrderFlowLevelKind::StopCluster, 21380.00).is_some());
        assert!(find("US30", OrderFlowLevelKind::RestingOffer, 43400.0).is_some());

        // Multi-level comma/and/slash lists extract every level with accurate per-level size attribution
        let eur_10480 = find("EURUSD", OrderFlowLevelKind::RestingBid, 1.0480)
            .expect("EURUSD bid 1.0480");
        assert_eq!(eur_10480.size_text.as_deref(), Some("EUR 500m"));
        let eur_10450 = find("EURUSD", OrderFlowLevelKind::RestingBid, 1.0450)
            .expect("EURUSD bid 1.0450");
        assert_eq!(eur_10450.size_text, None);
        assert!(find("EURUSD", OrderFlowLevelKind::RestingBid, 1.0420).is_some());
        assert!(find("EURUSD", OrderFlowLevelKind::RestingBid, 1.0400).is_some());

        let opt_10500 = find("EURUSD", OrderFlowLevelKind::NyCutOptionExpiry, 1.0500)
            .expect("EURUSD expiry 1.0500");
        assert_eq!(opt_10500.size_text.as_deref(), Some("EUR 1,250m"));
        let opt_10550 = find("EURUSD", OrderFlowLevelKind::NyCutOptionExpiry, 1.0550)
            .expect("EURUSD expiry 1.0550");
        assert_eq!(opt_10550.size_text.as_deref(), Some("EUR 850m"));
    }

    #[test]
    fn fix_round1_xml_multi_date_nested_source_and_media_namespace_do_not_collide() {
        let fetched_at_ms = 1_799_000_000_000i64;

        let atom_with_source_and_dual_dates = r#"<?xml version="1.0" encoding="utf-8"?>
        <feed xmlns="http://www.w3.org/2005/Atom">
          <title>Federal Reserve Press</title>
          <entry>
            <source>
              <id>https://www.federalreserve.gov/feeds/source</id>
              <title>Nested Source Title Should Be Ignored</title>
              <updated>2020-01-01T00:00:00Z</updated>
            </source>
            <id>https://www.federalreserve.gov/newsevents/pressreleases/monetary20261216a.htm</id>
            <updated>2026-12-20T18:00:00Z</updated>
            <published>2026-12-16T19:00:00Z</published>
            <title>FOMC December Statement</title>
            <link rel="alternate" href="https://www.federalreserve.gov/newsevents/pressreleases/monetary20261216a.htm"/>
            <summary>Target range maintained.</summary>
          </entry>
        </feed>"#;

        let atom_items = parse_rss_headlines(
            atom_with_source_and_dual_dates,
            "fed_press_monetary",
            "CENTRAL_BANK",
            fetched_at_ms,
        )
        .unwrap();
        assert_eq!(atom_items.len(), 1);
        assert_eq!(atom_items[0].title, "FOMC December Statement");
        // Must equal <published> 2026-12-16T19:00:00Z (1_797_447_600_000), NOT <updated> and NOT fetched_at_ms!
        assert_eq!(atom_items[0].published_at_ms, 1_797_447_600_000);

        let rss_with_media_and_dc_date = r#"<?xml version="1.0" encoding="UTF-8"?>
        <rss version="2.0" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:media="http://search.yahoo.com/mrss/">
          <channel>
            <item>
              <media:title>Thumbnail Chart Caption</media:title>
              <media:description>Thumbnail Alt Description</media:description>
              <title>ForexLive Orders Wrap</title>
              <link>https://www.investinglive.com/orders/wrap-1229/</link>
              <pubDate>Tue, 29 Dec 2026 12:00:00 GMT</pubDate>
              <dc:date>2026-12-29T12:05:00Z</dc:date>
              <description>Clean institutional orderboard body.</description>
            </item>
          </channel>
        </rss>"#;

        let rss_items = parse_rss_headlines(
            rss_with_media_and_dc_date,
            "forexlive_orders",
            "ORDERS",
            fetched_at_ms,
        )
        .unwrap();
        assert_eq!(rss_items.len(), 1);
        assert_eq!(rss_items[0].title, "ForexLive Orders Wrap");
        assert_eq!(rss_items[0].summary, "Clean institutional orderboard body.");
        // Must equal <pubDate> Tue, 29 Dec 2026 12:00:00 GMT (1_798_545_600_000), NOT concatenated -> fetched_at_ms!
        assert_eq!(rss_items[0].published_at_ms, 1_798_545_600_000);
    }

    #[test]
    fn presidential_federal_register_x_official_and_platform_fast_edge_classification_work() {
        let fetched_at_ms = 1_798_550_000_000i64;
        let fed_reg_json = r#"{
            "count": 2,
            "results": [
                {
                    "title": "Imposing Reciprocal Tariffs on Steel and Semiconductor Imports",
                    "type": "Presidential Document",
                    "abstract": "Executive Order modifying tariff schedules affecting US equities and bullion.",
                    "document_number": "2026-25999",
                    "html_url": "https://www.federalregister.gov/documents/2026/12/29/2026-25999/reciprocal-tariffs",
                    "publication_date": "2026-12-29"
                }
            ]
        }"#;
        let pres_items =
            parse_federal_register_presidential_json(fed_reg_json, fetched_at_ms).unwrap();
        assert_eq!(pres_items.len(), 1);
        assert_eq!(pres_items[0].platform_brand, "FEDERAL_REGISTER");
        assert_eq!(pres_items[0].shock_tier, "EXECUTIVE_TARIFF_SHOCK");
        assert!(pres_items[0].fast_edge_priority >= 90);
        assert!(pres_items[0].affected_symbols.contains(&"XAUUSD".to_string()));
        assert!(pres_items[0].affected_symbols.contains(&"US30".to_string()));

        let x_v2_json = r#"{
            "data": [
                {
                    "id": "1873456789012345678",
                    "created_at": "2026-12-29T14:00:00Z",
                    "text": "Major tariff and trade announcement coming at 2PM ET! Strong Dollar and Gold reserves."
                }
            ]
        }"#;
        let x_items = parse_official_x_v2_tweets_json(x_v2_json, "POTUS", fetched_at_ms).unwrap();
        assert_eq!(x_items.len(), 1);
        assert_eq!(x_items[0].platform_brand, "X_OFFICIAL");
        assert_eq!(x_items[0].shock_tier, "EXECUTIVE_TARIFF_SHOCK");
        assert!(x_items[0].link.contains("1873456789012345678"));

        // Verify all new official public hosts pass SSRF allowlist while x.com web scraping remains blocked
        assert!(validate_public_feed_url(
            &url::Url::parse("https://www.whitehouse.gov/news/feed/").unwrap()
        )
        .is_ok());
        assert!(validate_public_feed_url(
            &url::Url::parse("https://www.federalregister.gov/api/v1/documents.json").unwrap()
        )
        .is_ok());
        assert!(validate_public_feed_url(
            &url::Url::parse("https://api.x.com/2/tweets/search/recent").unwrap()
        )
        .is_ok());
        assert!(validate_public_feed_url(&url::Url::parse("https://x.com/POTUS").unwrap()).is_err());

        // Regression test: White House WordPress nav boilerplate ("All Presidential Actions Executive Orders")
        // on ceremonial articles must be stripped and NEVER trigger false-positive EXECUTIVE_TARIFF_SHOCK
        let ceremonial_xml = r#"<?xml version="1.0"?><rss version="2.0"><channel><item>
            <title>White House Christmas 2026: Volunteer Decorators and Performers</title>
            <link>https://www.whitehouse.gov/briefings-statements/2026/12/christmas/</link>
            <pubDate>Tue, 29 Dec 2026 22:41:00 GMT</pubDate>
            <description>Office of the First Lady White House Christmas 2026 Search Select Category All News Briefings &amp; Statements All Presidential Actions Executive Orders</description>
        </item></channel></rss>"#;
        let cer_items =
            parse_rss_headlines(ceremonial_xml, "whitehouse_presidential", "PRESIDENTIAL", fetched_at_ms)
                .unwrap();
        assert_eq!(cer_items.len(), 1);
        assert_eq!(cer_items[0].shock_tier, "MARKET_COMMENTARY");
        assert!(!cer_items[0].summary.contains("Search Select Category"));
    }
}


