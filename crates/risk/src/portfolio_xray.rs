//! Portfolio Risk X-Ray, VaR Backtesting (Basel Traffic Light), and Cross-Asset Correlation Regimes.
//!
//! Adapted with mathematical fidelity from HKUDS/Vibe-Trading (MIT License):
//! - `quantlib/risk.py` & `backtest/risk_xray.py` (Euler marginal volatility decomposition,
//!   non-interpolating historical VaR/CVaR, Gaussian parametric VaR, Ulcer/Pain Index,
//!   and peak-revisit max drawdown duration).
//! - `quantlib/var_backtest.py` (Kupiec POF, Christoffersen independence with gap-breaking
//!   missing observations, conditional coverage, and Basel Traffic Light audit).
//!
//! Sign convention:
//! - Returns are signed decimals (`-0.03` = -3% loss).
//! - Risk magnitudes (`historical_var`, `parametric_var`, `historical_cvar`, `max_drawdown`,
//!   `ulcer_index`, `pain_index`) follow the positive-loss convention (`0.028` = 2.8% loss).
//! - All public outputs are strictly finite (`NaN`/`Inf` never emitted); invalid or insufficient
//!   inputs degrade gracefully via `Option<f64>` and structured `warnings`.

use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::str::FromStr;

/// Required provenance disclosure attached to every [`PortfolioRiskXray`] report.
pub const PROVENANCE_NOTE: &str =
    "Historical weighted-basket volatility diagnosis; not realized PnL attribution or forecast";

/// Required provenance disclosure attached to every [`RebalanceProposalReport`].
pub const REBALANCE_PROVENANCE_NOTE: &str =
    "Deterministic value-only allocation proposal; zero broker orders or live execution";

/// Relative limit epsilon for Carino near-coincidence symmetric second-order formula.
const CARINO_LIMIT_EPS: f64 = 1e-8;

/// Relative tolerance used to snap compounded equity values within floating-point noise
/// of their running peak so peak revisits properly close prior drawdown episodes.
const PEAK_RECOVERY_RTOL: f64 = 1e-12;

/// Cumulative binomial probability below which the Basel supervisory zone is GREEN.
pub const BASEL_GREEN_MAX_CDF: f64 = 0.95;

/// Cumulative binomial probability at or above which the Basel supervisory zone is RED.
pub const BASEL_RED_MIN_CDF: f64 = 0.9999;

/// Standard Basel (1996) reference observation window (trading days).
pub const BASEL_WINDOW: usize = 250;

/// Standard Basel (1996) reference VaR confidence level.
pub const BASEL_CONFIDENCE: f64 = 0.99;

/// Maximum number of top/shift pairs surfaced in [`CorrelationRegimeReport`] summaries.
const TOP_PAIR_LIMIT: usize = 5;

// ============================================================================
// Pure Mathematical & Statistical Primitives
// ============================================================================

/// Returns `Some(v)` if `v` is finite (normalizing `-0.0` to `0.0`), else `None`.
#[inline]
fn finite_opt(v: f64) -> Option<f64> {
    if v.is_finite() {
        Some(if v == 0.0 { 0.0 } else { v })
    } else {
        None
    }
}

/// Evaluates `x * ln(y)` with the `0 * ln(0) = 0` convention used in likelihood ratios.
#[inline]
fn xlogy(x: f64, y: f64) -> f64 {
    if x == 0.0 {
        0.0
    } else {
        x * y.ln()
    }
}

/// High-precision complementary error function `erfc(x)`.
///
/// Uses the power series of `erf(x)` for `|x| <= 2.5` and Laplace's continued fraction
/// via modified Lentz's algorithm for `|x| > 2.5`, achieving ~1e-15 accuracy across the real line.
pub fn erfc(x: f64) -> f64 {
    if !x.is_finite() {
        return if x.is_nan() {
            f64::NAN
        } else if x.is_sign_positive() {
            0.0
        } else {
            2.0
        };
    }
    if x == 0.0 {
        return 1.0;
    }
    if x < 0.0 {
        return 2.0 - erfc(-x);
    }

    let sqrt_pi = std::f64::consts::PI.sqrt();
    if x <= 2.5 {
        let x2 = x * x;
        let mut term = x;
        let mut sum = x;
        for k in 1..200_u32 {
            term *= (2.0 * x2) / f64::from(2 * k + 1);
            sum += term;
            if term.abs() <= sum.abs() * f64::EPSILON {
                break;
            }
        }
        let erf_val = (2.0 / sqrt_pi) * (-x2).exp() * sum;
        (1.0 - erf_val).clamp(0.0, 2.0)
    } else {
        // Modified Lentz's algorithm for CF = 1 / (x + (1/2)/(x + (2/2)/(x + ...)))
        const TINY: f64 = 1e-300;
        let mut f = x;
        let mut c = x;
        let mut d = 0.0_f64;
        for k in 1..200_u32 {
            let a = f64::from(k) * 0.5;
            d = x + a * d;
            if d.abs() < TINY {
                d = TINY;
            }
            c = x + a / c;
            if c.abs() < TINY {
                c = TINY;
            }
            d = 1.0 / d;
            let delta = c * d;
            f *= delta;
            if (delta - 1.0).abs() <= f64::EPSILON {
                break;
            }
        }
        (((-x * x).exp() / sqrt_pi) / f).clamp(0.0, 2.0)
    }
}

/// Survival function `P(X >= x)` for a chi-square distribution with 1 degree of freedom:
/// `erfc(sqrt(x / 2))` for `x > 0`, `1.0` for `x <= 0`.
pub fn chi2_sf_df1(x: f64) -> f64 {
    if !x.is_finite() {
        return if x.is_sign_positive() { 0.0 } else { 1.0 };
    }
    if x <= 0.0 {
        1.0
    } else {
        erfc((x * 0.5).sqrt()).clamp(0.0, 1.0)
    }
}

/// Survival function `P(X >= x)` for a chi-square distribution with 2 degrees of freedom:
/// `exp(-x / 2)` for `x > 0`, `1.0` for `x <= 0`.
pub fn chi2_sf_df2(x: f64) -> f64 {
    if !x.is_finite() {
        return if x.is_sign_positive() { 0.0 } else { 1.0 };
    }
    if x <= 0.0 {
        1.0
    } else {
        (-0.5 * x).exp().clamp(0.0, 1.0)
    }
}

/// Inverse standard normal CDF (`Phi^{-1}(p)`) using Acklam's rational approximation
/// refined by one Halley iteration to full IEEE-754 double precision.
///
/// Returns `None` if `p` is not strictly inside `(0.0, 1.0)`.
pub fn norm_ppf(p: f64) -> Option<f64> {
    if !p.is_finite() || p <= 0.0 || p >= 1.0 {
        return None;
    }

    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239e0,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838e0,
        -2.549_732_539_343_734e0,
        4.374_664_141_464_968e0,
        2.938_163_982_698_783e0,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996e0,
        3.754_408_661_907_416e0,
    ];
    const P_LOW: f64 = 0.02425;
    const P_HIGH: f64 = 1.0 - P_LOW;

    let mut x = if p < P_LOW {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= P_HIGH {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    };

    // One Halley refinement step for full IEEE-754 precision.
    let cdf_err = 0.5 * erfc(-x * std::f64::consts::FRAC_1_SQRT_2) - p;
    let u = cdf_err * (2.0 * std::f64::consts::PI).sqrt() * (0.5 * x * x).exp();
    let denom = 1.0 + 0.5 * x * u;
    if u.is_finite() && denom.is_finite() && denom != 0.0 {
        x -= u / denom;
    }

    finite_opt(x)
}

/// Exact cumulative binomial probability `P(X <= k)` for `X ~ Binomial(n, p)`
/// computed via log-space PMF recurrence to prevent overflow/underflow.
///
/// Returns `None` if `p` is not finite or outside `[0.0, 1.0]`.
pub fn binom_cdf(k: usize, n: usize, p: f64) -> Option<f64> {
    if !p.is_finite() || !(0.0..=1.0).contains(&p) {
        return None;
    }
    if k >= n || p == 0.0 {
        return Some(1.0);
    }
    if p == 1.0 {
        return Some(0.0);
    }

    let ln_p = p.ln();
    let ln_q = (1.0 - p).ln();
    let mut ln_pmf = (n as f64) * ln_q;
    let mut cdf = ln_pmf.exp();

    for j in 1..=k {
        ln_pmf += ((n - j + 1) as f64).ln() - (j as f64).ln() + ln_p - ln_q;
        cdf += ln_pmf.exp();
    }

    finite_opt(cdf.clamp(0.0, 1.0))
}

/// Non-interpolating lower order-statistic index `ceil((1 - confidence) * n) - 1`,
/// clamped to `[0, n - 1]`. Uses exact decimal arithmetic on `confidence` so binary
/// cancellation (e.g. `(1 - 0.95) * 100 > 5`) never shifts an exact rank upward.
fn tail_index(n: usize, confidence: f64) -> usize {
    let rank_ceil = Decimal::from_str(&format!("{confidence}"))
        .ok()
        .and_then(|conf_dec| {
            let tail_prob = Decimal::ONE - conf_dec;
            let rank = tail_prob * Decimal::from(n);
            rank.ceil().to_usize()
        })
        .unwrap_or_else(|| ((1.0 - confidence) * (n as f64)).ceil() as usize);

    rank_ceil.saturating_sub(1).min(n.saturating_sub(1))
}

fn clean_finite_returns(returns: &[f64]) -> Vec<f64> {
    returns.iter().copied().filter(|v| v.is_finite()).collect()
}

fn mean_slice(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let sum: f64 = values.iter().copied().sum();
    finite_opt(sum / (values.len() as f64))
}

fn sample_std_ddof1(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    if let Some(&first) = values.first() {
        if values.iter().all(|&v| v == first) {
            return Some(0.0);
        }
    }
    let mean = mean_slice(values)?;
    let sum_sq: f64 = values
        .iter()
        .map(|v| {
            let d = *v - mean;
            d * d
        })
        .sum();
    let var = sum_sq / ((values.len() - 1) as f64);
    if var < 0.0 || !var.is_finite() {
        return None;
    }
    finite_opt(var.sqrt())
}

fn sample_covariance_ddof1(xs: &[f64], ys: &[f64]) -> Option<f64> {
    if xs.len() != ys.len() || xs.len() < 2 {
        return None;
    }
    let mean_x = mean_slice(xs)?;
    let mean_y = mean_slice(ys)?;
    let sum_prod: f64 = xs
        .iter()
        .zip(ys.iter())
        .map(|(x, y)| (*x - mean_x) * (*y - mean_y))
        .sum();
    finite_opt(sum_prod / ((xs.len() - 1) as f64))
}

// ============================================================================
// Standalone Risk Primitives (VaR, CVaR, Drawdown, Ulcer, Pain)
// ============================================================================

/// Non-interpolating empirical Historical Value at Risk (positive loss convention).
///
/// Sorts finite returns ascending and negates element `ceil((1 - confidence) * n) - 1`.
pub fn historical_var(returns: &[f64], confidence: f64) -> Option<f64> {
    if !confidence.is_finite() || confidence <= 0.0 || confidence >= 1.0 {
        return None;
    }
    let mut finite = clean_finite_returns(returns);
    if finite.is_empty() {
        return None;
    }
    finite.sort_by(f64::total_cmp);
    let idx = tail_index(finite.len(), confidence);
    finite.get(idx).and_then(|q| finite_opt(-(*q)))
}

/// Gaussian Parametric Value at Risk (positive loss convention):
/// `-(mu + z * sigma)` with sample `ddof=1` volatility and `z = Phi^{-1}(1 - confidence)`.
pub fn parametric_var(returns: &[f64], confidence: f64) -> Option<f64> {
    if !confidence.is_finite() || confidence <= 0.0 || confidence >= 1.0 {
        return None;
    }
    let finite = clean_finite_returns(returns);
    if finite.len() < 2 {
        return None;
    }
    let mu = mean_slice(&finite)?;
    let sigma = sample_std_ddof1(&finite)?;
    let z = norm_ppf(1.0 - confidence)?;
    finite_opt(-(mu + z * sigma))
}

/// Empirical Historical Conditional VaR / Expected Shortfall (positive loss convention).
///
/// Averages every return at or below the [`historical_var`] order statistic (inclusive),
/// guaranteeing `historical_cvar >= historical_var` by construction.
pub fn historical_cvar(returns: &[f64], confidence: f64) -> Option<f64> {
    if !confidence.is_finite() || confidence <= 0.0 || confidence >= 1.0 {
        return None;
    }
    let mut finite = clean_finite_returns(returns);
    if finite.is_empty() {
        return None;
    }
    finite.sort_by(f64::total_cmp);
    let idx = tail_index(finite.len(), confidence);
    let tail = finite.get(..=idx)?;
    let tail_mean = mean_slice(tail)?;
    finite_opt(-tail_mean)
}

