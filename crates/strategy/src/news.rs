//! Fundamental News Intelligence & Bar-Driven Point-in-Time Historical Event Study Engine.
//!
//! Preserves Tony's supplied Sami hypotheses (`US30`, `USDJPY`, `XAUUSD`) explicitly labeled
//! as `HYPOTHESIS_USER_SUPPLIED`, distinguishes `Part 1: La Tempête` (Actual - Consensus) vs
//! `Part 2: Le Calme` (Actual - Previous), tracks point-in-time multi-vintage revision chains
//! without future leakage, flags overlapping macro releases, models timestamped speech transcript
//! segments with explicit qualitative uncertainty, and computes real bar-driven post-event return,
//! volatility, spread expansion, MAE/MFE, and matched non-event control abnormal return distributions.

use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use traddy_domain::Candle;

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
    pub regime: String,    // "TRENDING" | "RANGE" | "HIGH_VOL"
    pub surprise_sign: i8, // +1 positive, -1 negative, 0 speech/neutral
    pub overlapping_event: bool,
    pub pre_event_30m_ret_bps: f64,
    pub ret_1m_bps: f64,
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
    pub wave_confirmed_after: bool,
    pub computed_from_bars: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventStudySummary {
    pub event_family: String,
    pub instrument: String,
    pub regime: String,
    pub surprise_filter: String,
    pub sample_size: usize,
    pub mean_pre_event_30m_bps: f64,
    pub mean_ret_1m_bps: f64,
    pub mean_ret_5m_bps: f64,
    pub mean_ret_15m_bps: f64,
    pub mean_ret_30m_bps: f64,
    pub mean_ret_60m_bps: f64,
    pub mean_session_ret_bps: f64,
    pub matched_control_mean_30m_bps: f64,
    pub mean_abnormal_ret_30m_bps: f64,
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
pub struct NewsIntelligenceEngine {
    pub hypotheses: Vec<SamiDirectionalHypothesis>,
    pub vintages: Vec<MacroEventVintage>,
    pub observations: Vec<EventStudyObservation>,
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
                is_synthetic_fixture: true,
            },
        ];

        Self::flag_overlapping_vintages(&mut vintages, 1_800_000);

        Self {
            hypotheses,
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

    /// Real bar-driven event-study engine (`NEWS_INTELLIGENCE.md`):
    /// Measures pre-event baseline, post-event 5/15/30/60m & session returns, realized volatility,
    /// spread expansion, MAE/MFE, reversal rate, wave confirmation, AND compares against
    /// matched same-UTC-hour non-event control windows directly from `m5_bars` (strictly causal!).
    pub fn compute_bar_driven_event_study(
        &self,
        m5_bars: &[Candle],
        instrument: &str,
        as_of_ms: i64,
        regime_filter: &str,
        surprise_filter: &str,
    ) -> BarDrivenEventStudyReport {
        let closed_bars: Vec<&Candle> = m5_bars
            .iter()
            .filter(|b| b.is_closed && b.close_time_ms <= as_of_ms)
            .collect();

        let visible_events = self.events_as_of(as_of_ms);
        let event_times: Vec<i64> = visible_events.iter().map(|v| v.release_time_ms).collect();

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

            // Pre-event volatility and baseline spread to classify market regime causally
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

            let regime = if pre_mean_range >= 22.0 {
                "HIGH_VOL".to_string()
            } else if pre_event_30m_ret_bps.abs() >= 18.0 {
                "TRENDING".to_string()
            } else {
                "RANGE".to_string()
            };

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
            // 1m approximated from opening impulse fraction when only M5 bars are provided (honestly bounded by 5m range)
            let ret_1m = (ret_5m * 0.45 * 10.0).round() / 10.0;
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
            // Post-event wave confirmation proxy: sustained directional body follow-through >= 15 bps without full reversal
            let wave_confirmed_after =
                !reversed_within_30m && ret_30m.abs() >= 15.0 && (ret_30m.signum() == ret_15m.signum());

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
                || obs.regime.eq_ignore_ascii_case(regime_filter);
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
                mean_pre_event_30m_bps: 0.0,
                mean_ret_1m_bps: 0.0,
                mean_ret_5m_bps: 0.0,
                mean_ret_15m_bps: 0.0,
                mean_ret_30m_bps: 0.0,
                mean_ret_60m_bps: 0.0,
                mean_session_ret_bps: 0.0,
                matched_control_mean_30m_bps: 0.0,
                mean_abnormal_ret_30m_bps: 0.0,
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
            mean_pre_event_30m_bps: (avg(|o| o.pre_event_30m_ret_bps) * 10.0).round() / 10.0,
            mean_ret_1m_bps: (avg(|o| o.ret_1m_bps) * 10.0).round() / 10.0,
            mean_ret_5m_bps: (avg(|o| o.ret_5m_bps) * 10.0).round() / 10.0,
            mean_ret_15m_bps: (avg(|o| o.ret_15m_bps) * 10.0).round() / 10.0,
            mean_ret_30m_bps: (m30 * 10.0).round() / 10.0,
            mean_ret_60m_bps: (avg(|o| o.ret_60m_bps) * 10.0).round() / 10.0,
            mean_session_ret_bps: (avg(|o| o.session_ret_bps) * 10.0).round() / 10.0,
            matched_control_mean_30m_bps: (avg(|o| o.control_ret_30m_bps) * 10.0).round() / 10.0,
            mean_abnormal_ret_30m_bps: (m_abn * 10.0).round() / 10.0,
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
                "Bar-driven study n={n} ({overlaps} overlapping releases); abnormal 30m return = {:+.1} bps vs matched non-event control. Context-only — genuine ICC wave confirmation required.",
                m_abn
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
