//! Vesper "Unfair Edge" Live Intelligence Layer (`crates/supervisor/src/live_intel.rs`).
//!
//! Wires:
//! - Process-wide `PublicFeedCache` wrapping `Arc<dyn MarketFeedAdapter>` (`LivePublicFeedClient` in prod,
//!   deterministic offline mocks in tests) with TTL deduplication (`45s` news, `30s` MTF bars).
//! - Tenant-scoped `TenantLiveIntelSettings` (`SYNTHETIC_SANDBOX` | `LIVE_PUBLIC_DELAYED`,
//!   Red-Folder Blackout `T-15m..T+5m`, `strict_prop_blackout_lock`, `sniper_mode`).
//! - 6 authenticated `/api/intel/*` endpoints:
//!   - `GET /api/intel/suite`
//!   - `GET /api/intel/manipulation`
//!   - `GET /api/intel/radar`
//!   - `GET /api/intel/live-news`
//!   - `POST /api/intel/sync`
//!   - `POST /api/intel/feed-mode`
//! - Pure offline-WAL deterministic compute helpers reused by `traddy-mcp` (`32` tools, zero outbound sockets).

use crate::{
    build_live_account_state, lock_state, EnterpriseContext, EnterpriseRuntime, SharedSupervisor,
    SupervisorEngine, TenantState,
};
use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use traddy_domain::{Candle, DeploymentMode, InstrumentRegistry, InstrumentSpec, Quote, Timeframe};
use traddy_governance::{authorize, Permission};
use traddy_indicators::{
    CrystalBallEngine, CrystalBallSinReport, ManipulationAndStructureEngine,
    ManipulationToolkitReport, SinIccSniperMode, TonyApexVfiEngine, TonyVfiConfig, TonyVfiReport,
};
use traddy_market_data::live_feeds::{
    DriveNewsBundle, FeedError, FeedSourceHealth, InstitutionalOrderLevel, LiveNewsHeadline,
    LivePublicFeedClient, LiveSymbolMtfBundle, MarketFeedAdapter, LIVE_PUBLIC_YAHOO_SYMBOLS,
};
use traddy_market_data::resample_causal;
use traddy_risk::evaluate_funded_account_health;
use traddy_strategy::radar::{
    evaluate_unified_setup_radar, fuse_live_calendar_with_sami, LiveMacroCalendarReport,
    SetupRadarInputs, SetupRadarReport, SymbolRadarSlice,
};

pub const FEED_MODE_SYNTHETIC: &str = "SYNTHETIC_SANDBOX";
pub const FEED_MODE_LIVE_PUBLIC: &str = "LIVE_PUBLIC_DELAYED";
/// Maximum delayed-quote age (`30 minutes`) before `RiskGate` evaluates at wall-clock `now_ms` and triggers `QUOTE_STALE`.
pub const MAX_DELAYED_PUBLIC_QUOTE_AGE_MS: i64 = 30 * 60_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TenantLiveIntelSettings {
    pub feed_mode: String,
    pub blackout_pre_mins: i64,
    pub blackout_post_mins: i64,
    pub strict_prop_blackout_lock: bool,
    #[serde(default)]
    pub sniper_mode: SinIccSniperMode,
    #[serde(default)]
    pub last_sync_at_ms: Option<i64>,
    #[serde(default)]
    pub last_source_health: Vec<FeedSourceHealth>,
}

impl Default for TenantLiveIntelSettings {
    fn default() -> Self {
        Self {
            feed_mode: FEED_MODE_SYNTHETIC.to_string(),
            blackout_pre_mins: 15,
            blackout_post_mins: 5,
            strict_prop_blackout_lock: false,
            sniper_mode: SinIccSniperMode::Balanced,
            last_sync_at_ms: None,
            last_source_health: Vec::new(),
        }
    }
}

impl TenantLiveIntelSettings {
    pub fn is_live_mode(&self) -> bool {
        self.feed_mode == FEED_MODE_LIVE_PUBLIC
    }
}

#[derive(Clone)]
struct CachedNewsEntry {
    fetched_at: Instant,
    bundle: DriveNewsBundle,
}

#[derive(Clone)]
struct CachedBarsEntry {
    fetched_at: Instant,
    bundle: LiveSymbolMtfBundle,
}

/// Process-wide upstream cache deduplicating bursts across local refreshes while keeping WAL persistence strictly per-tenant.
pub struct PublicFeedCache {
    adapter: Mutex<Arc<dyn MarketFeedAdapter>>,
    news_cache: Mutex<Option<CachedNewsEntry>>,
    bars_cache: Mutex<HashMap<String, CachedBarsEntry>>,
}

impl PublicFeedCache {
    pub fn new_default() -> Result<Self, String> {
        let client = LivePublicFeedClient::new().map_err(|e| e.to_string())?;
        Ok(Self {
            adapter: Mutex::new(Arc::new(client)),
            news_cache: Mutex::new(None),
            bars_cache: Mutex::new(HashMap::new()),
        })
    }

    pub fn set_adapter(&self, adapter: Arc<dyn MarketFeedAdapter>) {
        let mut g = self.adapter.lock().unwrap_or_else(|p| p.into_inner());
        *g = adapter;
        *self.news_cache.lock().unwrap_or_else(|p| p.into_inner()) = None;
        self.bars_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clear();
    }

    fn current_adapter(&self) -> Arc<dyn MarketFeedAdapter> {
        Arc::clone(&self.adapter.lock().unwrap_or_else(|p| p.into_inner()))
    }