/// Maximum drawdown peak-to-trough decomposition for a strictly positive equity curve.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaxDrawdownAnalysis {
    /// Worst peak-to-trough decline as a positive decimal fraction in `[0.0, 1.0)`.
    pub max_drawdown: f64,
    /// Worst peak-to-trough decline expressed in percent (`max_drawdown * 100.0`).
    pub max_drawdown_pct: f64,
    /// Index of the latest visit to the peak immediately preceding the worst trough.
    pub peak_index: usize,
    /// Index of the deepest trough.
    pub trough_index: usize,
    /// First index at or after `trough_index` where equity recovered to the peak value.
    pub recovery_index: Option<usize>,
    /// Whether the equity curve recovered to the peak after the worst trough.
    pub recovered: bool,
    /// Bars underwater from the latest visit to the peak to the worst trough
    /// (`trough_index - peak_index`), excluding any earlier already-recovered drawdowns.
    pub underwater_duration: usize,
    /// Bars from the worst trough to recovery, if recovered.
    pub trough_to_recovery_duration: Option<usize>,
    /// Total duration of the worst drawdown episode (to recovery, or to series end if ongoing).
    pub total_drawdown_duration: usize,
}

/// Validates a strictly positive finite equity curve and returns normalized values
/// where points within `PEAK_RECOVERY_RTOL` of their running peak snap to the peak.
fn normalized_positive_equity(equity: &[f64]) -> Option<(Vec<f64>, Vec<f64>, Vec<f64>)> {
    if equity.is_empty() {
        return None;
    }
    let mut values = Vec::with_capacity(equity.len());
    let mut peaks = Vec::with_capacity(equity.len());
    let mut drawdowns = Vec::with_capacity(equity.len());

    let mut running_peak = 0.0_f64;
    for &raw in equity {
        if !raw.is_finite() || raw <= 0.0 {
            return None;
        }
        let val = if running_peak > 0.0
            && (raw - running_peak).abs() <= PEAK_RECOVERY_RTOL * running_peak
        {
            running_peak
        } else {
            raw
        };
        if val > running_peak {
            running_peak = val;
        }
        let dd = (1.0 - val / running_peak).max(0.0);
        if !dd.is_finite() {
            return None;
        }
        values.push(val);
        peaks.push(running_peak);
        drawdowns.push(dd);
    }

    Some((values, peaks, drawdowns))
}

/// Computes Peter Martin's Ulcer Index (RMS percentage drawdown as a positive decimal fraction).
pub fn ulcer_index(equity: &[f64]) -> Option<f64> {
    let (_, _, drawdowns) = normalized_positive_equity(equity)?;
    let mean_sq = drawdowns.iter().map(|d| d * d).sum::<f64>() / (drawdowns.len() as f64);
    finite_opt(mean_sq.sqrt())
}

/// Computes the Pain Index (mean drawdown depth as a positive decimal fraction).
pub fn pain_index(equity: &[f64]) -> Option<f64> {
    let (_, _, drawdowns) = normalized_positive_equity(equity)?;
    mean_slice(&drawdowns)
}

/// Locates the worst peak-to-trough decline of a strictly positive equity curve.
///
/// Exact Vibe-Trading invariant: revisiting a peak closes any earlier drawdown episode,
/// so `peak_index` is the **latest** visit to the peak before `trough_index`, and
/// `underwater_duration` (`trough_index - peak_index`) excludes already-recovered drawdowns.
pub fn analyze_max_drawdown(equity: &[f64]) -> Option<MaxDrawdownAnalysis> {
    let (values, peaks, drawdowns) = normalized_positive_equity(equity)?;

    let mut trough_index = 0_usize;
    let mut max_dd = -1.0_f64;
    for (idx, &dd) in drawdowns.iter().enumerate() {
        if dd > max_dd {
            max_dd = dd;
            trough_index = idx;
        }
    }
    let max_drawdown = finite_opt(max_dd.max(0.0))?;
    let max_drawdown_pct = finite_opt(max_drawdown * 100.0)?;
    let target_peak = *peaks.get(trough_index)?;

    // Latest visit to the peak on or before trough_index (revisiting resets underwater count).
    let mut peak_index = 0_usize;
    for (idx, &val) in values.iter().enumerate().take(trough_index + 1) {
        if val >= target_peak {
            peak_index = idx;
        }
    }

    let peak_val = *values.get(peak_index)?;
    let recovery_index = values
        .iter()
        .enumerate()
        .skip(trough_index)
        .find_map(|(idx, &val)| if val >= peak_val { Some(idx) } else { None });

    let underwater_duration = trough_index.saturating_sub(peak_index);
    let trough_to_recovery_duration = recovery_index.map(|rec| rec.saturating_sub(trough_index));
    let last_idx = values.len().saturating_sub(1);
    let total_drawdown_duration = recovery_index
        .unwrap_or(last_idx)
        .saturating_sub(peak_index);

    Some(MaxDrawdownAnalysis {
        max_drawdown,
        max_drawdown_pct,
        peak_index,
        trough_index,
        recovery_index,
        recovered: recovery_index.is_some(),
        underwater_duration,
        trough_to_recovery_duration,
        total_drawdown_duration,
    })
}

// ============================================================================
// 1. Portfolio Risk X-Ray (Euler Marginal Volatility Decomposition)
// ============================================================================

/// Single asset return series and signed portfolio weight for [`compute_portfolio_risk_xray`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetReturnSeries {
    pub symbol: String,
    pub weight: f64,
    pub returns: Vec<f64>,
}

/// Diagnostic status for Euler volatility risk contributions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RiskContributionStatus {
    Ok,
    InsufficientObservations,
    ZeroVariance,
    InvalidParameters,
}

/// Signed marginal volatility risk contribution for one active asset.
///
/// Satisfies Euler's theorem: `sum(risk_contribution) == annualized_volatility`
/// and `sum(contribution_pct) == 100.0` whenever `contribution_status == Ok`.
/// Natural hedges carry negative `risk_contribution` and `contribution_pct`,
/// while concentrated risk drivers can exceed `100%`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetRiskContribution {
    pub symbol: String,
    pub weight: f64,
    /// Annualized decimal volatility contribution: `weight * Cov(r_i, r_p) / sigma_p * sqrt(ppy)`.
    pub risk_contribution: Option<f64>,
    /// Percentage share of portfolio volatility: `100.0 * risk_contribution / sigma_p`.
    pub contribution_pct: Option<f64>,
    /// Annualized marginal volatility (`Cov(r_i, r_p) / sigma_p * sqrt(ppy)`).
    pub marginal_volatility: Option<f64>,
    /// Standalone annualized volatility of this asset on the aligned sample.
    pub asset_annualized_volatility: Option<f64>,
    /// True when `contribution_pct < 0.0` (asset reduces total portfolio volatility).
    pub is_hedge: bool,
}

/// Complete Portfolio Risk X-Ray output.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PortfolioRiskXray {
    pub confidence: f64,
    pub periods_per_year: f64,
    pub sample_observations: usize,
    pub active_symbols: Vec<String>,
    pub excluded_zero_weight_symbols: Vec<String>,
    pub gross_exposure: f64,
    pub net_exposure: f64,
    pub hhi: Option<f64>,
    pub effective_n: Option<f64>,
    pub diversification_ratio: Option<f64>,
    pub mean_period_return: Option<f64>,
    pub period_volatility: Option<f64>,
    pub annualized_return: Option<f64>,
    pub annualized_volatility: Option<f64>,
    pub downside_deviation_annualized: Option<f64>,
    pub sharpe_ratio: Option<f64>,
    pub historical_var: Option<f64>,
    pub parametric_var: Option<f64>,
    pub historical_cvar: Option<f64>,
    pub ulcer_index: Option<f64>,
    pub pain_index: Option<f64>,
    pub max_drawdown: Option<MaxDrawdownAnalysis>,
    pub contribution_status: RiskContributionStatus,
    pub risk_contributions: Vec<AssetRiskContribution>,
    pub provenance_note: String,
    pub warnings: Vec<String>,
}

