//! Strategy Evolution Laboratory.
//!
//! Implements rigorous anti-overfitting quantitative research protocols (`STRATEGY_EVOLUTION.md`):
//! - Preregistered hypotheses & complete persistent trial registry
//! - Chronological train / validation / sealed-holdout splits with purge & embargo gaps
//! - Nested walk-forward fold evaluation & deterministic seeded evolutionary candidate search
//! - Cost / slippage / delay sensitivity matrix & volatility-regime stratification
//! - Multiple-testing correction (Bonferroni & Benjamini-Hochberg FDR)
//! - Block-bootstrap Monte Carlo drawdown & expectancy uncertainty bands
//! - Champion / Challenger versioning with explicit operator approval, independent reproduction hash,
//!   1-click rollback, and degraded-version retirement.

use rand::Rng;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalkForwardFold {
    pub fold_index: usize,
    pub train_start: usize,
    pub train_end: usize,
    pub purge_gap: usize,
    pub val_start: usize,
    pub val_end: usize,
    pub embargo_gap: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResearchSplitPlan {
    pub total_bars: usize,
    pub folds: Vec<WalkForwardFold>,
    pub sealed_holdout_start: usize,
    pub sealed_holdout_end: usize,
    pub holdout_sealed: bool,
}

/// Builds chronological purged & embargoed walk-forward folds plus an untouched final holdout.
pub fn build_chronological_splits(
    total_bars: usize,
    num_folds: usize,
    holdout_fraction: f64,
    purge_bars: usize,
    embargo_bars: usize,
) -> ResearchSplitPlan {
    let holdout_len = ((total_bars as f64) * holdout_fraction.clamp(0.10, 0.35)) as usize;
    let research_end = total_bars.saturating_sub(holdout_len);
    let fold_count = num_folds.max(1);
    let step = (research_end / (fold_count + 1)).max(10);

    let mut folds = Vec::new();
    for f in 0..fold_count {
        let train_end = ((f + 1) * step).min(research_end);
        let val_start = (train_end + purge_bars).min(research_end);
        let val_end = (val_start + step).min(research_end);
        if val_end > val_start {
            folds.push(WalkForwardFold {
                fold_index: f,
                train_start: 0,
                train_end,
                purge_gap: purge_bars,
                val_start,
                val_end,
                embargo_gap: embargo_bars,
            });
        }
    }

    ResearchSplitPlan {
        total_bars,
        folds,
        sealed_holdout_start: (research_end + embargo_bars).min(total_bars),
        sealed_holdout_end: total_bars,
        holdout_sealed: true,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StrategyLifecycleState {
    Preregistered,
    Challenger,
    Champion,
    Retired,
    Rejected,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum LifecycleError {
    #[error("strategy trial '{0}' not found in registry")]
    NotFound(String),
    #[error("promotion requires explicit human operator approval")]
    OperatorApprovalRequired,
    #[error("promotion requires non-empty independent reproduction hash")]
    IndependentReproductionRequired,
    #[error("promotion blocked: sample size {0} < minimum {1}")]
    InsufficientSampleSize(usize, usize),
    #[error("promotion blocked: failed Benjamini-Hochberg FDR 0.05 gate (q={0})")]
    FailedMultipleTestingGate(String),
    #[error("no previous champion available for rollback")]
    NoRollbackTarget,
    #[error("invalid lifecycle state transition: {from:?} -> {to:?}")]
    InvalidStateTransition {
        from: StrategyLifecycleState,
        to: StrategyLifecycleState,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrialRecord {
    pub trial_id: String,
    pub hypothesis_id: String,
    pub strategy_version: String,
    pub strategy_hash: String,
    pub dataset_hash: String,
    pub raw_p_value: f64,
    pub bonferroni_p_value: f64,
    pub bh_fdr_adjusted_p: f64,
    pub survives_fdr_05: bool,
    pub net_expectancy_r: f64,
    pub max_drawdown_pct: f64,
    pub sample_size: usize,
    pub status: String, // "PREREGISTERED" | "CHALLENGER" | "CHAMPION" | "RETIRED" | "REJECTED"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LifecycleAuditEntry {
    pub timestamp_ms: i64,
    pub trial_id: String,
    pub from_state: StrategyLifecycleState,
    pub to_state: StrategyLifecycleState,
    pub operator_approved: bool,
    pub reproduction_hash: Option<String>,
    pub reason: String,
}

/// Persistent Champion/Challenger/Rollback/Retire governance registry (`STRATEGY_EVOLUTION.md`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ChampionRegistry {
    pub current_champion_id: Option<String>,
    pub previous_champion_id: Option<String>,
    pub trials: Vec<TrialRecord>,
    pub history: Vec<LifecycleAuditEntry>,
}

impl ChampionRegistry {
    pub fn register_trial(&mut self, trial: TrialRecord) {
        if let Some(existing) = self.trials.iter_mut().find(|t| t.trial_id == trial.trial_id) {
            *existing = trial;
        } else {
            self.trials.push(trial);
        }
        apply_multiple_testing_correction(&mut self.trials);
    }

    pub fn parse_state(s: &str) -> StrategyLifecycleState {
        match s.trim().to_ascii_uppercase().as_str() {
            "CHAMPION" => StrategyLifecycleState::Champion,
            "CHALLENGER" | "BASELINE_CHALLENGER" | "SYNTHETIC_CANDIDATE_UNPROMOTED"
            | "CANDIDATE" | "CROSS_ASSET_EVAL" => StrategyLifecycleState::Challenger,
            "RETIRED" => StrategyLifecycleState::Retired,
            "REJECTED" | "ABSTAIN_CONTEXT_ONLY" => StrategyLifecycleState::Rejected,
            _ => StrategyLifecycleState::Preregistered,
        }
    }

    /// Promotes a validated Challenger to Champion ONLY with explicit operator approval,
    /// an independent reproduction hash, valid lifecycle state, and statistical / sample-size compliance.
    #[allow(clippy::too_many_arguments)]
    pub fn promote_to_champion(
        &mut self,
        trial_id: &str,
        operator_approved: bool,
        independent_repro_hash: &str,
        min_sample_size: usize,
        allow_synthetic_sandbox_override: bool,
        now_ms: i64,
        reason: &str,
    ) -> Result<&TrialRecord, LifecycleError> {
        if !operator_approved {
            return Err(LifecycleError::OperatorApprovalRequired);
        }
        if independent_repro_hash.trim().is_empty() {
            return Err(LifecycleError::IndependentReproductionRequired);
        }

        let idx = self
            .trials
            .iter()
            .position(|t| t.trial_id == trial_id)
            .ok_or_else(|| LifecycleError::NotFound(trial_id.into()))?;

        let from = Self::parse_state(&self.trials[idx].status);
        if matches!(
            from,
            StrategyLifecycleState::Rejected | StrategyLifecycleState::Retired
        ) {
            return Err(LifecycleError::InvalidStateTransition {
                from,
                to: StrategyLifecycleState::Champion,
            });
        }

        let sample = self.trials[idx].sample_size;
        let survives_fdr = self.trials[idx].survives_fdr_05;
        let bh_q = self.trials[idx].bh_fdr_adjusted_p;
        if sample < min_sample_size {
            return Err(LifecycleError::InsufficientSampleSize(sample, min_sample_size));
        }
        if !survives_fdr && !allow_synthetic_sandbox_override {
            return Err(LifecycleError::FailedMultipleTestingGate(format!("{bh_q:.4}")));
        }

        // Demote previous Champion cleanly to Retired and store it as rollback target
        if let Some(prev_id) = self.current_champion_id.clone() {
            if prev_id != trial_id {
                if let Some(prev) = self.trials.iter_mut().find(|t| t.trial_id == prev_id) {
                    prev.status = "RETIRED".into();
                }
                self.history.push(LifecycleAuditEntry {
                    timestamp_ms: now_ms,
                    trial_id: prev_id.clone(),
                    from_state: StrategyLifecycleState::Champion,
                    to_state: StrategyLifecycleState::Retired,
                    operator_approved: true,
                    reproduction_hash: Some(independent_repro_hash.into()),
                    reason: format!("Superseded by promoted champion {trial_id}"),
                });
                self.previous_champion_id = Some(prev_id);
            }
        }

        self.trials[idx].status = "CHAMPION".into();
        self.current_champion_id = Some(trial_id.into());
        self.history.push(LifecycleAuditEntry {
            timestamp_ms: now_ms,
            trial_id: trial_id.into(),
            from_state: from,
            to_state: StrategyLifecycleState::Champion,
            operator_approved: true,
            reproduction_hash: Some(independent_repro_hash.into()),
            reason: reason.into(),
        });

        Ok(&self.trials[idx])
    }

    /// 1-click rollback to previous Champion when the active Champion degrades in forward paper testing.
    pub fn rollback_champion(
        &mut self,
        now_ms: i64,
        reason: &str,
    ) -> Result<&TrialRecord, LifecycleError> {
        let prev_id = self
            .previous_champion_id
            .clone()
            .ok_or(LifecycleError::NoRollbackTarget)?;
        let prev_idx = self
            .trials
            .iter()
            .position(|t| t.trial_id == prev_id)
            .ok_or_else(|| LifecycleError::NotFound(prev_id.clone()))?;

        if let Some(curr_id) = self.current_champion_id.clone() {
            if let Some(curr) = self.trials.iter_mut().find(|t| t.trial_id == curr_id) {
                curr.status = "RETIRED".into();
            }
            self.history.push(LifecycleAuditEntry {
                timestamp_ms: now_ms,
                trial_id: curr_id,
                from_state: StrategyLifecycleState::Champion,
                to_state: StrategyLifecycleState::Retired,
                operator_approved: true,
                reproduction_hash: None,
                reason: format!("Rolled back: {reason}"),
            });
        }

        self.trials[prev_idx].status = "CHAMPION".into();
        self.current_champion_id = Some(prev_id.clone());
        self.previous_champion_id = None;
        self.history.push(LifecycleAuditEntry {
            timestamp_ms: now_ms,
            trial_id: prev_id,
            from_state: StrategyLifecycleState::Retired,
            to_state: StrategyLifecycleState::Champion,
            operator_approved: true,
            reproduction_hash: None,
            reason: format!("Restored via rollback: {reason}"),
        });

        Ok(&self.trials[prev_idx])
    }

    /// Retires a degraded strategy version permanently from active paper/research rotation.
    pub fn retire_strategy(
        &mut self,
        trial_id: &str,
        now_ms: i64,
        reason: &str,
    ) -> Result<&TrialRecord, LifecycleError> {
        let idx = self
            .trials
            .iter()
            .position(|t| t.trial_id == trial_id)
            .ok_or_else(|| LifecycleError::NotFound(trial_id.into()))?;
        let from = Self::parse_state(&self.trials[idx].status);
        self.trials[idx].status = "RETIRED".into();
        if self.current_champion_id.as_deref() == Some(trial_id) {
            self.current_champion_id = None;
        }
        self.history.push(LifecycleAuditEntry {
            timestamp_ms: now_ms,
            trial_id: trial_id.into(),
            from_state: from,
            to_state: StrategyLifecycleState::Retired,
            operator_approved: true,
            reproduction_hash: None,
            reason: reason.into(),
        });
        Ok(&self.trials[idx])
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WalkForwardFoldOutcome {
    pub fold_index: usize,
    pub train_bars: usize,
    pub val_bars: usize,
    pub selected_candidate_id: String,
    pub train_expectancy_r: f64,
    pub val_expectancy_r: f64,
    pub val_trades: usize,
    pub val_max_dd_pct: f64,
}

fn default_tp1_rr() -> f64 {
    1.5
}
fn default_tp2_rr() -> f64 {
    3.0
}
fn default_sampler() -> String {
    "TPE_ADAPTIVE".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvolutionCandidateResult {
    pub candidate_id: String,
    pub generation: usize,
    pub partial_tp1_fraction: f64,
    #[serde(default = "default_tp1_rr")]
    pub tp1_rr: f64,
    #[serde(default = "default_tp2_rr")]
    pub tp2_rr: f64,
    #[serde(default)]
    pub limit_entry_offset_ticks: i64,
    #[serde(default = "default_sampler")]
    pub sampler_mode: String,
    pub enforce_session_windows: bool,
    pub slippage_ticks_tested: i64,
    pub oos_mean_expectancy_r: f64,
    pub oos_total_trades: usize,
    pub oos_worst_dd_pct: f64,
    pub fitness_score: f64,
    pub raw_p_value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BaselineComparisonRow {
    pub baseline_id: String, // "BUY_AND_HOLD" | "EMA_8_18_CROSSOVER" | "NO_TRADE" | "ICC_CONFLUENCE_FULL"
    pub description: String,
    pub total_trades: usize,
    pub net_pnl_usd: f64,
    pub return_pct: f64,
    pub expectancy_r: f64,
    pub max_drawdown_pct: f64,
    pub exposure_pct: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionStressRow {
    pub scenario_id: String, // "DELAY_1_BAR" | "DELAY_2_BAR" | "MISSING_BARS_10PCT" | "VOLATILE_NEWS_3X" | "OPTIMISTIC_TIEBREAK" | "CONSERVATIVE_TIEBREAK"
    pub description: String,
    pub total_trades: usize,
    pub expectancy_r: f64,
    pub net_pnl_usd: f64,
    pub max_drawdown_pct: f64,
    pub delta_vs_baseline_r: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CostSensitivityCell {
    pub label: String,
    pub commission_bps: f64,
    pub slippage_ticks: i64,
    pub spread_multiplier: f64,
    pub expectancy_r: f64,
    pub net_pnl_usd: f64,
    pub max_drawdown_pct: f64,
    pub total_trades: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegimeStratificationRow {
    pub regime: String, // "TRENDING_LOW_OVERLAP" | "RANGE_CHOP" | "HIGH_VOL_EXPANSION"
    pub bar_count: usize,
    pub trades: usize,
    pub win_rate_pct: f64,
    pub expectancy_r: f64,
    pub max_drawdown_pct: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WalkForwardFoldMetric {
    pub fold_index: usize,
    pub is_bars: usize,
    pub oos_bars: usize,
    pub is_trades: usize,
    pub oos_trades: usize,
    pub is_expectancy_r: f64,
    pub oos_expectancy_r: f64,
    pub is_sharpe: f64,
    pub oos_sharpe: f64,
    pub fold_wfe: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WalkForwardStabilityReport {
    pub walk_forward_efficiency_wfe: f64,
    pub positive_oos_folds: usize,
    pub total_folds: usize,
    pub oos_is_consistency_score: f64,
    pub fold_matrix: Vec<WalkForwardFoldMetric>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct DeflatedSharpeReport {
    pub sample_size: usize,
    pub num_trials: usize,
    pub observed_sharpe: f64,
    pub sharpe_std_error: f64,
    pub benchmark_sr0: f64,
    pub probabilistic_sharpe_psr: f64,
    pub deflated_sharpe_dsr: f64,
    pub skewness: f64,
    pub kurtosis: f64,
    pub trials_sr_variance: f64,
    pub passes_dsr_95: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PboLogitBin {
    pub bin_low: f64,
    pub bin_high: f64,
    pub bin_center: f64,
    pub count: usize,
    pub frequency: f64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CscvPboReport {
    pub num_candidates: usize,
    pub num_partitions: usize,
    pub num_combinations: usize,
    pub sample_length: usize,
    pub pbo: f64,
    pub median_logit: f64,
    pub logit_histogram: Vec<PboLogitBin>,
    pub oos_degradation_slope: f64,
    pub prob_oos_loss: f64,
    pub overfit_verdict: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NestedEvolutionReport {
    pub symbol: String,
    pub seed: u64,
    pub generations: usize,
    pub population_size: usize,
    pub holdout_sealed: bool,
    pub sealed_holdout_bars_excluded: usize,
    pub split_plan: ResearchSplitPlan,
    pub fold_outcomes: Vec<WalkForwardFoldOutcome>,
    pub mean_oos_expectancy_r: f64,
    pub worst_oos_dd_pct: f64,
    pub leaderboard: Vec<EvolutionCandidateResult>,
    pub cost_sensitivity: Vec<CostSensitivityCell>,
    pub regime_breakdown: Vec<RegimeStratificationRow>,
    #[serde(default)]
    pub baselines: Vec<BaselineComparisonRow>,
    #[serde(default)]
    pub execution_stress: Vec<ExecutionStressRow>,
    #[serde(default)]
    pub deflated_sharpe: Option<DeflatedSharpeReport>,
    #[serde(default)]
    pub cscv_pbo: Option<CscvPboReport>,
    #[serde(default)]
    pub walk_forward_stability: Option<WalkForwardStabilityReport>,
}

/// Deterministic complementary error function approximation (Abramowitz & Stegun 7.1.26, max err < 1.5e-7).
fn approx_erfc(x: f64) -> f64 {
    let z = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * z);
    let poly = t
        * (0.254829592
            + t * (-0.284496736
                + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    let erfc_pos = poly * (-z * z).exp();
    if x >= 0.0 {
        erfc_pos
    } else {
        2.0 - erfc_pos
    }
}

/// Standard normal cumulative distribution function \Phi(z).
pub fn normal_cdf(z: f64) -> f64 {
    if !z.is_finite() {
        return if z.is_sign_positive() { 1.0 } else { 0.0 };
    }
    (0.5 * approx_erfc(-z / std::f64::consts::SQRT_2)).clamp(0.0, 1.0)
}

/// Inverse standard normal CDF \Phi^{-1}(p) via Peter J. Acklam's rational approximation
/// with one Newton-Raphson refinement step.
pub fn normal_inv_cdf(p: f64) -> f64 {
    let prob = p.clamp(1e-15, 1.0 - 1e-15);
    const A1: f64 = -3.969_683_028_665_376e1;
    const A2: f64 = 2.209_460_984_245_205e2;
    const A3: f64 = -2.759_285_104_469_687e2;
    const A4: f64 = 1.383_577_518_672_69e2;
    const A5: f64 = -3.066_479_806_614_716e1;
    const A6: f64 = 2.506_628_277_459_239;

    const B1: f64 = -5.447_609_879_822_406e1;
    const B2: f64 = 1.615_858_368_580_409e2;
    const B3: f64 = -1.556_989_798_598_866e2;
    const B4: f64 = 6.680_131_188_771_972e1;
    const B5: f64 = -1.328_068_155_288_572e1;

    const C1: f64 = -7.784_894_002_430_293e-3;
    const C2: f64 = -3.223_964_580_411_365e-1;
    const C3: f64 = -2.400_758_277_161_838;
    const C4: f64 = -2.549_732_539_343_734;
    const C5: f64 = 4.374_664_141_464_968;
    const C6: f64 = 2.938_163_982_698_783;

    const D1: f64 = 7.784_695_709_041_462e-3;
    const D2: f64 = 3.224_671_290_700_398e-1;
    const D3: f64 = 2.445_134_137_142_996;
    const D4: f64 = 3.754_408_661_907_416;

    const P_LOW: f64 = 0.02425;
    const P_HIGH: f64 = 1.0 - P_LOW;

    let x0 = if prob < P_LOW {
        let q = (-2.0 * prob.ln()).sqrt();
        (((((C1 * q + C2) * q + C3) * q + C4) * q + C5) * q + C6)
            / ((((D1 * q + D2) * q + D3) * q + D4) * q + 1.0)
    } else if prob <= P_HIGH {
        let q = prob - 0.5;
        let r = q * q;
        (((((A1 * r + A2) * r + A3) * r + A4) * r + A5) * r + A6) * q
            / (((((B1 * r + B2) * r + B3) * r + B4) * r + B5) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - prob).ln()).sqrt();
        -(((((C1 * q + C2) * q + C3) * q + C4) * q + C5) * q + C6)
            / ((((D1 * q + D2) * q + D3) * q + D4) * q + 1.0)
    };

    // Single Newton-Raphson refinement against normal_cdf
    let pdf = (-0.5 * x0 * x0).exp() / (2.0 * std::f64::consts::PI).sqrt();
    if pdf > 1e-15 {
        x0 - (normal_cdf(x0) - prob) / pdf
    } else {
        x0
    }
}

/// Bailey & López de Prado (2014) Probabilistic Sharpe Ratio (`PSR`) & Deflated Sharpe Ratio (`DSR`),
/// adjusting for non-Gaussian skewness, fat-tailed Pearson kurtosis, sample length, and multiple testing.
pub fn compute_deflated_sharpe_ratio(
    returns_r: &[f64],
    num_trials: usize,
    trials_sr_variance: Option<f64>,
) -> DeflatedSharpeReport {
    let clean: Vec<f64> = returns_r.iter().copied().filter(|r| r.is_finite()).collect();
    let t_len = clean.len();
    let m = num_trials.max(1);
    if t_len < 2 {
        return DeflatedSharpeReport {
            sample_size: t_len,
            num_trials: m,
            observed_sharpe: 0.0,
            sharpe_std_error: 1.0,
            benchmark_sr0: 0.0,
            probabilistic_sharpe_psr: 0.0,
            deflated_sharpe_dsr: 0.0,
            skewness: 0.0,
            kurtosis: 3.0,
            trials_sr_variance: trials_sr_variance.unwrap_or(0.0).max(0.0),
            passes_dsr_95: false,
        };
    }

    let tf = t_len as f64;
    let mean = clean.iter().sum::<f64>() / tf;
    let sample_var = clean.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (tf - 1.0);
    let pop_var = clean.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / tf;

    let (sr_hat, gamma3, gamma4) = if sample_var > 1e-18 && pop_var > 1e-18 {
        let sd_sample = sample_var.sqrt();
        let sd_pop = pop_var.sqrt();
        let sr = mean / sd_sample;
        let mut m3 = 0.0f64;
        let mut m4 = 0.0f64;
        for &r in &clean {
            let z = (r - mean) / sd_pop;
            let z2 = z * z;
            m3 += z2 * z;
            m4 += z2 * z2;
        }
        (sr, m3 / tf, (m4 / tf).max(1.0))
    } else if mean.abs() <= 1e-12 {
        (0.0, 0.0, 3.0)
    } else {
        (mean.signum() * 10.0, 0.0, 3.0)
    };

    let denom_t = (t_len.saturating_sub(1)).max(1) as f64;
    let sr_var_numer = 1.0 - gamma3 * sr_hat + ((gamma4 - 1.0) / 4.0) * sr_hat * sr_hat;
    let sigma_sr = (sr_var_numer / denom_t).max(1e-9).sqrt();

    let eff_trials_var = match trials_sr_variance {
        Some(v) if v.is_finite() && v > 1e-12 => v,
        _ => 1.0 / denom_t,
    };

    const EULER_MASCHERONI: f64 = std::f64::consts::EULER_GAMMA;
    let sr0 = if m > 1 {
        let mf = m as f64;
        let q1 = normal_inv_cdf(1.0 - 1.0 / mf);
        let q2 = normal_inv_cdf(1.0 - 1.0 / (mf * std::f64::consts::E));
        eff_trials_var.sqrt() * ((1.0 - EULER_MASCHERONI) * q1 + EULER_MASCHERONI * q2)
    } else {
        0.0
    };

    let psr = normal_cdf(sr_hat / sigma_sr);
    let dsr = normal_cdf((sr_hat - sr0) / sigma_sr);
    let passes_dsr_95 = dsr >= 0.95 && t_len >= 20;

    DeflatedSharpeReport {
        sample_size: t_len,
        num_trials: m,
        observed_sharpe: sr_hat,
        sharpe_std_error: sigma_sr,
        benchmark_sr0: sr0,
        probabilistic_sharpe_psr: psr,
        deflated_sharpe_dsr: dsr,
        skewness: gamma3,
        kurtosis: gamma4,
        trials_sr_variance: eff_trials_var,
        passes_dsr_95,
    }
}

/// Bailey, Borwein, López de Prado & Zhu (2017) Combinatorially Symmetric Cross-Validation (`CSCV`)
/// Probability of Backtest Overfitting (`PBO`).
pub fn compute_cscv_pbo(
    candidate_return_streams: &[Vec<f64>],
    n_partitions: usize,
) -> CscvPboReport {
    let s_parts = match n_partitions {
        6 | 8 | 10 => n_partitions,
        0 => 8,
        x if x < 7 => 6,
        x if x < 10 => 8,
        _ => 10,
    };
    let n_cand = candidate_return_streams.len();
    let min_t = candidate_return_streams
        .iter()
        .map(Vec::len)
        .min()
        .unwrap_or(0);

    if n_cand < 2 || min_t < s_parts {
        return CscvPboReport {
            num_candidates: n_cand,
            num_partitions: s_parts,
            num_combinations: 0,
            sample_length: min_t,
            pbo: 0.0,
            median_logit: 0.0,
            logit_histogram: Vec::new(),
            oos_degradation_slope: 0.0,
            prob_oos_loss: 0.0,
            overfit_verdict: "INSUFFICIENT_SAMPLE".to_string(),
        };
    }

    // Check that streams are not all identically constant across time and candidates
    let mut has_variation = false;
    let ref_val = candidate_return_streams[0][0];
    'outer: for stream in candidate_return_streams {
        for &v in stream.iter().take(min_t) {
            if v.is_finite() && (v - ref_val).abs() > 1e-12 {
                has_variation = true;
                break 'outer;
            }
        }
    }
    if !has_variation {
        return CscvPboReport {
            num_candidates: n_cand,
            num_partitions: s_parts,
            num_combinations: 0,
            sample_length: min_t,
            pbo: 0.0,
            median_logit: 0.0,
            logit_histogram: Vec::new(),
            oos_degradation_slope: 0.0,
            prob_oos_loss: 0.0,
            overfit_verdict: "INSUFFICIENT_SAMPLE".to_string(),
        };
    }

    // Partition [0..min_t) into S disjoint chronological blocks and precompute centered sufficient stats
    let mut part_ranges = Vec::with_capacity(s_parts);
    for p in 0..s_parts {
        let a = (p * min_t) / s_parts;
        let b = ((p + 1) * min_t) / s_parts;
        part_ranges.push((a, b));
    }

    let mut global_means = vec![0.0f64; n_cand];
    let mut block_sum = vec![vec![0.0f64; s_parts]; n_cand];
    let mut block_sq = vec![vec![0.0f64; s_parts]; n_cand];
    let block_cnt: Vec<usize> = part_ranges.iter().map(|&(a, b)| b - a).collect();

    for (c_idx, stream) in candidate_return_streams.iter().enumerate() {
        let gm = stream
            .iter()
            .take(min_t)
            .map(|v| if v.is_finite() { *v } else { 0.0 })
            .sum::<f64>()
            / (min_t as f64);
        global_means[c_idx] = gm;
        for (p_idx, &(a, b)) in part_ranges.iter().enumerate() {
            let mut s1 = 0.0f64;
            let mut s2 = 0.0f64;
            for &raw in &stream[a..b] {
                let v = if raw.is_finite() { raw - gm } else { -gm };
                s1 += v;
                s2 += v * v;
            }
            block_sum[c_idx][p_idx] = s1;
            block_sq[c_idx][p_idx] = s2;
        }
    }

    let half = s_parts / 2;
    let total_masks = 1usize << s_parts;
    let mut logits = Vec::new();
    let mut winner_is_sr = Vec::new();
    let mut winner_oos_sr = Vec::new();
    let mut is_sr_buf = vec![0.0f64; n_cand];
    let mut is_mean_buf = vec![0.0f64; n_cand];
    let mut oos_sr_buf = vec![0.0f64; n_cand];

    let eval_subset_sr = |c_idx: usize, mask: usize| -> (f64, f64) {
        let mut k = 0usize;
        let mut s1 = 0.0f64;
        let mut s2 = 0.0f64;
        for p in 0..s_parts {
            if (mask >> p) & 1 == 1 {
                k += block_cnt[p];
                s1 += block_sum[c_idx][p];
                s2 += block_sq[c_idx][p];
            }
        }
        if k == 0 {
            return (0.0, 0.0);
        }
        let kf = k as f64;
        let mean_centered = s1 / kf;
        let true_mean = global_means[c_idx] + mean_centered;
        let ss = (s2 - kf * mean_centered * mean_centered).max(0.0);
        let var = if k > 1 { ss / ((k - 1) as f64) } else { 0.0 };
        let sr = if var > 1e-18 {
            true_mean / var.sqrt()
        } else if true_mean.abs() <= 1e-12 {
            0.0
        } else {
            true_mean.signum() * 10.0
        };
        (sr, true_mean)
    };

    let full_mask = total_masks - 1;
    for is_mask in 0..total_masks {
        if is_mask.count_ones() as usize != half {
            continue;
        }
        let oos_mask = full_mask ^ is_mask;

        let mut best_idx = 0usize;
        for n in 0..n_cand {
            let (sr_is, mu_is) = eval_subset_sr(n, is_mask);
            let (sr_oos, _) = eval_subset_sr(n, oos_mask);
            is_sr_buf[n] = sr_is;
            is_mean_buf[n] = mu_is;
            oos_sr_buf[n] = sr_oos;
            if n > 0
                && (sr_is > is_sr_buf[best_idx] + 1e-12
                    || ((sr_is - is_sr_buf[best_idx]).abs() <= 1e-12
                        && mu_is > is_mean_buf[best_idx] + 1e-12))
            {
                best_idx = n;
            }
        }

        let target_oos = oos_sr_buf[best_idx];
        let mut strictly_less = 0usize;
        let mut tied_other = 0usize;
        for (n, &sr_o) in oos_sr_buf.iter().enumerate() {
            if n == best_idx {
                continue;
            }
            if sr_o + 1e-12 < target_oos {
                strictly_less += 1;
            } else if (sr_o - target_oos).abs() <= 1e-12 {
                tied_other += 1;
            }
        }
        // Rank in [1, N] where N = best OOS candidate and 1 = worst OOS candidate
        let rank_oos = 1.0 + strictly_less as f64 + 0.5 * (tied_other as f64);
        let omega_bar = (rank_oos / ((n_cand + 1) as f64)).clamp(1e-6, 1.0 - 1e-6);
        let logit = (omega_bar / (1.0 - omega_bar)).ln();

        logits.push(logit);
        winner_is_sr.push(is_sr_buf[best_idx]);
        winner_oos_sr.push(target_oos);
    }

    let n_combos = logits.len();
    if n_combos == 0 {
        return CscvPboReport {
            num_candidates: n_cand,
            num_partitions: s_parts,
            num_combinations: 0,
            sample_length: min_t,
            pbo: 0.0,
            median_logit: 0.0,
            logit_histogram: Vec::new(),
            oos_degradation_slope: 0.0,
            prob_oos_loss: 0.0,
            overfit_verdict: "INSUFFICIENT_SAMPLE".to_string(),
        };
    }

    let overfit_count = logits.iter().filter(|&&l| l <= 1e-12).count();
    let pbo = overfit_count as f64 / n_combos as f64;

    let mut sorted_logits = logits.clone();
    sorted_logits.sort_by(f64::total_cmp);
    let median_logit = if n_combos % 2 == 1 {
        sorted_logits[n_combos / 2]
    } else {
        0.5 * (sorted_logits[n_combos / 2 - 1] + sorted_logits[n_combos / 2])
    };

    // Build 8-bin logit histogram for UI chart
    let n_hist_bins = 8usize;
    let lo_edge = sorted_logits[0].min(-1.0) - 1e-6;
    let hi_edge = sorted_logits[n_combos - 1].max(1.0) + 1e-6;
    let step_w = ((hi_edge - lo_edge) / n_hist_bins as f64).max(1e-6);
    let mut counts = vec![0usize; n_hist_bins];
    for &l in &logits {
        let idx = (((l - lo_edge) / step_w).floor() as isize)
            .clamp(0, (n_hist_bins - 1) as isize) as usize;
        counts[idx] += 1;
    }
    let logit_histogram = (0..n_hist_bins)
        .map(|b| {
            let bl = lo_edge + (b as f64) * step_w;
            let bh = lo_edge + ((b + 1) as f64) * step_w;
            PboLogitBin {
                bin_low: (bl * 1000.0).round() / 1000.0,
                bin_high: (bh * 1000.0).round() / 1000.0,
                bin_center: (0.5 * (bl + bh) * 1000.0).round() / 1000.0,
                count: counts[b],
                frequency: counts[b] as f64 / n_combos as f64,
            }
        })
        .collect();

    // OLS OOS vs IS performance degradation slope
    let mean_is = winner_is_sr.iter().sum::<f64>() / n_combos as f64;
    let mean_oos = winner_oos_sr.iter().sum::<f64>() / n_combos as f64;
    let mut cov = 0.0f64;
    let mut var_is = 0.0f64;
    for i in 0..n_combos {
        let dx = winner_is_sr[i] - mean_is;
        cov += dx * (winner_oos_sr[i] - mean_oos);
        var_is += dx * dx;
    }
    let oos_degradation_slope = if var_is > 1e-12 {
        cov / var_is
    } else if mean_is.abs() > 1e-9 {
        (mean_oos - mean_is) / mean_is.abs()
    } else {
        0.0
    };

    let prob_oos_loss =
        winner_oos_sr.iter().filter(|&&sr| sr < 0.0).count() as f64 / n_combos as f64;

    let overfit_verdict = if pbo < 0.25 {
        "ROBUST"
    } else if pbo < 0.50 {
        "MODERATE_RISK"
    } else {
        "HIGH_OVERFIT_RISK"
    }
    .to_string();

    CscvPboReport {
        num_candidates: n_cand,
        num_partitions: s_parts,
        num_combinations: n_combos,
        sample_length: min_t,
        pbo,
        median_logit,
        logit_histogram,
        oos_degradation_slope,
        prob_oos_loss,
        overfit_verdict,
    }
}

/// Computes a deterministic two-sided p-value for H0: mean(R) == 0 directly from trade R-multiples.
pub fn compute_exact_two_sided_p_value(r_multiples: &[f64]) -> f64 {
    let n = r_multiples.len();
    if n == 0 {
        return 1.0;
    }
    if n <= 16 {
        let obs_abs_sum: f64 = r_multiples.iter().sum::<f64>().abs();
        let total = 1usize << n;
        let mut extreme = 0usize;
        for mask in 0..total {
            let mut s = 0.0f64;
            for (i, &r) in r_multiples.iter().enumerate() {
                if (mask >> i) & 1 == 0 {
                    s += r;
                } else {
                    s -= r;
                }
            }
            if s.abs() + 1e-12 >= obs_abs_sum {
                extreme += 1;
            }
        }
        return ((extreme as f64 / total as f64) * 10000.0).round() / 10000.0;
    }
    let nf = n as f64;
    let mean = r_multiples.iter().sum::<f64>() / nf;
    let var = r_multiples.iter().map(|r| (r - mean).powi(2)).sum::<f64>() / (nf - 1.0);
    let sd = var.sqrt();
    if sd <= 1e-12 {
        return if mean.abs() <= 1e-12 {
            1.0
        } else {
            ((2.0 * 0.5f64.powi(n.min(60) as i32)) * 10000.0).round() / 10000.0
        };
    }
    let z = (mean.abs() / (sd / nf.sqrt())) / std::f64::consts::SQRT_2;
    let p = approx_erfc(z).clamp(0.0, 1.0);
    (p * 10000.0).round() / 10000.0
}

/// Applies Bonferroni and Benjamini-Hochberg FDR multiple-testing correction across ALL logged trials.
pub fn apply_multiple_testing_correction(trials: &mut [TrialRecord]) {
    let m = trials.len();
    if m == 0 {
        return;
    }
    let mut order: Vec<usize> = (0..m).collect();
    order.sort_by(|&a, &b| {
        trials[a]
            .raw_p_value
            .partial_cmp(&trials[b].raw_p_value)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut bh_vals = vec![1.0f64; m];
    let mut running_min = 1.0f64;
    for rank_rev in (0..m).rev() {
        let idx = order[rank_rev];
        let rank = (rank_rev + 1) as f64;
        let q = (trials[idx].raw_p_value * (m as f64) / rank).min(1.0);
        running_min = running_min.min(q);
        bh_vals[idx] = running_min;
    }

    for (i, t) in trials.iter_mut().enumerate() {
        t.bonferroni_p_value = (t.raw_p_value * m as f64).min(1.0);
        t.bh_fdr_adjusted_p = (bh_vals[i] * 10000.0).round() / 10000.0;
        t.survives_fdr_05 = t.bh_fdr_adjusted_p <= 0.05 && t.sample_size >= 30;
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MonteCarloConeStep {
    pub step: usize,
    pub p05_r: f64,
    pub p25_r: f64,
    pub p50_r: f64,
    pub p75_r: f64,
    pub p95_r: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonteCarloBand {
    pub iterations: usize,
    pub block_size: usize,
    pub seed: u64,
    pub expectancy_p05_r: f64,
    pub expectancy_p50_r: f64,
    pub expectancy_p95_r: f64,
    pub max_dd_p50_r: f64,
    pub max_dd_p95_r: f64,
    #[serde(default)]
    pub equity_cones: Vec<MonteCarloConeStep>,
    #[serde(default)]
    pub prob_loss_at_horizon: f64,
    #[serde(default)]
    pub prob_dd_exceeds_4r: f64,
    #[serde(default)]
    pub prob_dd_exceeds_8r: f64,
    #[serde(default)]
    pub cvar95_max_dd_r: f64,
    #[serde(default)]
    pub median_ulcer_index_r: f64,
}

/// Politis–Romano (1994) Geometric Stationary Block-Bootstrap Monte Carlo (`TRADINGVIEW_VALIDATION.md`):
/// preserves serial trade correlation without artificial block-boundary non-stationarity, generating
/// up to 40-step cumulative R equity fan cones plus funded-account drawdown breach probabilities.
pub fn block_bootstrap_monte_carlo(
    r_multiples: &[f64],
    block_size: usize,
    iterations: usize,
    seed: u64,
) -> MonteCarloBand {
    if r_multiples.is_empty() || iterations == 0 {
        return MonteCarloBand {
            iterations,
            block_size,
            seed,
            expectancy_p05_r: 0.0,
            expectancy_p50_r: 0.0,
            expectancy_p95_r: 0.0,
            max_dd_p50_r: 0.0,
            max_dd_p95_r: 0.0,
            equity_cones: Vec::new(),
            prob_loss_at_horizon: 0.0,
            prob_dd_exceeds_4r: 0.0,
            prob_dd_exceeds_8r: 0.0,
            cvar95_max_dd_r: 0.0,
            median_ulcer_index_r: 0.0,
        };
    }

    let n = r_multiples.len();
    let b = block_size.clamp(1, n);
    let p_restart = 1.0 / (b as f64);

    // Build up to 40 evenly spaced 1-indexed horizon sample steps ending at step `n`
    let mut cone_steps: Vec<usize> = if n <= 40 {
        (1..=n).collect()
    } else {
        let mut steps = Vec::with_capacity(40);
        for k in 1..=40 {
            let st = (k * n).div_ceil(40).clamp(1, n);
            if steps.last().copied() != Some(st) {
                steps.push(st);
            }
        }
        if steps.last().copied() != Some(n) {
            steps.push(n);
        }
        steps
    };
    cone_steps.truncate(40);

    let mut cone_matrix: Vec<Vec<f64>> = vec![Vec::with_capacity(iterations); cone_steps.len()];
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut exp_samples = Vec::with_capacity(iterations);
    let mut dd_samples = Vec::with_capacity(iterations);
    let mut ulcer_samples = Vec::with_capacity(iterations);
    let mut loss_at_horizon_cnt = 0usize;
    let mut dd_gt_4r_cnt = 0usize;
    let mut dd_gt_8r_cnt = 0usize;

    for _ in 0..iterations {
        let mut eq = 0.0f64;
        let mut peak = 0.0f64;
        let mut max_dd = 0.0f64;
        let mut dd_sq_sum = 0.0f64;
        let mut cur_idx = rng.gen_range(0..n);
        let mut cone_ptr = 0usize;

        for step_1based in 1..=n {
            if step_1based > 1 {
                if b == 1 || rng.gen::<f64>() < p_restart {
                    cur_idx = rng.gen_range(0..n);
                } else {
                    cur_idx = (cur_idx + 1) % n;
                }
            }
            let r = r_multiples[cur_idx];
            eq += r;
            if eq > peak {
                peak = eq;
            }
            let dd = peak - eq;
            if dd > max_dd {
                max_dd = dd;
            }
            dd_sq_sum += dd * dd;

            if cone_ptr < cone_steps.len() && cone_steps[cone_ptr] == step_1based {
                cone_matrix[cone_ptr].push(eq);
                cone_ptr += 1;
            }
        }

        if eq < 0.0 {
            loss_at_horizon_cnt += 1;
        }
        if max_dd > 4.0 {
            dd_gt_4r_cnt += 1;
        }
        if max_dd > 8.0 {
            dd_gt_8r_cnt += 1;
        }
        exp_samples.push(eq / n as f64);
        dd_samples.push(max_dd);
        ulcer_samples.push((dd_sq_sum / n as f64).sqrt());
    }

    exp_samples.sort_by(f64::total_cmp);
    dd_samples.sort_by(f64::total_cmp);
    ulcer_samples.sort_by(f64::total_cmp);

    let interp_quantile = |sorted: &[f64], q: f64| -> f64 {
        if sorted.is_empty() {
            return 0.0;
        }
        if sorted.len() == 1 {
            return sorted[0];
        }
        let pos = ((sorted.len() - 1) as f64) * q.clamp(0.0, 1.0);
        let lo = pos.floor() as usize;
        let hi = pos.ceil() as usize;
        let frac = pos - (lo as f64);
        sorted[lo] * (1.0 - frac) + sorted[hi] * frac
    };
    let round3 = |v: f64| (v * 1000.0).round() / 1000.0;

    let mut equity_cones = Vec::with_capacity(cone_steps.len());
    for (s_idx, &step_num) in cone_steps.iter().enumerate() {
        let vals = &mut cone_matrix[s_idx];
        vals.sort_by(f64::total_cmp);
        let p05 = round3(interp_quantile(vals, 0.05));
        let p25 = round3(interp_quantile(vals, 0.25)).max(p05);
        let p50 = round3(interp_quantile(vals, 0.50)).max(p25);
        let p75 = round3(interp_quantile(vals, 0.75)).max(p50);
        let p95 = round3(interp_quantile(vals, 0.95)).max(p75);
        equity_cones.push(MonteCarloConeStep {
            step: step_num,
            p05_r: p05,
            p25_r: p25,
            p50_r: p50,
            p75_r: p75,
            p95_r: p95,
        });
    }

    let tail_k = ((dd_samples.len() as f64 * 0.05).ceil() as usize).max(1);
    let cvar95_max_dd_r = round3(
        dd_samples[dd_samples.len() - tail_k..].iter().sum::<f64>() / tail_k as f64,
    );

    let it_f = iterations as f64;
    let exp_p05 = round3(interp_quantile(&exp_samples, 0.05));
    let exp_p50 = round3(interp_quantile(&exp_samples, 0.50)).max(exp_p05);
    let exp_p95 = round3(interp_quantile(&exp_samples, 0.95)).max(exp_p50);
    let dd_p50 = round3(interp_quantile(&dd_samples, 0.50));
    let dd_p95 = round3(interp_quantile(&dd_samples, 0.95)).max(dd_p50);

    MonteCarloBand {
        iterations,
        block_size: b,
        seed,
        expectancy_p05_r: exp_p05,
        expectancy_p50_r: exp_p50,
        expectancy_p95_r: exp_p95,
        max_dd_p50_r: dd_p50,
        max_dd_p95_r: dd_p95,
        equity_cones,
        prob_loss_at_horizon: round3(loss_at_horizon_cnt as f64 / it_f),
        prob_dd_exceeds_4r: round3(dd_gt_4r_cnt as f64 / it_f),
        prob_dd_exceeds_8r: round3(dd_gt_8r_cnt as f64 / it_f),
        cvar95_max_dd_r: cvar95_max_dd_r.max(dd_p95),
        median_ulcer_index_r: round3(interp_quantile(&ulcer_samples, 0.50)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deflated_sharpe_decreases_monotonically_with_trials_and_penalizes_non_normality() {
        // Check probit / normal_cdf round-trip accuracy
        for &p in &[0.01, 0.05, 0.25, 0.50, 0.75, 0.95, 0.99] {
            let z = normal_inv_cdf(p);
            assert!((normal_cdf(z) - p).abs() < 1e-6);
        }

        let returns: Vec<f64> = (0..40)
            .map(|i| match i % 5 {
                0 => -0.8,
                1 => 0.6,
                2 => 0.9,
                3 => -0.3,
                _ => 1.1,
            })
            .collect();

        let d1 = compute_deflated_sharpe_ratio(&returns, 1, Some(0.05));
        let d10 = compute_deflated_sharpe_ratio(&returns, 10, Some(0.05));
        let d100 = compute_deflated_sharpe_ratio(&returns, 100, Some(0.05));

        assert_eq!(d1.benchmark_sr0, 0.0);
        assert!((d1.deflated_sharpe_dsr - d1.probabilistic_sharpe_psr).abs() < 1e-12);
        assert!(d10.benchmark_sr0 > d1.benchmark_sr0);
        assert!(d100.benchmark_sr0 > d10.benchmark_sr0);
        assert!(
            d1.deflated_sharpe_dsr > d10.deflated_sharpe_dsr
                && d10.deflated_sharpe_dsr > d100.deflated_sharpe_dsr,
            "DSR must decrease strictly monotonically as num_trials grows: M=1 ({}) > M=10 ({}) > M=100 ({})",
            d1.deflated_sharpe_dsr,
            d10.deflated_sharpe_dsr,
            d100.deflated_sharpe_dsr
        );

        // Construct two positive-Sharpe series with identical mean and variance where one has
        // strong negative skewness & fat tails (kurtosis >> 3) and the other is symmetric/mild:
        // Symmetric 3-point distribution around mean +0.40: {0.40 - a, 0.40, 0.40 + a} vs
        // Negatively skewed crash-prone series with identical mean & variance!
        let n = 60usize;
        // Negatively skewed: 57 small gains + 3 deep tail crashes
        let mut neg_skew: Vec<f64> = vec![0.60; 57];
        neg_skew.extend_from_slice(&[-3.40, -3.40, -3.40]); // sum = 34.2 - 10.2 = 24.0 => mean = 0.40
        let target_mean: f64 = 0.40;
        let target_ss: f64 = neg_skew.iter().map(|r| (r - target_mean).powi(2)).sum();
        // Symmetric series with exact same mean (0.40) and exact same sum of squares (target_ss):
        // 30 values at 0.40 + delta, 30 values at 0.40 - delta => 60 * delta^2 = target_ss
        let delta = (target_ss / n as f64).sqrt();
        let mut sym_gaussian_like = Vec::with_capacity(n);
        for i in 0..n {
            sym_gaussian_like.push(if i % 2 == 0 {
                target_mean + delta
            } else {
                target_mean - delta
            });
        }

        let rep_sym = compute_deflated_sharpe_ratio(&sym_gaussian_like, 5, Some(0.04));
        let rep_tail = compute_deflated_sharpe_ratio(&neg_skew, 5, Some(0.04));
        assert!((rep_sym.observed_sharpe - rep_tail.observed_sharpe).abs() < 1e-9);
        assert!(rep_tail.skewness < -2.0);
        assert!(rep_tail.kurtosis > 8.0);
        assert!(
            rep_tail.sharpe_std_error > rep_sym.sharpe_std_error,
            "negative skewness & fat kurtosis must inflate SR standard error ({} vs {})",
            rep_tail.sharpe_std_error,
            rep_sym.sharpe_std_error
        );
        assert!(
            rep_tail.deflated_sharpe_dsr < rep_sym.deflated_sharpe_dsr,
            "negative skewness & fat kurtosis must reduce DSR ({} vs {})",
            rep_tail.deflated_sharpe_dsr,
            rep_sym.deflated_sharpe_dsr
        );
    }

    #[test]
    fn cscv_pbo_yields_low_pbo_for_genuine_drift_and_high_pbo_for_symmetric_noise() {
        let mut rng = ChaCha8Rng::seed_from_u64(2026);
        let t_len = 80usize;
        let n_cands = 10usize;

        // 1. One candidate (idx 0) has genuine persistent positive drift across all windows; others are zero-mean noise
        let mut signal_streams: Vec<Vec<f64>> = (0..n_cands).map(|_| Vec::with_capacity(t_len)).collect();
        for _ in 0..t_len {
            signal_streams[0].push(0.85 + rng.gen_range(-0.35..0.35));
            for stream in signal_streams.iter_mut().skip(1) {
                stream.push(rng.gen_range(-1.0..1.0));
            }
        }
        let rep_signal = compute_cscv_pbo(&signal_streams, 8);
        assert_eq!(rep_signal.num_combinations, 70); // C(8, 4) = 70
        assert!((7..=9).contains(&rep_signal.logit_histogram.len()));
        assert_eq!(
            rep_signal.logit_histogram.iter().map(|b| b.count).sum::<usize>(),
            70
        );
        assert!(
            rep_signal.pbo < 0.20,
            "genuine persistent drift candidate should yield PBO < 0.20, got {}",
            rep_signal.pbo
        );
        assert_eq!(rep_signal.overfit_verdict, "ROBUST");

        // 2. Pure symmetric zero-mean random noise across 16 candidates -> high PBO (>= 0.40)
        let mut noise_rng = ChaCha8Rng::seed_from_u64(777);
        let mut noise_streams: Vec<Vec<f64>> = (0..16).map(|_| Vec::with_capacity(96)).collect();
        for stream in &mut noise_streams {
            for _ in 0..96 {
                stream.push(noise_rng.gen_range(-1.0..1.0));
            }
        }
        let rep_noise = compute_cscv_pbo(&noise_streams, 8);
        assert_eq!(rep_noise.num_combinations, 70);
        assert!(
            rep_noise.pbo >= 0.40,
            "pure symmetric noise candidates must yield PBO >= 0.40, got {}",
            rep_noise.pbo
        );
        assert!(matches!(
            rep_noise.overfit_verdict.as_str(),
            "MODERATE_RISK" | "HIGH_OVERFIT_RISK"
        ));
    }

    #[test]
    fn stationary_block_bootstrap_cones_maintain_strict_quantile_ordering() {
        let trades_r: Vec<f64> = (0..65)
            .map(|i| match i % 6 {
                0 | 3 => -1.0,
                1 => 1.5,
                2 => 0.4,
                4 => 2.6,
                _ => -0.5,
            })
            .collect();
        let mc = block_bootstrap_monte_carlo(&trades_r, 3, 500, 42);
        assert!(!mc.equity_cones.is_empty());
        assert!(mc.equity_cones.len() <= 40);
        assert_eq!(mc.equity_cones.last().unwrap().step, trades_r.len());
        for step in &mc.equity_cones {
            assert!(
                step.p05_r <= step.p25_r
                    && step.p25_r <= step.p50_r
                    && step.p50_r <= step.p75_r
                    && step.p75_r <= step.p95_r,
                "cone quantile ordering violated at step {}: {:?}",
                step.step,
                step
            );
        }
        assert!((0.0..=1.0).contains(&mc.prob_loss_at_horizon));
        assert!((0.0..=1.0).contains(&mc.prob_dd_exceeds_4r));
        assert!((0.0..=1.0).contains(&mc.prob_dd_exceeds_8r));
        assert!(mc.prob_dd_exceeds_8r <= mc.prob_dd_exceeds_4r);
        assert!(mc.cvar95_max_dd_r >= mc.max_dd_p95_r);
        assert!(mc.median_ulcer_index_r >= 0.0);
    }
}