    pub async fn fetch_news_cached(
        &self,
        mode: DeploymentMode,
        egress_opt_in: Option<bool>,
        force_refresh: bool,
    ) -> Result<DriveNewsBundle, FeedError> {
        // Always enforce enterprise egress policy BEFORE consulting any shared cache!
        traddy_market_data::live_feeds::enforce_egress_policy(mode, egress_opt_in)?;

        if !force_refresh {
            let guard = self.news_cache.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(entry) = guard.as_ref() {
                if entry.fetched_at.elapsed() < Duration::from_secs(45) {
                    return Ok(entry.bundle.clone());
                }
            }
        }
        let adapter = self.current_adapter();
        let bundle = adapter.fetch_all_drive_news(mode, egress_opt_in).await?;
        *self.news_cache.lock().unwrap_or_else(|p| p.into_inner()) = Some(CachedNewsEntry {
            fetched_at: Instant::now(),
            bundle: bundle.clone(),
        });
        Ok(bundle)
    }

    pub async fn fetch_mtf_bars_cached(
        &self,
        symbol: &str,
        mode: DeploymentMode,
        egress_opt_in: Option<bool>,
        force_refresh: bool,
    ) -> Result<LiveSymbolMtfBundle, FeedError> {
        traddy_market_data::live_feeds::enforce_egress_policy(mode, egress_opt_in)?;
        let upper = symbol.trim().to_ascii_uppercase();
        if !force_refresh {
            let guard = self.bars_cache.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(entry) = guard.get(&upper) {
                if entry.fetched_at.elapsed() < Duration::from_secs(30) {
                    return Ok(entry.bundle.clone());
                }
            }
        }
        let adapter = self.current_adapter();
        let bundle = adapter
            .fetch_live_mtf_bars(&upper, mode, egress_opt_in)
            .await?;
        self.bars_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(
                upper,
                CachedBarsEntry {
                    fetched_at: Instant::now(),
                    bundle: bundle.clone(),
                },
            );
        Ok(bundle)
    }
}

pub fn basis_proxy_for_spot_or_micro(symbol: &str) -> Option<&'static str> {
    match symbol.trim().to_ascii_uppercase().as_str() {
        "XAUUSD" => Some("GC"),
        "XAGUSD" => Some("SI"),
        "MNQ" => Some("NQ"),
        _ => None,
    }
}

pub fn parse_env_egress_opt_in() -> Option<bool> {
    std::env::var("TRADDY_EXTERNAL_EGRESS_ENABLED")
        .ok()
        .and_then(|v| {
            let t = v.trim();
            if t == "1" || t.eq_ignore_ascii_case("true") {
                Some(true)
            } else if t == "0" || t.eq_ignore_ascii_case("false") {
                Some(false)
            } else {
                None
            }
        })
}

pub fn parse_timeframe_param(raw: Option<&str>) -> Timeframe {
    match raw.unwrap_or("M5").trim().to_ascii_uppercase().as_str() {
        "M1" | "1M" => Timeframe::M1,
        "M15" | "15M" => Timeframe::M15,
        "M30" | "30M" => Timeframe::M30,
        "H1" | "1H" => Timeframe::H1,
        "H4" | "4H" => Timeframe::H4,
        "D1" | "1D" => Timeframe::D1,
        _ => Timeframe::M5,
    }
}

pub fn parse_sniper_mode_param(
    raw: Option<&str>,
    fallback: SinIccSniperMode,
) -> SinIccSniperMode {
    match raw.map(|s| s.trim().to_ascii_uppercase()) {
        Some(ref s) if s == "SNIPER" => SinIccSniperMode::Sniper,
        Some(ref s) if s == "BALANCED" => SinIccSniperMode::Balanced,
        Some(ref s) if s == "AGGRESSIVE" => SinIccSniperMode::Aggressive,
        _ => fallback,
    }
}

#[derive(Debug, Clone)]
pub struct SymbolSeriesSnapshot {
    pub symbol: String,
    pub feed_mode: String,
    pub as_of_ms: i64,
    pub basis_proxy_symbol: Option<String>,
    pub m5_bars: Vec<Candle>,
    pub m15_bars: Vec<Candle>,
    pub h1_bars: Vec<Candle>,
    pub h4_bars: Vec<Candle>,
    pub d1_bars: Vec<Candle>,
    pub target_tf_bars: Vec<Candle>,
    pub target_tf: Timeframe,
}

/// Snapshots the active causal bar series for `symbol` (either `live_twins` in `LIVE_PUBLIC_DELAYED`
/// or `twins` in `SYNTHETIC_SANDBOX`) under a short lock so indicator evaluation runs outside `lock_state`.
pub fn snapshot_symbol_series_for_intel(
    guard: &SupervisorEngine,
    requested_symbol: Option<&str>,
    target_tf: Timeframe,
) -> Result<SymbolSeriesSnapshot, (StatusCode, Json<serde_json::Value>)> {
    let raw = requested_symbol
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
    let sym = spec.symbol.clone();

    if guard.live_intel_settings.is_live_mode() {
        if let Some(live) = guard.live_twins.get(&sym) {
            let as_of_ms = live
                .m5_bars
                .last()
                .map(|b| b.close_time_ms)
                .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
            let target_tf_bars = match target_tf {
                Timeframe::M1 | Timeframe::M5 => live.m5_bars.clone(),
                Timeframe::M15 => live.m15_bars.clone(),
                Timeframe::M30 => live.m30_bars.clone(),
                Timeframe::H1 => live.h1_bars.clone(),
                Timeframe::H4 => live.h4_bars.clone(),
                Timeframe::D1 => live.d1_bars.clone(),
            };
            return Ok(SymbolSeriesSnapshot {
                symbol: sym,
                feed_mode: FEED_MODE_LIVE_PUBLIC.to_string(),
                as_of_ms,
                basis_proxy_symbol: None,
                m5_bars: live.m5_bars.clone(),
                m15_bars: live.m15_bars.clone(),
                h1_bars: live.h1_bars.clone(),
                h4_bars: live.h4_bars.clone(),
                d1_bars: live.d1_bars.clone(),
                target_tf_bars,
                target_tf,
            });
        }
    }

    if let Some(twin) = guard.twins.get(&sym) {
        let m5_bars = twin.visible_bars(Timeframe::M5);
        let m15_bars = twin.visible_bars(Timeframe::M15);
        let h1_bars = twin.visible_bars(Timeframe::H1);
        let h4_bars = twin.visible_bars(Timeframe::H4);
        let d1_bars = {
            let d1 = resample_causal(&m5_bars, Timeframe::D1);
            if d1.is_empty() {
                h4_bars.clone()
            } else {
                d1
            }
        };
        let target_tf_bars = match target_tf {
            Timeframe::M1 => twin.visible_m1_bars().unwrap_or_else(|| m5_bars.clone()),
            Timeframe::M5 => m5_bars.clone(),
            Timeframe::M15 => m15_bars.clone(),
            Timeframe::M30 => twin.visible_bars(Timeframe::M30),
            Timeframe::H1 => h1_bars.clone(),
            Timeframe::H4 => h4_bars.clone(),
            Timeframe::D1 => d1_bars.clone(),
        };
        let proxy = if guard.live_intel_settings.is_live_mode() {
            basis_proxy_for_spot_or_micro(&sym).map(str::to_string)
        } else {
            None
        };
        return Ok(SymbolSeriesSnapshot {
            symbol: sym,
            feed_mode: FEED_MODE_SYNTHETIC.to_string(),
            as_of_ms: twin.virtual_clock_ms,
            basis_proxy_symbol: proxy,
            m5_bars,
            m15_bars,
            h1_bars,
            h4_bars,
            d1_bars,
            target_tf_bars,
            target_tf,
        });
    }

    Err((
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(serde_json::json!({
            "status": "FAIL_CLOSED_NO_ACTIVE_TWIN",
            "symbol": sym,
            "proxy_symbol": basis_proxy_for_spot_or_micro(&sym),
            "error": format!("No active twin or live public bar bundle loaded for '{sym}'")
        })),
    ))
}