/// Computes the full Portfolio Risk X-Ray for a weighted basket of assets.
///
/// Key invariants preserved from HKUDS/Vibe-Trading:
/// - Zero-weight assets are excluded **before** sample alignment so they never truncate
///   or alter the active basket's return sample.
/// - Portfolio returns are `r_p[t] = sum_i w_i * r_i[t]` over strictly finite aligned bars.
/// - Risk contributions obey Euler's identity (`sum(risk_contribution) == annualized_volatility`),
///   with negative values identifying hedges (`is_hedge == true`).
/// - Zero-volatility or insufficient samples yield `None` gracefully (zero panics / zero NaNs).
pub fn compute_portfolio_risk_xray(
    assets: &[AssetReturnSeries],
    confidence: f64,
    periods_per_year: f64,
) -> PortfolioRiskXray {
    let mut warnings = Vec::new();

    let confidence_valid = confidence.is_finite() && confidence > 0.0 && confidence < 1.0;
    if !confidence_valid {
        warnings.push("confidence must be finite and strictly within (0, 1)".to_string());
    }
    let ppy_valid = periods_per_year.is_finite() && periods_per_year > 0.0;
    if !ppy_valid {
        warnings.push("periods_per_year must be finite and strictly positive".to_string());
    }

    let safe_confidence = if confidence.is_finite() {
        confidence
    } else {
        0.0
    };
    let safe_ppy = if periods_per_year.is_finite() {
        periods_per_year
    } else {
        0.0
    };

    // Exclude zero-weight assets BEFORE alignment (Vibe-Trading invariant).
    let mut active: Vec<&AssetReturnSeries> = Vec::new();
    let mut excluded_zero_weight_symbols = Vec::new();
    for asset in assets {
        if !asset.weight.is_finite() {
            warnings.push(format!(
                "excluded asset '{}' due to non-finite weight",
                asset.symbol
            ));
            continue;
        }
        if asset.weight == 0.0 {
            excluded_zero_weight_symbols.push(asset.symbol.clone());
            continue;
        }
        active.push(asset);
    }

    let active_symbols: Vec<String> = active.iter().map(|a| a.symbol.clone()).collect();
    let gross_exposure = finite_opt(active.iter().map(|a| a.weight.abs()).sum()).unwrap_or(0.0);
    let net_exposure = finite_opt(active.iter().map(|a| a.weight).sum()).unwrap_or(0.0);

    let (hhi, effective_n) = if gross_exposure > 0.0 {
        let sum_sq: f64 = active
            .iter()
            .map(|a| {
                let share = a.weight.abs() / gross_exposure;
                share * share
            })
            .sum();
        let hhi_val = finite_opt(sum_sq);
        let eff_n = hhi_val.and_then(|h| if h > 0.0 { finite_opt(1.0 / h) } else { None });
        (hhi_val, eff_n)
    } else {
        (None, None)
    };

    if active.is_empty() {
        warnings.push("no active assets with nonzero finite weight".to_string());
        return PortfolioRiskXray {
            confidence: safe_confidence,
            periods_per_year: safe_ppy,
            sample_observations: 0,
            active_symbols,
            excluded_zero_weight_symbols,
            gross_exposure,
            net_exposure,
            hhi,
            effective_n,
            diversification_ratio: None,
            mean_period_return: None,
            period_volatility: None,
            annualized_return: None,
            annualized_volatility: None,
            downside_deviation_annualized: None,
            sharpe_ratio: None,
            historical_var: None,
            parametric_var: None,
            historical_cvar: None,
            ulcer_index: None,
            pain_index: None,
            max_drawdown: None,
            contribution_status: RiskContributionStatus::InsufficientObservations,
            risk_contributions: Vec::new(),
            provenance_note: PROVENANCE_NOTE.to_string(),
            warnings,
        };
    }

    // Align across active assets only, keeping indices where every active asset has a finite return.
    let min_len = active.iter().map(|a| a.returns.len()).min().unwrap_or(0);
    let mut aligned_asset_returns: Vec<Vec<f64>> = vec![Vec::with_capacity(min_len); active.len()];
    let mut port_returns: Vec<f64> = Vec::with_capacity(min_len);
    let mut dropped_non_finite = 0_usize;

    for t in 0..min_len {
        let mut all_finite = true;
        let mut rp = 0.0_f64;
        for asset in &active {
            match asset.returns.get(t).copied() {
                Some(r) if r.is_finite() => {
                    rp += asset.weight * r;
                }
                _ => {
                    all_finite = false;
                    break;
                }
            }
        }
        if all_finite && rp.is_finite() {
            for (idx, asset) in active.iter().enumerate() {
                if let (Some(col), Some(&r)) =
                    (aligned_asset_returns.get_mut(idx), asset.returns.get(t))
                {
                    col.push(r);
                }
            }
            port_returns.push(rp);
        } else {
            dropped_non_finite += 1;
        }
    }

    if dropped_non_finite > 0 {
        warnings.push(format!(
            "dropped {dropped_non_finite} aligned bar(s) containing non-finite asset returns"
        ));
    }

    let sample_observations = port_returns.len();
    let mean_period_return = mean_slice(&port_returns);
    let period_volatility = sample_std_ddof1(&port_returns);
    let annualize_sqrt = if ppy_valid {
        finite_opt(periods_per_year.sqrt())
    } else {
        None
    };

    let annualized_return = if ppy_valid {
        mean_period_return.and_then(|m| finite_opt(m * periods_per_year))
    } else {
        None
    };
    let annualized_volatility = match (period_volatility, annualize_sqrt) {
        (Some(vol), Some(ann)) => finite_opt(vol * ann),
        _ => None,
    };

    let downside_deviation_annualized = if !port_returns.is_empty() {
        let mean_sq_neg = port_returns
            .iter()
            .map(|&r| {
                let loss = r.min(0.0);
                loss * loss
            })
            .sum::<f64>()
            / (sample_observations as f64);
        match (finite_opt(mean_sq_neg.sqrt()), annualize_sqrt) {
            (Some(dd_period), Some(ann)) => finite_opt(dd_period * ann),
            _ => None,
        }
    } else {
        None
    };

    let sharpe_ratio = match (annualized_return, annualized_volatility) {
        (Some(ann_ret), Some(ann_vol)) if ann_vol > 0.0 => finite_opt(ann_ret / ann_vol),
        _ => None,
    };

    let hist_var = if confidence_valid {
        historical_var(&port_returns, confidence)
    } else {
        None
    };
    let param_var = if confidence_valid {
        parametric_var(&port_returns, confidence)
    } else {
        None
    };
    let hist_cvar = if confidence_valid {
        historical_cvar(&port_returns, confidence)
    } else {
        None
    };

    // Build wealth path starting at 1.0 before bar 0 so initial losses are captured.
    let mut equity_curve = Vec::with_capacity(sample_observations + 1);
    let mut wealth = 1.0_f64;
    let mut wealth_positive = sample_observations > 0;
    equity_curve.push(wealth);
    for &r in &port_returns {
        wealth *= 1.0 + r;
        if !wealth.is_finite() || wealth <= 0.0 {
            wealth_positive = false;
            break;
        }
        equity_curve.push(wealth);
    }

    let (ulcer, pain, max_dd) = if wealth_positive {
        (
            ulcer_index(&equity_curve),
            pain_index(&equity_curve),
            analyze_max_drawdown(&equity_curve),
        )
    } else {
        if sample_observations > 0 {
            warnings.push(
                "compounded wealth became non-positive or non-finite; drawdown metrics unavailable"
                    .to_string(),
            );
        }
        (None, None, None)
    };

    // Asset standalone volatilities & diversification ratio.
    let asset_period_vols: Vec<Option<f64>> = aligned_asset_returns
        .iter()
        .map(|col| sample_std_ddof1(col))
        .collect();

    let diversification_ratio = if active.len() >= 2 {
        match period_volatility {
            Some(pvol) if pvol > 0.0 => {
                let mut weighted_vol_sum = 0.0_f64;
                let mut all_ok = true;
                for (asset, vol_opt) in active.iter().zip(asset_period_vols.iter()) {
                    if let Some(v) = vol_opt {
                        weighted_vol_sum += asset.weight.abs() * (*v);
                    } else {
                        all_ok = false;
                        break;
                    }
                }
                if all_ok {
                    finite_opt(weighted_vol_sum / pvol)
                } else {
                    None
                }
            }
            _ => None,
        }
    } else {
        None
    };

    // Signed marginal volatility risk contributions (Euler decomposition).
    let (contribution_status, risk_contributions) = if !ppy_valid {
        let rows = active
            .iter()
            .map(|a| AssetRiskContribution {
                symbol: a.symbol.clone(),
                weight: a.weight,
                risk_contribution: None,
                contribution_pct: None,
                marginal_volatility: None,
                asset_annualized_volatility: None,
                is_hedge: false,
            })
            .collect();
        (RiskContributionStatus::InvalidParameters, rows)
    } else if sample_observations < 2 {
        let rows = active
            .iter()
            .map(|a| AssetRiskContribution {
                symbol: a.symbol.clone(),
                weight: a.weight,
                risk_contribution: None,
                contribution_pct: None,
                marginal_volatility: None,
                asset_annualized_volatility: None,
                is_hedge: false,
            })
            .collect();
        (RiskContributionStatus::InsufficientObservations, rows)
    } else {
        let ann = annualize_sqrt.unwrap_or(0.0);
        match period_volatility {
            Some(sigma_p) if sigma_p > 1e-15 => {
                let sigma_p_ann = sigma_p * ann;
                let mut rows = Vec::with_capacity(active.len());
                for ((asset, col), &asset_vol_opt) in active
                    .iter()
                    .zip(aligned_asset_returns.iter())
                    .zip(asset_period_vols.iter())
                {
                    let cov = sample_covariance_ddof1(col, &port_returns);
                    let marginal_period = cov.and_then(|c| finite_opt(c / sigma_p));
                    let marginal_ann = marginal_period.and_then(|m| finite_opt(m * ann));
                    let rc_ann = marginal_ann.and_then(|m| finite_opt(asset.weight * m));
                    let pct = if sigma_p_ann > 0.0 {
                        rc_ann.and_then(|rc| finite_opt(100.0 * rc / sigma_p_ann))
                    } else {
                        None
                    };
                    let asset_ann_vol = asset_vol_opt.and_then(|v| finite_opt(v * ann));
                    let is_hedge = pct.is_some_and(|p| p < 0.0);

                    rows.push(AssetRiskContribution {
                        symbol: asset.symbol.clone(),
                        weight: asset.weight,
                        risk_contribution: rc_ann,
                        contribution_pct: pct,
                        marginal_volatility: marginal_ann,
                        asset_annualized_volatility: asset_ann_vol,
                        is_hedge,
                    });
                }
                (RiskContributionStatus::Ok, rows)
            }
            _ => {
                let rows = active
                    .iter()
                    .zip(asset_period_vols.iter())
                    .map(|(a, &asset_vol_opt)| AssetRiskContribution {
                        symbol: a.symbol.clone(),
                        weight: a.weight,
                        risk_contribution: None,
                        contribution_pct: None,
                        marginal_volatility: None,
                        asset_annualized_volatility: asset_vol_opt
                            .and_then(|v| finite_opt(v * ann)),
                        is_hedge: false,
                    })
                    .collect();
                (RiskContributionStatus::ZeroVariance, rows)
            }
        }
    };

    PortfolioRiskXray {
        confidence: safe_confidence,
        periods_per_year: safe_ppy,
        sample_observations,
        active_symbols,
        excluded_zero_weight_symbols,
        gross_exposure,
        net_exposure,
        hhi,
        effective_n,
        diversification_ratio,
        mean_period_return,
        period_volatility,
        annualized_return,
        annualized_volatility,
        downside_deviation_annualized,
        sharpe_ratio,
        historical_var: hist_var,
        parametric_var: param_var,
        historical_cvar: hist_cvar,
        ulcer_index: ulcer,
        pain_index: pain,
        max_drawdown: max_dd,
        contribution_status,
        risk_contributions,
        provenance_note: PROVENANCE_NOTE.to_string(),
        warnings,
    }
}

// ============================================================================
// 2. VaR Backtest & Basel Traffic Light Audit
// ============================================================================

/// Basel supervisory traffic light zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BaselZone {
    Green,
    Yellow,
    Red,
}

/// Kupiec Proportion of Failures (POF) unconditional coverage test result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KupiecPofResult {
    pub observations: usize,
    pub violations: usize,
    pub expected_violations: f64,
    pub violation_rate: f64,
    pub expected_rate: f64,
    pub lr_pof: f64,
    pub p_value: f64,
    pub pass_5pct: bool,
}

/// Christoffersen first-order Markov independence test result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChristoffersenIndependenceResult {
    pub n00: usize,
    pub n01: usize,
    pub n10: usize,
    pub n11: usize,
    pub prob_breach_after_calm: f64,
    pub prob_breach_after_breach: f64,
    pub lr_ind: f64,
    pub p_value: f64,
    /// False when no valid transition leaves a breach or calm state (`from_breach == 0 || from_calm == 0`).
    pub identified: bool,
    pub pass_5pct: bool,
}

/// Joint Christoffersen conditional coverage test (`LR_cc = LR_pof + LR_ind`, chi-square df=2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChristoffersenConditionalCoverageResult {
    pub lr_cc: f64,
    pub p_value: f64,
    pub pass_5pct: bool,
}

/// Basel supervisory traffic light classification with exact binomial CDF and 250-day equivalent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BaselTrafficLightResult {
    pub zone: BaselZone,
    pub violations: usize,
    pub observations: usize,
    /// Violations scaled linearly to a 250-day supervisory window (`violations * 250 / observations`).
    pub scaled_250d_violations: f64,
    /// Cumulative binomial probability `P(X <= violations)` under `Binomial(observations, 1 - confidence)`.
    pub cumulative_probability: f64,
    /// Basel (1996) capital scaling factor (3.00–4.00) when sample is 250 obs at 99% confidence.
    pub scaling_factor: Option<f64>,
    pub scaling_factor_basis: String,
}

/// Full VaR backtest audit report combining Kupiec POF, Christoffersen independence,
/// conditional coverage, and Basel Traffic Light assessment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VarBacktestReport {
    pub confidence: f64,
    pub observations: usize,
    pub violations: usize,
    pub dropped_observations: usize,
    pub breach_indices: Vec<usize>,
    pub kupiec: Option<KupiecPofResult>,
    pub independence: Option<ChristoffersenIndependenceResult>,
    pub conditional_coverage: Option<ChristoffersenConditionalCoverageResult>,
    pub traffic_light: Option<BaselTrafficLightResult>,
    pub warnings: Vec<String>,
}

fn basel_scaling_factor_250_99(violations: usize) -> f64 {
    match violations {
        0..=4 => 3.00,
        5 => 3.40,
        6 => 3.50,
        7 => 3.65,
        8 => 3.75,
        9 => 3.85,
        _ => 4.00,
    }
}

