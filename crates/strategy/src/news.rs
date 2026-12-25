//! Fundamental News Intelligence & Bar-Driven Point-in-Time Historical Event Study Engine.
//!
//! Preserves Tony's supplied Sami hypotheses (`US30`, `USDJPY`, `XAUUSD`) explicitly labeled
//! as `HYPOTHESIS_USER_SUPPLIED`, distinguishes `Part 1: La Tempête` (Actual - Consensus) vs
//! `Part 2: Le Calme` (Actual - Previous), tracks point-in-time multi-vintage revision chains
//! without future leakage, flags overlapping macro releases, models timestamped speech transcript
//! segments with explicit qualitative uncertainty, and computes real bar-driven post-event return,
//! volatility, spread expansion, MAE/MFE, real `WaveStateMachine` confirmation, and matched
//! non-event control abnormal return distributions.
//!
//! Honesty guarantee: `ret_1m_bps` is computed ONLY when genuine M1 bars are provided (`Option<f64>`);
//! when only M5 bars are present, `ret_1m_bps` is `None` (never approximated as a proxy multiple).

use crate::rules::RuleRegistry;
use crate::wave::WaveStateMachine;
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use traddy_domain::{classify_session, Candle, Timeframe, WaveConfig};

fn default_rate_regime() -> String {
    "PAUSED".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SamiPhase {
    TempeteActualVsConsensus,
    CalmeActualVsPrevious,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProviderColor {
    Green,
    Red,
    Neutral,
    SpeechQualitative,
}

/// Point-in-time revision record for a macro release (strictly filtered by `revision_time_ms <= as_of_ms`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VintageRevision {
    pub revision_time_ms: i64,
    pub revised_field: String, // e.g. "prior" | "actual"
    pub old_value: f64,
    pub new_value: f64,
    pub source_note: String,
}

/// Timestamped qualitative speech transcript segment with explicit uncertainty (never forced numeric surprise).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpeechSegment {
    pub offset_secs: i64,
    pub speaker: String,
    pub excerpt: String,
    pub uncertainty_note: String,
    pub requires_wave_confirmation: bool,
}

/// Full Sami macro indicator specification catalog (`NEWS_INTELLIGENCE.md`).
/// Every entry is explicitly tagged `HYPOTHESIS_USER_SUPPLIED` so directional hypotheses are never
/// confused with verified statistical law.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamiIndicatorSpec {
    pub id: String,
    pub name: String,
    pub country: String,
    pub importance_stars: u8, // 1..=4
    pub category: String,     // INFLATION | LABOR | GROWTH_ACTIVITY | CENTRAL_BANK | HOUSING | FISCAL_TRADE
    pub instruments_affected: Vec<String>,
    pub us30_bias_on_green: String,
    pub usdjpy_bias_on_green: String,
    pub xauusd_bias_on_green: String,
    pub inverted_interpretation: bool,
    pub is_speech: bool,
    pub label: String, // Always "HYPOTHESIS_USER_SUPPLIED"
    pub source_locator: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MacroEventVintage {
    pub event_id: String,
    pub title: String,
    pub country: String,
    pub importance_stars: u8, // 1..=4 (e.g. Fed Chair Powell ****)
    pub release_time_ms: i64,
    pub vintage_time_ms: i64,
    pub source_url: String,
    pub actual: Option<f64>,
    pub forecast: Option<f64>,
    pub prior: Option<f64>,
    pub revised_prior: Option<f64>,
    pub units: String,
    pub provider_color: ProviderColor,
    pub historical_mean_abs_ac: Option<f64>,
    pub is_speech: bool,
    pub transcript_segment: Option<String>,
    #[serde(default)]
    pub transcript_segments: Vec<SpeechSegment>,
    #[serde(default)]
    pub revision_history: Vec<VintageRevision>,
    #[serde(default)]
    pub overlapping_events: Vec<String>,
    #[serde(default = "default_rate_regime")]
    pub rate_regime: String, // "HIKING" | "PAUSED" | "CUTTING"
    pub is_synthetic_fixture: bool,
}

impl MacroEventVintage {
    pub fn surprise_ac(&self) -> Option<f64> {
        Some(self.actual? - self.forecast?)
    }

    pub fn surprise_ap(&self) -> Option<f64> {
        Some(self.actual? - self.prior?)
    }

    /// Computes Sami workbook 1..=3 intensity scale against `Moyenne A-C`.
    pub fn sami_intensity(&self) -> Option<u8> {
        let s = self.surprise_ac()?.abs();
        let mean = self.historical_mean_abs_ac?.max(1e-9);
        let ratio = s / mean;
        if ratio < 0.75 {
            Some(1) // Faible
        } else if ratio < 1.5 {
            Some(2) // Moyen
        } else {
            Some(3) // Fort
        }
    }