/// Evaluates whether a live Red-Folder Blackout is currently active for `guard` at `now_ms`.
pub fn current_live_macro_report(guard: &SupervisorEngine, now_ms: i64) -> LiveMacroCalendarReport {
    fuse_live_calendar_with_sami(
        &guard.live_ff_calendar,
        &guard.live_mfx_calendar,
        now_ms,
        guard.live_intel_settings.blackout_pre_mins,
        guard.live_intel_settings.blackout_post_mins,
    )
}

/// Resolves `(Quote, eval_now_ms)` for `POST /api/paper/order`, strictly enforcing:
/// 1. Spot/micro vs futures basis separation (`XAUUSD` -> `GC`, `XAGUSD` -> `SI`, `MNQ` -> `NQ`) in `LIVE_PUBLIC_DELAYED`.
/// 2. `< 30m` delayed public feed evaluation at `bar.close_time_ms + 10` vs `>= 30m` stale evaluation at `wall_now_ms` (`QUOTE_STALE`).
pub fn resolve_order_quote_and_eval_clock(
    guard: &SupervisorEngine,
    inst: &InstrumentSpec,
    wall_now_ms: i64,
) -> Result<(Quote, i64), (StatusCode, Json<serde_json::Value>)> {
    if guard.live_intel_settings.is_live_mode() {
        if let Some(proxy) = basis_proxy_for_spot_or_micro(&inst.symbol) {
            if !guard.live_twins.contains_key(&inst.symbol) {
                return Err((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(serde_json::json!({
                        "status": "REJECTED",
                        "error_code": "NO_DIRECT_PUBLIC_SPOT_FEED",
                        "symbol": inst.symbol,
                        "proxy_symbol": proxy,
                        "error": format!(
                            "LIVE_PUBLIC_DELAYED has no direct public spot/micro feed for '{}'; switch explicitly to basis proxy '{}'",
                            inst.symbol, proxy
                        )
                    })),
                ));
            }
        }
        if let Some(bundle) = guard.live_twins.get(&inst.symbol) {
            if let Some(last_bar) = bundle.m5_bars.last() {
                let half_spread = inst.tick_size.max(dec!(0.0001));
                let bid = (last_bar.close - half_spread).max(inst.tick_size);
                let ask = last_bar.close + half_spread;
                let quote = Quote {
                    symbol: inst.symbol.clone(),
                    bid,
                    ask,
                    event_time_ms: last_bar.close_time_ms,
                    ingestion_time_ms: last_bar.close_time_ms,
                    source: last_bar.source.clone(),
                    is_synthetic: false,
                };
                let age_ms = wall_now_ms.saturating_sub(last_bar.close_time_ms);
                let eval_now_ms = if age_ms < MAX_DELAYED_PUBLIC_QUOTE_AGE_MS {
                    last_bar.close_time_ms + 10
                } else {
                    wall_now_ms
                };
                return Ok((quote, eval_now_ms));
            }
        }
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error_code": "LIVE_BARS_NOT_SYNCED",
                "symbol": inst.symbol,
                "error": format!("No synced live bars available for '{}'; invoke POST /api/intel/sync first", inst.symbol)
            })),
        ));
    }

    match guard.twins.get(&inst.symbol) {
        Some(t) => Ok((t.current_quote_with_spec(inst), t.virtual_clock_ms + 10)),
        None => Err((
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": format!("No active digital twin for symbol '{}'", inst.symbol)
            })),
        )),
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct FullIntelSuitePayload {
    pub symbol: String,
    pub timeframe: Timeframe,
    pub feed_mode: String,
    pub as_of_ms: i64,
    pub basis_proxy_symbol: Option<String>,
    pub tony_vfi: TonyVfiReport,
    pub manipulation: ManipulationToolkitReport,
    pub crystal_ball_sin: CrystalBallSinReport,
    pub orderflow_levels: Vec<InstitutionalOrderLevel>,
    pub recent_headlines: Vec<LiveNewsHeadline>,
    pub macro_calendar: LiveMacroCalendarReport,
}