/// Runs the VaR backtest and Basel Traffic Light audit over aligned return and VaR forecast slices.
///
/// Exact Vibe-Trading invariants:
/// - Violation occurs strictly when `return < -var_forecast` (equality is not a breach).
/// - `None` or non-finite pairs are excluded from coverage counts AND **break** consecutive
///   transitions in Christoffersen's independence test so observations across a missing gap
///   never form a spurious `(n00, n01, n10, n11)` transition.
/// - Basel zone is determined by cumulative binomial probability (`< 0.95` GREEN,
///   `[0.95, 0.9999)` YELLOW, `>= 0.9999` RED), which matches the exact 250-day 99% table
///   (0–4 GREEN, 5–9 YELLOW, 10+ RED) and scales cleanly to any window length.
pub fn run_var_backtest(
    returns: &[Option<f64>],
    var_forecasts: &[Option<f64>],
    confidence: f64,
) -> VarBacktestReport {
    let mut warnings = Vec::new();
    let safe_confidence = if confidence.is_finite() {
        confidence
    } else {
        0.0
    };
    let confidence_valid = confidence.is_finite() && confidence > 0.0 && confidence < 1.0;
    if !confidence_valid {
        warnings.push("confidence must be finite and strictly within (0, 1)".to_string());
    }

    let aligned_len = returns.len().min(var_forecasts.len());
    let length_diff = returns.len().abs_diff(var_forecasts.len());
    if length_diff > 0 {
        warnings.push(format!(
            "returns (len {}) and var_forecasts (len {}) differ in length; aligned over first {aligned_len} entries",
            returns.len(),
            var_forecasts.len()
        ));
    }

    let mut breach_at: Vec<Option<bool>> = Vec::with_capacity(aligned_len);
    let mut breach_indices: Vec<usize> = Vec::new();
    let mut observations = 0_usize;
    let mut violations = 0_usize;
    let mut dropped_observations = length_diff;

    for idx in 0..aligned_len {
        let pair = match (returns.get(idx).copied().flatten(), var_forecasts.get(idx).copied().flatten()) {
            (Some(r), Some(v)) if r.is_finite() && v.is_finite() => Some((r, v)),
            _ => None,
        };
        if let Some((r, v)) = pair {
            observations += 1;
            let is_breach = r < -v;
            if is_breach {
                violations += 1;
                breach_indices.push(idx);
            }
            breach_at.push(Some(is_breach));
        } else {
            dropped_observations += 1;
            breach_at.push(None);
        }
    }

    if !confidence_valid || observations == 0 {
        if observations == 0 {
            warnings.push("no finite (return, var_forecast) observation pairs available".to_string());
        }
        return VarBacktestReport {
            confidence: safe_confidence,
            observations,
            violations,
            dropped_observations,
            breach_indices,
            kupiec: None,
            independence: None,
            conditional_coverage: None,
            traffic_light: None,
            warnings,
        };
    }

    // 1. Kupiec POF unconditional coverage test
    let expected_rate = 1.0 - confidence;
    let obs_f = observations as f64;
    let viol_f = violations as f64;
    let calm_f = (observations - violations) as f64;
    let observed_rate = viol_f / obs_f;

    let restricted = xlogy(calm_f, 1.0 - expected_rate) + xlogy(viol_f, expected_rate);
    let unrestricted = xlogy(calm_f, 1.0 - observed_rate) + xlogy(viol_f, observed_rate);
    let lr_pof = finite_opt((-2.0 * (restricted - unrestricted)).max(0.0)).unwrap_or(0.0);
    let p_pof = chi2_sf_df1(lr_pof);
    let kupiec = KupiecPofResult {
        observations,
        violations,
        expected_violations: finite_opt(obs_f * expected_rate).unwrap_or(0.0),
        violation_rate: finite_opt(observed_rate).unwrap_or(0.0),
        expected_rate: finite_opt(expected_rate).unwrap_or(0.0),
        lr_pof,
        p_value: p_pof,
        pass_5pct: p_pof >= 0.05,
    };

    // 2. Christoffersen independence test — strictly consecutive observed pairs only!
    let mut n00 = 0_usize;
    let mut n01 = 0_usize;
    let mut n10 = 0_usize;
    let mut n11 = 0_usize;

    for t in 1..breach_at.len() {
        if let (Some(prev), Some(curr)) = (
            breach_at.get(t - 1).copied().flatten(),
            breach_at.get(t).copied().flatten(),
        ) {
            match (prev, curr) {
                (false, false) => n00 += 1,
                (false, true) => n01 += 1,
                (true, false) => n10 += 1,
                (true, true) => n11 += 1,
            }
        }
    }

    let from_calm = n00 + n01;
    let from_breach = n10 + n11;
    let total_transitions = from_calm + from_breach;

    let pi01 = if from_calm > 0 {
        (n01 as f64) / (from_calm as f64)
    } else {
        0.0
    };
    let pi11 = if from_breach > 0 {
        (n11 as f64) / (from_breach as f64)
    } else {
        0.0
    };
    let pi = if total_transitions > 0 {
        ((n01 + n11) as f64) / (total_transitions as f64)
    } else {
        0.0
    };

    let identified = from_breach > 0 && from_calm > 0;
    let lr_ind = if !identified {
        0.0
    } else {
        let ind_restricted =
            xlogy((n00 + n10) as f64, 1.0 - pi) + xlogy((n01 + n11) as f64, pi);
        let ind_unrestricted = xlogy(n00 as f64, 1.0 - pi01)
            + xlogy(n01 as f64, pi01)
            + xlogy(n10 as f64, 1.0 - pi11)
            + xlogy(n11 as f64, pi11);
        finite_opt((-2.0 * (ind_restricted - ind_unrestricted)).max(0.0)).unwrap_or(0.0)
    };
    let p_ind = chi2_sf_df1(lr_ind);
    let independence = ChristoffersenIndependenceResult {
        n00,
        n01,
        n10,
        n11,
        prob_breach_after_calm: finite_opt(pi01).unwrap_or(0.0),
        prob_breach_after_breach: finite_opt(pi11).unwrap_or(0.0),
        lr_ind,
        p_value: p_ind,
        identified,
        pass_5pct: !identified || p_ind >= 0.05,
    };

    // 3. Christoffersen conditional coverage test (joint LR_cc = LR_pof + LR_ind, df=2)
    let lr_cc = finite_opt(lr_pof + lr_ind).unwrap_or(0.0);
    let p_cc = chi2_sf_df2(lr_cc);
    let conditional_coverage = ChristoffersenConditionalCoverageResult {
        lr_cc,
        p_value: p_cc,
        pass_5pct: p_cc >= 0.05,
    };

    // 4. Basel Traffic Light audit
    let cdf = binom_cdf(violations, observations, expected_rate).unwrap_or(1.0);
    let zone = if cdf < BASEL_GREEN_MAX_CDF {
        BaselZone::Green
    } else if cdf < BASEL_RED_MIN_CDF {
        BaselZone::Yellow
    } else {
        BaselZone::Red
    };
    let scaled_250d_violations =
        finite_opt(viol_f * (BASEL_WINDOW as f64) / obs_f).unwrap_or(0.0);

    let on_basel_basis =
        observations == BASEL_WINDOW && (confidence - BASEL_CONFIDENCE).abs() <= 1e-12;
    let (scaling_factor, scaling_factor_basis) = if on_basel_basis {
        (
            Some(basel_scaling_factor_250_99(violations)),
            format!(
                "Basel (1996) table for {BASEL_WINDOW} observations at {:.0}% confidence",
                BASEL_CONFIDENCE * 100.0
            ),
        )
    } else {
        (
            None,
            format!(
                "not reported: Basel table is tabulated for {BASEL_WINDOW} observations at {:.0}% confidence; sample has {observations} at {:.1}% (250d-scaled violations: {scaled_250d_violations:.2})",
                BASEL_CONFIDENCE * 100.0,
                confidence * 100.0
            ),
        )
    };

    let traffic_light = BaselTrafficLightResult {
        zone,
        violations,
        observations,
        scaled_250d_violations,
        cumulative_probability: cdf,
        scaling_factor,
        scaling_factor_basis,
    };

    VarBacktestReport {
        confidence: safe_confidence,
        observations,
        violations,
        dropped_observations,
        breach_indices,
        kupiec: Some(kupiec),
        independence: Some(independence),
        conditional_coverage: Some(conditional_coverage),
        traffic_light: Some(traffic_light),
        warnings,
    }
}

// ============================================================================
// 3. Cross-Asset Correlation Regime Matrix
// ============================================================================

/// Cross-asset correlation co-movement regime classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CorrelationRegimeLabel {
    Decoupled,
    Normal,
    ElevatedCoMovement,
    CrisisConvergence,
}

/// Pairwise baseline vs recent correlation summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CorrelationPair {
    pub symbol_a: String,
    pub symbol_b: String,
    pub baseline_corr: Option<f64>,
    pub recent_corr: Option<f64>,
    /// Correlation shift: `recent_corr - baseline_corr`.
    pub delta: Option<f64>,
}

/// Full cross-asset correlation regime matrix and stress diagnostics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorrelationRegimeReport {
    pub symbols: Vec<String>,
    pub recent_window: usize,
    /// Full-sample symmetric Pearson correlation matrix (`[i][i] == Some(1.0)`).
    pub baseline_matrix: Vec<Vec<Option<f64>>>,
    /// Recent-window symmetric Pearson correlation matrix (`[i][i] == Some(1.0)`).
    pub recent_matrix: Vec<Vec<Option<f64>>>,
    pub all_pairs: Vec<CorrelationPair>,
    pub top_positive_pairs: Vec<CorrelationPair>,
    pub top_negative_pairs: Vec<CorrelationPair>,
    pub biggest_regime_shifts: Vec<CorrelationPair>,
    /// Mean off-diagonal `|baseline_corr|` across all valid pairs.
    pub baseline_stress_index: Option<f64>,
    /// Mean off-diagonal `|recent_corr|` across all valid pairs.
    pub recent_stress_index: Option<f64>,
    /// Stress shift: `recent_stress_index - baseline_stress_index`.
    pub stress_delta: Option<f64>,
    pub regime_label: CorrelationRegimeLabel,
    pub warnings: Vec<String>,
}

/// Computes Pearson correlation over finite `(x, y)` pairs, strictly clamped to `[-1.0, 1.0]`.
fn pearson_pairs(pairs: &[(f64, f64)]) -> Option<f64> {
    if pairs.len() < 2 {
        return None;
    }
    if let Some(&(fx, fy)) = pairs.first() {
        if pairs.iter().all(|&(x, _)| x == fx) || pairs.iter().all(|&(_, y)| y == fy) {
            return None;
        }
    }
    let n = pairs.len() as f64;
    let mean_x = pairs.iter().map(|(x, _)| *x).sum::<f64>() / n;
    let mean_y = pairs.iter().map(|(_, y)| *y).sum::<f64>() / n;
    if !mean_x.is_finite() || !mean_y.is_finite() {
        return None;
    }

    let mut sxx = 0.0_f64;
    let mut syy = 0.0_f64;
    let mut sxy = 0.0_f64;
    for &(x, y) in pairs {
        let dx = x - mean_x;
        let dy = y - mean_y;
        sxx += dx * dx;
        syy += dy * dy;
        sxy += dx * dy;
    }

    if sxx <= 0.0 || syy <= 0.0 || !sxx.is_finite() || !syy.is_finite() || !sxy.is_finite() {
        return None;
    }
    let denom = (sxx * syy).sqrt();
    if denom <= 0.0 || !denom.is_finite() {
        return None;
    }
    finite_opt((sxy / denom).clamp(-1.0, 1.0))
}

fn classify_correlation_regime(
    stress: Option<f64>,
    stress_delta: Option<f64>,
) -> CorrelationRegimeLabel {
    let Some(s) = stress else {
        return CorrelationRegimeLabel::Normal;
    };
    let delta = stress_delta.unwrap_or(0.0);
    if s >= 0.70 || (s >= 0.65 && delta >= 0.20) {
        CorrelationRegimeLabel::CrisisConvergence
    } else if s >= 0.45 {
        CorrelationRegimeLabel::ElevatedCoMovement
    } else if s >= 0.20 {
        CorrelationRegimeLabel::Normal
    } else {
        CorrelationRegimeLabel::Decoupled
    }
}

