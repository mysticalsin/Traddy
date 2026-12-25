//! Fundamental News Intelligence & Point-in-Time Historical Event Study Engine.
//!
//! Preserves Tony's supplied Sami hypotheses (`US30`, `USDJPY`, `XAUUSD`) explicitly labeled
//! as `HYPOTHESIS_USER_SUPPLIED`, distinguishes `Part 1: La Tempête` (Actual - Consensus) vs
//! `Part 2: Le Calme` (Actual - Previous), tracks point-in-time revisions/vintages without
//! future leakage, and computes empirical 1/5/15/30/60m & session return distributions.

use serde::{Deserialize, Serialize};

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
    pub instrument: String,
    pub regime: String, // e.g. "HIKING_HIGH_VOL", "CUTTING_TREND", "RANGE"
    pub surprise_sign: i8, // +1 positive, -1 negative, 0 neutral
    pub ret_1m_bps: f64,
    pub ret_5m_bps: f64,
    pub ret_15m_bps: f64,
    pub ret_30m_bps: f64,
    pub ret_60m_bps: f64,
    pub session_ret_bps: f64,
    pub realized_vol_bps: f64,
    pub mfe_bps: f64,
    pub mae_bps: f64,
    pub reversed_within_30m: bool,
    pub wave_confirmed_after: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EventStudySummary {
    pub event_family: String,
    pub instrument: String,
    pub regime: String,
    pub sample_size: usize,
    pub mean_ret_1m_bps: f64,
    pub mean_ret_5m_bps: f64,
    pub mean_ret_15m_bps: f64,
    pub mean_ret_30m_bps: f64,
    pub mean_ret_60m_bps: f64,
    pub mean_session_ret_bps: f64,
    pub ci95_30m_low_bps: f64,
    pub ci95_30m_high_bps: f64,
    pub reversal_rate: f64,
    pub wave_confirmation_rate: f64,
    pub hypothesis_alignment_note: String,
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

        // Deterministic point-in-time fixtures labeled synthetic_fixture: true
        let base_t: i64 = 1_793_626_200_000; // 2026-11-02 13:30 UTC (08:30 EST CPI/Claims window)
        let vintages = vec![
            MacroEventVintage {
                event_id: "EVT-US-CPI-2026-11".into(),
                title: "United States CPI m/m ***".into(),
                country: "USD".into(),
                importance_stars: 3,
                release_time_ms: base_t,
                vintage_time_ms: base_t,
                source_url: "https://www.bls.gov/cpi/".into(),
                actual: Some(0.1),
                forecast: Some(0.3),
                prior: Some(0.2),
                revised_prior: None,
                units: "% MoM".into(),
                provider_color: ProviderColor::Red,
                historical_mean_abs_ac: Some(0.12),
                is_speech: false,
                transcript_segment: None,
                is_synthetic_fixture: true,
            },
            MacroEventVintage {
                event_id: "EVT-US-CLAIMS-2026-11".into(),
                title: "Initial Jobless Claims *".into(),
                country: "USD".into(),
                importance_stars: 2,
                release_time_ms: base_t + 86_400_000,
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
                is_synthetic_fixture: true,
            },
            MacroEventVintage {
                event_id: "EVT-FOMC-POWELL-2026-11".into(),
                title: "Fed Chair Powell Speaks ****".into(),
                country: "USD".into(),
                importance_stars: 4,
                release_time_ms: base_t + 172_800_000,
                vintage_time_ms: base_t + 172_800_000,
                source_url: "https://www.federalreserve.gov/monetarypolicy.htm".into(),
                actual: None,
                forecast: None,
                prior: None,
                revised_prior: None,
                units: "Speech".into(),
                provider_color: ProviderColor::SpeechQualitative,
                historical_mean_abs_ac: None,
                is_speech: true,
                transcript_segment: Some("Synthetic placeholder: data-dependent path; quantitative surprise intentionally None.".into()),
                is_synthetic_fixture: true,
            },
        ];

        // Synthetic historical event-study observations across regimes for XAUUSD / USDJPY / US30
        let observations = vec![
            EventStudyObservation { event_id: "CPI-H1".into(), instrument: "XAUUSD".into(), regime: "CUTTING_CYCLE".into(), surprise_sign: -1, ret_1m_bps: 28.0, ret_5m_bps: 45.0, ret_15m_bps: 62.0, ret_30m_bps: 74.0, ret_60m_bps: 88.0, session_ret_bps: 112.0, realized_vol_bps: 44.0, mfe_bps: 120.0, mae_bps: -18.0, reversed_within_30m: false, wave_confirmed_after: true },
            EventStudyObservation { event_id: "CPI-H2".into(), instrument: "XAUUSD".into(), regime: "CUTTING_CYCLE".into(), surprise_sign: -1, ret_1m_bps: 22.0, ret_5m_bps: 31.0, ret_15m_bps: 48.0, ret_30m_bps: 55.0, ret_60m_bps: 64.0, session_ret_bps: 80.0, realized_vol_bps: 39.0, mfe_bps: 92.0, mae_bps: -24.0, reversed_within_30m: false, wave_confirmed_after: true },
            EventStudyObservation { event_id: "CPI-H3".into(), instrument: "XAUUSD".into(), regime: "CUTTING_CYCLE".into(), surprise_sign: -1, ret_1m_bps: 35.0, ret_5m_bps: 12.0, ret_15m_bps: -15.0, ret_30m_bps: -28.0, ret_60m_bps: -10.0, session_ret_bps: -18.0, realized_vol_bps: 58.0, mfe_bps: 40.0, mae_bps: -45.0, reversed_within_30m: true, wave_confirmed_after: false },
            EventStudyObservation { event_id: "CPI-H4".into(), instrument: "XAUUSD".into(), regime: "CUTTING_CYCLE".into(), surprise_sign: -1, ret_1m_bps: 19.0, ret_5m_bps: 38.0, ret_15m_bps: 52.0, ret_30m_bps: 61.0, ret_60m_bps: 71.0, session_ret_bps: 95.0, realized_vol_bps: 37.0, mfe_bps: 105.0, mae_bps: -14.0, reversed_within_30m: false, wave_confirmed_after: true },
            EventStudyObservation { event_id: "CPI-J1".into(), instrument: "USDJPY".into(), regime: "CUTTING_CYCLE".into(), surprise_sign: -1, ret_1m_bps: -24.0, ret_5m_bps: -36.0, ret_15m_bps: -49.0, ret_30m_bps: -58.0, ret_60m_bps: -65.0, session_ret_bps: -78.0, realized_vol_bps: 34.0, mfe_bps: 14.0, mae_bps: -86.0, reversed_within_30m: false, wave_confirmed_after: true },
            EventStudyObservation { event_id: "CPI-J2".into(), instrument: "USDJPY".into(), regime: "CUTTING_CYCLE".into(), surprise_sign: -1, ret_1m_bps: -18.0, ret_5m_bps: -29.0, ret_15m_bps: -41.0, ret_30m_bps: -44.0, ret_60m_bps: -52.0, session_ret_bps: -61.0, realized_vol_bps: 31.0, mfe_bps: 10.0, mae_bps: -70.0, reversed_within_30m: false, wave_confirmed_after: true },
            EventStudyObservation { event_id: "CPI-U1".into(), instrument: "US30".into(), regime: "CUTTING_CYCLE".into(), surprise_sign: -1, ret_1m_bps: 16.0, ret_5m_bps: 28.0, ret_15m_bps: 42.0, ret_30m_bps: 51.0, ret_60m_bps: 60.0, session_ret_bps: 74.0, realized_vol_bps: 42.0, mfe_bps: 88.0, mae_bps: -20.0, reversed_within_30m: false, wave_confirmed_after: true },
        ];

        Self {
            hypotheses,
            vintages,
            observations,
        }
    }

    /// Strict point-in-time retrieval: NEVER returns events or revisions with `vintage_time_ms > as_of_ms`.
    pub fn events_as_of(&self, as_of_ms: i64) -> Vec<&MacroEventVintage> {
        self.vintages
            .iter()
            .filter(|v| v.vintage_time_ms <= as_of_ms)
            .collect()
    }

    pub fn summarize_event_study(&self, instrument: &str, regime: &str) -> EventStudySummary {
        let matched: Vec<&EventStudyObservation> = self
            .observations
            .iter()
            .filter(|o| o.instrument == instrument && (regime == "ALL" || o.regime == regime))
            .collect();
        let n = matched.len();
        if n == 0 {
            return EventStudySummary {
                event_family: "US CPI / Macro (Synthetic Fixture)".into(),
                instrument: instrument.into(),
                regime: regime.into(),
                sample_size: 0,
                mean_ret_1m_bps: 0.0,
                mean_ret_5m_bps: 0.0,
                mean_ret_15m_bps: 0.0,
                mean_ret_30m_bps: 0.0,
                mean_ret_60m_bps: 0.0,
                mean_session_ret_bps: 0.0,
                ci95_30m_low_bps: 0.0,
                ci95_30m_high_bps: 0.0,
                reversal_rate: 0.0,
                wave_confirmation_rate: 0.0,
                hypothesis_alignment_note: "INSUFFICIENT_SAMPLE_ABSTAIN".into(),
            };
        }

        let avg = |f: fn(&EventStudyObservation) -> f64| matched.iter().map(|o| f(o)).sum::<f64>() / n as f64;
        let m30 = avg(|o| o.ret_30m_bps);
        let var30 = if n > 1 {
            matched.iter().map(|o| (o.ret_30m_bps - m30).powi(2)).sum::<f64>() / (n - 1) as f64
        } else {
            0.0
        };
        let se30 = (var30 / n as f64).sqrt();
        let rev_rate = matched.iter().filter(|o| o.reversed_within_30m).count() as f64 / n as f64;
        let wave_rate = matched.iter().filter(|o| o.wave_confirmed_after).count() as f64 / n as f64;

        EventStudySummary {
            event_family: "US CPI / Macro (Synthetic Fixture)".into(),
            instrument: instrument.into(),
            regime: regime.into(),
            sample_size: n,
            mean_ret_1m_bps: (avg(|o| o.ret_1m_bps) * 10.0).round() / 10.0,
            mean_ret_5m_bps: (avg(|o| o.ret_5m_bps) * 10.0).round() / 10.0,
            mean_ret_15m_bps: (avg(|o| o.ret_15m_bps) * 10.0).round() / 10.0,
            mean_ret_30m_bps: (m30 * 10.0).round() / 10.0,
            mean_ret_60m_bps: (avg(|o| o.ret_60m_bps) * 10.0).round() / 10.0,
            mean_session_ret_bps: (avg(|o| o.session_ret_bps) * 10.0).round() / 10.0,
            ci95_30m_low_bps: ((m30 - 1.96 * se30) * 10.0).round() / 10.0,
            ci95_30m_high_bps: ((m30 + 1.96 * se30) * 10.0).round() / 10.0,
            reversal_rate: (rev_rate * 1000.0).round() / 1000.0,
            wave_confirmation_rate: (wave_rate * 1000.0).round() / 1000.0,
            hypothesis_alignment_note: format!(
                "Synthetic fixture n={n}; context-only — requires genuine ICC wave confirmation before paper setup."
            ),
        }
    }
}
