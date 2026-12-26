//! Market State Engine & Independent-Group Confluence Engine.
//!
//! Enforces V4/V5/V8 principles:
//! - Confluence is ONE coequal pillar alongside Market Structure, Wave Confirmation,
//!   Key Levels, Fundamental News Context, and Data Quality — NEVER the sole strategy.
//! - Correlated signals inside the same evidence group count ONCE (no double counting).
//! - Missing mandatory evidence (e.g. stale feed or absent genuine wave) yields WAIT.
//! - Supports clean ablation modes: `ConfluenceFull`, `WaveOnly`, `LevelsOnly`, `NewsOnly`.

use crate::wave::{WaveSetupProposal, WaveState};
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use traddy_domain::{SessionKind, Side};
use traddy_indicators::{KeyLevel, LevelReaction, WaveQualityMetrics};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EvidenceGroupKind {
    HigherTfStructure,
    LevelReaction,
    WaveConfirmation,
    SessionLiquidity,
    NewsRegime,
    DataQuality,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Polarity {
    Bullish,
    Bearish,
    Neutral,
    Veto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawSignal {
    pub id: String,
    pub group: EvidenceGroupKind,
    pub correlation_bucket: String,
    pub polarity: Polarity,
    pub strength: f64, // Diagnostic [0.0, 1.0], NOT calibrated probability
    pub mandatory: bool,
    pub source_rule_id: String,
    pub explanation: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AblationMode {
    ConfluenceFull,
    WaveOnly,
    LevelsOnly,
    NewsOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroupScore {
    pub group: EvidenceGroupKind,
    pub polarity: Polarity,
    pub deduplicated_strength: f64,
    pub raw_signal_count: usize,
    pub effective_independent_count: usize,
    pub explanations: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DecisionPosture {
    Wait,
    PaperCandidate,
    AbstainVeto,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvidenceCard {
    pub signal_id: String,
    pub group: EvidenceGroupKind,
    pub correlation_bucket: String,
    pub polarity: Polarity,
    pub strength: f64,
    pub mandatory: bool,
    pub deduplicated_kept: bool,
    pub source_rule_id: String,
    pub explanation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfluenceAssessment {
    pub mode: AblationMode,
    pub posture: DecisionPosture,
    pub proposed_side: Option<Side>,
    pub diagnostic_score: f64, // Explicitly diagnostic, NOT probability
    pub independent_supporting_groups: usize,
    pub group_scores: Vec<GroupScore>,
    #[serde(default)]
    pub evidence_cards: Vec<EvidenceCard>,
    pub contrary_evidence: Vec<String>,
    pub abstention_reasons: Vec<String>,
    pub source_rule_ids: Vec<String>,
}

pub struct ConfluenceEngine;

impl ConfluenceEngine {
    /// Evaluates raw signals strictly deduplicating correlated buckets within each group
    /// so correlated indicators (e.g. RSI + Stoch + MACD or 3 overlapping MAs) count ONCE,
    /// AND strictly enforces every `mandatory: true` signal (unmet mandatory signal -> WAIT!).
    pub fn evaluate(
        signals: &[RawSignal],
        mode: AblationMode,
        wave_proposal: Option<&WaveSetupProposal>,
        data_is_fresh: bool,
    ) -> ConfluenceAssessment {
        let mut abstention_reasons = Vec::new();
        let mut contrary_evidence = Vec::new();
        let mut rule_ids = Vec::new();
        let mut evidence_cards = Vec::new();

        if !data_is_fresh {
            abstention_reasons.push("DATA_QUALITY_STALE_OR_CORRUPT".into());
        }

        // Filter groups according to ablation mode
        let allowed_group = |g: EvidenceGroupKind| match mode {
            AblationMode::ConfluenceFull => true,
            AblationMode::WaveOnly => matches!(g, EvidenceGroupKind::WaveConfirmation | EvidenceGroupKind::DataQuality),
            AblationMode::LevelsOnly => matches!(g, EvidenceGroupKind::LevelReaction | EvidenceGroupKind::DataQuality),
            AblationMode::NewsOnly => matches!(g, EvidenceGroupKind::NewsRegime | EvidenceGroupKind::DataQuality),
        };

        // Group by EvidenceGroupKind -> then deduplicate by correlation_bucket (max strength per bucket)
        let mut grouped: HashMap<EvidenceGroupKind, Vec<&RawSignal>> = HashMap::new();
        for s in signals.iter().filter(|s| allowed_group(s.group)) {
            grouped.entry(s.group).or_default().push(s);
            if !rule_ids.contains(&s.source_rule_id) {
                rule_ids.push(s.source_rule_id.clone());
            }
            // Enforce mandatory signal presence/strength (e.g., mandatory HTF bias or DataQuality unmet => WAIT)
            if s.mandatory {
                let unmet = match s.group {
                    EvidenceGroupKind::DataQuality => s.strength <= 0.0 || s.polarity == Polarity::Veto,
                    _ => s.strength <= 0.0 || matches!(s.polarity, Polarity::Neutral | Polarity::Veto),
                };
                if unmet {
                    abstention_reasons.push(format!("MANDATORY_SIGNAL_UNMET:{}", s.id));
                }
            }
        }

        let mut group_scores = Vec::new();
        let mut has_veto = !data_is_fresh;
        let mut bull_groups = 0usize;
        let mut bear_groups = 0usize;
        let mut score_sum = 0.0f64;

        for (group, items) in &grouped {
            let mut buckets: HashMap<&str, (String, Polarity, f64, String)> = HashMap::new();
            for item in items {
                if item.polarity == Polarity::Veto {
                    has_veto = true;
                    abstention_reasons.push(format!("{:?}: {}", group, item.explanation));
                }
                let entry = buckets.entry(item.correlation_bucket.as_str()).or_insert((
                    item.id.clone(),
                    item.polarity,
                    -1.0,
                    item.explanation.clone(),
                ));
                if item.strength > entry.2 {
                    *entry = (
                        item.id.clone(),
                        item.polarity,
                        item.strength.clamp(0.0, 1.0),
                        item.explanation.clone(),
                    );
                }
            }

            for item in items {
                let kept = buckets
                    .get(item.correlation_bucket.as_str())
                    .is_some_and(|(winner_id, _, _, _)| winner_id == &item.id);
                evidence_cards.push(EvidenceCard {
                    signal_id: item.id.clone(),
                    group: item.group,
                    correlation_bucket: item.correlation_bucket.clone(),
                    polarity: item.polarity,
                    strength: (item.strength.clamp(0.0, 1.0) * 100.0).round() / 100.0,
                    mandatory: item.mandatory,
                    deduplicated_kept: kept,
                    source_rule_id: item.source_rule_id.clone(),
                    explanation: item.explanation.clone(),
                });
            }

            let effective_count = buckets.len();
            let mut bull_str = 0.0;
            let mut bear_str = 0.0;
            let mut explanations = Vec::new();
            for (_, pol, st, exp) in buckets.values() {
                match pol {
                    Polarity::Bullish => bull_str += *st,
                    Polarity::Bearish => bear_str += *st,
                    Polarity::Veto => has_veto = true,
                    Polarity::Neutral => {}
                }
                explanations.push(exp.clone());
            }

            let (group_pol, group_str) = if bull_str > bear_str + 0.05 {
                bull_groups += 1;
                (Polarity::Bullish, (bull_str / effective_count.max(1) as f64).min(1.0))
            } else if bear_str > bull_str + 0.05 {
                bear_groups += 1;
                (Polarity::Bearish, (bear_str / effective_count.max(1) as f64).min(1.0))
            } else {
                (Polarity::Neutral, 0.0)
            };

            score_sum += group_str;
            group_scores.push(GroupScore {
                group: *group,
                polarity: group_pol,
                deduplicated_strength: (group_str * 1000.0).round() / 1000.0,
                raw_signal_count: items.len(),
                effective_independent_count: effective_count,
                explanations,
            });
        }

        // Determine directional side & contrary evidence
        let target_side = wave_proposal.map(|p| p.side).or({
            if bull_groups > bear_groups {
                Some(Side::Buy)
            } else if bear_groups > bull_groups {
                Some(Side::Sell)
            } else {
                None
            }
        });

        for gs in &group_scores {
            match (target_side, gs.polarity) {
                (Some(Side::Buy), Polarity::Bearish) => contrary_evidence.push(format!(
                    "Bearish {:?}: {}",
                    gs.group,
                    gs.explanations.join("; ")
                )),
                (Some(Side::Sell), Polarity::Bullish) => contrary_evidence.push(format!(
                    "Bullish {:?}: {}",
                    gs.group,
                    gs.explanations.join("; ")
                )),
                _ => {}
            }
        }

        // Core invariant: in ConfluenceFull & WaveOnly modes, NO genuine wave => WAIT!
        if matches!(mode, AblationMode::ConfluenceFull | AblationMode::WaveOnly) && wave_proposal.is_none() {
            abstention_reasons.push("NO_GENUINE_CONFIRMED_WAVE_WAIT".into());
        }
        // NewsOnly is explicitly context-only per NEWS_INTELLIGENCE.md
        if matches!(mode, AblationMode::NewsOnly) {
            abstention_reasons.push("NEWS_IS_CONTEXT_NOT_STANDALONE_TRIGGER".into());
        }

        let supporting_groups = match target_side {
            Some(Side::Buy) => bull_groups,
            Some(Side::Sell) => bear_groups,
            None => 0,
        };

        // Contradictory higher-timeframe structure vetoes candidate
        let htf_contradiction = group_scores.iter().any(|g| {
            g.group == EvidenceGroupKind::HigherTfStructure
                && matches!(
                    (target_side, g.polarity),
                    (Some(Side::Buy), Polarity::Bearish) | (Some(Side::Sell), Polarity::Bullish)
                )
        });
        if htf_contradiction {
            abstention_reasons.push("HIGHER_TIMEFRAME_STRUCTURE_CONTRADICTION".into());
        }

        let min_groups_needed = match mode {
            AblationMode::ConfluenceFull => 2,
            AblationMode::WaveOnly | AblationMode::LevelsOnly => 1,
            AblationMode::NewsOnly => 99,
        };

        let posture = if has_veto || htf_contradiction {
            DecisionPosture::AbstainVeto
        } else if !abstention_reasons.is_empty() || supporting_groups < min_groups_needed {
            if supporting_groups < min_groups_needed {
                abstention_reasons.push(format!(
                    "INSUFFICIENT_INDEPENDENT_EVIDENCE ({supporting_groups}/{min_groups_needed})"
                ));
            }
            DecisionPosture::Wait
        } else {
            DecisionPosture::PaperCandidate
        };

        let denom = group_scores.len().max(1) as f64;
        ConfluenceAssessment {
            mode,
            posture,
            proposed_side: if posture == DecisionPosture::PaperCandidate {
                target_side
            } else {
                None
            },
            diagnostic_score: ((score_sum / denom) * 100.0).round() / 100.0,
            independent_supporting_groups: supporting_groups,
            group_scores,
            evidence_cards,
            contrary_evidence,
            abstention_reasons,
            source_rule_ids: rule_ids,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StructureState {
    pub htf_trend: String,
    pub ltf_trend: String,
    pub in_no_trade_zone: bool,
    pub active_fvg_count: usize,
    pub active_swing_high: Option<Decimal>,
    pub active_swing_low: Option<Decimal>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LiquidityState {
    pub in_icc_volume_window: bool,
    pub spread_ticks: i64,
    pub spread_vs_median_ratio: f64,
    pub volume_zscore: f64,
    pub liquidity_regime: String, // "THIN" | "NORMAL" | "ELEVATED"
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct VolatilityState {
    pub atr_14: f64,
    pub atr_bps: f64,
    pub realized_vol_bps: f64,
    pub vol_regime: String, // "COMPRESSED" | "NORMAL" | "EXPANDED"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrossAssetCorrelation {
    pub peer_symbol: String,
    pub window_bars: usize,
    pub pearson_r: f64,
    pub relationship: String, // "POSITIVE" | "INVERSE" | "UNCORRELATED"
}

/// Computes causal rolling Pearson correlation across two return series (zero lookahead).
pub fn compute_pearson_correlation(xs: &[f64], ys: &[f64]) -> Option<f64> {
    let n = xs.len().min(ys.len());
    if n < 5 {
        return None;
    }
    let x = &xs[xs.len() - n..];
    let y = &ys[ys.len() - n..];
    let mx = x.iter().sum::<f64>() / n as f64;
    let my = y.iter().sum::<f64>() / n as f64;
    let mut num = 0.0;
    let mut dx2 = 0.0;
    let mut dy2 = 0.0;
    for i in 0..n {
        let a = x[i] - mx;
        let b = y[i] - my;
        num += a * b;
        dx2 += a * a;
        dy2 += b * b;
    }
    let denom = (dx2 * dy2).sqrt();
    if denom <= 1e-12 {
        return Some(0.0);
    }
    Some(((num / denom).clamp(-1.0, 1.0) * 1000.0).round() / 1000.0)
}

/// Versioned Market State Engine snapshot (`MARKET_STATE_ENGINE.md`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketStateSnapshot {
    pub schema_version: String,
    pub snapshot_id: String,
    pub symbol: String,
    pub event_time_ms: i64,
    pub ingestion_time_ms: i64,
    pub source: String,
    pub is_synthetic: bool,
    pub data_quality_ok: bool,
    pub feed_age_ms: i64,
    pub last_price: Decimal,
    pub session: SessionKind,
    pub htf_bias: Polarity,
    pub wave_state: WaveState,
    #[serde(default)]
    pub structure: StructureState,
    #[serde(default)]
    pub liquidity: LiquidityState,
    #[serde(default)]
    pub volatility: VolatilityState,
    #[serde(default)]
    pub correlations: Vec<CrossAssetCorrelation>,
    pub key_levels: Vec<KeyLevel>,
    pub recent_reactions: Vec<LevelReaction>,
    pub wave_quality: WaveQualityMetrics,
    pub active_news_context: Vec<String>,
    pub confluence: ConfluenceAssessment,
    pub uncertainty: f64,
    /// Orderflow/microstructure footprint diagnostics. Always `hypothesis_only` research output
    /// (`RESEARCH_HYPOTHESIS`); never an instructor rule and never feeds the ICC wave state machine.
    #[serde(default)]
    pub microstructure: Option<traddy_indicators::MicrostructureFootprintState>,
}