/// Computes the full-sample and recent-window cross-asset Pearson correlation matrices,
/// pairwise regime shifts, natural hedges, and overall Regime Stress Index.
pub fn compute_correlation_regime_matrix(
    series: &[(String, Vec<f64>)],
    recent_window: usize,
) -> CorrelationRegimeReport {
    let mut warnings = Vec::new();
    let n = series.len();
    let symbols: Vec<String> = series.iter().map(|(sym, _)| sym.clone()).collect();

    if recent_window < 2 {
        warnings.push(format!(
            "recent_window ({recent_window}) < 2; recent correlations are undefined"
        ));
    }

    let mut baseline_matrix: Vec<Vec<Option<f64>>> = vec![vec![None; n]; n];
    let mut recent_matrix: Vec<Vec<Option<f64>>> = vec![vec![None; n]; n];

    for i in 0..n {
        if let Some(cell) = baseline_matrix.get_mut(i).and_then(|row| row.get_mut(i)) {
            *cell = Some(1.0);
        }
        if let Some(cell) = recent_matrix.get_mut(i).and_then(|row| row.get_mut(i)) {
            *cell = Some(1.0);
        }
    }

    let mut all_pairs: Vec<CorrelationPair> = Vec::with_capacity(n.saturating_mul(n.saturating_sub(1)) / 2);
    let mut baseline_abs_sum = 0.0_f64;
    let mut baseline_abs_count = 0_usize;
    let mut recent_abs_sum = 0.0_f64;
    let mut recent_abs_count = 0_usize;

    for i in 0..n {
        for j in (i + 1)..n {
            let (Some((sym_a, vec_a)), Some((sym_b, vec_b))) = (series.get(i), series.get(j))
            else {
                continue;
            };
            let common_len = vec_a.len().min(vec_b.len());
            let valid_pairs: Vec<(f64, f64)> = vec_a
                .iter()
                .zip(vec_b.iter())
                .take(common_len)
                .filter_map(|(&x, &y)| {
                    if x.is_finite() && y.is_finite() {
                        Some((x, y))
                    } else {
                        None
                    }
                })
                .collect();

            let base_corr = pearson_pairs(&valid_pairs);
            let rec_corr = if recent_window >= 2 {
                let start = valid_pairs.len().saturating_sub(recent_window);
                valid_pairs.get(start..).and_then(pearson_pairs)
            } else {
                None
            };

            if let Some(cell) = baseline_matrix.get_mut(i).and_then(|row| row.get_mut(j)) {
                *cell = base_corr;
            }
            if let Some(cell) = baseline_matrix.get_mut(j).and_then(|row| row.get_mut(i)) {
                *cell = base_corr;
            }
            if let Some(cell) = recent_matrix.get_mut(i).and_then(|row| row.get_mut(j)) {
                *cell = rec_corr;
            }
            if let Some(cell) = recent_matrix.get_mut(j).and_then(|row| row.get_mut(i)) {
                *cell = rec_corr;
            }

            if let Some(r) = base_corr {
                baseline_abs_sum += r.abs();
                baseline_abs_count += 1;
            }
            if let Some(r) = rec_corr {
                recent_abs_sum += r.abs();
                recent_abs_count += 1;
            }

            let delta = match (rec_corr, base_corr) {
                (Some(r), Some(b)) => finite_opt(r - b),
                _ => None,
            };

            all_pairs.push(CorrelationPair {
                symbol_a: sym_a.clone(),
                symbol_b: sym_b.clone(),
                baseline_corr: base_corr,
                recent_corr: rec_corr,
                delta,
            });
        }
    }

    let baseline_stress_index = if baseline_abs_count > 0 {
        finite_opt(baseline_abs_sum / (baseline_abs_count as f64))
    } else {
        None
    };
    let recent_stress_index = if recent_abs_count > 0 {
        finite_opt(recent_abs_sum / (recent_abs_count as f64))
    } else {
        None
    };
    let stress_delta = match (recent_stress_index, baseline_stress_index) {
        (Some(r), Some(b)) => finite_opt(r - b),
        _ => None,
    };

    if n < 2 || (recent_stress_index.is_none() && baseline_stress_index.is_none()) {
        warnings.push(
            "fewer than 2 instruments with valid return variance; regime defaulted to NORMAL"
                .to_string(),
        );
    }

    let active_stress = recent_stress_index.or(baseline_stress_index);
    let regime_label = classify_correlation_regime(active_stress, stress_delta);

    let effective_corr = |pair: &CorrelationPair| pair.recent_corr.or(pair.baseline_corr);

    let mut top_positive_pairs: Vec<CorrelationPair> = all_pairs
        .iter()
        .filter(|p| effective_corr(p).is_some_and(|r| r > 0.0))
        .cloned()
        .collect();
    top_positive_pairs.sort_by(|a, b| {
        let ra = effective_corr(a).unwrap_or(0.0);
        let rb = effective_corr(b).unwrap_or(0.0);
        rb.total_cmp(&ra)
            .then_with(|| a.symbol_a.cmp(&b.symbol_a))
            .then_with(|| a.symbol_b.cmp(&b.symbol_b))
    });
    top_positive_pairs.truncate(TOP_PAIR_LIMIT);

    let mut top_negative_pairs: Vec<CorrelationPair> = all_pairs
        .iter()
        .filter(|p| effective_corr(p).is_some_and(|r| r < 0.0))
        .cloned()
        .collect();
    top_negative_pairs.sort_by(|a, b| {
        let ra = effective_corr(a).unwrap_or(0.0);
        let rb = effective_corr(b).unwrap_or(0.0);
        ra.total_cmp(&rb)
            .then_with(|| a.symbol_a.cmp(&b.symbol_a))
            .then_with(|| a.symbol_b.cmp(&b.symbol_b))
    });
    top_negative_pairs.truncate(TOP_PAIR_LIMIT);

    let mut biggest_regime_shifts: Vec<CorrelationPair> = all_pairs
        .iter()
        .filter(|p| p.delta.is_some())
        .cloned()
        .collect();
    biggest_regime_shifts.sort_by(|a, b| {
        let da = a.delta.map(f64::abs).unwrap_or(0.0);
        let db = b.delta.map(f64::abs).unwrap_or(0.0);
        match db.total_cmp(&da) {
            Ordering::Equal => a
                .symbol_a
                .cmp(&b.symbol_a)
                .then_with(|| a.symbol_b.cmp(&b.symbol_b)),
            other => other,
        }
    });
    biggest_regime_shifts.truncate(TOP_PAIR_LIMIT);

    CorrelationRegimeReport {
        symbols,
        recent_window,
        baseline_matrix,
        recent_matrix,
        all_pairs,
        top_positive_pairs,
        top_negative_pairs,
        biggest_regime_shifts,
        baseline_stress_index,
        recent_stress_index,
        stress_delta,
        regime_label,
        warnings,
    }
}

// ============================================================================
// 4. Brinson-Fachler Performance Attribution & Carino Multi-Period Linking
// ============================================================================

/// Single-period attribution breakdown for one sector / asset bucket.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SectorAttributionEffect {
    pub sector: String,
    pub portfolio_weight: f64,
    pub benchmark_weight: f64,
    pub active_weight: f64,
    pub portfolio_return: f64,
    pub benchmark_return: f64,
    pub allocation: f64,
    pub selection: f64,
    pub interaction: f64,
    pub total_effect: f64,
}

/// Complete single-period Brinson-Fachler attribution report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrinsonResult {
    pub period_label: String,
    pub sectors: Vec<SectorAttributionEffect>,
    pub portfolio_return: f64,
    pub benchmark_return: f64,
    pub active_return: f64,
    pub allocation: f64,
    pub selection: f64,
    pub interaction: f64,
    pub identity_residual: f64,
}

/// Carino-linked cumulative attribution effect for one sector across multiple periods.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkedSectorEffect {
    pub sector: String,
    pub allocation: f64,
    pub selection: f64,
    pub interaction: f64,
    pub total_effect: f64,
}

/// Residual-free Carino multi-period linked Brinson-Fachler attribution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkedAttribution {
    pub periods_linked: usize,
    pub sectors: Vec<LinkedSectorEffect>,
    pub portfolio_return: f64,
    pub benchmark_return: f64,
    pub active_return: f64,
    pub allocation: f64,
    pub selection: f64,
    pub interaction: f64,
    pub identity_residual: f64,
    pub scaling_factors: Vec<f64>,
}

/// Computes single-period Brinson-Fachler attribution separating excess return into
/// Allocation, Selection, and Interaction effects.
///
/// Mirrors HKUDS/Vibe-Trading's strict validation contract:
/// - Rejects empty sector sets, non-finite weights/returns, or negative/non-finite tolerances.
/// - Rejects unequal portfolio vs benchmark total weights beyond `weight_sum_tolerance`.
/// - Missing return for a zero-weight sector is inferred from the opposite side; missing
///   return for a non-zero weight is explicitly rejected rather than returning `NaN`.
pub fn brinson_fachler(
    period_label: &str,
    portfolio_weights: &BTreeMap<String, f64>,
    benchmark_weights: &BTreeMap<String, f64>,
    portfolio_returns: &BTreeMap<String, f64>,
    benchmark_returns: &BTreeMap<String, f64>,
    weight_sum_tolerance: f64,
) -> Result<BrinsonResult, String> {
    if !weight_sum_tolerance.is_finite() || weight_sum_tolerance < 0.0 {
        return Err("weight_sum_tolerance must be finite and non-negative".to_string());
    }

    let mut ordered: Vec<String> = portfolio_weights.keys().cloned().collect();
    for sector in benchmark_weights.keys() {
        if !portfolio_weights.contains_key(sector) {
            ordered.push(sector.clone());
        }
    }
    if ordered.is_empty() {
        return Err("brinson_fachler needs at least one sector".to_string());
    }

    for (sector, &w) in portfolio_weights {
        if !w.is_finite() {
            return Err(format!("sector '{sector}' has non-finite portfolio weight"));
        }
    }
    for (sector, &w) in benchmark_weights {
        if !w.is_finite() {
            return Err(format!("sector '{sector}' has non-finite benchmark weight"));
        }
    }

    let portfolio_total: f64 = portfolio_weights.values().copied().sum();
    let benchmark_total: f64 = benchmark_weights.values().copied().sum();
    if !portfolio_total.is_finite()
        || !benchmark_total.is_finite()
        || (portfolio_total - benchmark_total).abs() > weight_sum_tolerance
    {
        return Err(format!(
            "portfolio ({portfolio_total:.6}) and benchmark ({benchmark_total:.6}) weights must sum within tolerance {weight_sum_tolerance}"
        ));
    }

    let mut resolved: Vec<(String, f64, f64, f64, f64)> = Vec::with_capacity(ordered.len());
    for sector in ordered {
        let w_p = portfolio_weights.get(&sector).copied().unwrap_or(0.0);
        let w_b = benchmark_weights.get(&sector).copied().unwrap_or(0.0);
        let opt_rp = portfolio_returns.get(&sector).copied();
        let opt_rb = benchmark_returns.get(&sector).copied();

        let r_p = match opt_rp {
            Some(v) => v,
            None => {
                if w_p != 0.0 {
                    return Err(format!(
                        "sector '{sector}' has portfolio weight {w_p} but no portfolio return"
                    ));
                }
                opt_rb.ok_or_else(|| {
                    format!("sector '{sector}' has neither portfolio nor benchmark return")
                })?
            }
        };
        let r_b = match opt_rb {
            Some(v) => v,
            None => {
                if w_b != 0.0 {
                    return Err(format!(
                        "sector '{sector}' has benchmark weight {w_b} but no benchmark return"
                    ));
                }
                r_p
            }
        };
        if !r_p.is_finite() || !r_b.is_finite() {
            return Err(format!("sector '{sector}' has non-finite return"));
        }
        resolved.push((sector, w_p, w_b, r_p, r_b));
    }

    let total_portfolio_return: f64 = resolved.iter().map(|(_, wp, _, rp, _)| wp * rp).sum();
    let total_benchmark_return: f64 = resolved.iter().map(|(_, _, wb, _, rb)| wb * rb).sum();
    if !total_portfolio_return.is_finite() || !total_benchmark_return.is_finite() {
        return Err("total portfolio or benchmark return overflowed to non-finite".to_string());
    }

    let mut sectors = Vec::with_capacity(resolved.len());
    let mut sum_alloc = 0.0_f64;
    let mut sum_select = 0.0_f64;
    let mut sum_inter = 0.0_f64;

    for (sector, w_p, w_b, r_p, r_b) in resolved {
        let active_weight = w_p - w_b;
        let allocation = active_weight * (r_b - total_benchmark_return);
        let selection = w_b * (r_p - r_b);
        let interaction = active_weight * (r_p - r_b);
        let total_effect = allocation + selection + interaction;
        sum_alloc += allocation;
        sum_select += selection;
        sum_inter += interaction;
        sectors.push(SectorAttributionEffect {
            sector,
            portfolio_weight: w_p,
            benchmark_weight: w_b,
            active_weight,
            portfolio_return: r_p,
            benchmark_return: r_b,
            allocation,
            selection,
            interaction,
            total_effect,
        });
    }

    let active_return = total_portfolio_return - total_benchmark_return;
    let identity_residual = (active_return - (sum_alloc + sum_select + sum_inter)).abs();

    Ok(BrinsonResult {
        period_label: period_label.to_string(),
        sectors,
        portfolio_return: total_portfolio_return,
        benchmark_return: total_benchmark_return,
        active_return,
        allocation: sum_alloc,
        selection: sum_select,
        interaction: sum_inter,
        identity_residual,
    })
}

/// Computes the Carino logarithmic linking factor `(ln(1+Rp) - ln(1+Rb)) / (Rp - Rb)`,
/// using the second-order symmetric limit `2 / ((1+Rp) + (1+Rb))` near coincidence.
pub fn carino_factor(portfolio_return: f64, benchmark_return: f64) -> Result<f64, String> {
    if !portfolio_return.is_finite() || !benchmark_return.is_finite() {
        return Err("Carino linking needs finite portfolio and benchmark returns".to_string());
    }
    let portfolio_wealth = 1.0 + portfolio_return;
    let benchmark_wealth = 1.0 + benchmark_return;
    if portfolio_wealth <= 0.0 || benchmark_wealth <= 0.0 {
        return Err(format!(
            "Carino linking requires returns strictly above -100%; got portfolio={portfolio_return} benchmark={benchmark_return}"
        ));
    }
    let min_wealth = portfolio_wealth.min(benchmark_wealth);
    if (portfolio_return - benchmark_return).abs() < CARINO_LIMIT_EPS * min_wealth {
        return Ok(2.0 / (portfolio_wealth + benchmark_wealth));
    }
    let val = (portfolio_wealth.ln() - benchmark_wealth.ln())
        / (portfolio_return - benchmark_return);
    if !val.is_finite() {
        return Err("Carino factor produced non-finite output".to_string());
    }
    Ok(val)
}

