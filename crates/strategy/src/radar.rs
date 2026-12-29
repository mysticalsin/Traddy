//! Unified "God-Mode" Setup Radar, Cross-Source Sami Macro Calendar Fusion,
//! Mistake Shield & Execution Blueprint Engine (`traddy-strategy`).

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use traddy_domain::{instrument_pip_size, Candle, InstrumentRegistry, Side};
use traddy_indicators::{
    CrystalBallEngine, FvgFillState, LiquidityPoolStatus, ManipulationAndStructureEngine,
    SinIccSniperMode, SinNyBoxStatus, TonyApexVfiEngine, TonyVfiConfig, ZoneStatus,
};
use traddy_market_data::live_feeds::{
    CalendarImpact, InstitutionalOrderLevel, LiveNewsHeadline, OrderFlowLevelKind, RawCalendarItem,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolMacroBias {
    pub symbol: String,
    pub direction: Side,
    pub model_label: String,
    pub rationale: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FusedMacroEvent {
    pub event_key: String,
    pub title: String,
    pub country: String,
    pub release_time_ms: i64,
    pub impact: CalendarImpact,
    pub sources: Vec<String>,
    pub actual_raw: String,
    pub forecast_raw: String,
    pub previous_raw: String,
    pub actual_value: Option<f64>,
    pub forecast_value: Option<f64>,
    pub previous_value: Option<f64>,
    pub unit: String,
    pub surprise_tempete_ac: Option<f64>,
    pub surprise_calme_ap: Option<f64>,
    pub sami_intensity: Option<u8>,
    pub sami_phase_note: String,
    pub symbol_biases: Vec<SymbolMacroBias>,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveMacroCalendarReport {
    pub evaluated_at_ms: i64,
    pub blackout_pre_mins: i64,
    pub blackout_post_mins: i64,
    pub is_red_folder_blackout: bool,
    pub active_blackout_event: Option<String>,
    pub next_red_event_title: Option<String>,
    pub next_red_event_countdown_secs: Option<i64>,
    pub events: Vec<FusedMacroEvent>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ConvictionTier {
    APlusGodMode,
    HighConfluence,
    Watchlist,
    BlockedOrWait,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExecutionBlueprint {
    pub side: Side,
    pub entry: Decimal,
    pub structural_sl: Decimal,
    pub tp1_price: Decimal,
    pub tp2_price: Decimal,
    pub rr_ratio: f64,
    pub standard_qty: Decimal,
    pub funded_headroom_clamped_qty: Decimal,
    pub risk_usd: Decimal,
    pub rationale: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetupRadarRow {
    pub symbol: String,
    pub feed_mode: String,
    pub composite_edge_score: u8,
    pub direction: Option<Side>,
    pub conviction_tier: ConvictionTier,
    pub tony_vfi_badge: String,
    pub ny_box_badge: String,
    pub sniper_badge: String,
    pub manipulation_badge: String,
    pub golden_zone_fvg_badge: String,
    pub crystal_ball_summary: String,
    pub orderflow_proximity_note: Option<String>,
    pub sami_macro_badge: String,
    pub fast_edge_headline_badge: Option<String>,
    pub mistake_shield_warnings: Vec<String>,
    pub blackout_capped: bool,
    pub blueprint: Option<ExecutionBlueprint>,
}

pub struct SymbolRadarSlice<'a> {
    pub symbol: &'a str,
    pub feed_mode: &'a str,
    pub m5_bars: &'a [Candle],
    pub m15_bars: &'a [Candle],
    pub h1_bars: &'a [Candle],
    pub h4_bars: &'a [Candle],
    pub d1_bars: &'a [Candle],
}

pub struct SetupRadarInputs<'a> {
    pub symbols: &'a [SymbolRadarSlice<'a>],
    pub registry: &'a InstrumentRegistry,
    pub macro_calendar: &'a LiveMacroCalendarReport,
    pub orderflow_levels: &'a [InstitutionalOrderLevel],
    pub headlines: &'a [LiveNewsHeadline],
    pub sniper_mode: SinIccSniperMode,
    pub account_equity_usd: Decimal,
    pub risk_pct: Decimal,
    pub funded_remaining_daily_headroom_usd: Option<Decimal>,
    pub recent_journal_mistakes: &'a [String],
    pub now_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetupRadarReport {
    pub evaluated_at_ms: i64,
    pub is_red_folder_blackout: bool,
    pub next_red_event_countdown_secs: Option<i64>,
    pub rows: Vec<SetupRadarRow>,
}

fn canonical_event_slug(title: &str) -> String {
    let lower = title.trim().to_ascii_lowercase();
    if lower.contains("non-farm")
        || lower.contains("nonfarm")
        || (lower.contains("nfp") && !lower.contains("nonfarm productivity"))
    {
        return "nfp".to_string();
    }
    if (lower.contains("core cpi") || lower.contains("core inflation"))
        && (lower.contains("m/m") || lower.contains("mom") || lower.contains("monthly"))
    {
        return "core_cpi_mom".to_string();
    }
    if (lower.contains("core cpi") || lower.contains("core inflation"))
        && (lower.contains("y/y") || lower.contains("yoy") || lower.contains("annual"))
    {
        return "core_cpi_yoy".to_string();
    }
    if (lower.contains("cpi") || lower.contains("inflation rate"))
        && (lower.contains("m/m") || lower.contains("mom"))
    {
        return "cpi_mom".to_string();
    }
    if (lower.contains("cpi") || lower.contains("inflation rate"))
        && (lower.contains("y/y") || lower.contains("yoy"))
    {
        return "cpi_yoy".to_string();
    }
    if lower.contains("unemployment claims") || lower.contains("initial jobless claims") {
        return "initial_jobless_claims".to_string();
    }
    if lower.contains("unemployment rate") {
        return "unemployment_rate".to_string();
    }
    if lower.contains("fomc") || lower.contains("federal funds rate") {
        return "fomc_rate".to_string();
    }

    let mut slug = String::with_capacity(lower.len());
    let mut prev_sep = true;
    for ch in lower.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_sep = false;
        } else if !prev_sep {
            slug.push('_');
            prev_sep = true;
        }
    }
    slug.trim_matches('_').to_string()
}

fn sami_moyenne_ac_benchmark(slug: &str, forecast_val: Option<f64>) -> f64 {
    match slug {
        "core_cpi_mom" | "cpi_mom" | "unemployment_rate" => 0.10,
        "core_cpi_yoy" | "cpi_yoy" => 0.15,
        "nfp" => 35.0,
        "initial_jobless_claims" => 10.0,
        s if s.contains("gdp") || s.contains("fomc") || s.contains("rate") => 0.20,
        s if s.contains("pmi") || s.contains("ism") => 1.20,
        _ => forecast_val
            .map(|f| (f.abs() * 0.10).max(0.10))
            .unwrap_or(0.20),
    }
}

fn event_higher_is_hawkish_for_currency(slug: &str, title: &str) -> bool {
    let lower = title.to_ascii_lowercase();
    !(slug == "unemployment_rate"
        || slug == "initial_jobless_claims"
        || lower.contains("unemployment")
        || lower.contains("jobless claims"))
}

fn build_symbol_macro_biases(
    country: &str,
    slug: &str,
    title: &str,
    surprise_ac: f64,
    intensity: u8,
) -> Vec<SymbolMacroBias> {
    if surprise_ac.abs() < 1e-9 {
        return Vec::new();
    }
    let higher_is_strong_ccy = event_higher_is_hawkish_for_currency(slug, title);
    let ccy_bullish = if higher_is_strong_ccy {
        surprise_ac > 0.0
    } else {
        surprise_ac < 0.0
    };
    let ccy = country.trim().to_ascii_uppercase();
    let mut out = Vec::new();

    if ccy == "USD" || ccy == "US" {
        let usd_bull = ccy_bullish;
        let polarity_str = if usd_bull {
            "Hawkish/Strong USD surprise"
        } else {
            "Dovish/Soft USD surprise"
        };
        // Sami workbook covered instruments (explicitly labeled HYPOTHESIS_USER_SUPPLIED)
        out.push(SymbolMacroBias {
            symbol: "XAUUSD".into(),
            direction: if usd_bull { Side::Sell } else { Side::Buy },
            model_label: "HYPOTHESIS_USER_SUPPLIED".into(),
            rationale: format!(
                "{polarity_str} (Sami intensity {intensity}/3) -> inverse real-yield Gold pressure"
            ),
        });
        out.push(SymbolMacroBias {
            symbol: "USDJPY".into(),
            direction: if usd_bull { Side::Buy } else { Side::Sell },
            model_label: "HYPOTHESIS_USER_SUPPLIED".into(),
            rationale: format!(
                "{polarity_str} (Sami intensity {intensity}/3) -> US-JP rate differential impulse"
            ),
        });
        out.push(SymbolMacroBias {
            symbol: "US30".into(),
            direction: if usd_bull { Side::Sell } else { Side::Buy },
            model_label: "HYPOTHESIS_USER_SUPPLIED".into(),
            rationale: format!(
                "{polarity_str} (Sami intensity {intensity}/3) -> discount-rate repricing on Dow"
            ),
        });

        // Non-workbook instruments (explicitly labeled STANDARD_MACRO_SURPRISE_MODEL)
        for (sym, dir) in [
            ("EURUSD", if usd_bull { Side::Sell } else { Side::Buy }),
            ("GBPUSD", if usd_bull { Side::Sell } else { Side::Buy }),
            ("GC", if usd_bull { Side::Sell } else { Side::Buy }),
            ("SI", if usd_bull { Side::Sell } else { Side::Buy }),
            ("NAS100", if usd_bull { Side::Sell } else { Side::Buy }),
            ("NQ", if usd_bull { Side::Sell } else { Side::Buy }),
            ("MNQ", if usd_bull { Side::Sell } else { Side::Buy }),
            ("YM", if usd_bull { Side::Sell } else { Side::Buy }),
        ] {
            out.push(SymbolMacroBias {
                symbol: sym.into(),
                direction: dir,
                model_label: "STANDARD_MACRO_SURPRISE_MODEL".into(),
                rationale: format!("{polarity_str} (A-C={surprise_ac:+.2})"),
            });
        }
    } else if ccy == "EUR" || ccy == "EMU" || ccy == "EZ" {
        out.push(SymbolMacroBias {
            symbol: "EURUSD".into(),
            direction: if ccy_bullish { Side::Buy } else { Side::Sell },
            model_label: "STANDARD_MACRO_SURPRISE_MODEL".into(),
            rationale: format!("EUR macro surprise (A-C={surprise_ac:+.2})"),
        });
    } else if ccy == "GBP" || ccy == "UK" || ccy == "GB" {
        out.push(SymbolMacroBias {
            symbol: "GBPUSD".into(),
            direction: if ccy_bullish { Side::Buy } else { Side::Sell },
            model_label: "STANDARD_MACRO_SURPRISE_MODEL".into(),
            rationale: format!("GBP macro surprise (A-C={surprise_ac:+.2})"),
        });
    } else if ccy == "JPY" || ccy == "JP" {
        out.push(SymbolMacroBias {
            symbol: "USDJPY".into(),
            direction: if ccy_bullish { Side::Sell } else { Side::Buy },
            model_label: "STANDARD_MACRO_SURPRISE_MODEL".into(),
            rationale: format!("JPY macro surprise (A-C={surprise_ac:+.2})"),
        });
    }

    out
}

/// Fuses ForexFactory JSON and Myfxbook RSS calendar feeds into deduplicated point-in-time events,
/// preserving `None` for unreleased actuals (never coercing empty actuals to `0.0`), computing Sami
/// *La Tempête* (`A-C`) and *Le Calme* (`A-P`) intensity (`1..=3`), and evaluating Red-Folder Blackout windows.
pub fn fuse_live_calendar_with_sami(
    ff_items: &[RawCalendarItem],
    mfx_items: &[RawCalendarItem],
    now_ms: i64,
    blackout_pre_mins: i64,
    blackout_post_mins: i64,
) -> LiveMacroCalendarReport {
    let mut merged: BTreeMap<(i64, String, String), RawCalendarItem> = BTreeMap::new();
    let mut sources_map: BTreeMap<(i64, String, String), Vec<String>> = BTreeMap::new();

    for item in ff_items.iter().chain(mfx_items.iter()) {
        let country = item.country.trim().to_ascii_uppercase();
        let slug = canonical_event_slug(&item.title);
        let hour_bucket = item.release_time_ms.div_euclid(3_600_000);
        let key = (hour_bucket, country, slug);

        let src_list = sources_map.entry(key.clone()).or_default();
        if !src_list.iter().any(|s| s == &item.source_id) {
            src_list.push(item.source_id.clone());
        }

        if let Some(existing) = merged.get_mut(&key) {
            // CalendarImpact derives Ord in severity order: High < Medium < Low < Holiday < Unknown
            if item.impact < existing.impact {
                existing.impact = item.impact;
                existing.impact_raw = item.impact_raw.clone();
            }
            if existing.actual_value.is_none() && item.actual_value.is_some() {
                existing.actual_value = item.actual_value;
                existing.actual_raw = item.actual_raw.clone();
                existing.actual_unit = item.actual_unit.clone();
                if existing.unit.is_empty() {
                    existing.unit = item.unit.clone();
                }
            }
            if existing.forecast_value.is_none() && item.forecast_value.is_some() {
                existing.forecast_value = item.forecast_value;
                existing.forecast_raw = item.forecast_raw.clone();
                existing.forecast_unit = item.forecast_unit.clone();
            }
            if existing.previous_value.is_none() && item.previous_value.is_some() {
                existing.previous_value = item.previous_value;
                existing.previous_raw = item.previous_raw.clone();
                existing.previous_unit = item.previous_unit.clone();
            }
            if existing.url.is_none() && item.url.is_some() {
                existing.url = item.url.clone();
            }
        } else {
            merged.insert(key, item.clone());
        }
    }

    let pre_ms = blackout_pre_mins.max(0) * 60_000;
    let post_ms = blackout_post_mins.max(0) * 60_000;

    let mut is_red_folder_blackout = false;
    let mut active_blackout_event: Option<String> = None;
    let mut next_red_event_title: Option<String> = None;
    let mut next_red_event_countdown_secs: Option<i64> = None;
    let mut events = Vec::with_capacity(merged.len());

    for (key, mut raw) in merged {
        let (_, country, slug) = &key;
        // Causality guard: if an event is strictly in the future relative to `now_ms`, hide any actual!
        if raw.release_time_ms > now_ms {
            raw.actual_value = None;
            raw.actual_raw.clear();
            raw.actual_unit.clear();
        }

        let surprise_tempete_ac = raw.surprise_vs_forecast().map(|(d, _)| d);
        let surprise_calme_ap = raw.surprise_vs_previous().map(|(d, _)| d);
        let sami_intensity = surprise_tempete_ac.map(|ac| {
            let bench = sami_moyenne_ac_benchmark(slug, raw.forecast_value);
            let ratio = ac.abs() / bench.max(1e-6);
            if ratio >= 1.5 {
                3u8
            } else if ratio >= 0.75 {
                2u8
            } else {
                1u8
            }
        });

        let sami_phase_note = match (surprise_tempete_ac, surprise_calme_ap, sami_intensity) {
            (Some(ac), Some(ap), Some(int)) => {
                let aligned = (ac >= 0.0 && ap >= 0.0) || (ac <= 0.0 && ap <= 0.0);
                if aligned {
                    format!("La Tempête ({ac:+.2}) & Le Calme ({ap:+.2}) aligned — Intensity {int}/3")
                } else {
                    format!("La Tempête ({ac:+.2}) diverges from Le Calme ({ap:+.2}) — Whip-saw risk ({int}/3)")
                }
            }
            (Some(ac), None, Some(int)) => {
                format!("La Tempête (A-C={ac:+.2}) — Intensity {int}/3")
            }
            _ => "UNRELEASED — awaiting official print (no zero-coercion)".to_string(),
        };

        let symbol_biases = match (surprise_tempete_ac, sami_intensity) {
            (Some(ac), Some(int)) => build_symbol_macro_biases(country, slug, &raw.title, ac, int),
            _ => Vec::new(),
        };

        if raw.impact == CalendarImpact::High {
            if now_ms >= raw.release_time_ms - pre_ms && now_ms <= raw.release_time_ms + post_ms {
                is_red_folder_blackout = true;
                if active_blackout_event.is_none() {
                    active_blackout_event = Some(format!("{} ({})", raw.title, country));
                }
            }
            if raw.release_time_ms >= now_ms {
                let secs = (raw.release_time_ms - now_ms) / 1000;
                if next_red_event_countdown_secs.is_none_or(|best| secs < best) {
                    next_red_event_countdown_secs = Some(secs);
                    next_red_event_title = Some(format!("{} ({})", raw.title, country));
                }
            }
        }

        let sources = sources_map.remove(&key).unwrap_or_default();
        events.push(FusedMacroEvent {
            event_key: format!("{}:{}:{}", country, slug, key.0),
            title: raw.title,
            country: country.clone(),
            release_time_ms: raw.release_time_ms,
            impact: raw.impact,
            sources,
            actual_raw: raw.actual_raw,
            forecast_raw: raw.forecast_raw,
            previous_raw: raw.previous_raw,
            actual_value: raw.actual_value,
            forecast_value: raw.forecast_value,
            previous_value: raw.previous_value,
            unit: raw.unit,
            surprise_tempete_ac,
            surprise_calme_ap,
            sami_intensity,
            sami_phase_note,
            symbol_biases,
            url: raw.url,
        });
    }

    events.sort_by_key(|e| e.release_time_ms);

    LiveMacroCalendarReport {
        evaluated_at_ms: now_ms,
        blackout_pre_mins,
        blackout_post_mins,
        is_red_folder_blackout,
        active_blackout_event,
        next_red_event_title,
        next_red_event_countdown_secs,
        events,
    }
}

fn symbols_in_same_macro_family(a: &str, b: &str) -> bool {
    let ua = a.trim().to_ascii_uppercase();
    let ub = b.trim().to_ascii_uppercase();
    if ua == ub {
        return true;
    }
    matches!(
        (ua.as_str(), ub.as_str()),
        ("XAUUSD", "GC")
            | ("GC", "XAUUSD")
            | ("XAGUSD", "SI")
            | ("SI", "XAGUSD")
            | ("NAS100", "NQ")
            | ("NQ", "NAS100")
            | ("MNQ", "NQ")
            | ("NQ", "MNQ")
            | ("MNQ", "NAS100")
            | ("NAS100", "MNQ")
            | ("US30", "YM")
            | ("YM", "US30")
    )
}

fn quantize_to_tick(price: Decimal, tick_size: Decimal) -> Decimal {
    if tick_size <= Decimal::ZERO {
        return price.round_dp(4);
    }
    ((price / tick_size).round() * tick_size).normalize()
}

/// Evaluates the Unified "God-Mode" Setup Radar across all active instruments, combining
/// Tony's 8-script TradingView arsenal, Deep Manipulation & Trap scores, ForexLive `/Orders`,
/// Presidential / Central Bank / X Fast-Edge shocks, Sami Macro Calendar fusion, Mistake Shield,
/// and Funded-Headroom-Clamped Execution Blueprints.
pub fn evaluate_unified_setup_radar(inputs: &SetupRadarInputs<'_>) -> SetupRadarReport {
    let mut rows = Vec::with_capacity(inputs.symbols.len());

    for slice in inputs.symbols {
        let closed_m5: Vec<&Candle> = slice
            .m5_bars
            .iter()
            .filter(|b| b.is_closed && b.close_time_ms <= inputs.now_ms)
            .collect();

        let Some(last_bar) = closed_m5.last().copied() else {
            rows.push(SetupRadarRow {
                symbol: slice.symbol.to_string(),
                feed_mode: slice.feed_mode.to_string(),
                composite_edge_score: 0,
                direction: None,
                conviction_tier: ConvictionTier::BlockedOrWait,
                tony_vfi_badge: "NO CLOSED BARS".into(),
                ny_box_badge: "NO DATA".into(),
                sniper_badge: "NO DATA".into(),
                manipulation_badge: "NO DATA".into(),
                golden_zone_fvg_badge: "NO DATA".into(),
                crystal_ball_summary: "Warming up".into(),
                orderflow_proximity_note: None,
                sami_macro_badge: "NEUTRAL".into(),
                fast_edge_headline_badge: None,
                mistake_shield_warnings: vec!["Insufficient closed bar history".into()],
                blackout_capped: inputs.macro_calendar.is_red_folder_blackout,
                blueprint: None,
            });
            continue;
        };

        let vfi = TonyApexVfiEngine::evaluate_as_of(
            slice.m5_bars,
            slice.h1_bars,
            slice.h4_bars,
            inputs.now_ms,
            &TonyVfiConfig::default(),
        );
        let manip = ManipulationAndStructureEngine::evaluate_as_of(
            slice.m5_bars,
            slice.h1_bars,
            slice.h4_bars,
            slice.d1_bars,
            inputs.now_ms,
        );
        let cb_sin = CrystalBallEngine::evaluate_as_of(
            slice.m5_bars,
            slice.m15_bars,
            slice.h1_bars,
            slice.h4_bars,
            inputs.now_ms,
            inputs.sniper_mode,
        );

        let mut bull_pts: i32 = 15;
        let mut bear_pts: i32 = 15;
        let mut warnings: Vec<String> = Vec::new();

        // 1. Structural & MTF Trend Foundation
        match manip.swing_trend {
            Some(Side::Buy) => bull_pts += 12,
            Some(Side::Sell) => bear_pts += 12,
            None => {}
        }
        match manip.internal_trend {
            Some(Side::Buy) => bull_pts += 8,
            Some(Side::Sell) => bear_pts += 8,
            None => {}
        }
        let ema200_bull_cnt = cb_sin
            .icc_sniper
            .mtf_ema200_bull
            .iter()
            .filter(|&&b| b)
            .count();
        if ema200_bull_cnt >= 3 {
            bull_pts += 8;
        } else if ema200_bull_cnt <= 1 {
            bear_pts += 8;
        }

        // 2. Tony Apex VFI [Apex Predator 3%]
        let tony_vfi_badge = if let Some(pt) = &vfi.latest {
            if pt.tony_buy {
                bull_pts += 24;
                format!("APEX BUY ▲ (K={:+.1}, Δ={:.1}pt)", pt.ltf_k, pt.sync_diff)
            } else if pt.tony_sell {
                bear_pts += 24;
                format!("APEX SELL ▼ (K={:+.1}, Δ={:.1}pt)", pt.ltf_k, pt.sync_diff)
            } else if pt.waterfall_buy && pt.is_synced {
                bull_pts += 14;
                format!("WATERFALL BULL + SYNC (Δ={:.1}pt)", pt.sync_diff)
            } else if pt.waterfall_sell && pt.is_synced {
                bear_pts += 14;
                format!("WATERFALL BEAR + SYNC (Δ={:.1}pt)", pt.sync_diff)
            } else if pt.macro_uptrend {
                bull_pts += 6;
                format!("4H FLOW BULL (K={:+.1})", pt.ltf_k)
            } else {
                bear_pts += 6;
                format!("4H FLOW BEAR (K={:+.1})", pt.ltf_k)
            }
        } else {
            "VFI WARMUP".to_string()
        };

        // 3. Deep Manipulation, Judas Sweeps, Ghost Liquidity & Breakers
        let active_manip = manip
            .manipulation_zones
            .iter()
            .filter(|z| z.status == ZoneStatus::Active)
            .max_by_key(|z| z.initial_score);
        let swept_ghost = manip.ghost_liquidity_lines.iter().filter(|g| g.swept).count();
        let swept_pools = manip
            .liquidity_pools
            .iter()
            .filter(|p| p.status == LiquidityPoolStatus::Swept)
            .count();

        let manipulation_badge = if let Some(z) = active_manip {
            let bonus = (z.initial_score as i32 / 5).clamp(10, 22);
            match z.direction {
                Side::Buy => bull_pts += bonus,
                Side::Sell => bear_pts += bonus,
            }
            format!("{:?} ({}/100)", z.kind, z.initial_score)
        } else if swept_ghost > 0 || swept_pools > 0 {
            if manip.internal_trend == Some(Side::Buy) {
                bull_pts += 10;
            } else if manip.internal_trend == Some(Side::Sell) {
                bear_pts += 10;
            }
            format!("LIQ SWEPT (Ghost:{swept_ghost} / EQ:{swept_pools})")
        } else if !manip.breaker_blocks.is_empty() || !manip.order_blocks.is_empty() {
            let bull_ob = manip
                .order_blocks
                .iter()
                .filter(|o| o.status == ZoneStatus::Active && o.direction == Side::Buy)
                .count();
            let bear_ob = manip
                .order_blocks
                .iter()
                .filter(|o| o.status == ZoneStatus::Active && o.direction == Side::Sell)
                .count();
            if bull_ob > bear_ob {
                bull_pts += 7;
            } else if bear_ob > bull_ob {
                bear_pts += 7;
            }
            format!("OB:{} / BREAKER:{}", manip.order_blocks.len(), manip.breaker_blocks.len())
        } else {
            "CLEAN STRUCTURE".to_string()
        };

        for ind in manip.inducement_warnings.iter().rev().take(2) {
            warnings.push(format!("TRAP SHIELD [{}]: {}", ind.code, ind.detail));
        }

        // 4. Tony Golden Zone [61.8%-70.5%] + FVG Quality + Turk OFI + S/R Pro
        let fresh_fvgs = manip
            .fvg_boxes
            .iter()
            .filter(|f| matches!(f.state, FvgFillState::Fresh | FvgFillState::Partial))
            .count();
        let golden_zone_fvg_badge = if manip.golden_fib.valid {
            let gz_bonus = if !manip.golden_fib.fvg_gz_overlaps.is_empty() {
                16
            } else if manip.golden_fib.golden_zone_touched {
                11
            } else {
                6
            };
            match manip.golden_fib.direction {
                Side::Buy => bull_pts += gz_bonus,
                Side::Sell => bear_pts += gz_bonus,
            }
            if !manip.golden_fib.fvg_gz_overlaps.is_empty() {
                format!(
                    "FVG + GZ CONFLUENCE (Trend {}%)",
                    manip.golden_fib.trend_score_pct
                )
            } else if manip.golden_fib.golden_zone_touched {
                format!(
                    "GOLDEN ZONE 61.8-70.5% TOUCH (Trend {}%)",
                    manip.golden_fib.trend_score_pct
                )
            } else {
                format!(
                    "FIB {:?} (FVG:{fresh_fvgs} / TURK:{})",
                    manip.golden_fib.direction,
                    manip.turk_imbalances.len()
                )
            }
        } else {
            format!(
                "FVG:{fresh_fvgs} | TURK:{} | SR:{}",
                manip.turk_imbalances.len(),
                manip.sr_pro_zones.len()
            )
        };

        // 5. Sin NY 08:00-08:15 ET Trading Plan & Sin ICC Sniper
        let ny_box_badge = match cb_sin.ny_box_plan.status {
            SinNyBoxStatus::TriggeredLong => {
                bull_pts += 16;
                "NY BOX LONG TRIGGERED (1:3R)".to_string()
            }
            SinNyBoxStatus::TriggeredShort => {
                bear_pts += 16;
                "NY BOX SHORT TRIGGERED (1:3R)".to_string()
            }
            SinNyBoxStatus::Armed => "NY 08:00 BOX ARMED".to_string(),
            SinNyBoxStatus::BuildingBox => "BUILDING 08:00-08:15 BOX".to_string(),
            SinNyBoxStatus::BlockedTrendVwapLong => {
                warnings.push(
                    "SIN NY PLAN: Long breakout blocked by 1H EMA(50) / Daily VWAP gate".into(),
                );
                "BLOCKED (TREND/VWAP)".to_string()
            }
            SinNyBoxStatus::BlockedTrendVwapShort => {
                warnings.push(
                    "SIN NY PLAN: Short breakout blocked by 1H EMA(50) / Daily VWAP gate".into(),
                );
                "BLOCKED (TREND/VWAP)".to_string()
            }
            SinNyBoxStatus::SessionClosed => "NY SESSION STANDBY".to_string(),
        };

        let sniper_badge = if let Some(sig) = &cb_sin.icc_sniper.latest_signal {
            match sig.direction {
                Side::Buy => bull_pts += 14,
                Side::Sell => bear_pts += 14,
            }
            format!("SNIPER {:?} ({:?} 1:2R)", sig.direction, sig.mode)
        } else if let Some(kz) = cb_sin.icc_sniper.active_killzone {
            format!("KILLZONE {kz:?} ACTIVE")
        } else {
            format!("{:?} STANDBY", cb_sin.icc_sniper.mode)
        };

        // 6. Sin Crystal Ball [V2.0 DYNAMIC]
        let cb_bull = cb_sin.crystal_ball.hh_prob_pct + cb_sin.crystal_ball.hl_prob_pct;
        let cb_bear = cb_sin.crystal_ball.ll_prob_pct + cb_sin.crystal_ball.lh_prob_pct;
        if cb_bull >= 58.0 {
            bull_pts += 9;
        } else if cb_bear >= 58.0 {
            bear_pts += 9;
        }
        if cb_sin.crystal_ball.ha_streak >= 2 {
            bull_pts += 4;
        } else if cb_sin.crystal_ball.ha_streak <= -2 {
            bear_pts += 4;
        }
        let crystal_ball_summary = format!(
            "{} | Bull {:.0}% (HH {:.0}/HL {:.0}) vs Bear {:.0}% (LL {:.0}/LH {:.0}) | HA {:+}",
            cb_sin.crystal_ball.market_phase,
            cb_bull,
            cb_sin.crystal_ball.hh_prob_pct,
            cb_sin.crystal_ball.hl_prob_pct,
            cb_bear,
            cb_sin.crystal_ball.ll_prob_pct,
            cb_sin.crystal_ball.lh_prob_pct,
            cb_sin.crystal_ball.ha_streak
        );

        // 7. ForexLive /Orders Institutional Level Proximity
        let close_f64 = last_bar.close.to_f64().unwrap_or(0.0);
        let pip_f64 = instrument_pip_size(slice.symbol).to_f64().unwrap_or(0.01);
        let prox_tol = (close_f64.abs() * 0.004).max(pip_f64 * 25.0);
        let nearest_of = inputs
            .orderflow_levels
            .iter()
            .filter(|lvl| lvl.symbol.eq_ignore_ascii_case(slice.symbol))
            .min_by(|a, b| {
                let da = (a.price - close_f64).abs();
                let db = (b.price - close_f64).abs();
                da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
            });

        let orderflow_proximity_note = if let Some(lvl) = nearest_of {
            let dist = (lvl.price - close_f64).abs();
            if dist <= prox_tol {
                match lvl.kind {
                    OrderFlowLevelKind::RestingBid => bull_pts += 10,
                    OrderFlowLevelKind::RestingOffer => bear_pts += 10,
                    OrderFlowLevelKind::StopCluster | OrderFlowLevelKind::NyCutOptionExpiry => {
                        bull_pts += 4;
                        bear_pts += 4;
                    }
                }
                Some(format!(
                    "{:?} @ {:.2} ({})",
                    lvl.kind,
                    lvl.price,
                    lvl.size_text.as_deref().unwrap_or("Institutional desk")
                ))
            } else {
                None
            }
        } else {
            None
        };

        // 8. Presidential / Central-Bank / Official X Fast-Edge Headlines
        let top_shock = inputs
            .headlines
            .iter()
            .filter(|h| {
                h.published_at_ms <= inputs.now_ms
                    && h.fast_edge_priority >= 80
                    && (h.affected_symbols.is_empty()
                        || h.affected_symbols
                            .iter()
                            .any(|s| symbols_in_same_macro_family(s, slice.symbol)))
            })
            .max_by_key(|h| (h.fast_edge_priority, h.published_at_ms));

        let fast_edge_headline_badge = if let Some(h) = top_shock {
            let lower_h = h.title.to_ascii_lowercase();
            let sym_upper = slice.symbol.to_ascii_uppercase();
            let gold_safe_haven = (sym_upper == "XAUUSD" || sym_upper == "GC")
                && (h.shock_tier == "EXECUTIVE_TARIFF_SHOCK"
                    || lower_h.contains("safe-haven")
                    || lower_h.contains("tariff")
                    || lower_h.contains("rate cut"));
            if gold_safe_haven || lower_h.contains("bullish") || lower_h.contains("boost") {
                bull_pts += 9;
            } else if lower_h.contains("bearish") || lower_h.contains("selloff") {
                bear_pts += 9;
            } else {
                bull_pts += 4;
                bear_pts += 4;
            }
            Some(format!(
                "[{} | {}] {}",
                h.platform_brand,
                h.shock_tier,
                h.title.chars().take(72).collect::<String>()
            ))
        } else {
            None
        };

        // 9. Sami Macro Surprise Alignment
        let latest_bias = inputs
            .macro_calendar
            .events
            .iter()
            .rev()
            .filter(|e| e.release_time_ms <= inputs.now_ms)
            .find_map(|e| {
                e.symbol_biases
                    .iter()
                    .find(|b| b.symbol.eq_ignore_ascii_case(slice.symbol))
                    .map(|b| (e, b))
            });

        let sami_macro_badge = if inputs.macro_calendar.is_red_folder_blackout {
            format!(
                "RED-FOLDER BLACKOUT ({})",
                inputs
                    .macro_calendar
                    .active_blackout_event
                    .as_deref()
                    .unwrap_or("HIGH IMPACT")
            )
        } else if let Some((ev, bias)) = latest_bias {
            match bias.direction {
                Side::Buy => bull_pts += 7,
                Side::Sell => bear_pts += 7,
            }
            format!(
                "{:?} [{}] ({})",
                bias.direction,
                ev.title,
                bias.model_label
            )
        } else {
            "CALM MACRO WINDOW".to_string()
        };

        // 10. Resolve Direction & Composite Score
        let (direction, raw_winning_pts, losing_pts) = if bull_pts >= bear_pts {
            (Some(Side::Buy), bull_pts, bear_pts)
        } else {
            (Some(Side::Sell), bear_pts, bull_pts)
        };
        let conflict_penalty = ((losing_pts - 15).max(0) / 3).min(18);
        let mut composite_score = (raw_winning_pts - conflict_penalty).clamp(0, 100) as u8;

        // 11. Mistake Shield from Trader's Recent Journal Patterns
        for mistake in inputs.recent_journal_mistakes {
            let code = mistake.trim().to_ascii_uppercase();
            if code.contains("FOMO") {
                warnings.push(
                    "MISTAKE SHIELD [FOMO_CHASE]: Wait for closed-bar pullback into Golden Zone / FVG — never chase extended impulse candles."
                        .into(),
                );
            } else if code.contains("EARLY") || code.contains("ANTICIPAT") {
                warnings.push(
                    "MISTAKE SHIELD [EARLY_ENTRY]: Require barstate.isconfirmed CHoCH + Surgical 3-pt VFI sync before staging."
                        .into(),
                );
            } else if code.contains("STOP") || code.contains("REVENGE") {
                warnings.push(
                    "MISTAKE SHIELD [DISCIPLINE_LOCK]: Keep structural SL immutable behind Local Creator and respect funded daily headroom."
                        .into(),
                );
            } else if !code.is_empty() {
                warnings.push(format!(
                    "MISTAKE SHIELD [{code}]: Verify structural checklist before staging paper execution."
                ));
            }
        }

        // 12. Red-Folder Blackout Hard Cap (<= 35, BlockedOrWait)
        let blackout_capped = inputs.macro_calendar.is_red_folder_blackout;
        if blackout_capped {
            composite_score = composite_score.min(35);
            warnings.insert(
                0,
                format!(
                    "RED-FOLDER BLACKOUT CAP: Score capped <= 35 during T-{}m..T+{}m high-impact release window.",
                    inputs.macro_calendar.blackout_pre_mins,
                    inputs.macro_calendar.blackout_post_mins
                ),
            );
        }

        let conviction_tier = if blackout_capped || composite_score < 40 {
            ConvictionTier::BlockedOrWait
        } else if composite_score >= 80 {
            ConvictionTier::APlusGodMode
        } else if composite_score >= 62 {
            ConvictionTier::HighConfluence
        } else {
            ConvictionTier::Watchlist
        };

        // 13. Build Structural Execution Blueprint with Standard & Funded-Headroom-Clamped Sizing
        let blueprint = direction.and_then(|side| {
            let spec = inputs.registry.resolve(slice.symbol).ok();
            let tick_size = spec
                .map(|s| s.tick_size)
                .unwrap_or_else(|| instrument_pip_size(slice.symbol));
            let entry = quantize_to_tick(last_bar.close, tick_size);

            // Compute average recent bar range across up to 14 closed M5 bars for protective structural buffer
            let recent_slice = &closed_m5[closed_m5.len().saturating_sub(14)..];
            let avg_range = if recent_slice.is_empty() {
                tick_size * dec!(20)
            } else {
                let sum: Decimal = recent_slice.iter().map(|b| (b.high - b.low).abs()).sum();
                (sum / Decimal::from(recent_slice.len() as u64)).max(tick_size * dec!(10))
            };

            let candidate_sl_f64 = match side {
                Side::Buy => cb_sin
                    .ny_box_plan
                    .stop_loss
                    .filter(|&sl| sl < close_f64 - 1e-9)
                    .or_else(|| {
                        cb_sin
                            .icc_sniper
                            .latest_signal
                            .as_ref()
                            .filter(|s| s.direction == Side::Buy && s.stop_loss < close_f64 - 1e-9)
                            .map(|s| s.stop_loss)
                    })
                    .or_else(|| {
                        active_manip
                            .filter(|z| z.direction == Side::Buy && z.zone_low < close_f64 - 1e-9)
                            .map(|z| z.zone_low)
                    }),
                Side::Sell => cb_sin
                    .ny_box_plan
                    .stop_loss
                    .filter(|&sl| sl > close_f64 + 1e-9)
                    .or_else(|| {
                        cb_sin
                            .icc_sniper
                            .latest_signal
                            .as_ref()
                            .filter(|s| s.direction == Side::Sell && s.stop_loss > close_f64 + 1e-9)
                            .map(|s| s.stop_loss)
                    })
                    .or_else(|| {
                        active_manip
                            .filter(|z| z.direction == Side::Sell && z.zone_high > close_f64 + 1e-9)
                            .map(|z| z.zone_high)
                    }),
            };

            let fallback_dist = (avg_range * dec!(1.8)).max(tick_size * dec!(15));
            let raw_sl = candidate_sl_f64
                .and_then(Decimal::from_f64_retain)
                .unwrap_or_else(|| match side {
                    Side::Buy => entry - fallback_dist,
                    Side::Sell => entry + fallback_dist,
                });

            let structural_sl = match side {
                Side::Buy => quantize_to_tick(raw_sl.min(entry - tick_size * dec!(5)), tick_size),
                Side::Sell => quantize_to_tick(raw_sl.max(entry + tick_size * dec!(5)), tick_size),
            };
            let stop_dist = (entry - structural_sl).abs();
            if stop_dist <= Decimal::ZERO {
                return None;
            }

            let tp1_price = match side {
                Side::Buy => quantize_to_tick(entry + stop_dist * dec!(1.5), tick_size),
                Side::Sell => quantize_to_tick(entry - stop_dist * dec!(1.5), tick_size),
            };
            let tp2_price = match side {
                Side::Buy => quantize_to_tick(entry + stop_dist * dec!(3.0), tick_size),
                Side::Sell => quantize_to_tick(entry - stop_dist * dec!(3.0), tick_size),
            };

            let risk_pct_clamped = inputs.risk_pct.max(dec!(0.05)).min(dec!(2.0));
            let target_risk_usd =
                (inputs.account_equity_usd.max(Decimal::ZERO) * risk_pct_clamped / dec!(100))
                    .round_dp(2);

            let (standard_qty, funded_headroom_clamped_qty, effective_risk_usd) =
                if let Some(inst) = spec {
                    let unit_risk = inst.dollar_risk(entry, structural_sl, dec!(1));
                    if unit_risk > Decimal::ZERO {
                        let std_q = inst.round_quantity_down(target_risk_usd / unit_risk);
                        let clamped_budget = match inputs.funded_remaining_daily_headroom_usd {
                            Some(headroom) => {
                                target_risk_usd.min((headroom.max(Decimal::ZERO)) * dec!(0.80))
                            }
                            None => target_risk_usd,
                        };
                        let funded_q = inst
                            .round_quantity_down(clamped_budget / unit_risk)
                            .min(std_q);
                        let eff_risk = inst.dollar_risk(entry, structural_sl, std_q).round_dp(2);
                        (std_q, funded_q, eff_risk)
                    } else {
                        (dec!(1), dec!(1), target_risk_usd)
                    }
                } else {
                    let raw_q = (target_risk_usd / stop_dist).round_dp(2).max(dec!(0.01));
                    let clamped_q = match inputs.funded_remaining_daily_headroom_usd {
                        Some(headroom) => {
                            let budget =
                                target_risk_usd.min(headroom.max(Decimal::ZERO) * dec!(0.80));
                            (budget / stop_dist).round_dp(2).min(raw_q)
                        }
                        None => raw_q,
                    };
                    (raw_q, clamped_q, target_risk_usd)
                };

            Some(ExecutionBlueprint {
                side,
                entry,
                structural_sl,
                tp1_price,
                tp2_price,
                rr_ratio: 3.0,
                standard_qty,
                funded_headroom_clamped_qty,
                risk_usd: effective_risk_usd,
                rationale: format!(
                    "Paper-only {:?} blueprint: TP1 1.5R ({tp1_price}) + Break-Even shift, TP2 3.0R ({tp2_price}), funded-headroom clamped qty {funded_headroom_clamped_qty} <= std {standard_qty}.",
                    side
                ),
            })
        });

        rows.push(SetupRadarRow {
            symbol: slice.symbol.to_string(),
            feed_mode: slice.feed_mode.to_string(),
            composite_edge_score: composite_score,
            direction,
            conviction_tier,
            tony_vfi_badge,
            ny_box_badge,
            sniper_badge,
            manipulation_badge,
            golden_zone_fvg_badge,
            crystal_ball_summary,
            orderflow_proximity_note,
            sami_macro_badge,
            fast_edge_headline_badge,
            mistake_shield_warnings: warnings,
            blackout_capped,
            blueprint,
        });
    }

    rows.sort_by(|a, b| {
        b.composite_edge_score
            .cmp(&a.composite_edge_score)
            .then_with(|| a.symbol.cmp(&b.symbol))
    });

    SetupRadarReport {
        evaluated_at_ms: inputs.now_ms,
        is_red_folder_blackout: inputs.macro_calendar.is_red_folder_blackout,
        next_red_event_countdown_secs: inputs.macro_calendar.next_red_event_countdown_secs,
        rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ide::load_tony_suite_presets;
    use crate::rules::{InstructorNamespace, RuleRegistry};
    use rust_decimal_macros::dec;
    use std::path::Path;
    use traddy_domain::{Candle, InstrumentRegistry, Timeframe};
    use traddy_indicators::SinIccSniperMode;
    use traddy_market_data::live_feeds::{
        CalendarImpact, InstitutionalOrderLevel, LiveNewsHeadline, OrderFlowLevelKind,
        RawCalendarItem,
    };

    #[test]
    fn tony_sin_namespace_has_7_verified_rules_and_ide_loads_all_7_pine_presets() {
        let reg = RuleRegistry::seeded_from_verified_manifest();
        assert_eq!(reg.approved_for(InstructorNamespace::Icc).len(), 6);
        assert_eq!(reg.approved_for(InstructorNamespace::TonySin).len(), 7);
        assert_eq!(reg.approved_for(InstructorNamespace::Sami).len(), 0);
        assert_eq!(reg.approved_for(InstructorNamespace::CueBanks).len(), 0);
        assert_eq!(reg.approved_for(InstructorNamespace::Sci).len(), 0);

        let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .expect("workspace root");
        let presets = load_tony_suite_presets(repo_root);
        assert_eq!(presets.len(), 7);
        for p in &presets {
            assert!(!p.source_code.is_empty(), "empty source for {}", p.filename);
            assert_eq!(p.sha256.len(), 64);
            assert!(
                reg.approved_for(InstructorNamespace::TonySin)
                    .iter()
                    .any(|r| r.source_sha256.as_deref() == Some(p.sha256.as_str())),
                "preset {} sha256 {} missing in RuleRegistry",
                p.filename,
                p.sha256
            );
        }
        let apex = presets
            .iter()
            .find(|p| p.filename == "tony_vfi_apex_predator.pine")
            .expect("apex preset");
        assert_eq!(
            apex.sha256,
            "0453282b9404e043f646811e25e3291aa5feec9fda9e114935f930c79aad4937"
        );
        assert_eq!(apex.provenance, "USER_VERBATIM_PINE");
        assert!(!apex.overlay);
    }

    #[test]
    fn unreleased_actual_never_coerces_to_zero_surprise_and_ff_myfxbook_deduplicate() {
        let release_ms = 1_798_551_000_000i64; // T+10m from now_ms
        let now_ms = release_ms - 10 * 60_000; // T-10m -> inside T-15m..T+5m blackout!

        let ff = vec![
            RawCalendarItem {
                source_id: "forexfactory_calendar".into(),
                event_id: "ff1".into(),
                title: "Non-Farm Employment Change".into(),
                country: "USD".into(),
                release_time_ms: release_ms,
                fetched_at_ms: now_ms,
                impact: CalendarImpact::High,
                impact_raw: "High".into(),
                actual_raw: "".into(),
                forecast_raw: "200K".into(),
                previous_raw: "180K".into(),
                actual_value: None,
                forecast_value: Some(200.0),
                previous_value: Some(180.0),
                unit: "K".into(),
                actual_unit: "".into(),
                forecast_unit: "K".into(),
                previous_unit: "K".into(),
                url: None,
            },
            RawCalendarItem {
                source_id: "forexfactory_calendar".into(),
                event_id: "ff2".into(),
                title: "Core CPI m/m".into(),
                country: "USD".into(),
                release_time_ms: release_ms - 3_600_000,
                fetched_at_ms: now_ms,
                impact: CalendarImpact::High,
                impact_raw: "High".into(),
                actual_raw: "".into(),
                forecast_raw: "0.2%".into(),
                previous_raw: "0.2%".into(),
                actual_value: None,
                forecast_value: Some(0.2),
                previous_value: Some(0.2),
                unit: "%".into(),
                actual_unit: "".into(),
                forecast_unit: "%".into(),
                previous_unit: "%".into(),
                url: None,
            },
        ];

        // Myfxbook publishes the actual for Core CPI (+0.4% vs +0.2% forecast) and also lists unreleased NFP
        let mfx = vec![
            RawCalendarItem {
                source_id: "myfxbook_calendar".into(),
                event_id: "mfx1".into(),
                title: "Non-Farm Payrolls".into(),
                country: "USD".into(),
                release_time_ms: release_ms,
                fetched_at_ms: now_ms,
                impact: CalendarImpact::High,
                impact_raw: "High".into(),
                actual_raw: "".into(),
                forecast_raw: "200K".into(),
                previous_raw: "180K".into(),
                actual_value: None,
                forecast_value: Some(200.0),
                previous_value: Some(180.0),
                unit: "K".into(),
                actual_unit: "".into(),
                forecast_unit: "K".into(),
                previous_unit: "K".into(),
                url: None,
            },
            RawCalendarItem {
                source_id: "myfxbook_calendar".into(),
                event_id: "mfx2".into(),
                title: "Core CPI m/m".into(),
                country: "USD".into(),
                release_time_ms: release_ms - 3_600_000,
                fetched_at_ms: now_ms,
                impact: CalendarImpact::High,
                impact_raw: "High".into(),
                actual_raw: "0.4%".into(),
                forecast_raw: "0.2%".into(),
                previous_raw: "0.2%".into(),
                actual_value: Some(0.4),
                forecast_value: Some(0.2),
                previous_value: Some(0.2),
                unit: "%".into(),
                actual_unit: "%".into(),
                forecast_unit: "%".into(),
                previous_unit: "%".into(),
                url: None,
            },
        ];

        let fused = fuse_live_calendar_with_sami(&ff, &mfx, now_ms, 15, 5);
        // Must deduplicate into 2 events (1 NFP + 1 Core CPI)
        assert_eq!(fused.events.len(), 2);
        assert!(fused.is_red_folder_blackout);
        assert_eq!(fused.next_red_event_countdown_secs, Some(600));

        let nfp = fused
            .events
            .iter()
            .find(|e| e.release_time_ms == release_ms)
            .expect("fused NFP");
        // Unreleased actual MUST keep surprise_tempete_ac == None (never -200.0!)
        assert_eq!(nfp.actual_value, None);
        assert_eq!(nfp.surprise_tempete_ac, None);
        assert_eq!(nfp.sami_intensity, None);
        assert_eq!(nfp.sources.len(), 2);

        let cpi = fused
            .events
            .iter()
            .find(|e| e.title.contains("CPI"))
            .expect("fused Core CPI");
        assert!((cpi.surprise_tempete_ac.unwrap() - 0.2).abs() < 1e-6);
        assert!(cpi.sami_intensity.unwrap() >= 2);
        assert!(cpi
            .symbol_biases
            .iter()
            .any(|b| b.symbol == "XAUUSD" && b.model_label == "HYPOTHESIS_USER_SUPPLIED"));
        assert!(cpi
            .symbol_biases
            .iter()
            .any(|b| b.symbol == "EURUSD" && b.model_label == "STANDARD_MACRO_SURPRISE_MODEL"));
    }

    #[test]
    fn setup_radar_boosts_aligned_apex_vfi_judas_gz_and_caps_during_red_folder_blackout() {
        let registry = InstrumentRegistry::canonical();
        // Build 80 closed M5 bars on XAUUSD trending up cleanly into a bullish bounce
        let base_ms = 1_798_549_200_000i64;
        let mut m5_bars = Vec::new();
        for i in 0..80usize {
            let open_t = base_ms + (i as i64) * 300_000;
            let wave = if i < 30 {
                2620.0 + (i as f64) * 1.2
            } else if i < 50 {
                2656.0 - ((i - 30) as f64) * 1.1 // pullback into Golden Zone ~2634
            } else {
                2634.0 + ((i - 50) as f64) * 1.4
            };
            let o = rust_decimal::Decimal::from_f64_retain(wave).unwrap().round_dp(2);
            let c = rust_decimal::Decimal::from_f64_retain(wave + 0.8).unwrap().round_dp(2);
            let h = c + dec!(1.20);
            let l = o - dec!(0.90);
            m5_bars.push(Candle {
                symbol: "XAUUSD".into(),
                timeframe: Timeframe::M5,
                open_time_ms: open_t,
                close_time_ms: open_t + 300_000,
                open: o,
                high: h,
                low: l,
                close: c,
                volume: dec!(250),
                spread_ticks: 3,
                is_closed: true,
                source: "TEST".into(),
                is_synthetic: false,
            });
        }
        let m15_bars = traddy_market_data::resample_causal(&m5_bars, Timeframe::M15);
        let h1_bars = traddy_market_data::resample_causal(&m5_bars, Timeframe::H1);
        let h4_bars = traddy_market_data::resample_causal(&m5_bars, Timeframe::H4);
        let d1_bars = h4_bars.clone();
        let now_ms = m5_bars.last().unwrap().close_time_ms;

        let orderflow = vec![InstitutionalOrderLevel {
            level_id: "of1".into(),
            symbol: "XAUUSD".into(),
            kind: OrderFlowLevelKind::RestingBid,
            price: m5_bars.last().unwrap().close.to_string().parse::<f64>().unwrap() - 0.5,
            price_decimal: m5_bars.last().unwrap().close - dec!(0.50),
            size_text: Some("$500m".into()),
            note: "Sovereign bids".into(),
            source_id: "forexlive_orders".into(),
            source_url: "https://investinglive.com/orders/1".into(),
            headline_id: "h1".into(),
            published_at_ms: now_ms - 60_000,
        }];
        let headlines = vec![LiveNewsHeadline {
            headline_id: "pres1".into(),
            source_id: "whitehouse_presidential".into(),
            category: "PRESIDENTIAL".into(),
            title: "White House announces new tariff review boosting gold safe-haven demand".into(),
            summary: "Executive tariff review.".into(),
            link: "https://www.whitehouse.gov/news/1".into(),
            published_at_ms: now_ms - 30_000,
            fetched_at_ms: now_ms,
            platform_brand: "WHITE_HOUSE".into(),
            shock_tier: "EXECUTIVE_TARIFF_SHOCK".into(),
            affected_symbols: vec!["XAUUSD".into(), "GC".into()],
            fast_edge_priority: 96,
        }];

        let calm_macro = fuse_live_calendar_with_sami(&[], &[], now_ms, 15, 5);
        let sym_slice = [SymbolRadarSlice {
            symbol: "XAUUSD",
            feed_mode: "SYNTHETIC_SANDBOX",
            m5_bars: &m5_bars,
            m15_bars: &m15_bars,
            h1_bars: &h1_bars,
            h4_bars: &h4_bars,
            d1_bars: &d1_bars,
        }];
        let report_calm = evaluate_unified_setup_radar(&SetupRadarInputs {
            symbols: &sym_slice,
            registry: &registry,
            macro_calendar: &calm_macro,
            orderflow_levels: &orderflow,
            headlines: &headlines,
            sniper_mode: SinIccSniperMode::Balanced,
            account_equity_usd: dec!(100000),
            risk_pct: dec!(0.5),
            funded_remaining_daily_headroom_usd: Some(dec!(200)),
            recent_journal_mistakes: &["FOMO_CHASE".to_string()],
            now_ms,
        });
        assert_eq!(report_calm.rows.len(), 1);
        let row_calm = &report_calm.rows[0];
        assert!(!row_calm.blackout_capped);
        assert!(row_calm.composite_edge_score > 35);
        let bp = row_calm.blueprint.as_ref().expect("execution blueprint");
        assert!(bp.funded_headroom_clamped_qty <= bp.standard_qty);
        assert!(!row_calm.mistake_shield_warnings.is_empty());

        // Active Red-Folder Blackout MUST cap composite_edge_score <= 35 and mark blackout_capped = true!
        let blackout_ff = vec![RawCalendarItem {
            source_id: "forexfactory_calendar".into(),
            event_id: "ff_red".into(),
            title: "FOMC Statement".into(),
            country: "USD".into(),
            release_time_ms: now_ms + 5 * 60_000,
            fetched_at_ms: now_ms,
            impact: CalendarImpact::High,
            impact_raw: "High".into(),
            actual_raw: "".into(),
            forecast_raw: "".into(),
            previous_raw: "".into(),
            actual_value: None,
            forecast_value: None,
            previous_value: None,
            unit: "".into(),
            actual_unit: "".into(),
            forecast_unit: "".into(),
            previous_unit: "".into(),
            url: None,
        }];
        let blackout_macro = fuse_live_calendar_with_sami(&blackout_ff, &[], now_ms, 15, 5);
        let report_blackout = evaluate_unified_setup_radar(&SetupRadarInputs {
            symbols: &sym_slice,
            registry: &registry,
            macro_calendar: &blackout_macro,
            orderflow_levels: &orderflow,
            headlines: &headlines,
            sniper_mode: SinIccSniperMode::Balanced,
            account_equity_usd: dec!(100000),
            risk_pct: dec!(0.5),
            funded_remaining_daily_headroom_usd: Some(dec!(200)),
            recent_journal_mistakes: &[],
            now_ms,
        });
        assert!(report_blackout.rows[0].blackout_capped);
        assert!(report_blackout.rows[0].composite_edge_score <= 35);
        assert_eq!(
            report_blackout.rows[0].conviction_tier,
            ConvictionTier::BlockedOrWait
        );
    }
}