pub fn evaluate_full_intel_suite(
    snap: &SymbolSeriesSnapshot,
    sniper_mode: SinIccSniperMode,
    orderflow_levels: &[InstitutionalOrderLevel],
    headlines: &[LiveNewsHeadline],
    macro_calendar: LiveMacroCalendarReport,
) -> FullIntelSuitePayload {
    let tony_vfi = TonyApexVfiEngine::evaluate_as_of(
        &snap.target_tf_bars,
        &snap.h1_bars,
        &snap.h4_bars,
        snap.as_of_ms,
        &TonyVfiConfig::default(),
    );
    let manipulation = ManipulationAndStructureEngine::evaluate_as_of(
        &snap.target_tf_bars,
        &snap.h1_bars,
        &snap.h4_bars,
        &snap.d1_bars,
        snap.as_of_ms,
    );
    let crystal_ball_sin = CrystalBallEngine::evaluate_as_of(
        &snap.target_tf_bars,
        &snap.m15_bars,
        &snap.h1_bars,
        &snap.h4_bars,
        snap.as_of_ms,
        sniper_mode,
    );
    let filtered_orders: Vec<InstitutionalOrderLevel> = orderflow_levels
        .iter()
        .filter(|l| l.symbol.eq_ignore_ascii_case(&snap.symbol))
        .take(25)
        .cloned()
        .collect();
    let recent_headlines: Vec<LiveNewsHeadline> = headlines.iter().take(30).cloned().collect();

    FullIntelSuitePayload {
        symbol: snap.symbol.clone(),
        timeframe: snap.target_tf,
        feed_mode: snap.feed_mode.clone(),
        as_of_ms: snap.as_of_ms,
        basis_proxy_symbol: snap.basis_proxy_symbol.clone(),
        tony_vfi,
        manipulation,
        crystal_ball_sin,
        orderflow_levels: filtered_orders,
        recent_headlines,
        macro_calendar,
    }
}

pub struct OwnedSymbolRadarData {
    pub symbol: String,
    pub feed_mode: String,
    pub m5_bars: Vec<Candle>,
    pub m15_bars: Vec<Candle>,
    pub h1_bars: Vec<Candle>,
    pub h4_bars: Vec<Candle>,
    pub d1_bars: Vec<Candle>,
}

pub struct OwnedRadarSnapshot {
    pub symbols: Vec<OwnedSymbolRadarData>,
    pub registry: InstrumentRegistry,
    pub macro_calendar: LiveMacroCalendarReport,
    pub orderflow_levels: Vec<InstitutionalOrderLevel>,
    pub headlines: Vec<LiveNewsHeadline>,
    pub sniper_mode: SinIccSniperMode,
    pub account_equity_usd: Decimal,
    pub risk_pct: Decimal,
    pub funded_remaining_daily_headroom_usd: Option<Decimal>,
    pub recent_journal_mistakes: Vec<String>,
    pub now_ms: i64,
}

pub fn snapshot_radar_inputs(guard: &SupervisorEngine) -> OwnedRadarSnapshot {
    let wall_now_ms = chrono::Utc::now().timestamp_millis();
    let mut owned_symbols = Vec::new();

    if guard.live_intel_settings.is_live_mode() && !guard.live_twins.is_empty() {
        let mut keys: Vec<String> = guard.live_twins.keys().cloned().collect();
        keys.sort();
        for sym in keys {
            if let Some(b) = guard.live_twins.get(&sym) {
                owned_symbols.push(OwnedSymbolRadarData {
                    symbol: sym,
                    feed_mode: FEED_MODE_LIVE_PUBLIC.to_string(),
                    m5_bars: b.m5_bars.clone(),
                    m15_bars: b.m15_bars.clone(),
                    h1_bars: b.h1_bars.clone(),
                    h4_bars: b.h4_bars.clone(),
                    d1_bars: b.d1_bars.clone(),
                });
            }
        }
    } else {
        let mut keys: Vec<String> = guard.twins.keys().cloned().collect();
        keys.sort();
        for sym in keys {
            if let Some(t) = guard.twins.get(&sym) {
                let m5 = t.visible_bars(Timeframe::M5);
                let m15 = t.visible_bars(Timeframe::M15);
                let h1 = t.visible_bars(Timeframe::H1);
                let h4 = t.visible_bars(Timeframe::H4);
                let d1 = {
                    let d = resample_causal(&m5, Timeframe::D1);
                    if d.is_empty() {
                        h4.clone()
                    } else {
                        d
                    }
                };
                owned_symbols.push(OwnedSymbolRadarData {
                    symbol: sym,
                    feed_mode: FEED_MODE_SYNTHETIC.to_string(),
                    m5_bars: m5,
                    m15_bars: m15,
                    h1_bars: h1,
                    h4_bars: h4,
                    d1_bars: d1,
                });
            }
        }
    }

    let now_ms = if guard.live_intel_settings.is_live_mode() {
        wall_now_ms
    } else {
        guard
            .twins
            .get(&guard.active_symbol)
            .map(|t| t.virtual_clock_ms)
            .unwrap_or(wall_now_ms)
    };
    let macro_calendar = current_live_macro_report(guard, wall_now_ms);
    let metrics = guard
        .paper_broker
        .account_metrics_for(&guard.active_account_id);
    let funded_headroom = guard
        .funded_accounts
        .get(&guard.active_account_id)
        .and_then(|pol| {
            let acc = build_live_account_state(guard, &guard.active_account_id, now_ms);
            evaluate_funded_account_health(&acc, pol).daily_loss_headroom_usd
        });

    let mut mistakes: Vec<String> = Vec::new();
    for ann in guard.journal_annotations.values() {
        for tag in &ann.mistake_tags {
            if !mistakes.iter().any(|m| m.eq_ignore_ascii_case(tag)) {
                mistakes.push(tag.clone());
            }
        }
    }

    OwnedRadarSnapshot {
        symbols: owned_symbols,
        registry: guard.instruments.clone(),
        macro_calendar,
        orderflow_levels: guard.live_orderflow.clone(),
        headlines: guard.live_headlines.clone(),
        sniper_mode: guard.live_intel_settings.sniper_mode,
        account_equity_usd: metrics.cash_usd.max(dec!(10000)),
        risk_pct: guard.strategy_ir.risk_pct_per_trade,
        funded_remaining_daily_headroom_usd: funded_headroom,
        recent_journal_mistakes: mistakes,
        now_ms,
    }
}