/// Links chronological single-period [`BrinsonResult`] slices into a residual-free
/// cumulative multi-period attribution using Carino logarithmic scaling.
pub fn carino_link(periods: &[BrinsonResult]) -> Result<LinkedAttribution, String> {
    if periods.is_empty() {
        return Err("carino_link requires at least one period".to_string());
    }

    let mut portfolio_wealth = 1.0_f64;
    let mut benchmark_wealth = 1.0_f64;
    for p in periods {
        if !p.portfolio_return.is_finite() || !p.benchmark_return.is_finite() {
            return Err("carino_link encountered non-finite period return".to_string());
        }
        if 1.0 + p.portfolio_return <= 0.0 || 1.0 + p.benchmark_return <= 0.0 {
            return Err("carino_link requires all period returns strictly above -100%".to_string());
        }
        portfolio_wealth *= 1.0 + p.portfolio_return;
        benchmark_wealth *= 1.0 + p.benchmark_return;
    }

    let total_portfolio_return = portfolio_wealth - 1.0;
    let total_benchmark_return = benchmark_wealth - 1.0;
    let total_factor = carino_factor(total_portfolio_return, total_benchmark_return)?;
    if total_factor == 0.0 || !total_factor.is_finite() {
        return Err("Carino total scaling factor is degenerate".to_string());
    }

    let mut scaling_factors = Vec::with_capacity(periods.len());
    for p in periods {
        let f_t = carino_factor(p.portfolio_return, p.benchmark_return)?;
        scaling_factors.push(f_t / total_factor);
    }

    let mut order: Vec<String> = Vec::new();
    let mut accum: BTreeMap<String, [f64; 3]> = BTreeMap::new();
    for (p, &scale) in periods.iter().zip(scaling_factors.iter()) {
        for s in &p.sectors {
            if !accum.contains_key(&s.sector) {
                order.push(s.sector.clone());
            }
            let entry = accum.entry(s.sector.clone()).or_insert([0.0; 3]);
            entry[0] += scale * s.allocation;
            entry[1] += scale * s.selection;
            entry[2] += scale * s.interaction;
        }
    }

    let mut linked_sectors = Vec::with_capacity(order.len());
    let mut sum_alloc = 0.0_f64;
    let mut sum_select = 0.0_f64;
    let mut sum_inter = 0.0_f64;
    for sector in order {
        let vals = accum.get(&sector).copied().unwrap_or([0.0; 3]);
        sum_alloc += vals[0];
        sum_select += vals[1];
        sum_inter += vals[2];
        linked_sectors.push(LinkedSectorEffect {
            sector,
            allocation: vals[0],
            selection: vals[1],
            interaction: vals[2],
            total_effect: vals[0] + vals[1] + vals[2],
        });
    }

    let active_return = total_portfolio_return - total_benchmark_return;
    let identity_residual = (active_return - (sum_alloc + sum_select + sum_inter)).abs();

    Ok(LinkedAttribution {
        periods_linked: periods.len(),
        sectors: linked_sectors,
        portfolio_return: total_portfolio_return,
        benchmark_return: total_benchmark_return,
        active_return,
        allocation: sum_alloc,
        selection: sum_select,
        interaction: sum_inter,
        identity_residual,
        scaling_factors,
    })
}

// ============================================================================
// 5. Deterministic Value-Only Portfolio Rebalance Planner (Zero Orders)
// ============================================================================

/// Value-only allocation delta for a single holding or CASH residual.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RebalanceProposalRow {
    pub symbol: String,
    pub current_weight: f64,
    pub target_weight: f64,
    pub drift_bps: f64,
    pub current_value_usd: f64,
    pub target_value_usd: f64,
    pub delta_value_usd: f64,
    pub action: String, // "INCREASE_ALLOCATION" | "REDUCE_ALLOCATION" | "HOLD"
    pub estimated_cost_usd: f64,
}

/// Complete value-only portfolio rebalance proposal. Never submits or constructs broker orders.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RebalanceProposalReport {
    pub value_only_proposal: bool,
    pub executes_orders: bool,
    pub provenance_note: String,
    pub total_equity_usd: f64,
    pub slippage_bps: f64,
    pub current_gross_weight: f64,
    pub target_gross_weight: f64,
    pub one_way_turnover_pct: f64,
    pub total_estimated_cost_usd: f64,
    pub estimated_cost_bps: f64,
    pub net_delta_check_usd: f64,
    pub rows: Vec<RebalanceProposalRow>,
}

/// Computes a deterministic value-only allocation delta table between `current_weights` and
/// `target_weights` over `total_equity_usd`, auto-reconciling residual `CASH` so net portfolio
/// dollar deltas sum to `0.00` (when both sides have finite weights).
///
/// Structurally barred from order execution (`value_only_proposal = true`, `executes_orders = false`).
pub fn propose_portfolio_rebalance(
    total_equity_usd: f64,
    current_weights: &BTreeMap<String, f64>,
    target_weights: &BTreeMap<String, f64>,
    slippage_bps: f64,
) -> Result<RebalanceProposalReport, String> {
    if !total_equity_usd.is_finite() || total_equity_usd <= 0.0 {
        return Err("total_equity_usd must be finite and strictly positive".to_string());
    }
    if !slippage_bps.is_finite() || slippage_bps < 0.0 || slippage_bps > 500.0 {
        return Err("slippage_bps must be finite and within [0, 500]".to_string());
    }
    if current_weights.is_empty() && target_weights.is_empty() {
        return Err("rebalance requires at least one holding".to_string());
    }

    for (sym, &w) in current_weights {
        if !w.is_finite() {
            return Err(format!("current weight for '{sym}' is non-finite"));
        }
    }
    for (sym, &w) in target_weights {
        if !w.is_finite() {
            return Err(format!("target weight for '{sym}' is non-finite"));
        }
    }

    let mut cur = current_weights.clone();
    let mut tgt = target_weights.clone();
    let cur_sum: f64 = cur.values().copied().sum();
    let tgt_sum: f64 = tgt.values().copied().sum();
    if !cur.contains_key("CASH") && (1.0 - cur_sum).abs() > 1e-9 {
        cur.insert("CASH".to_string(), 1.0 - cur_sum);
    }
    if !tgt.contains_key("CASH") && (1.0 - tgt_sum).abs() > 1e-9 {
        tgt.insert("CASH".to_string(), 1.0 - tgt_sum);
    }

    let cur_final_sum: f64 = cur.values().copied().sum();
    let tgt_final_sum: f64 = tgt.values().copied().sum();
    if (cur_final_sum - 1.0).abs() > 1e-3 || (tgt_final_sum - 1.0).abs() > 1e-3 {
        return Err(format!(
            "weights including CASH must sum to 1.0 (got current={cur_final_sum:.4}, target={tgt_final_sum:.4})"
        ));
    }

    let mut symbols: Vec<String> = cur.keys().cloned().collect();
    for sym in tgt.keys() {
        if !cur.contains_key(sym) {
            symbols.push(sym.clone());
        }
    }
    // Keep CASH at bottom for readability
    symbols.sort_by(|a, b| match (a == "CASH", b == "CASH") {
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        _ => a.cmp(b),
    });

    let mut rows = Vec::with_capacity(symbols.len());
    let mut abs_delta_sum = 0.0_f64;
    let mut net_delta_sum = 0.0_f64;
    let mut total_cost_usd = 0.0_f64;

    for sym in symbols {
        let w_c = cur.get(&sym).copied().unwrap_or(0.0);
        let w_t = tgt.get(&sym).copied().unwrap_or(0.0);
        let drift_bps = (w_t - w_c) * 10_000.0;
        let v_c = w_c * total_equity_usd;
        let v_t = w_t * total_equity_usd;
        let delta = v_t - v_c;
        let is_cash = sym == "CASH";
        let action = if delta.abs() < 1e-2 {
            "HOLD"
        } else if delta > 0.0 {
            "INCREASE_ALLOCATION"
        } else {
            "REDUCE_ALLOCATION"
        };
        let cost = if is_cash {
            0.0
        } else {
            delta.abs() * (slippage_bps / 10_000.0)
        };
        abs_delta_sum += delta.abs();
        net_delta_sum += delta;
        total_cost_usd += cost;

        rows.push(RebalanceProposalRow {
            symbol: sym,
            current_weight: w_c,
            target_weight: w_t,
            drift_bps,
            current_value_usd: v_c,
            target_value_usd: v_t,
            delta_value_usd: delta,
            action: action.to_string(),
            estimated_cost_usd: cost,
        });
    }

    let one_way_turnover_pct = (0.5 * abs_delta_sum / total_equity_usd) * 100.0;
    let estimated_cost_bps = (total_cost_usd / total_equity_usd) * 10_000.0;
    let current_gross_weight: f64 = cur
        .iter()
        .filter(|(k, _)| k.as_str() != "CASH")
        .map(|(_, v)| v.abs())
        .sum();
    let target_gross_weight: f64 = tgt
        .iter()
        .filter(|(k, _)| k.as_str() != "CASH")
        .map(|(_, v)| v.abs())
        .sum();

    Ok(RebalanceProposalReport {
        value_only_proposal: true,
        executes_orders: false,
        provenance_note: REBALANCE_PROVENANCE_NOTE.to_string(),
        total_equity_usd,
        slippage_bps,
        current_gross_weight,
        target_gross_weight,
        one_way_turnover_pct,
        total_estimated_cost_usd: total_cost_usd,
        estimated_cost_bps,
        net_delta_check_usd: net_delta_sum,
        rows,
    })
}

