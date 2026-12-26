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
}

/// Session/block-bootstrap Monte Carlo to preserve serial trade correlation (`TRADINGVIEW_VALIDATION.md`).
pub fn block_bootstrap_monte_carlo(
    r_multiples: &[f64],
    block_size: usize,
    iterations: usize,
    seed: u64,
) -> MonteCarloBand {
    if r_multiples.is_empty() {
        return MonteCarloBand {
            iterations,
            block_size,
            seed,
            expectancy_p05_r: 0.0,
            expectancy_p50_r: 0.0,
            expectancy_p95_r: 0.0,
            max_dd_p50_r: 0.0,
            max_dd_p95_r: 0.0,
        };
    }
    let n = r_multiples.len();
    let b = block_size.clamp(1, n);
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let mut exp_samples = Vec::with_capacity(iterations);
    let mut dd_samples = Vec::with_capacity(iterations);

    for _ in 0..iterations {
        let mut eq = 0.0f64;
        let mut peak = 0.0f64;
        let mut max_dd = 0.0f64;
        let mut count = 0usize;
        while count < n {
            let start = rng.gen_range(0..n);
            for offset in 0..b {
                if count >= n {
                    break;
                }
                let r = r_multiples[(start + offset) % n];
                eq += r;
                if eq > peak {
                    peak = eq;
                }
                let dd = peak - eq;
                if dd > max_dd {
                    max_dd = dd;
                }
                count += 1;
            }
        }
        exp_samples.push(eq / n as f64);
        dd_samples.push(max_dd);
    }

    exp_samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    dd_samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pct = |arr: &[f64], p: f64| -> f64 {
        if arr.is_empty() {
            return 0.0;
        }
        let idx = (((arr.len() - 1) as f64) * p).round() as usize;
        (arr[idx.min(arr.len() - 1)] * 1000.0).round() / 1000.0
    };

    MonteCarloBand {
        iterations,
        block_size: b,
        seed,
        expectancy_p05_r: pct(&exp_samples, 0.05),
        expectancy_p50_r: pct(&exp_samples, 0.50),
        expectancy_p95_r: pct(&exp_samples, 0.95),
        max_dd_p50_r: pct(&dd_samples, 0.50),
        max_dd_p95_r: pct(&dd_samples, 0.95),
    }
}