pub fn compute_owned_radar(owned: OwnedRadarSnapshot) -> SetupRadarReport {
    let slices: Vec<SymbolRadarSlice<'_>> = owned
        .symbols
        .iter()
        .map(|s| SymbolRadarSlice {
            symbol: s.symbol.as_str(),
            feed_mode: s.feed_mode.as_str(),
            m5_bars: &s.m5_bars,
            m15_bars: &s.m15_bars,
            h1_bars: &s.h1_bars,
            h4_bars: &s.h4_bars,
            d1_bars: &s.d1_bars,
        })
        .collect();
    evaluate_unified_setup_radar(&SetupRadarInputs {
        symbols: &slices,
        registry: &owned.registry,
        macro_calendar: &owned.macro_calendar,
        orderflow_levels: &owned.orderflow_levels,
        headlines: &owned.headlines,
        sniper_mode: owned.sniper_mode,
        account_equity_usd: owned.account_equity_usd,
        risk_pct: owned.risk_pct,
        funded_remaining_daily_headroom_usd: owned.funded_remaining_daily_headroom_usd,
        recent_journal_mistakes: &owned.recent_journal_mistakes,
        now_ms: owned.now_ms,
    })
}

/// Compact summary attached to `/ws/stream` telemetry ticks & Vesper Copilot context.
pub fn build_live_intel_summary(guard: &SupervisorEngine) -> serde_json::Value {
    let wall_now_ms = chrono::Utc::now().timestamp_millis();
    let macro_rep = current_live_macro_report(guard, wall_now_ms);
    let top_headline = guard.live_headlines.first().map(|h| {
        serde_json::json!({
            "platform_brand": h.platform_brand,
            "shock_tier": h.shock_tier,
            "title": h.title,
            "published_at_ms": h.published_at_ms,
        })
    });
    serde_json::json!({
        "feed_mode": guard.live_intel_settings.feed_mode,
        "strict_prop_blackout_lock": guard.live_intel_settings.strict_prop_blackout_lock,
        "is_red_folder_blackout": macro_rep.is_red_folder_blackout,
        "active_blackout_event": macro_rep.active_blackout_event,
        "next_red_event_title": macro_rep.next_red_event_title,
        "next_red_event_countdown_secs": macro_rep.next_red_event_countdown_secs,
        "synced_live_symbols": guard.live_twins.keys().cloned().collect::<Vec<_>>(),
        "live_headline_count": guard.live_headlines.len(),
        "live_orderflow_count": guard.live_orderflow.len(),
        "last_sync_at_ms": guard.live_intel_settings.last_sync_at_ms,
        "top_fast_edge_headline": top_headline,
    })
}

// ============================================================================
// HTTP Handlers (`/api/intel/*`)
// ============================================================================

pub fn routes() -> Router<Arc<EnterpriseRuntime>> {
    Router::new()
        .route("/api/intel/suite", get(get_intel_suite))
        .route("/api/intel/manipulation", get(get_intel_manipulation))
        .route("/api/intel/radar", get(get_intel_radar))
        .route("/api/intel/live-news", get(get_intel_live_news))
        .route("/api/intel/sync", post(post_intel_sync))
        .route("/api/intel/feed-mode", post(post_intel_feed_mode))
}

#[derive(Debug, Deserialize)]
pub struct IntelQuery {
    pub symbol: Option<String>,
    pub tf: Option<String>,
    pub mode: Option<String>,
}

async fn get_intel_suite(
    TenantState(st): TenantState,
    Query(q): Query<IntelQuery>,
) -> impl IntoResponse {
    let tf = parse_timeframe_param(q.tf.as_deref());
    let (snap, sniper_mode, orders, headlines, macro_rep, settings) = {
        let guard = lock_state(&st);
        let snap = match snapshot_symbol_series_for_intel(&guard, q.symbol.as_deref(), tf) {
            Ok(s) => s,
            Err(err) => return err.into_response(),
        };
        let sm = parse_sniper_mode_param(q.mode.as_deref(), guard.live_intel_settings.sniper_mode);
        let wall_now = chrono::Utc::now().timestamp_millis();
        (
            snap,
            sm,
            guard.live_orderflow.clone(),
            guard.live_headlines.clone(),
            current_live_macro_report(&guard, wall_now),
            guard.live_intel_settings.clone(),
        )
    };

    let res = tokio::task::spawn_blocking(move || {
        evaluate_full_intel_suite(&snap, sniper_mode, &orders, &headlines, macro_rep)
    })
    .await;

    match res {
        Ok(payload) => Json(serde_json::json!({
            "settings": settings,
            "suite": payload,
        }))
        .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("intel suite worker failed: {e}") })),
        )
            .into_response(),
    }
}

async fn get_intel_manipulation(
    TenantState(st): TenantState,
    Query(q): Query<IntelQuery>,
) -> impl IntoResponse {
    let tf = parse_timeframe_param(q.tf.as_deref());
    let (snap, orders) = {
        let guard = lock_state(&st);
        let snap = match snapshot_symbol_series_for_intel(&guard, q.symbol.as_deref(), tf) {
            Ok(s) => s,
            Err(err) => return err.into_response(),
        };
        (snap, guard.live_orderflow.clone())
    };

    let res = tokio::task::spawn_blocking(move || {
        let manip = ManipulationAndStructureEngine::evaluate_as_of(
            &snap.target_tf_bars,
            &snap.h1_bars,
            &snap.h4_bars,
            &snap.d1_bars,
            snap.as_of_ms,
        );
        let sym_orders: Vec<InstitutionalOrderLevel> = orders
            .into_iter()
            .filter(|l| l.symbol.eq_ignore_ascii_case(&snap.symbol))
            .collect();
        serde_json::json!({
            "symbol": snap.symbol,
            "timeframe": snap.target_tf,
            "feed_mode": snap.feed_mode,
            "as_of_ms": snap.as_of_ms,
            "basis_proxy_symbol": snap.basis_proxy_symbol,
            "manipulation": manip,
            "orderflow_levels": sym_orders,
        })
    })
    .await;

    match res {
        Ok(val) => Json(val).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("manipulation worker failed: {e}") })),
        )
            .into_response(),
    }
}