// ============================================================================
// Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn euler_risk_contribution_identity_and_negative_beta_hedge() {
        // Construct a 3-asset portfolio:
        // - EQ: core risk driver (+0.85 weight)
        // - GOLD: moderate diversifier (+0.30 weight)
        // - HEDGE: synthetic negative-beta hedge (+0.25 weight, strongly inverse to EQ)
        let n = 120_usize;
        let mut eq_rets = Vec::with_capacity(n);
        let mut gold_rets = Vec::with_capacity(n);
        let mut hedge_rets = Vec::with_capacity(n);

        for t in 0..n {
            let x = t as f64;
            let eq = 0.015 * (x * 0.37).sin() + 0.008 * (x * 0.91).cos();
            let gold = 0.003 * eq + 0.009 * (x * 0.53 + 1.1).sin();
            // Strong negative beta to EQ plus tiny idiosyncratic noise
            let hedge = -0.85 * eq + 0.0015 * (x * 1.13).cos();
            eq_rets.push(eq);
            gold_rets.push(gold);
            hedge_rets.push(hedge);
        }

        let assets = vec![
            AssetReturnSeries {
                symbol: "MNQ".to_string(),
                weight: 0.85,
                returns: eq_rets,
            },
            AssetReturnSeries {
                symbol: "XAUUSD".to_string(),
                weight: 0.30,
                returns: gold_rets,
            },
            AssetReturnSeries {
                symbol: "SQQQ_HEDGE".to_string(),
                weight: 0.25,
                returns: hedge_rets,
            },
        ];

        let report = compute_portfolio_risk_xray(&assets, 0.95, 252.0);
        assert_eq!(report.contribution_status, RiskContributionStatus::Ok);
        assert_eq!(report.provenance_note, PROVENANCE_NOTE);
        assert_eq!(report.sample_observations, n);

        let total_vol = report
            .annualized_volatility
            .expect("annualized volatility should be Some");
        assert!(total_vol > 0.0);

        let sum_rc: f64 = report
            .risk_contributions
            .iter()
            .map(|c| c.risk_contribution.expect("risk contribution Some"))
            .sum();
        let sum_pct: f64 = report
            .risk_contributions
            .iter()
            .map(|c| c.contribution_pct.expect("contribution pct Some"))
            .sum();

        // Euler identity holds to < 1e-9 (in practice ~1e-15).
        assert!(
            (sum_rc - total_vol).abs() < 1e-9,
            "Euler identity violated: sum_rc={sum_rc}, total_vol={total_vol}"
        );
        assert!(
            (sum_pct - 100.0).abs() < 1e-9,
            "Contribution percentages must sum to 100%: got {sum_pct}"
        );

        // Verify negative-beta hedge has negative contribution_pct and is_hedge == true.
        let hedge = report
            .risk_contributions
            .iter()
            .find(|c| c.symbol == "SQQQ_HEDGE")
            .expect("hedge contribution present");
        let hedge_pct = hedge.contribution_pct.expect("hedge pct");
        assert!(
            hedge_pct < 0.0,
            "negative-beta hedge must have negative contribution_pct, got {hedge_pct}"
        );
        assert!(hedge.is_hedge);

        // Core driver compensates for negative hedge, exceeding 100% risk share!
        let mnq = report
            .risk_contributions
            .iter()
            .find(|c| c.symbol == "MNQ")
            .expect("MNQ contribution present");
        assert!(
            mnq.contribution_pct.expect("mnq pct") > 100.0,
            "concentrated driver should exceed 100% when offset by negative-beta hedge"
        );
        assert!(!mnq.is_hedge);

        // Tail risk ordering invariant: CVaR >= VaR.
        let var95 = report.historical_var.expect("historical VaR");
        let cvar95 = report.historical_cvar.expect("historical CVaR");
        assert!(cvar95 >= var95);
        assert!(report.parametric_var.is_some());
        assert!(report.ulcer_index.is_some());
        assert!(report.pain_index.is_some());
        assert!(report.max_drawdown.is_some());
    }

    #[test]
    fn zero_weight_asset_excluded_before_alignment() {
        let base_a = vec![0.01, -0.02, 0.015, -0.005, 0.02, -0.01, 0.008, -0.012];
        let base_b = vec![-0.005, 0.012, -0.008, 0.01, -0.004, 0.009, -0.003, 0.006];

        let without_zero = vec![
            AssetReturnSeries {
                symbol: "ES".to_string(),
                weight: 0.6,
                returns: base_a.clone(),
            },
            AssetReturnSeries {
                symbol: "GC".to_string(),
                weight: 0.4,
                returns: base_b.clone(),
            },
        ];

        // Zero-weight asset has only 2 bars and a NaN: must NOT shrink or taint the aligned sample!
        let with_zero = vec![
            AssetReturnSeries {
                symbol: "ES".to_string(),
                weight: 0.6,
                returns: base_a,
            },
            AssetReturnSeries {
                symbol: "GC".to_string(),
                weight: 0.4,
                returns: base_b,
            },
            AssetReturnSeries {
                symbol: "FLAT_DEAD".to_string(),
                weight: 0.0,
                returns: vec![f64::NAN, 0.50],
            },
        ];

        let r1 = compute_portfolio_risk_xray(&without_zero, 0.95, 252.0);
        let r2 = compute_portfolio_risk_xray(&with_zero, 0.95, 252.0);

        assert_eq!(r1.sample_observations, 8);
        assert_eq!(r2.sample_observations, 8);
        assert_eq!(r2.excluded_zero_weight_symbols, vec!["FLAT_DEAD"]);
        assert_eq!(r2.active_symbols, vec!["ES", "GC"]);
        assert_eq!(r1.annualized_volatility, r2.annualized_volatility);
        assert_eq!(r1.historical_var, r2.historical_var);
        assert_eq!(r1.historical_cvar, r2.historical_cvar);
        assert_eq!(r1.max_drawdown, r2.max_drawdown);
    }

    #[test]
    fn zero_volatility_and_insufficient_sample_return_none_gracefully() {
        // Constant returns => zero portfolio variance.
        let flat = vec![AssetReturnSeries {
            symbol: "TBILL".to_string(),
            weight: 1.0,
            returns: vec![0.001; 20],
        }];
        let flat_report = compute_portfolio_risk_xray(&flat, 0.95, 252.0);
        assert_eq!(
            flat_report.contribution_status,
            RiskContributionStatus::ZeroVariance
        );
        assert_eq!(flat_report.annualized_volatility, Some(0.0));
        assert!(flat_report.sharpe_ratio.is_none());
        assert_eq!(flat_report.risk_contributions.len(), 1);
        assert!(flat_report.risk_contributions[0].risk_contribution.is_none());
        assert!(flat_report.risk_contributions[0].contribution_pct.is_none());

        // Single observation => insufficient observations.
        let single = vec![AssetReturnSeries {
            symbol: "MNQ".to_string(),
            weight: 1.0,
            returns: vec![0.01],
        }];
        let single_report = compute_portfolio_risk_xray(&single, 0.95, 252.0);
        assert_eq!(
            single_report.contribution_status,
            RiskContributionStatus::InsufficientObservations
        );
        assert!(single_report.annualized_volatility.is_none());
        assert!(single_report.parametric_var.is_none());
        assert!(single_report.risk_contributions[0].risk_contribution.is_none());
    }

    #[test]
    fn max_drawdown_underwater_duration_excludes_earlier_recovered_drawdowns() {
        // Equity path:
        // idx 0: 100.0 (initial peak)
        // idx 1:  90.0 (-10% earlier drawdown)
        // idx 2:  85.0 (-15% earlier trough)
        // idx 3: 100.0 (FULL RECOVERY — revisits peak 100.0, closing earlier drawdown!)
        // idx 4:  95.0 (new drawdown starts after idx 3)
        // idx 5:  70.0 (-30% worst trough)
        // idx 6:  80.0 (still underwater)
        let equity = vec![100.0, 90.0, 85.0, 100.0, 95.0, 70.0, 80.0];
        let dd = analyze_max_drawdown(&equity).expect("valid drawdown analysis");

        assert!((dd.max_drawdown - 0.30).abs() < 1e-12);
        assert!((dd.max_drawdown_pct - 30.0).abs() < 1e-10);
        assert_eq!(dd.peak_index, 3, "must use latest peak revisit before worst trough");
        assert_eq!(dd.trough_index, 5);
        assert_eq!(
            dd.underwater_duration, 2,
            "underwater duration must exclude earlier recovered drawdown (5 - 3 == 2, not 5 - 0 == 5)"
        );
        assert!(!dd.recovered);
        assert_eq!(dd.recovery_index, None);
        assert_eq!(dd.total_drawdown_duration, 3); // 6 - 3

        // Also test via return compounding with exact floating-point recovery noise:
        // start=1.0 -> -10% (0.9) -> +1/9 (1.0) -> -20% (0.8) -> +25% (1.0)
        let returns = vec![-0.10, 1.0 / 9.0, -0.20, 0.25];
        let xray = compute_portfolio_risk_xray(
            &[AssetReturnSeries {
                symbol: "SPY".to_string(),
                weight: 1.0,
                returns,
            }],
            0.95,
            252.0,
        );
        let mdd = xray.max_drawdown.expect("xray max drawdown");
        // Equity curve has prepended 1.0: [1.0, 0.9, 1.0, 0.8, 1.0]
        assert!((mdd.max_drawdown - 0.20).abs() < 1e-12);
        assert_eq!(mdd.peak_index, 2);
        assert_eq!(mdd.trough_index, 3);
        assert_eq!(mdd.underwater_duration, 1);
        assert!(mdd.recovered);
        assert_eq!(mdd.recovery_index, Some(4));
        assert_eq!(mdd.trough_to_recovery_duration, Some(1));
    }

    #[test]
    fn chi2_survival_and_norm_ppf_accuracy() {
        // Known exact quantiles:
        // chi2(1) 95% quantile = 3.841458820694124 -> sf = 0.05
        assert!((chi2_sf_df1(3.841_458_820_694_124) - 0.05).abs() < 1e-12);
        // chi2(1) 99% quantile = 6.6348966010212145 -> sf = 0.01
        assert!((chi2_sf_df1(6.634_896_601_021_214_5) - 0.01).abs() < 1e-12);
        // chi2(1) deep tail x = 20.0 (z = sqrt(10) > 2.5, exercises continued fraction branch)
        assert!((chi2_sf_df1(20.0) - 7.744_216_431_044_07e-6).abs() < 1e-15);

        // chi2(2) 95% quantile = 5.991464547107979 -> sf = 0.05
        assert!((chi2_sf_df2(5.991_464_547_107_979) - 0.05).abs() < 1e-12);

        // Standard normal quantiles
        let z95 = norm_ppf(0.05).expect("norm_ppf(0.05)");
        let z99 = norm_ppf(0.01).expect("norm_ppf(0.01)");
        assert!((z95 - (-1.644_853_626_951_472_9)).abs() < 1e-12);
        assert!((z99 - (-2.326_347_874_040_840_8)).abs() < 1e-12);
    }

    #[test]
    fn var_backtest_kupiec_christoffersen_gap_breaking_and_basel_zones() {
        // 1. Gap-breaking test for Christoffersen independence:
        // Sequence: [BREACH, None, BREACH, CALM, CALM, BREACH, BREACH, CALM]
        // Indices:     0      1      2      3     4      5       6      7
        // Valid adjacent transitions ONLY:
        //   (2->3): 1->0 => n10 = 1
        //   (3->4): 0->0 => n00 = 1
        //   (4->5): 0->1 => n01 = 1
        //   (5->6): 1->1 => n11 = 1
        //   (6->7): 1->0 => n10 = 2
        // Crucially, (0->2) across index 1 (None) MUST NOT increment n11!
        let returns = vec![
            Some(-0.05),      // 0: breach
            None,             // 1: missing gap
            Some(-0.04),      // 2: breach (NOT adjacent to 0!)
            Some(0.01),       // 3: calm
            Some(0.01),       // 4: calm
            Some(-0.06),      // 5: breach
            Some(-0.07),      // 6: breach (adjacent to 5 -> n11)
            Some(0.02),       // 7: calm
            Some(f64::NAN),   // 8: non-finite gap
            Some(-0.08),      // 9: breach (NOT adjacent to 7)
        ];
        let vars = vec![Some(0.02); returns.len()];
        let gap_report = run_var_backtest(&returns, &vars, 0.95);

        assert_eq!(gap_report.observations, 8);
        assert_eq!(gap_report.dropped_observations, 2);
        assert_eq!(gap_report.violations, 5);
        assert_eq!(gap_report.breach_indices, vec![0, 2, 5, 6, 9]);

        let ind = gap_report.independence.expect("independence result");
        assert_eq!((ind.n00, ind.n01, ind.n10, ind.n11), (1, 1, 2, 1));
        assert!(ind.identified);

        // Conditional coverage LR_cc == LR_pof + LR_ind exactly.
        let kup = gap_report.kupiec.expect("kupiec result");
        let cc = gap_report
            .conditional_coverage
            .expect("conditional coverage result");
        assert!((cc.lr_cc - (kup.lr_pof + ind.lr_ind)).abs() < 1e-12);

        // 2. Basel Traffic Light exact 250-day 99% thresholds:
        //    4 violations => GREEN (multiplier 3.00)
        //    5 violations => YELLOW (multiplier 3.40)
        //    9 violations => YELLOW (multiplier 3.85)
        //   10 violations => RED (multiplier 4.00)
        let make_250_series = |breaches: usize| {
            let mut r = vec![Some(0.005); 250];
            let v = vec![Some(0.02); 250];
            // Space breaches out so they are non-clustered
            for k in 0..breaches {
                r[k * 20] = Some(-0.05);
            }
            run_var_backtest(&r, &v, 0.99)
        };

        let r4 = make_250_series(4);
        let tl4 = r4.traffic_light.expect("tl4");
        assert_eq!(tl4.zone, BaselZone::Green);
        assert_eq!(tl4.scaling_factor, Some(3.00));
        assert!(r4.kupiec.expect("kup4").pass_5pct);

        let r5 = make_250_series(5);
        let tl5 = r5.traffic_light.expect("tl5");
        assert_eq!(tl5.zone, BaselZone::Yellow);
        assert_eq!(tl5.scaling_factor, Some(3.40));

        let r9 = make_250_series(9);
        let tl9 = r9.traffic_light.expect("tl9");
        assert_eq!(tl9.zone, BaselZone::Yellow);
        assert_eq!(tl9.scaling_factor, Some(3.85));

        let r10 = make_250_series(10);
        let tl10 = r10.traffic_light.expect("tl10");
        assert_eq!(tl10.zone, BaselZone::Red);
        assert_eq!(tl10.scaling_factor, Some(4.00));
        assert!(!r10.kupiec.expect("kup10").pass_5pct);

        // 3. Clustered breaches fail Christoffersen independence even when Kupiec passes!
        let mut r_cluster = vec![Some(0.005); 250];
        let v_cluster = vec![Some(0.02); 250];
        // 3 consecutive breaches out of 250 at 99% (expected 2.5 -> Kupiec passes easily!)
        r_cluster[50] = Some(-0.05);
        r_cluster[51] = Some(-0.05);
        r_cluster[52] = Some(-0.05);
        let cluster_report = run_var_backtest(&r_cluster, &v_cluster, 0.99);
        assert!(cluster_report.kupiec.expect("kup cluster").pass_5pct);
        assert!(
            !cluster_report
                .independence
                .expect("ind cluster")
                .pass_5pct,
            "consecutive breach cluster must fail Christoffersen independence"
        );
    }

    #[test]
    fn correlation_regime_matrix_symmetry_bounds_hedges_and_shifts() {
        // 100 bars total; recent_window = 40.
        // First 60 bars: A and B are weakly correlated; C is a strong negative hedge to A.
        // Last 40 bars: A and B converge strongly positive (regime shift!), C stays negative hedge.
        let n = 100_usize;
        let mut a = Vec::with_capacity(n);
        let mut b = Vec::with_capacity(n);
        let mut c = Vec::with_capacity(n);

        for t in 0..n {
            let x = t as f64;
            let base_a = 0.02 * (x * 0.41).sin() + 0.01 * (x * 0.77).cos();
            let indep = 0.02 * (x * 1.19 + 0.7).sin();
            a.push(base_a);
            if t < 60 {
                // Early regime: weakly correlated
                b.push(0.10 * base_a + 0.95 * indep);
            } else {
                // Recent regime: sharp positive convergence
                b.push(0.95 * base_a + 0.05 * indep);
            }
            // Persistent natural hedge (negative correlation to A)
            c.push(-0.90 * base_a + 0.002 * (x * 0.63).cos());
        }

        let report = compute_correlation_regime_matrix(
            &[
                ("MNQ".to_string(), a),
                ("MES".to_string(), b),
                ("TLT_HEDGE".to_string(), c),
            ],
            40,
        );

        assert_eq!(report.symbols, vec!["MNQ", "MES", "TLT_HEDGE"]);

        // Verify symmetry, diagonal == 1.0, and bounds [-1.0, 1.0] for both matrices.
        for mat in [&report.baseline_matrix, &report.recent_matrix] {
            assert_eq!(mat.len(), 3);
            for i in 0..3 {
                assert_eq!(mat[i].len(), 3);
                assert_eq!(mat[i][i], Some(1.0), "diagonal must equal 1.0");
                for j in 0..3 {
                    assert_eq!(mat[i][j], mat[j][i], "matrix must be strictly symmetric");
                    if let Some(r) = mat[i][j] {
                        assert!(
                            (-1.0..=1.0).contains(&r),
                            "correlation out of bounds [-1, 1]: {r}"
                        );
                    }
                }
            }
        }

        // Negative hedge pair (MNQ, TLT_HEDGE) must be detected in top_negative_pairs.
        let top_neg = report
            .top_negative_pairs
            .first()
            .expect("must detect natural negative hedge pair");
        assert!(top_neg.recent_corr.expect("recent hedge corr") < -0.90);

        // Biggest regime shift must involve MES (which shifted from weak to ~0.99 convergence).
        let top_shift = report
            .biggest_regime_shifts
            .first()
            .expect("must detect regime shift");
        assert!(
            top_shift.delta.expect("delta").abs() > 0.20,
            "expected large correlation regime shift, got {:?}",
            top_shift.delta
        );

        // Recent stress index should exceed baseline stress index and flag CrisisConvergence.
        let base_stress = report.baseline_stress_index.expect("baseline stress");
        let rec_stress = report.recent_stress_index.expect("recent stress");
        assert!(rec_stress > base_stress);
        assert_eq!(
            report.regime_label,
            CorrelationRegimeLabel::CrisisConvergence
        );
    }

    #[test]
    fn historical_var_exact_decimal_rank_avoids_binary_float_shift() {
        // 100 distinct returns: -0.100, -0.099, ..., -0.001.
        // At 95% confidence, (1 - 0.95) * 100 = 5 exactly -> 0-based index 4 -> -0.096 (VaR = 0.096).
        // Naive f64 `(1.0 - 0.95) * 100.0 = 5.000000000000004` would ceil to 6 (index 5 -> 0.095)!
        let returns: Vec<f64> = (0..100).map(|i| -0.100 + (i as f64) * 0.001).collect();
        let var95 = historical_var(&returns, 0.95).expect("var95");
        let cvar95 = historical_cvar(&returns, 0.95).expect("cvar95");
        assert!((var95 - 0.096).abs() < 1e-12, "expected 0.096, got {var95}");
        // Tail averages indices 0..=4: (-0.100, -0.099, -0.098, -0.097, -0.096) => mean -0.098 -> CVaR 0.098.
        assert!(
            (cvar95 - 0.098).abs() < 1e-12,
            "expected 0.098, got {cvar95}"
        );
        assert!(cvar95 >= var95);
    }

    #[test]
    fn basel_traffic_light_scales_cleanly_for_non_250_day_windows() {
        // 125-day window at 99% confidence:
        // 2 violations => scaled_250d = 4.0, binom_cdf(2, 125, 0.01) ~= 0.870 < 0.95 => GREEN
        // 3 violations => scaled_250d = 6.0, binom_cdf(3, 125, 0.01) ~= 0.963 => YELLOW
        // 7 violations => scaled_250d = 14.0, binom_cdf(7, 125, 0.01) ~= 0.99996 => RED
        let run_125 = |breaches: usize| {
            let mut r = vec![Some(0.01); 125];
            let v = vec![Some(0.02); 125];
            for k in 0..breaches {
                r[k * 10] = Some(-0.05);
            }
            run_var_backtest(&r, &v, 0.99)
        };

        let tl2 = run_125(2).traffic_light.expect("tl2");
        assert_eq!(tl2.zone, BaselZone::Green);
        assert_eq!(tl2.scaling_factor, None);
        assert!((tl2.scaled_250d_violations - 4.0).abs() < 1e-12);

        let tl3 = run_125(3).traffic_light.expect("tl3");
        assert_eq!(tl3.zone, BaselZone::Yellow);
        assert_eq!(tl3.scaling_factor, None);

        let tl7 = run_125(7).traffic_light.expect("tl7");
        assert_eq!(tl7.zone, BaselZone::Red);
        assert_eq!(tl7.scaling_factor, None);
    }

    #[test]
    fn correlation_matrix_handles_flat_asset_without_hiding_valid_pairs() {
        let report = compute_correlation_regime_matrix(
            &[
                ("A".to_string(), vec![0.01, -0.02, 0.03, -0.01, 0.02]),
                ("B".to_string(), vec![0.02, -0.04, 0.06, -0.02, 0.04]),
                ("FLAT".to_string(), vec![0.001; 5]),
            ],
            5,
        );

        // A and B are perfectly correlated (+1.0), while FLAT pairs are None.
        assert!((report.baseline_matrix[0][1].expect("A-B corr") - 1.0).abs() < 1e-12);
        assert_eq!(report.baseline_matrix[0][2], None);
        assert_eq!(report.baseline_matrix[1][2], None);
        assert_eq!(report.baseline_matrix[2][2], Some(1.0));
        // Regime stress index still computed from valid pair (A, B).
        assert!((report.baseline_stress_index.expect("stress") - 1.0).abs() < 1e-12);
    }

    #[test]
    fn all_reports_serialize_and_deserialize_strict_json_without_nan() {
        let xray = compute_portfolio_risk_xray(
            &[
                AssetReturnSeries {
                    symbol: "MNQ".to_string(),
                    weight: 0.7,
                    returns: vec![0.01, -0.02, 0.015, -0.005, 0.02, -0.01],
                },
                AssetReturnSeries {
                    symbol: "XAUUSD".to_string(),
                    weight: 0.3,
                    returns: vec![-0.005, 0.01, -0.004, 0.008, -0.003, 0.006],
                },
            ],
            0.95,
            252.0,
        );
        let xray_json = serde_json::to_string(&xray).expect("serialize xray");
        assert!(!xray_json.contains("NaN"));
        assert!(xray_json.contains(PROVENANCE_NOTE));
        let xray_decoded: PortfolioRiskXray =
            serde_json::from_str(&xray_json).expect("deserialize xray");
        assert_eq!(xray_decoded.active_symbols, xray.active_symbols);

        let bt = run_var_backtest(
            &[Some(0.01), Some(-0.04), Some(0.02), Some(0.01)],
            &[Some(0.02), Some(0.02), Some(0.02), Some(0.02)],
            0.95,
        );
        let bt_json = serde_json::to_string(&bt).expect("serialize backtest");
        assert!(!bt_json.contains("NaN"));
        assert!(bt_json.contains("\"GREEN\"") || bt_json.contains("\"YELLOW\"") || bt_json.contains("\"RED\""));
        let bt_decoded: VarBacktestReport =
            serde_json::from_str(&bt_json).expect("deserialize backtest");
        assert_eq!(bt_decoded.observations, bt.observations);

        let corr = compute_correlation_regime_matrix(
            &[
                ("A".to_string(), vec![0.01, -0.02, 0.03, -0.01, 0.02]),
                ("B".to_string(), vec![0.02, 0.01, -0.01, 0.03, -0.02]),
            ],
            5,
        );
        let corr_json = serde_json::to_string(&corr).expect("serialize corr");
        assert!(!corr_json.contains("NaN"));
        let corr_decoded: CorrelationRegimeReport =
            serde_json::from_str(&corr_json).expect("deserialize corr");
        assert_eq!(corr_decoded.symbols, corr.symbols);
        assert_eq!(corr_decoded.regime_label, corr.regime_label);
    }

    #[test]
    fn brinson_fachler_exact_identity_and_zero_weight_inference() {
        let mut pw = BTreeMap::new();
        pw.insert("METALS".to_string(), 0.45);
        pw.insert("INDICES".to_string(), 0.40);
        pw.insert("FX".to_string(), 0.15);

        let mut bw = BTreeMap::new();
        bw.insert("METALS".to_string(), 0.30);
        bw.insert("INDICES".to_string(), 0.45);
        bw.insert("FX".to_string(), 0.25);
        bw.insert("ZERO_ONLY".to_string(), 0.0);

        let mut pr = BTreeMap::new();
        pr.insert("METALS".to_string(), 0.06);
        pr.insert("INDICES".to_string(), 0.03);
        pr.insert("FX".to_string(), -0.01);

        let mut br = BTreeMap::new();
        br.insert("METALS".to_string(), 0.04);
        br.insert("INDICES".to_string(), 0.035);
        br.insert("FX".to_string(), -0.02);
        br.insert("ZERO_ONLY".to_string(), 0.01);

        let res = brinson_fachler("Q1", &pw, &bw, &pr, &br, 1e-6).expect("valid brinson");
        assert!(res.identity_residual < 1e-12);
        assert!(
            ((res.allocation + res.selection + res.interaction) - res.active_return).abs() < 1e-12
        );
        // Zero-weight sector inferred cleanly without error or NaN
        let zero_row = res.sectors.iter().find(|s| s.sector == "ZERO_ONLY").expect("zero row");
        assert_eq!(zero_row.portfolio_return, 0.01);
        assert_eq!(zero_row.total_effect, 0.0);

        // Reject NaN and unbalanced weights explicitly
        let mut bad_pr = pr.clone();
        bad_pr.insert("METALS".to_string(), f64::NAN);
        assert!(brinson_fachler("BAD", &pw, &bw, &bad_pr, &br, 1e-6).is_err());

        let mut bad_pw = pw.clone();
        bad_pw.insert("METALS".to_string(), 0.80);
        assert!(brinson_fachler("UNBALANCED", &bad_pw, &bw, &pr, &br, 1e-6).is_err());
    }

    #[test]
    fn carino_multi_period_linking_is_residual_free_and_handles_coincidence() {
        // Exact coincidence limit
        let f_eq = carino_factor(0.05, 0.05).expect("coincidence");
        assert!((f_eq - (1.0 / 1.05)).abs() < 1e-12);
        // Near-coincidence stability
        let f_near = carino_factor(0.05 + 1e-12, 0.05).expect("near coincidence");
        assert!((f_near - (1.0 / 1.05)).abs() < 1e-9);
        // Wealth <= 0 rejected
        assert!(carino_factor(-1.0, 0.02).is_err());
        assert!(carino_factor(0.02, -1.05).is_err());

        let make_period = |label: &str, rp_m: f64, rp_i: f64, rb_m: f64, rb_i: f64| {
            let mut pw = BTreeMap::new();
            pw.insert("METALS".to_string(), 0.60);
            pw.insert("INDICES".to_string(), 0.40);
            let mut bw = BTreeMap::new();
            bw.insert("METALS".to_string(), 0.50);
            bw.insert("INDICES".to_string(), 0.50);
            let mut pr = BTreeMap::new();
            pr.insert("METALS".to_string(), rp_m);
            pr.insert("INDICES".to_string(), rp_i);
            let mut br = BTreeMap::new();
            br.insert("METALS".to_string(), rb_m);
            br.insert("INDICES".to_string(), rb_i);
            brinson_fachler(label, &pw, &bw, &pr, &br, 1e-6).expect("period")
        };

        let periods = vec![
            make_period("P1", 0.04, 0.02, 0.03, 0.025),
            make_period("P2", -0.02, 0.03, -0.015, 0.02),
            make_period("P3", 0.03, 0.03, 0.03, 0.03),
            make_period("P4", 0.05, -0.01, 0.02, -0.005),
        ];
        let linked = carino_link(&periods).expect("carino link");
        assert_eq!(linked.periods_linked, 4);
        assert!(linked.identity_residual < 1e-12);
        assert!(
            ((linked.allocation + linked.selection + linked.interaction) - linked.active_return)
                .abs()
                < 1e-12
        );
    }

    #[test]
    fn value_only_rebalance_conserves_dollars_and_never_executes_orders() {
        let mut cur = BTreeMap::new();
        cur.insert("XAUUSD".to_string(), 0.30);
        cur.insert("US30".to_string(), 0.25);
        cur.insert("MNQ".to_string(), 0.25);
        cur.insert("USDJPY".to_string(), -0.15);

        let mut tgt = BTreeMap::new();
        tgt.insert("XAUUSD".to_string(), 0.40);
        tgt.insert("US30".to_string(), 0.20);
        tgt.insert("MNQ".to_string(), 0.20);
        tgt.insert("USDJPY".to_string(), -0.10);

        let rep = propose_portfolio_rebalance(100_000.0, &cur, &tgt, 5.0).expect("rebalance");
        assert!(rep.value_only_proposal);
        assert!(!rep.executes_orders);
        assert_eq!(rep.provenance_note, REBALANCE_PROVENANCE_NOTE);
        assert!(rep.net_delta_check_usd.abs() < 1e-6);
        assert!(rep.one_way_turnover_pct > 0.0);
        assert!(rep.total_estimated_cost_usd > 0.0);

        // Invalid inputs rejected fail-closed
        assert!(propose_portfolio_rebalance(0.0, &cur, &tgt, 5.0).is_err());
        assert!(propose_portfolio_rebalance(100_000.0, &cur, &tgt, -1.0).is_err());
        let mut bad_tgt = tgt.clone();
        bad_tgt.insert("CASH".to_string(), 0.90);
        assert!(propose_portfolio_rebalance(100_000.0, &cur, &bad_tgt, 5.0).is_err());
    }
}