    /// Returns a strict point-in-time view of this event as of `as_of_ms`, stripping any revisions
    /// published after `as_of_ms` so historical research never leaks revised prints!
    pub fn as_of_snapshot(&self, as_of_ms: i64) -> Option<Self> {
        if self.vintage_time_ms > as_of_ms {
            return None;
        }
        let visible_revs: Vec<VintageRevision> = self
            .revision_history
            .iter()
            .filter(|r| r.revision_time_ms <= as_of_ms)
            .cloned()
            .collect();
        let mut snap = self.clone();
        snap.revision_history = visible_revs.clone();
        if visible_revs.is_empty() && !self.revision_history.is_empty() {
            snap.revised_prior = None;
        } else if let Some(last_prior_rev) = visible_revs
            .iter()
            .rev()
            .find(|r| r.revised_field == "prior")
        {
            snap.revised_prior = Some(last_prior_rev.new_value);
        }
        Some(snap)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SamiDirectionalHypothesis {
    pub id: String,
    pub instrument: String,
    pub event_family: String,
    pub user_supplied_mapping: String,
    pub label: String, // Always "HYPOTHESIS_USER_SUPPLIED"
    pub inverse_caution: bool,
    pub source_locator: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventStudyObservation {
    pub event_id: String,
    pub title: String,
    pub instrument: String,
    pub release_time_ms: i64,
    pub regime: String,           // "TRENDING" | "RANGE" | "HIGH_VOL"
    pub rate_regime: String,      // "HIKING" | "PAUSED" | "CUTTING"
    pub session: String,          // SessionKind debug label
    pub liquidity_regime: String, // "THIN" | "NORMAL" | "ELEVATED"
    pub surprise_sign: i8,        // +1 positive, -1 negative, 0 speech/neutral
    pub overlapping_event: bool,
    pub pre_event_30m_ret_bps: f64,
    pub ret_1m_bps: Option<f64>, // Some(...) ONLY from genuine M1 bars; None if M1 absent!
    pub ret_5m_bps: f64,
    pub ret_15m_bps: f64,
    pub ret_30m_bps: f64,
    pub ret_60m_bps: f64,
    pub session_ret_bps: f64,
    pub control_ret_30m_bps: f64,
    pub abnormal_ret_30m_bps: f64,
    pub realized_vol_bps: f64,
    pub control_vol_bps: f64,
    pub spread_expansion_ratio: f64,
    pub mfe_bps: f64,
    pub mae_bps: f64,
    pub reversed_within_30m: bool,
    pub wave_confirmed_after: bool, // Computed via real causal WaveStateMachine (not a return proxy!)
    pub computed_from_bars: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventStudySummary {
    pub event_family: String,
    pub instrument: String,
    pub regime: String,
    pub surprise_filter: String,
    pub sample_size: usize,
    pub m1_bars_available: bool,
    pub mean_pre_event_30m_bps: f64,
    pub mean_ret_1m_bps: Option<f64>,
    pub mean_ret_5m_bps: f64,
    pub mean_ret_15m_bps: f64,
    pub mean_ret_30m_bps: f64,
    pub mean_ret_60m_bps: f64,
    pub mean_session_ret_bps: f64,
    pub matched_control_mean_30m_bps: f64,
    pub mean_abnormal_ret_30m_bps: f64,
    pub is_sample_size: usize,
    pub oos_sample_size: usize,
    pub is_mean_abnormal_30m_bps: Option<f64>,
    pub oos_mean_abnormal_30m_bps: Option<f64>,
    pub mean_spread_expansion_ratio: f64,
    pub ci95_30m_low_bps: f64,
    pub ci95_30m_high_bps: f64,
    pub ci95_abnormal_30m_low_bps: f64,
    pub ci95_abnormal_30m_high_bps: f64,
    pub reversal_rate: f64,
    pub wave_confirmation_rate: f64,
    pub overlapping_event_count: usize,
    pub computed_from_bars: bool,
    pub hypothesis_alignment_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BarDrivenEventStudyReport {
    pub instrument: String,
    pub regime_filter: String,
    pub surprise_filter: String,
    pub summary: EventStudySummary,
    pub observations: Vec<EventStudyObservation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportVintagesReport {
    pub imported_count: usize,
    pub skipped_count: usize,
    pub total_vintages: usize,
    pub overlapping_count: usize,
    pub errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NewsIntelligenceEngine {
    pub hypotheses: Vec<SamiDirectionalHypothesis>,
    #[serde(default)]
    pub sami_catalog: Vec<SamiIndicatorSpec>,
    pub vintages: Vec<MacroEventVintage>,
    pub observations: Vec<EventStudyObservation>,
}

/// Causal M5 -> M15 resampling helper internal to `traddy-strategy` (zero lookahead).
fn aggregate_m5_to_m15_causal(m5: &[&Candle]) -> Vec<Candle> {
    let tf_ms = Timeframe::M15.duration_ms();
    let mut out: Vec<Candle> = Vec::new();
    let mut bucket: Vec<&Candle> = Vec::new();
    let mut cur_bucket_start: Option<i64> = None;

    let flush = |b: &[&Candle], b_start: i64, out: &mut Vec<Candle>| {
        if b.len() < 3 {
            return;
        }
        let first = b[0];
        let last = b[b.len() - 1];
        let mut hi = first.high;
        let mut lo = first.low;
        let mut vol = rust_decimal::Decimal::ZERO;
        let mut max_sp = first.spread_ticks;
        for c in b {
            if c.high > hi {
                hi = c.high;
            }
            if c.low < lo {
                lo = c.low;
            }
            vol += c.volume;
            if c.spread_ticks > max_sp {
                max_sp = c.spread_ticks;
            }
        }
        out.push(Candle {
            symbol: first.symbol.clone(),
            timeframe: Timeframe::M15,
            open_time_ms: b_start,
            close_time_ms: b_start + tf_ms,
            open: first.open,
            high: hi,
            low: lo,
            close: last.close,
            volume: vol,
            spread_ticks: max_sp,
            is_closed: true,
            source: first.source.clone(),
            is_synthetic: first.is_synthetic,
        });
    };

    for c in m5 {
        let b_start = c.open_time_ms.div_euclid(tf_ms) * tf_ms;
        if let Some(prev) = cur_bucket_start {
            if prev != b_start {
                flush(&bucket, prev, &mut out);
                bucket.clear();
            }
        }
        cur_bucket_start = Some(b_start);
        bucket.push(c);
    }
    if let Some(prev) = cur_bucket_start {
        flush(&bucket, prev, &mut out);
    }
    out
}

fn build_sami_indicator_catalog() -> Vec<SamiIndicatorSpec> {
    let spec = |id: &str,
                name: &str,
                stars: u8,
                cat: &str,
                us30: &str,
                usdjpy: &str,
                xauusd: &str,
                inv: bool,
                speech: bool| SamiIndicatorSpec {
        id: id.into(),
        name: name.into(),
        country: "USD".into(),
        importance_stars: stars,
        category: cat.into(),
        instruments_affected: vec!["US30".into(), "USDJPY".into(), "XAUUSD".into(), "MNQ".into()],
        us30_bias_on_green: us30.into(),
        usdjpy_bias_on_green: usdjpy.into(),
        xauusd_bias_on_green: xauusd.into(),
        inverted_interpretation: inv,
        is_speech: speech,
        label: "HYPOTHESIS_USER_SUPPLIED".into(),
        source_locator: "NEWS_INTELLIGENCE.md + Sami Calendar Methodology".into(),
    };

    vec![
        spec("SAMI-IND-01", "US CPI m/m", 3, "INFLATION", "BEARISH (rate-hike pressure)", "BULLISH (stronger USD)", "BEARISH (higher real yields)", true, false),
        spec("SAMI-IND-02", "US CPI y/y", 3, "INFLATION", "BEARISH (rate-hike pressure)", "BULLISH (stronger USD)", "BEARISH (higher real yields)", true, false),
        spec("SAMI-IND-03", "US Core CPI m/m", 3, "INFLATION", "BEARISH (sticky inflation)", "BULLISH (stronger USD)", "BEARISH (higher real yields)", true, false),
        spec("SAMI-IND-04", "US Core CPI y/y", 3, "INFLATION", "BEARISH (sticky inflation)", "BULLISH (stronger USD)", "BEARISH (higher real yields)", true, false),
        spec("SAMI-IND-05", "US Core PCE Price Index m/m", 3, "INFLATION", "BEARISH (Fed hawkish risk)", "BULLISH (stronger USD)", "BEARISH (higher yields)", true, false),
        spec("SAMI-IND-06", "US PCE Price Index y/y", 2, "INFLATION", "BEARISH (rate-regime dependent)", "BULLISH (stronger USD)", "BEARISH (higher yields)", true, false),
        spec("SAMI-IND-07", "US PPI m/m", 2, "INFLATION", "BEARISH (pipeline inflation)", "BULLISH (stronger USD)", "BEARISH (higher yields)", true, false),
        spec("SAMI-IND-08", "US Core PPI m/m", 2, "INFLATION", "BEARISH (pipeline inflation)", "BULLISH (stronger USD)", "BEARISH (higher yields)", true, false),
        spec("SAMI-IND-09", "US Non-Farm Payrolls (NFP)", 3, "LABOR", "REGIME-DEPENDENT (growth vs Fed)", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-10", "US Unemployment Rate", 2, "LABOR", "REGIME-DEPENDENT (lower = tighter labor)", "BULLISH on lower print", "BEARISH on lower print", true, false),
        spec("SAMI-IND-11", "US Average Hourly Earnings m/m", 2, "LABOR", "BEARISH (wage-inflation pressure)", "BULLISH (stronger USD)", "BEARISH (hawkish Fed)", true, false),
        spec("SAMI-IND-12", "US Initial Jobless Claims", 2, "LABOR", "REGIME-DEPENDENT (lower = resilient labor)", "BULLISH on lower claims", "BEARISH on lower claims", true, false),
        spec("SAMI-IND-13", "US Continuing Jobless Claims", 1, "LABOR", "REGIME-DEPENDENT", "BULLISH on lower claims", "BEARISH on lower claims", true, false),
        spec("SAMI-IND-14", "US JOLTS Job Openings", 2, "LABOR", "REGIME-DEPENDENT (tight labor vs Fed)", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-15", "US ADP Non-Farm Employment Change", 2, "LABOR", "REGIME-DEPENDENT", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-16", "US ISM Manufacturing PMI", 2, "GROWTH_ACTIVITY", "BULLISH (expansion) / regime check", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-17", "US ISM Manufacturing Prices", 2, "INFLATION", "BEARISH (input inflation)", "BULLISH (stronger USD)", "BEARISH (higher yields)", true, false),
        spec("SAMI-IND-18", "US ISM Services PMI", 3, "GROWTH_ACTIVITY", "REGIME-DEPENDENT (dominant US sector)", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-19", "US S&P Global Flash Manufacturing PMI", 2, "GROWTH_ACTIVITY", "BULLISH (expansion) / regime check", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-20", "US S&P Global Flash Services PMI", 2, "GROWTH_ACTIVITY", "REGIME-DEPENDENT", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-21", "US Retail Sales m/m", 3, "GROWTH_ACTIVITY", "BULLISH (consumer strength) / Fed check", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-22", "US Core Retail Sales m/m", 2, "GROWTH_ACTIVITY", "BULLISH (consumer demand)", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-23", "US Advance GDP q/q", 3, "GROWTH_ACTIVITY", "BULLISH (growth)", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-24", "US Durable Goods Orders m/m", 2, "GROWTH_ACTIVITY", "BULLISH (capex strength)", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-25", "US Core Durable Goods Orders m/m", 2, "GROWTH_ACTIVITY", "BULLISH (capex strength)", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-26", "US CB Consumer Confidence", 2, "GROWTH_ACTIVITY", "BULLISH (sentiment)", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-27", "US Prelim UMich Consumer Sentiment", 2, "GROWTH_ACTIVITY", "BULLISH (watch 5y inflation expectations)", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-28", "US FOMC Federal Funds Rate Decision", 4, "CENTRAL_BANK", "BEARISH on hawkish surprise / BULLISH on dovish", "BULLISH on higher rate", "BEARISH on higher rate", true, false),
        spec("SAMI-IND-29", "US FOMC Economic Projections (SEP)", 3, "CENTRAL_BANK", "QUALITATIVE + DOT-PLOT MEDIAN", "BULLISH on higher terminal dots", "BEARISH on higher terminal dots", true, false),
        spec("SAMI-IND-30", "Fed Chair Powell Speaks ****", 4, "CENTRAL_BANK", "QUALITATIVE SPEECH — ABSTAIN UNTIL WAVE", "QUALITATIVE SPEECH — ABSTAIN UNTIL WAVE", "QUALITATIVE SPEECH — ABSTAIN UNTIL WAVE", false, true),
        spec("SAMI-IND-31", "US Federal Budget Balance", 2, "FISCAL_TRADE", "INVERTED PER USER NOTE — VERIFY REGIME", "INVERTED PER USER NOTE (deficit impact)", "INVERTED PER USER NOTE", true, false),
        spec("SAMI-IND-32", "US Empire State & Philly Fed Mfg Index", 1, "GROWTH_ACTIVITY", "BULLISH (regional industrial impulse)", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
        spec("SAMI-IND-33", "US Housing Starts, Permits, Home Sales & Trade Balance", 1, "HOUSING", "BULLISH (cyclical growth)", "BULLISH (stronger USD)", "BEARISH (stronger USD)", false, false),
    ]
}

impl NewsIntelligenceEngine {
    pub fn seeded() -> Self {
        let hypotheses = vec![
            SamiDirectionalHypothesis {
                id: "SAMI-US30-CPI".into(),
                instrument: "US30".into(),
                event_family: "US CPI m/m & Core CPI".into(),
                user_supplied_mapping: "Hot/good USD CPI can drive US30 DOWN (inverse rate expectations)".into(),
                label: "HYPOTHESIS_USER_SUPPLIED".into(),
                inverse_caution: true,
                source_locator: "NEWS_INTELLIGENCE.md §US30 + alt_calendar.xlsx".into(),
            },
            SamiDirectionalHypothesis {
                id: "SAMI-US30-POWELL".into(),
                instrument: "US30".into(),
                event_family: "Fed Chair Powell Speaks **** / FOMC".into(),
                user_supplied_mapping: "Qualitative transcript & policy tone; no numeric surprise — abstain until wave confirmation".into(),
                label: "HYPOTHESIS_USER_SUPPLIED".into(),
                inverse_caution: false,
                source_locator: "NEWS_INTELLIGENCE.md §US30".into(),
            },
            SamiDirectionalHypothesis {
                id: "SAMI-USDJPY-CPI".into(),
                instrument: "USDJPY".into(),
                event_family: "US CPI / Flash Services & Mfg PMI".into(),
                user_supplied_mapping: "Green (good USD) = bullish USDJPY; Red (bad USD) = bearish USDJPY; Federal Budget Balance inverted per user note".into(),
                label: "HYPOTHESIS_USER_SUPPLIED".into(),
                inverse_caution: true,
                source_locator: "NEWS_INTELLIGENCE.md §USD/JPY".into(),
            },
            SamiDirectionalHypothesis {
                id: "SAMI-XAUUSD-USD".into(),
                instrument: "XAUUSD".into(),
                event_family: "US CPI *** / Unemployment ** / Initial Claims * / Powell ****".into(),
                user_supplied_mapping: "Red USD news historically linked with XAUUSD strength; Green USD news with XAUUSD weakness (verify by rate regime)".into(),
                label: "HYPOTHESIS_USER_SUPPLIED".into(),
                inverse_caution: true,
                source_locator: "NEWS_INTELLIGENCE.md §XAU/USD + sami_calendar.xlsx".into(),
            },
        ];

        // Deterministic point-in-time fixtures aligned to the 4-day Digital Twin timeline
        // Base twin start = 2026-11-02 12:00 UTC (1_793_620_800_000) -> 08:30 EST = 13:30 UTC (base_t)
        let base_t: i64 = 1_793_626_200_000; // Day 1 13:30 UTC
        let mut vintages = vec![
            MacroEventVintage {
                event_id: "EVT-US-CPI-2026-11-02".into(),
                title: "United States CPI m/m ***".into(),
                country: "USD".into(),
                importance_stars: 3,
                release_time_ms: base_t,
                vintage_time_ms: base_t,
                source_url: "https://www.bls.gov/cpi/".into(),
                actual: Some(0.1),
                forecast: Some(0.3),
                prior: Some(0.2),
                revised_prior: Some(0.1),
                units: "% MoM".into(),
                provider_color: ProviderColor::Red,
                historical_mean_abs_ac: Some(0.12),
                is_speech: false,
                transcript_segment: None,
                transcript_segments: vec![],
                revision_history: vec![VintageRevision {
                    revision_time_ms: base_t + 2_592_000_000, // Next month's CPI release revision
                    revised_field: "prior".into(),
                    old_value: 0.2,
                    new_value: 0.1,
                    source_note: "BLS benchmark revision published 30 days later (must stay hidden before revision_time_ms)".into(),
                }],
                overlapping_events: vec![],
                rate_regime: "PAUSED".into(),
                is_synthetic_fixture: true,
            },
            MacroEventVintage {
                event_id: "EVT-US-CORE-CPI-2026-11-02".into(),
                title: "United States Core CPI m/m ***".into(),
                country: "USD".into(),
                importance_stars: 3,
                release_time_ms: base_t, // Simultaneous release -> triggers overlap flag!
                vintage_time_ms: base_t,
                source_url: "https://www.bls.gov/cpi/".into(),
                actual: Some(0.2),
                forecast: Some(0.3),
                prior: Some(0.3),
                revised_prior: None,
                units: "% MoM".into(),
                provider_color: ProviderColor::Red,
                historical_mean_abs_ac: Some(0.10),
                is_speech: false,
                transcript_segment: None,
                transcript_segments: vec![],
                revision_history: vec![],
                overlapping_events: vec![],
                rate_regime: "PAUSED".into(),
                is_synthetic_fixture: true,
            },
            MacroEventVintage {
                event_id: "EVT-US-PMI-2026-11-02".into(),
                title: "ISM Manufacturing PMI **".into(),
                country: "USD".into(),
                importance_stars: 2,
                release_time_ms: base_t + 5_400_000, // Day 1 15:00 UTC (10:00 EST)
                vintage_time_ms: base_t + 5_400_000,
                source_url: "https://www.ismworld.org/".into(),
                actual: Some(51.4),
                forecast: Some(49.8),
                prior: Some(49.2),
                revised_prior: None,
                units: "Index".into(),
                provider_color: ProviderColor::Green,
                historical_mean_abs_ac: Some(1.1),
                is_speech: false,
                transcript_segment: None,
                transcript_segments: vec![],
                revision_history: vec![],
                overlapping_events: vec![],
                rate_regime: "PAUSED".into(),
                is_synthetic_fixture: true,
            },
            MacroEventVintage {
                event_id: "EVT-US-CLAIMS-2026-11-03".into(),
                title: "Initial Jobless Claims *".into(),
                country: "USD".into(),
                importance_stars: 2,
                release_time_ms: base_t + 86_400_000, // Day 2 13:30 UTC
                vintage_time_ms: base_t + 86_400_000,
                source_url: "https://www.dol.gov/ui/data.pdf".into(),
                actual: Some(242.0),
                forecast: Some(225.0),
                prior: Some(221.0),
                revised_prior: Some(223.0),
                units: "K".into(),
                provider_color: ProviderColor::Red,
                historical_mean_abs_ac: Some(11.5),
                is_speech: false,
                transcript_segment: None,
                transcript_segments: vec![],
                revision_history: vec![VintageRevision {
                    revision_time_ms: base_t + 86_400_000,
                    revised_field: "prior".into(),
                    old_value: 221.0,
                    new_value: 223.0,
                    source_note: "DOL concurrent prior-week revision published with release".into(),
                }],
                overlapping_events: vec![],
                rate_regime: "PAUSED".into(),
                is_synthetic_fixture: true,
            },
            MacroEventVintage {
                event_id: "EVT-US-ADP-2026-11-04".into(),
                title: "ADP Non-Farm Employment Change **".into(),
                country: "USD".into(),
                importance_stars: 2,
                release_time_ms: base_t + 172_800_000, // Day 3 13:30 UTC
                vintage_time_ms: base_t + 172_800_000,
                source_url: "https://adpemploymentreport.com/".into(),
                actual: Some(196.0),
                forecast: Some(150.0),
                prior: Some(143.0),
                revised_prior: Some(148.0),
                units: "K".into(),
                provider_color: ProviderColor::Green,
                historical_mean_abs_ac: Some(24.0),
                is_speech: false,
                transcript_segment: None,
                transcript_segments: vec![],
                revision_history: vec![VintageRevision {
                    revision_time_ms: base_t + 172_800_000,
                    revised_field: "prior".into(),
                    old_value: 143.0,
                    new_value: 148.0,
                    source_note: "Prior month payroll revision concurrent with release".into(),
                }],
                overlapping_events: vec![],
                rate_regime: "CUTTING".into(),
                is_synthetic_fixture: true,
            },
            MacroEventVintage {
                event_id: "EVT-FOMC-POWELL-2026-11-04".into(),
                title: "Fed Chair Powell Speaks ****".into(),
                country: "USD".into(),
                importance_stars: 4,
                release_time_ms: base_t + 189_000_000, // Day 3 18:00 UTC (13:00 EST)
                vintage_time_ms: base_t + 189_000_000,
                source_url: "https://www.federalreserve.gov/monetarypolicy.htm".into(),
                actual: None,
                forecast: None,
                prior: None,
                revised_prior: None,
                units: "Speech".into(),
                provider_color: ProviderColor::SpeechQualitative,
                historical_mean_abs_ac: None,
                is_speech: true,
                transcript_segment: Some(
                    "Synthetic qualitative placeholder: data-dependent path; quantitative surprise intentionally None.".into(),
                ),
                transcript_segments: vec![
                    SpeechSegment {
                        offset_secs: 0,
                        speaker: "Fed Chair Powell".into(),
                        excerpt: "[SYNTHETIC FIXTURE] Opening prepared remarks reiterate dual-mandate balance and data-dependent meetings.".into(),
                        uncertainty_note: "Qualitative tone carries high directional ambiguity; numeric surprise is intentionally None.".into(),
                        requires_wave_confirmation: true,
                    },
                    SpeechSegment {
                        offset_secs: 720,
                        speaker: "Fed Chair Powell (Q&A)".into(),
                        excerpt: "[SYNTHETIC FIXTURE] Q&A emphasizes patience before committing to preset rate adjustments.".into(),
                        uncertainty_note: "Two-way whip risk elevated during Q&A; wait for post-speech 15m BOS + 5m CHoCH confirmation.".into(),
                        requires_wave_confirmation: true,
                    },
                ],
                revision_history: vec![],
                overlapping_events: vec![],
                rate_regime: "CUTTING".into(),
                is_synthetic_fixture: true,
            },
            MacroEventVintage {
                event_id: "EVT-US-NFP-2026-11-05".into(),
                title: "United States Non-Farm Payrolls ***".into(),
                country: "USD".into(),
                importance_stars: 3,
                release_time_ms: base_t + 288_000_000, // Strictly inside final 20% sealed holdout window (81.5h > 76.8h cutoff!)
                vintage_time_ms: base_t + 288_000_000,
                source_url: "https://www.bls.gov/ces/".into(),
                actual: Some(118.0),
                forecast: Some(175.0),
                prior: Some(182.0),
                revised_prior: Some(165.0),
                units: "K".into(),
                provider_color: ProviderColor::Red,
                historical_mean_abs_ac: Some(38.0),
                is_speech: false,
                transcript_segment: None,
                transcript_segments: vec![],
                revision_history: vec![VintageRevision {
                    revision_time_ms: base_t + 288_000_000,
                    revised_field: "prior".into(),
                    old_value: 182.0,
                    new_value: 165.0,
                    source_note: "Two-month net payroll revision released with NFP".into(),
                }],
                overlapping_events: vec![],
                rate_regime: "CUTTING".into(),
                is_synthetic_fixture: true,
            },
        ];

        Self::flag_overlapping_vintages(&mut vintages, 1_800_000);

        Self {
            hypotheses,
            sami_catalog: build_sami_indicator_catalog(),
            vintages,
            observations: vec![],
        }
    }

    /// Flags any macro releases occurring within `window_ms` (default ±30m) of another release.
    pub fn flag_overlapping_vintages(vintages: &mut [MacroEventVintage], window_ms: i64) {
        let times: Vec<(String, i64)> = vintages
            .iter()
            .map(|v| (v.event_id.clone(), v.release_time_ms))
            .collect();
        for v in vintages.iter_mut() {
            v.overlapping_events = times
                .iter()
                .filter(|(id, t)| id != &v.event_id && (*t - v.release_time_ms).abs() <= window_ms)
                .map(|(id, _)| id.clone())
                .collect();
        }
    }

    /// Strict point-in-time retrieval: NEVER returns events or revisions with `vintage_time_ms > as_of_ms`.
    pub fn events_as_of(&self, as_of_ms: i64) -> Vec<MacroEventVintage> {
        self.vintages
            .iter()
            .filter_map(|v| v.as_of_snapshot(as_of_ms))
            .collect()
    }

    /// Imports macro release vintages from CSV with strict point-in-time validation (`vintage_time_ms >= release_time_ms`).
    /// Header: `event_id,title,country,importance_stars,release_time_ms,vintage_time_ms,actual,forecast,prior,units,provider_color,is_speech,rate_regime,source_url`
    pub fn import_vintages_csv(&mut self, csv: &str) -> ImportVintagesReport {
        let mut imported_count = 0usize;
        let mut skipped_count = 0usize;
        let mut errors = Vec::new();

        for (line_no, raw_line) in csv.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || (line_no == 0 && line.to_lowercase().contains("event_id")) {
                continue;
            }
            let cols: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
            if cols.len() < 10 {
                skipped_count += 1;
                errors.push(format!("line {}: expected >= 10 columns, got {}", line_no + 1, cols.len()));
                continue;
            }
            let event_id = cols[0].to_string();
            let title = cols[1].to_string();
            let country = if cols[2].is_empty() { "USD".to_string() } else { cols[2].to_string() };
            let importance_stars = cols[3].parse::<u8>().unwrap_or(2).clamp(1, 4);
            let Ok(release_time_ms) = cols[4].parse::<i64>() else {
                skipped_count += 1;
                errors.push(format!("line {}: invalid release_time_ms '{}'", line_no + 1, cols[4]));
                continue;
            };
            let vintage_time_ms = cols[5].parse::<i64>().unwrap_or(release_time_ms);
            if vintage_time_ms < release_time_ms {
                skipped_count += 1;
                errors.push(format!(
                    "line {}: vintage_time_ms ({vintage_time_ms}) < release_time_ms ({release_time_ms}) rejected to prevent lookahead",
                    line_no + 1
                ));
                continue;
            }
            let actual = if cols[6].is_empty() { None } else { cols[6].parse::<f64>().ok() };
            let forecast = if cols[7].is_empty() { None } else { cols[7].parse::<f64>().ok() };
            let prior = if cols[8].is_empty() { None } else { cols[8].parse::<f64>().ok() };
            let units = cols[9].to_string();
            let provider_color = match cols.get(10).copied().unwrap_or("NEUTRAL").to_uppercase().as_str() {
                "GREEN" => ProviderColor::Green,
                "RED" => ProviderColor::Red,
                "SPEECH_QUALITATIVE" | "SPEECH" => ProviderColor::SpeechQualitative,
                _ => ProviderColor::Neutral,
            };
            let is_speech = cols
                .get(11)
                .map(|v| matches!(v.to_lowercase().as_str(), "true" | "1" | "yes"))
                .unwrap_or(provider_color == ProviderColor::SpeechQualitative);
            let rate_regime = cols
                .get(12)
                .filter(|v| !v.is_empty())
                .map(|v| v.to_uppercase())
                .unwrap_or_else(default_rate_regime);
            let source_url = cols
                .get(13)
                .filter(|v| !v.is_empty())
                .map(|v| (*v).to_string())
                .unwrap_or_else(|| "local://csv-import".into());

            let rec = MacroEventVintage {
                event_id: event_id.clone(),
                title,
                country,
                importance_stars,
                release_time_ms,
                vintage_time_ms,
                source_url,
                actual,
                forecast,
                prior,
                revised_prior: None,
                units,
                provider_color,
                historical_mean_abs_ac: None,
                is_speech,
                transcript_segment: None,
                transcript_segments: vec![],
                revision_history: vec![],
                overlapping_events: vec![],
                rate_regime,
                is_synthetic_fixture: false,
            };
            if let Some(existing) = self.vintages.iter_mut().find(|v| v.event_id == event_id) {
                *existing = rec;
            } else {
                self.vintages.push(rec);
            }
            imported_count += 1;
        }

        self.vintages.sort_by_key(|v| v.release_time_ms);
        Self::flag_overlapping_vintages(&mut self.vintages, 1_800_000);
        let overlapping_count = self
            .vintages
            .iter()
            .filter(|v| !v.overlapping_events.is_empty())
            .count();

        ImportVintagesReport {
            imported_count,
            skipped_count,
            total_vintages: self.vintages.len(),
            overlapping_count,
            errors,
        }
    }

    /// Imports macro release vintages from JSON array (or `{"vintages": [...]}`), validating point-in-time honesty.
    pub fn import_vintages_json(&mut self, json: &str) -> Result<ImportVintagesReport, String> {
        let parsed: Vec<MacroEventVintage> = if let Ok(vec) = serde_json::from_str::<Vec<MacroEventVintage>>(json) {
            vec
        } else {
            let val: serde_json::Value = serde_json::from_str(json).map_err(|e| format!("Invalid JSON: {e}"))?;
            let arr = val
                .get("vintages")
                .ok_or_else(|| "JSON must be an array of MacroEventVintage or {\"vintages\": [...]}".to_string())?;
            serde_json::from_value(arr.clone()).map_err(|e| format!("Invalid vintages array: {e}"))?
        };

        let mut imported_count = 0usize;
        let mut skipped_count = 0usize;
        let mut errors = Vec::new();

        for v in parsed {
            if v.vintage_time_ms < v.release_time_ms {
                skipped_count += 1;
                errors.push(format!(
                    "{}: vintage_time_ms ({}) < release_time_ms ({}) rejected to prevent lookahead",
                    v.event_id, v.vintage_time_ms, v.release_time_ms
                ));
                continue;
            }
            if let Some(existing) = self.vintages.iter_mut().find(|x| x.event_id == v.event_id) {
                *existing = v;
            } else {
                self.vintages.push(v);
            }
            imported_count += 1;
        }

        self.vintages.sort_by_key(|v| v.release_time_ms);
        Self::flag_overlapping_vintages(&mut self.vintages, 1_800_000);
        let overlapping_count = self
            .vintages
            .iter()
            .filter(|v| !v.overlapping_events.is_empty())
            .count();

        Ok(ImportVintagesReport {
            imported_count,
            skipped_count,
            total_vintages: self.vintages.len(),
            overlapping_count,
            errors,
        })
    }

    /// Backward-compatible bar-driven event study using M5 bars only (`ret_1m_bps = None` — zero fabricated 1m proxies!).
    pub fn compute_bar_driven_event_study(
        &self,
        m5_bars: &[Candle],
        instrument: &str,
        as_of_ms: i64,
        regime_filter: &str,
        surprise_filter: &str,
    ) -> BarDrivenEventStudyReport {
        self.compute_bar_driven_event_study_with_m1(
            m5_bars,
            None,
            instrument,
            as_of_ms,
            regime_filter,
            surprise_filter,
        )
    }

    /// Real bar-driven event-study engine (`NEWS_INTELLIGENCE.md`):
    /// - Measures `ret_1m_bps` ONLY from genuine `m1_bars` when present (`None` otherwise — never fabricated!).
    /// - Evaluates `wave_confirmed_after` using the REAL causal `WaveStateMachine` over post-event bars.
    /// - Tags `regime`, `rate_regime`, `session`, and `liquidity_regime` causally.
    /// - Compares against matched same-UTC-hour non-event control windows and reports IS/OOS splits.
    pub fn compute_bar_driven_event_study_with_m1(
        &self,
        m5_bars: &[Candle],
        m1_bars: Option<&[Candle]>,
        instrument: &str,
        as_of_ms: i64,
        regime_filter: &str,
        surprise_filter: &str,
    ) -> BarDrivenEventStudyReport {
        let closed_bars: Vec<&Candle> = m5_bars
            .iter()
            .filter(|b| b.is_closed && b.close_time_ms <= as_of_ms)
            .collect();
        let closed_m1: Vec<&Candle> = m1_bars
            .map(|bars| {
                bars.iter()
                    .filter(|b| b.is_closed && b.close_time_ms <= as_of_ms)
                    .collect()
            })
            .unwrap_or_default();

        let visible_events = self.events_as_of(as_of_ms);
        let event_times: Vec<i64> = visible_events.iter().map(|v| v.release_time_ms).collect();
        let rules = RuleRegistry::seeded_from_verified_manifest();

        let mut observations = Vec::new();

        for ev in &visible_events {
            // Find the first M5 bar whose window covers or immediately follows release_time_ms
            let pos = closed_bars.partition_point(|b| b.open_time_ms < ev.release_time_ms);
            // Require at least 6 bars pre-event (30m) and 6 bars post-event (30m) inside visible history
            if pos < 6 || pos + 6 >= closed_bars.len() {
                continue;
            }
            let base_bar = closed_bars[pos - 1];
            let base_px = base_bar.close.to_f64().unwrap_or(0.0);
            if base_px <= 0.0 {
                continue;
            }

            let bps_from = |px: f64| ((px - base_px) / base_px) * 10_000.0;
            let pre_px = closed_bars[pos - 6].open.to_f64().unwrap_or(base_px);
            let pre_event_30m_ret_bps = ((base_px - pre_px) / pre_px.max(1e-9)) * 10_000.0;

            // Pre-event volatility and baseline spread to classify market & liquidity regime causally
            let pre_slice = &closed_bars[(pos - 6)..pos];
            let pre_ranges_bps: Vec<f64> = pre_slice
                .iter()
                .map(|b| {
                    let h = b.high.to_f64().unwrap_or(base_px);
                    let l = b.low.to_f64().unwrap_or(base_px);
                    ((h - l) / base_px) * 10_000.0
                })
                .collect();
            let pre_mean_range = pre_ranges_bps.iter().sum::<f64>() / pre_ranges_bps.len() as f64;
            let pre_mean_spread = (pre_slice.iter().map(|b| b.spread_ticks.max(1)).sum::<i64>()
                as f64)
                / pre_slice.len() as f64;
            let pre_mean_vol = pre_slice
                .iter()
                .map(|b| b.volume.to_f64().unwrap_or(0.0))
                .sum::<f64>()
                / pre_slice.len().max(1) as f64;

            let regime = if pre_mean_range >= 22.0 {
                "HIGH_VOL".to_string()
            } else if pre_event_30m_ret_bps.abs() >= 18.0 {
                "TRENDING".to_string()
            } else {
                "RANGE".to_string()
            };
            let liquidity_regime = if pre_mean_spread >= 20.0 || pre_mean_vol < 100.0 {
                "THIN".to_string()
            } else if pre_mean_vol >= 350.0 {
                "ELEVATED".to_string()
            } else {
                "NORMAL".to_string()
            };
            let session_label = format!("{:?}", classify_session(ev.release_time_ms));

            let surprise_sign = match ev.surprise_ac() {
                Some(s) if s > 1e-9 => 1i8,
                Some(s) if s < -1e-9 => -1i8,
                _ => 0i8,
            };

            let ret_at = |offset: usize| -> f64 {
                let idx = (pos + offset).min(closed_bars.len() - 1);
                bps_from(closed_bars[idx].close.to_f64().unwrap_or(base_px))
            };
            let ret_5m = ret_at(0);
            // Genuine 1m return ONLY when real M1 bars cover the release timestamp! Never fabricated!
            let ret_1m: Option<f64> = if !closed_m1.is_empty() {
                let m1_pos = closed_m1.partition_point(|b| b.open_time_ms < ev.release_time_ms);
                if m1_pos > 0 && m1_pos < closed_m1.len() {
                    let b_pre = closed_m1[m1_pos - 1];
                    let b_ev = closed_m1[m1_pos];
                    // Ensure the M1 bar actually covers the event minute (within 60s of release)
                    if (b_ev.open_time_ms - ev.release_time_ms).abs() <= 60_000 {
                        let m1_base = b_pre.close.to_f64().unwrap_or(0.0);
                        let m1_close = b_ev.close.to_f64().unwrap_or(m1_base);
                        if m1_base > 0.0 {
                            Some((((m1_close - m1_base) / m1_base) * 10_000.0 * 10.0).round() / 10.0)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            let ret_15m = ret_at(2);
            let ret_30m = ret_at(5);
            let ret_60m = ret_at(11);
            let session_ret = ret_at(47); // 4 hours post-event (clamped to visible bars)

            let post_end = (pos + 6).min(closed_bars.len());
            let post_slice = &closed_bars[pos..post_end];
            let post_rets: Vec<f64> = post_slice
                .iter()
                .map(|b| {
                    let o = b.open.to_f64().unwrap_or(base_px);
                    let c = b.close.to_f64().unwrap_or(base_px);
                    ((c - o) / o.max(1e-9)) * 10_000.0
                })
                .collect();
            let mean_pr = post_rets.iter().sum::<f64>() / post_rets.len().max(1) as f64;
            let realized_vol_bps = (post_rets
                .iter()
                .map(|r| (r - mean_pr).powi(2))
                .sum::<f64>()
                / post_rets.len().max(1) as f64)
                .sqrt();

            let post_max_spread = post_slice
                .iter()
                .map(|b| b.spread_ticks.max(1))
                .max()
                .unwrap_or(1) as f64;
            let spread_expansion_ratio = (post_max_spread / pre_mean_spread.max(1.0) * 100.0).round() / 100.0;

            let max_high = post_slice
                .iter()
                .map(|b| b.high.to_f64().unwrap_or(base_px))
                .fold(base_px, f64::max);
            let min_low = post_slice
                .iter()
                .map(|b| b.low.to_f64().unwrap_or(base_px))
                .fold(base_px, f64::min);
            let mfe_bps = bps_from(max_high);
            let mae_bps = bps_from(min_low);

            let reversed_within_30m =
                (ret_5m > 2.0 && ret_30m < -2.0) || (ret_5m < -2.0 && ret_30m > 2.0);

            // Real causal WaveStateMachine confirmation check over [pos-36 .. pos+18] (up to 90m post-event)
            let wave_start = pos.saturating_sub(36);
            let wave_end = (pos + 18).min(closed_bars.len());
            let wave_m5_slice = &closed_bars[wave_start..wave_end];
            let wave_m15_bars = aggregate_m5_to_m15_causal(wave_m5_slice);
            let mut fsm = WaveStateMachine::new(
                instrument,
                WaveConfig {
                    require_approved_rules: true,
                    require_closed_bars: true,
                    allow_wick_only_break: false,
                    indication_minutes: 15,
                    confirmation_minutes: 5,
                    enforce_session_windows: false,
                },
            );
            let mut m15_idx = 0usize;
            for b5 in wave_m5_slice {
                while m15_idx < wave_m15_bars.len() && wave_m15_bars[m15_idx].close_time_ms <= b5.close_time_ms {
                    fsm.on_m15_bar(&wave_m15_bars[m15_idx], &rules);
                    m15_idx += 1;
                }
                fsm.on_m5_bar(b5, &rules);
            }
            let wave_confirmed_after = fsm
                .proposals
                .iter()
                .any(|p| p.timestamp_ms >= ev.release_time_ms && p.timestamp_ms <= ev.release_time_ms + 5_400_000);

            // Matched non-event control windows: same UTC hour-of-day (±1h) on bars strictly >90m away from ANY macro event!
            let target_tod_ms = ev.release_time_ms.rem_euclid(86_400_000);
            let mut ctrl_rets = Vec::new();
            let mut ctrl_vols = Vec::new();
            let mut c_idx = 6usize;
            while c_idx + 6 < closed_bars.len() {
                let bt = closed_bars[c_idx].open_time_ms;
                let tod = bt.rem_euclid(86_400_000);
                let near_same_hour = (tod - target_tod_ms).abs() <= 3_600_000;
                let far_from_events = event_times.iter().all(|&et| (bt - et).abs() > 5_400_000);
                if near_same_hour && far_from_events {
                    let cb_px = closed_bars[c_idx - 1].close.to_f64().unwrap_or(0.0);
                    if cb_px > 0.0 {
                        let c30 = ((closed_bars[c_idx + 5].close.to_f64().unwrap_or(cb_px) - cb_px)
                            / cb_px)
                            * 10_000.0;
                        ctrl_rets.push(c30);
                        let c_slice = &closed_bars[c_idx..(c_idx + 6)];
                        let c_r: Vec<f64> = c_slice
                            .iter()
                            .map(|b| {
                                let o = b.open.to_f64().unwrap_or(cb_px);
                                let cl = b.close.to_f64().unwrap_or(cb_px);
                                ((cl - o) / o.max(1e-9)) * 10_000.0
                            })
                            .collect();
                        let cm = c_r.iter().sum::<f64>() / c_r.len().max(1) as f64;
                        let cv = (c_r.iter().map(|r| (r - cm).powi(2)).sum::<f64>()
                            / c_r.len().max(1) as f64)
                            .sqrt();
                        ctrl_vols.push(cv);
                    }
                    c_idx += 12; // non-overlapping hourly stride
                } else {
                    c_idx += 1;
                }
            }

            let control_ret_30m_bps = if ctrl_rets.is_empty() {
                0.0
            } else {
                ctrl_rets.iter().sum::<f64>() / ctrl_rets.len() as f64
            };
            let control_vol_bps = if ctrl_vols.is_empty() {
                realized_vol_bps
            } else {
                ctrl_vols.iter().sum::<f64>() / ctrl_vols.len() as f64
            };
            let abnormal_ret_30m_bps = ret_30m - control_ret_30m_bps;

            let obs = EventStudyObservation {
                event_id: ev.event_id.clone(),
                title: ev.title.clone(),
                instrument: instrument.to_string(),
                release_time_ms: ev.release_time_ms,
                regime,
                rate_regime: ev.rate_regime.clone(),
                session: session_label,
                liquidity_regime,
                surprise_sign,
                overlapping_event: !ev.overlapping_events.is_empty(),
                pre_event_30m_ret_bps: (pre_event_30m_ret_bps * 10.0).round() / 10.0,
                ret_1m_bps: ret_1m,
                ret_5m_bps: (ret_5m * 10.0).round() / 10.0,
                ret_15m_bps: (ret_15m * 10.0).round() / 10.0,
                ret_30m_bps: (ret_30m * 10.0).round() / 10.0,
                ret_60m_bps: (ret_60m * 10.0).round() / 10.0,
                session_ret_bps: (session_ret * 10.0).round() / 10.0,
                control_ret_30m_bps: (control_ret_30m_bps * 10.0).round() / 10.0,
                abnormal_ret_30m_bps: (abnormal_ret_30m_bps * 10.0).round() / 10.0,
                realized_vol_bps: (realized_vol_bps * 10.0).round() / 10.0,
                control_vol_bps: (control_vol_bps * 10.0).round() / 10.0,
                spread_expansion_ratio,
                mfe_bps: (mfe_bps * 10.0).round() / 10.0,
                mae_bps: (mae_bps * 10.0).round() / 10.0,
                reversed_within_30m,
                wave_confirmed_after,
                computed_from_bars: true,
            };

            let regime_ok = regime_filter.eq_ignore_ascii_case("ALL")
                || obs.regime.eq_ignore_ascii_case(regime_filter)
                || obs.rate_regime.eq_ignore_ascii_case(regime_filter);
            let surprise_ok = match surprise_filter.to_uppercase().as_str() {
                "POSITIVE" | "GREEN" => obs.surprise_sign > 0,
                "NEGATIVE" | "RED" => obs.surprise_sign < 0,
                "SPEECH" | "NEUTRAL" => obs.surprise_sign == 0,
                _ => true,
            };
            if regime_ok && surprise_ok {
                observations.push(obs);
            }
        }

        let summary = Self::aggregate_observations(
            &observations,
            instrument,
            regime_filter,
            surprise_filter,
        );

        BarDrivenEventStudyReport {
            instrument: instrument.to_string(),
            regime_filter: regime_filter.to_string(),
            surprise_filter: surprise_filter.to_string(),
            summary,
            observations,
        }
    }

    pub fn aggregate_observations(
        matched: &[EventStudyObservation],
        instrument: &str,
        regime: &str,
        surprise_filter: &str,
    ) -> EventStudySummary {
        let n = matched.len();
        if n == 0 {
            return EventStudySummary {
                event_family: "US Macro Releases (Bar-Driven Event Study)".into(),
                instrument: instrument.into(),
                regime: regime.into(),
                surprise_filter: surprise_filter.into(),
                sample_size: 0,
                m1_bars_available: false,
                mean_pre_event_30m_bps: 0.0,
                mean_ret_1m_bps: None,
                mean_ret_5m_bps: 0.0,
                mean_ret_15m_bps: 0.0,
                mean_ret_30m_bps: 0.0,
                mean_ret_60m_bps: 0.0,
                mean_session_ret_bps: 0.0,
                matched_control_mean_30m_bps: 0.0,
                mean_abnormal_ret_30m_bps: 0.0,
                is_sample_size: 0,
                oos_sample_size: 0,
                is_mean_abnormal_30m_bps: None,
                oos_mean_abnormal_30m_bps: None,
                mean_spread_expansion_ratio: 1.0,
                ci95_30m_low_bps: 0.0,
                ci95_30m_high_bps: 0.0,
                ci95_abnormal_30m_low_bps: 0.0,
                ci95_abnormal_30m_high_bps: 0.0,
                reversal_rate: 0.0,
                wave_confirmation_rate: 0.0,
                overlapping_event_count: 0,
                computed_from_bars: true,
                hypothesis_alignment_note: "INSUFFICIENT_SAMPLE_ABSTAIN".into(),
            };
        }

        let avg = |f: fn(&EventStudyObservation) -> f64| {
            matched.iter().map(f).sum::<f64>() / n as f64
        };
        let m1_vals: Vec<f64> = matched.iter().filter_map(|o| o.ret_1m_bps).collect();
        let mean_ret_1m_bps = if m1_vals.is_empty() {
            None
        } else {
            Some(((m1_vals.iter().sum::<f64>() / m1_vals.len() as f64) * 10.0).round() / 10.0)
        };
        let m1_bars_available = !m1_vals.is_empty();

        // Chronological 60%/40% In-Sample / Out-of-Sample stability split
        let mut sorted = matched.to_vec();
        sorted.sort_by_key(|o| o.release_time_ms);
        let (is_sample_size, oos_sample_size, is_mean_abnormal_30m_bps, oos_mean_abnormal_30m_bps) =
            if sorted.len() >= 2 {
                let split = ((sorted.len() * 60) / 100).clamp(1, sorted.len() - 1);
                let is_slice = &sorted[..split];
                let oos_slice = &sorted[split..];
                let is_m = (is_slice.iter().map(|o| o.abnormal_ret_30m_bps).sum::<f64>()
                    / is_slice.len() as f64
                    * 10.0)
                    .round()
                    / 10.0;
                let oos_m = (oos_slice.iter().map(|o| o.abnormal_ret_30m_bps).sum::<f64>()
                    / oos_slice.len() as f64
                    * 10.0)
                    .round()
                    / 10.0;
                (is_slice.len(), oos_slice.len(), Some(is_m), Some(oos_m))
            } else {
                (sorted.len(), 0, Some(sorted[0].abnormal_ret_30m_bps), None)
            };

        let m30 = avg(|o| o.ret_30m_bps);
        let m_abn = avg(|o| o.abnormal_ret_30m_bps);
        let se = |vals: Vec<f64>, mean: f64| -> f64 {
            if vals.len() <= 1 {
                0.0
            } else {
                let var = vals.iter().map(|v| (v - mean).powi(2)).sum::<f64>()
                    / (vals.len() - 1) as f64;
                (var / vals.len() as f64).sqrt()
            }
        };
        let se30 = se(matched.iter().map(|o| o.ret_30m_bps).collect(), m30);
        let se_abn = se(matched.iter().map(|o| o.abnormal_ret_30m_bps).collect(), m_abn);
        let rev_rate = matched.iter().filter(|o| o.reversed_within_30m).count() as f64 / n as f64;
        let wave_rate = matched.iter().filter(|o| o.wave_confirmed_after).count() as f64 / n as f64;
        let overlaps = matched.iter().filter(|o| o.overlapping_event).count();

        EventStudySummary {
            event_family: "US Macro Releases (Bar-Driven Event Study vs Matched Control)".into(),
            instrument: instrument.into(),
            regime: regime.into(),
            surprise_filter: surprise_filter.into(),
            sample_size: n,
            m1_bars_available,
            mean_pre_event_30m_bps: (avg(|o| o.pre_event_30m_ret_bps) * 10.0).round() / 10.0,
            mean_ret_1m_bps,
            mean_ret_5m_bps: (avg(|o| o.ret_5m_bps) * 10.0).round() / 10.0,
            mean_ret_15m_bps: (avg(|o| o.ret_15m_bps) * 10.0).round() / 10.0,
            mean_ret_30m_bps: (m30 * 10.0).round() / 10.0,
            mean_ret_60m_bps: (avg(|o| o.ret_60m_bps) * 10.0).round() / 10.0,
            mean_session_ret_bps: (avg(|o| o.session_ret_bps) * 10.0).round() / 10.0,
            matched_control_mean_30m_bps: (avg(|o| o.control_ret_30m_bps) * 10.0).round() / 10.0,
            mean_abnormal_ret_30m_bps: (m_abn * 10.0).round() / 10.0,
            is_sample_size,
            oos_sample_size,
            is_mean_abnormal_30m_bps,
            oos_mean_abnormal_30m_bps,
            mean_spread_expansion_ratio: (avg(|o| o.spread_expansion_ratio) * 100.0).round() / 100.0,
            ci95_30m_low_bps: ((m30 - 1.96 * se30) * 10.0).round() / 10.0,
            ci95_30m_high_bps: ((m30 + 1.96 * se30) * 10.0).round() / 10.0,
            ci95_abnormal_30m_low_bps: ((m_abn - 1.96 * se_abn) * 10.0).round() / 10.0,
            ci95_abnormal_30m_high_bps: ((m_abn + 1.96 * se_abn) * 10.0).round() / 10.0,
            reversal_rate: (rev_rate * 1000.0).round() / 1000.0,
            wave_confirmation_rate: (wave_rate * 1000.0).round() / 1000.0,
            overlapping_event_count: overlaps,
            computed_from_bars: true,
            hypothesis_alignment_note: format!(
                "Bar-driven study n={n} (IS={is_sample_size}, OOS={oos_sample_size}, {overlaps} overlapping); abnormal 30m return = {:+.1} bps vs matched control; M1 granularity: {}. Context-only — genuine ICC wave confirmation required.",
                m_abn,
                if m1_bars_available { "REAL_M1_BARS" } else { "NONE_M5_ONLY" }
            ),
        }
    }

    pub fn summarize_event_study(&self, instrument: &str, regime: &str) -> EventStudySummary {
        let matched: Vec<EventStudyObservation> = self
            .observations
            .iter()
            .filter(|o| o.instrument == instrument && (regime == "ALL" || o.regime == regime))
            .cloned()
            .collect();
        Self::aggregate_observations(&matched, instrument, regime, "ALL")
    }
}