async fn get_intel_radar(TenantState(st): TenantState) -> impl IntoResponse {
    let owned = {
        let guard = lock_state(&st);
        snapshot_radar_inputs(&guard)
    };
    match tokio::task::spawn_blocking(move || compute_owned_radar(owned)).await {
        Ok(report) => Json(report).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("radar worker failed: {e}") })),
        )
            .into_response(),
    }
}

async fn get_intel_live_news(TenantState(st): TenantState) -> impl IntoResponse {
    let guard = lock_state(&st);
    let wall_now = chrono::Utc::now().timestamp_millis();
    let macro_calendar = current_live_macro_report(&guard, wall_now);
    let x_configured = std::env::var("TRADDY_X_BEARER_TOKEN")
        .ok()
        .or_else(|| std::env::var("X_BEARER_TOKEN").ok())
        .is_some_and(|s| !s.trim().is_empty());

    Json(serde_json::json!({
        "settings": guard.live_intel_settings,
        "x_official_api_configured": x_configured,
        "macro_calendar": macro_calendar,
        "headlines": guard.live_headlines,
        "orderflow_levels": guard.live_orderflow,
        "source_health": guard.live_intel_settings.last_source_health,
    }))
}

#[derive(Debug, Default, Deserialize)]
pub struct IntelSyncReq {
    #[serde(default)]
    pub symbols: Option<Vec<String>>,
    #[serde(default)]
    pub force_refresh: Option<bool>,
}

async fn post_intel_sync(
    State(rt): State<Arc<EnterpriseRuntime>>,
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<IntelSyncReq>,
) -> impl IntoResponse {
    if let Err(e) = authorize(&ctx, Permission::SubmitPaperOrder, &ctx.tenant_id) {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error_code": "PERMISSION_DENIED",
                "error": e.to_string(),
            })),
        )
            .into_response();
    }

    let egress_opt_in = parse_env_egress_opt_in();
    if let Err(feed_err) =
        traddy_market_data::live_feeds::enforce_egress_policy(rt.deployment_mode, egress_opt_in)
    {
        let code = match feed_err {
            FeedError::AirgapBlocked => "AIRGAP_EGRESS_BLOCKED",
            _ => "EXTERNAL_EGRESS_DISABLED_BY_POLICY",
        };
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error_code": code,
                "error": feed_err.to_string(),
            })),
        )
            .into_response();
    }

    let force = req.force_refresh.unwrap_or(false);
    let target_symbols: Vec<String> = match req.symbols {
        Some(list) if !list.is_empty() => list
            .into_iter()
            .map(|s| s.trim().to_ascii_uppercase())
            .filter(|s| !s.is_empty())
            .collect(),
        _ => LIVE_PUBLIC_YAHOO_SYMBOLS
            .iter()
            .map(|(sym, _)| (*sym).to_string())
            .collect(),
    };

    // Perform all external network fetches OUTSIDE `lock_state`!
    let news_res = rt
        .feed_cache
        .fetch_news_cached(rt.deployment_mode, egress_opt_in, force)
        .await;

    let news_bundle = match news_res {
        Ok(b) => b,
        Err(FeedError::AirgapBlocked) => {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "status": "REJECTED",
                    "error_code": "AIRGAP_EGRESS_BLOCKED",
                    "error": "external network egress is blocked in on_prem_air_gapped mode",
                })),
            )
                .into_response();
        }
        Err(FeedError::EnterprisePolicyDisabled) => {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "status": "REJECTED",
                    "error_code": "EXTERNAL_EGRESS_DISABLED_BY_POLICY",
                    "error": "external public feed egress is disabled by enterprise deployment policy",
                })),
            )
                .into_response();
        }
        Err(e) => {
            return (
                StatusCode::BAD_GATEWAY,
                Json(serde_json::json!({
                    "status": "UPSTREAM_FEED_ERROR",
                    "error": e.to_string(),
                })),
            )
                .into_response();
        }
    };

    let mut synced_bars: Vec<LiveSymbolMtfBundle> = Vec::new();
    let mut symbol_notices: Vec<serde_json::Value> = Vec::new();
    for sym in &target_symbols {
        match rt
            .feed_cache
            .fetch_mtf_bars_cached(sym, rt.deployment_mode, egress_opt_in, force)
            .await
        {
            Ok(bundle) => synced_bars.push(bundle),
            Err(FeedError::NoDirectPublicSpotFeed {
                symbol,
                proxy_symbol,
            }) => {
                symbol_notices.push(serde_json::json!({
                    "symbol": symbol,
                    "status": "NO_DIRECT_PUBLIC_SPOT_FEED",
                    "proxy_symbol": proxy_symbol,
                }));
            }
            Err(e) => {
                symbol_notices.push(serde_json::json!({
                    "symbol": sym,
                    "status": "FETCH_FAILED",
                    "error": e.to_string(),
                }));
            }
        }
    }

    // Persist atomically into the calling tenant's isolated SQLite WAL + memory under a brief lock
    let wall_now = chrono::Utc::now().timestamp_millis();
    let response_payload = {
        let mut guard = lock_state(&st);
        guard.live_ff_calendar = news_bundle.forexfactory_items.clone();
        guard.live_mfx_calendar = news_bundle.myfxbook_items.clone();
        guard.live_headlines = news_bundle.headlines.clone();
        guard.live_orderflow = news_bundle.orderflow_levels.clone();
        guard.live_intel_settings.last_sync_at_ms = Some(wall_now);
        guard.live_intel_settings.last_source_health = news_bundle.source_health.clone();

        guard.state_store.save_live_news_bundle(&news_bundle);
        for bundle in &synced_bars {
            guard.state_store.save_live_mtf_bundle(bundle);
            guard.live_twins.insert(bundle.symbol.clone(), bundle.clone());
        }
        guard
            .state_store
            .save_live_intel_settings(&guard.live_intel_settings);

        let audit_summary = format!(
            "Synced {} headlines, {} institutional orders, {} macro calendar items, {} live MTF symbols",
            guard.live_headlines.len(),
            guard.live_orderflow.len(),
            guard.live_ff_calendar.len() + guard.live_mfx_calendar.len(),
            synced_bars.len()
        );
        let audit_payload = serde_json::json!({
            "feed_mode": guard.live_intel_settings.feed_mode,
            "synced_symbols": synced_bars.iter().map(|b| &b.symbol).collect::<Vec<_>>(),
            "symbol_notices": symbol_notices,
        });
        let _ = guard.audit.append_for_tenant(
            &ctx.tenant_id,
            wall_now,
            &ctx.principal_id,
            "LIVE_INTEL_SYNC",
            &audit_summary,
            &audit_payload,
            &ctx.traceparent,
        );

        let macro_rep = current_live_macro_report(&guard, wall_now);
        serde_json::json!({
            "status": "LIVE_INTEL_SYNCED",
            "feed_mode": guard.live_intel_settings.feed_mode,
            "synced_at_ms": wall_now,
            "headlines_count": guard.live_headlines.len(),
            "orderflow_levels_count": guard.live_orderflow.len(),
            "calendar_events_count": macro_rep.events.len(),
            "is_red_folder_blackout": macro_rep.is_red_folder_blackout,
            "next_red_event_countdown_secs": macro_rep.next_red_event_countdown_secs,
            "synced_symbols": synced_bars.iter().map(|b| &b.symbol).collect::<Vec<_>>(),
            "symbol_notices": symbol_notices,
            "source_health": news_bundle.source_health,
        })
    };

    (StatusCode::OK, Json(response_payload)).into_response()
}

#[derive(Debug, Deserialize)]
pub struct FeedModeReq {
    pub feed_mode: Option<String>,
    pub blackout_pre_mins: Option<i64>,
    pub blackout_post_mins: Option<i64>,
    pub strict_prop_blackout_lock: Option<bool>,
    pub sniper_mode: Option<String>,
}

async fn post_intel_feed_mode(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<FeedModeReq>,
) -> impl IntoResponse {
    if let Err(e) = authorize(&ctx, Permission::SubmitPaperOrder, &ctx.tenant_id) {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "status": "REJECTED",
                "error_code": "PERMISSION_DENIED",
                "error": e.to_string(),
            })),
        )
            .into_response();
    }

    let mut guard = lock_state(&st);
    // Disabling `strict_prop_blackout_lock` when currently enabled requires `Permission::MutateRiskOrPolicy`
    if guard.live_intel_settings.strict_prop_blackout_lock
        && req.strict_prop_blackout_lock == Some(false)
    {
        if let Err(e) = authorize(&ctx, Permission::MutateRiskOrPolicy, &ctx.tenant_id) {
            return (
                StatusCode::FORBIDDEN,
                Json(serde_json::json!({
                    "status": "REJECTED",
                    "error_code": "MUTATE_RISK_POLICY_REQUIRED",
                    "error": format!("Disabling strict_prop_blackout_lock requires MutateRiskOrPolicy: {e}"),
                })),
            )
                .into_response();
        }
    }

    if let Some(ref mode_raw) = req.feed_mode {
        match mode_raw.trim().to_ascii_uppercase().as_str() {
            "LIVE_PUBLIC_DELAYED" | "LIVE" | "LIVE_PUBLIC" => {
                guard.live_intel_settings.feed_mode = FEED_MODE_LIVE_PUBLIC.to_string();
            }
            "SYNTHETIC_SANDBOX" | "SANDBOX" | "SYNTHETIC" => {
                guard.live_intel_settings.feed_mode = FEED_MODE_SYNTHETIC.to_string();
            }
            other => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(serde_json::json!({
                        "status": "REJECTED",
                        "error": format!("Invalid feed_mode '{other}': expected SYNTHETIC_SANDBOX or LIVE_PUBLIC_DELAYED")
                    })),
                )
                    .into_response();
            }
        }
    }
    if let Some(pre) = req.blackout_pre_mins {
        guard.live_intel_settings.blackout_pre_mins = pre.clamp(0, 120);
    }
    if let Some(post) = req.blackout_post_mins {
        guard.live_intel_settings.blackout_post_mins = post.clamp(0, 120);
    }
    if let Some(lock) = req.strict_prop_blackout_lock {
        guard.live_intel_settings.strict_prop_blackout_lock = lock;
    }
    if req.sniper_mode.is_some() {
        guard.live_intel_settings.sniper_mode = parse_sniper_mode_param(
            req.sniper_mode.as_deref(),
            guard.live_intel_settings.sniper_mode,
        );
    }

    guard
        .state_store
        .save_live_intel_settings(&guard.live_intel_settings);
    let wall_now = chrono::Utc::now().timestamp_millis();
    let mode_summary = format!(
        "Updated live intel settings: mode={}, prop_lock={}",
        guard.live_intel_settings.feed_mode, guard.live_intel_settings.strict_prop_blackout_lock
    );
    let mode_payload = serde_json::json!(&guard.live_intel_settings);
    let _ = guard.audit.append_for_tenant(
        &ctx.tenant_id,
        wall_now,
        &ctx.principal_id,
        "LIVE_INTEL_FEED_MODE",
        &mode_summary,
        &mode_payload,
        &ctx.traceparent,
    );

    (
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "SETTINGS_UPDATED",
            "settings": guard.live_intel_settings,
        })),
    )
        .into_response()
}

// ============================================================================
// Offline-WAL Deterministic MCP Helpers (Zero Outbound Sockets)
// ============================================================================

pub fn mcp_get_manipulation_zones(
    st: &SharedSupervisor,
    symbol: Option<&str>,
    tf_raw: Option<&str>,
) -> Result<serde_json::Value, String> {
    let tf = parse_timeframe_param(tf_raw);
    let (snap, orders) = {
        let guard = lock_state(st);
        let snap = snapshot_symbol_series_for_intel(&guard, symbol, tf)
            .map_err(|(_, b)| b.0.to_string())?;
        (snap, guard.live_orderflow.clone())
    };
    let manip = ManipulationAndStructureEngine::evaluate_as_of(
        &snap.target_tf_bars,
        &snap.h1_bars,
        &snap.h4_bars,
        &snap.d1_bars,
        snap.as_of_ms,
    );
    let sym_orders: Vec<InstitutionalOrderLevel> = orders
        .into_iter()
        .filter(|l| l.symbol.eq_ignore_ascii_case(&snap.symbol))
        .collect();
    Ok(serde_json::json!({
        "symbol": snap.symbol,
        "timeframe": snap.target_tf,
        "feed_mode": snap.feed_mode,
        "as_of_ms": snap.as_of_ms,
        "offline_wal_only": true,
        "manipulation": manip,
        "orderflow_levels": sym_orders,
    }))
}

pub fn mcp_get_tony_apex_vfi(
    st: &SharedSupervisor,
    symbol: Option<&str>,
    tf_raw: Option<&str>,
) -> Result<serde_json::Value, String> {
    let tf = parse_timeframe_param(tf_raw);
    let snap = {
        let guard = lock_state(st);
        snapshot_symbol_series_for_intel(&guard, symbol, tf).map_err(|(_, b)| b.0.to_string())?
    };
    let report = TonyApexVfiEngine::evaluate_as_of(
        &snap.target_tf_bars,
        &snap.h1_bars,
        &snap.h4_bars,
        snap.as_of_ms,
        &TonyVfiConfig::default(),
    );
    Ok(serde_json::json!({
        "symbol": snap.symbol,
        "timeframe": snap.target_tf,
        "feed_mode": snap.feed_mode,
        "as_of_ms": snap.as_of_ms,
        "offline_wal_only": true,
        "tony_vfi": report,
    }))
}

pub fn mcp_get_crystal_ball_prediction(
    st: &SharedSupervisor,
    symbol: Option<&str>,
    tf_raw: Option<&str>,
) -> Result<serde_json::Value, String> {
    let tf = parse_timeframe_param(tf_raw);
    let (snap, mode) = {
        let guard = lock_state(st);
        let snap = snapshot_symbol_series_for_intel(&guard, symbol, tf)
            .map_err(|(_, b)| b.0.to_string())?;
        (snap, guard.live_intel_settings.sniper_mode)
    };
    let report = CrystalBallEngine::evaluate_as_of(
        &snap.target_tf_bars,
        &snap.m15_bars,
        &snap.h1_bars,
        &snap.h4_bars,
        snap.as_of_ms,
        mode,
    );
    Ok(serde_json::json!({
        "symbol": snap.symbol,
        "timeframe": snap.target_tf,
        "feed_mode": snap.feed_mode,
        "as_of_ms": snap.as_of_ms,
        "offline_wal_only": true,
        "crystal_ball": report.crystal_ball,
    }))
}

pub fn mcp_get_sin_session_plans(
    st: &SharedSupervisor,
    symbol: Option<&str>,
    tf_raw: Option<&str>,
    mode_raw: Option<&str>,
) -> Result<serde_json::Value, String> {
    let tf = parse_timeframe_param(tf_raw);
    let (snap, mode) = {
        let guard = lock_state(st);
        let snap = snapshot_symbol_series_for_intel(&guard, symbol, tf)
            .map_err(|(_, b)| b.0.to_string())?;
        let m = parse_sniper_mode_param(mode_raw, guard.live_intel_settings.sniper_mode);
        (snap, m)
    };
    let report = CrystalBallEngine::evaluate_as_of(
        &snap.target_tf_bars,
        &snap.m15_bars,
        &snap.h1_bars,
        &snap.h4_bars,
        snap.as_of_ms,
        mode,
    );
    Ok(serde_json::json!({
        "symbol": snap.symbol,
        "timeframe": snap.target_tf,
        "feed_mode": snap.feed_mode,
        "as_of_ms": snap.as_of_ms,
        "offline_wal_only": true,
        "ny_box_plan": report.ny_box_plan,
        "icc_sniper": report.icc_sniper,
    }))
}

pub fn mcp_get_setup_radar(st: &SharedSupervisor) -> Result<serde_json::Value, String> {
    let owned = {
        let guard = lock_state(st);
        snapshot_radar_inputs(&guard)
    };
    let report = compute_owned_radar(owned);
    serde_json::to_value(report).map_err(|e| format!("serialize radar error: {e}"))
}

pub fn mcp_get_live_drive_news(st: &SharedSupervisor) -> Result<serde_json::Value, String> {
    let guard = lock_state(st);
    let wall_now = chrono::Utc::now().timestamp_millis();
    let macro_calendar = current_live_macro_report(&guard, wall_now);
    Ok(serde_json::json!({
        "offline_wal_only": true,
        "feed_mode": guard.live_intel_settings.feed_mode,
        "last_sync_at_ms": guard.live_intel_settings.last_sync_at_ms,
        "macro_calendar": macro_calendar,
        "headlines": guard.live_headlines,
        "orderflow_levels": guard.live_orderflow,
    }))
}
