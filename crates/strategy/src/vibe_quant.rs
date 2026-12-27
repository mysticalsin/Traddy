//! Quantitative Analytics Suite adapted from MIT-licensed HKUDS/Vibe-Trading patterns.
//!
//! Provides deterministic, zero-lookahead, strictly finite-validated analytics:
//! 1. **Options Payoff & Volatility Surface Lab** — Black-Scholes-Merton pricing & Greeks,
//!    identifiability-gated implied volatility inversion (Brenner-Subrahmanyam + Newton-Raphson +
//!    bisection fallback), multi-leg payoff & Spot×IV heat-grid analysis with 5 built-in presets,
//!    and European call no-arbitrage IV surface diagnostics.
//! 2. **Alpha Factor Zoo & Cost Replay + Shared-Date Comparison + Decay Scanner** — 16 strictly
//!    causal OHLCV factors across `Alpha101`, `Qlib158`, `GTJA191`, and `Academic` families,
//!    multi-horizon Pearson/Spearman IC & ICIR benchmarking, causal lagged long-short cost replay
//!    (spread, linear impact, ADV participation cap, short borrow), shared-date strategy comparison,
//!    and edge half-life decay scanning.
//! 3. **Shadow Account Replay** — Actual trade log vs. deterministic ICC rule-gated shadow replay
//!    quantifying behavioral alpha ($ and R), saved fees, drawdown improvement, and top behavioral leaks.

use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::PI;
use traddy_domain::Candle;

/// Canonical OHLCV bar alias matching `traddy_domain::Candle`.
pub type Bar = Candle;

// ============================================================================
// Constants (matching HKUDS/Vibe-Trading quantlib conventions)
// ============================================================================

/// Widest annualized volatility considered by the IV solver (1000%).
pub const MAX_SIGMA: f64 = 10.0;
/// Narrowest annualized volatility considered by the IV solver (bisection lower bracket).
pub const MIN_SIGMA: f64 = 1e-6;
/// Below this vega (per 1.0 vol), Newton's step is unreliable and hands over to bisection.
pub const MIN_VEGA: f64 = 1e-10;
/// Upper clamp for the Brenner-Subrahmanyam ATM seed.
pub const MAX_SEED_SIGMA: f64 = 5.0;
/// Lower clamp for the Brenner-Subrahmanyam ATM seed.
pub const MIN_SEED_SIGMA: f64 = 1e-3;
/// One volatility point (1% vol): a solved IV is only reported when moving sigma by this
/// amount shifts the option price by at least the solve tolerance.
pub const SIGMA_RESOLUTION: f64 = 0.01;

const IV_SOLVE_TOL: f64 = 1e-6;
const IV_MAX_NEWTON_ITER: usize = 200;
const IV_MAX_BISECTION_ITER: usize = 128;
const SURFACE_PRICE_RTOL: f64 = 1e-9;
const SURFACE_FINDING_LIMIT: usize = 20;
const SURFACE_OBSERVATION_LIMIT: usize = 400;
const BREAKEVEN_TOL: f64 = 1e-9;

// ============================================================================
// Standard Normal PDF & CDF
// ============================================================================

/// Standard normal probability density function `phi(x)`.
pub fn norm_pdf(x: f64) -> f64 {
    if !x.is_finite() {
        return 0.0;
    }
    let val = (-0.5 * x * x).exp() / (2.0 * PI).sqrt();
    if val.is_finite() { val } else { 0.0 }
}

/// Standard normal cumulative distribution function `Phi(x)`.
///
/// Uses Abramowitz-Stegun 26.2.17 rational approximation (max absolute error `< 7.5e-8`)
/// with direct tail evaluation for `x < 0` to prevent catastrophic cancellation and guarantee
/// exact symmetry `norm_cdf(x) + norm_cdf(-x) == 1.0`.
pub fn norm_cdf(x: f64) -> f64 {
    if !x.is_finite() {
        return if x.is_sign_positive() { 1.0 } else { 0.0 };
    }
    let ax = x.abs();
    if ax > 38.0 {
        return if x >= 0.0 { 1.0 } else { 0.0 };
    }
    const P: f64 = 0.231_641_9;
    const B1: f64 = 0.319_381_530;
    const B2: f64 = -0.356_563_782;
    const B3: f64 = 1.781_477_937;
    const B4: f64 = -1.821_255_978;
    const B5: f64 = 1.330_274_429;

    let t = 1.0 / (1.0 + P * ax);
    let poly = t * (B1 + t * (B2 + t * (B3 + t * (B4 + t * B5))));
    let tail = (norm_pdf(ax) * poly).clamp(0.0, 0.5);
    if x >= 0.0 { 1.0 - tail } else { tail }
}

#[inline]
fn sanitize_finite(v: f64, fallback: f64) -> f64 {
    if v.is_finite() { v } else { fallback }
}

#[inline]
fn round6(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    let r = (v * 1_000_000.0).round() / 1_000_000.0;
    if r == 0.0 { 0.0 } else { r }
}

// ============================================================================
// Section 1: Options Payoff & Volatility Surface Lab
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OptionKind {
    #[serde(alias = "call", alias = "Call", alias = "C", alias = "c")]
    Call,
    #[serde(alias = "put", alias = "Put", alias = "P", alias = "p")]
    Put,
    #[serde(alias = "underlying", alias = "Underlying", alias = "stock", alias = "spot")]
    Underlying,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptionLeg {
    pub kind: OptionKind,
    pub strike: f64,
    pub expiry_years: f64,
    pub iv: f64,
    pub quantity: f64,
    #[serde(default)]
    pub entry_price: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptionsStrategySpec {
    pub name: String,
    pub spot: f64,
    pub risk_free_rate: f64,
    pub dividend_yield: f64,
    pub legs: Vec<OptionLeg>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct OptionGreeks {
    pub price: f64,
    pub delta: f64,
    pub gamma: f64,
    pub vega: f64,
    pub theta: f64,
    pub rho: f64,
}

#[inline]
fn immediate_intrinsic(spot: f64, strike: f64, is_call: bool) -> f64 {
    if is_call {
        (spot - strike).max(0.0)
    } else {
        (strike - spot).max(0.0)
    }
}

#[inline]
fn no_arbitrage_bounds(spot: f64, strike: f64, t: f64, r: f64, q: f64, is_call: bool) -> (f64, f64) {
    let spot_pv = spot * (-q * t).exp();
    let strike_pv = strike * (-r * t).exp();
    if is_call {
        ((spot_pv - strike_pv).max(0.0), spot_pv)
    } else {
        ((strike_pv - spot_pv).max(0.0), strike_pv)
    }
}

/// Prices a European option under Black-Scholes-Merton.
///
/// Conventions (matching HKUDS/Vibe-Trading `quantlib/options.py`):
/// - `t` is in years; `r` and `q` are continuously compounded annual rates.
/// - Degenerate expiry (`t <= 0.0`) or non-positive spot/strike returns immediate intrinsic value.
/// - Non-positive volatility (`sigma <= 0.0`) with `t > 0.0` returns discounted forward intrinsic.
pub fn bs_price(spot: f64, strike: f64, t: f64, r: f64, q: f64, sigma: f64, is_call: bool) -> f64 {
    if !(spot.is_finite()
        && strike.is_finite()
        && t.is_finite()
        && r.is_finite()
        && q.is_finite()
        && sigma.is_finite())
    {
        return 0.0;
    }
    if t <= 0.0 || spot <= 0.0 || strike <= 0.0 {
        return immediate_intrinsic(spot, strike, is_call);
    }
    let spot_pv = spot * (-q * t).exp();
    let strike_pv = strike * (-r * t).exp();
    if !(spot_pv.is_finite() && strike_pv.is_finite()) {
        return 0.0;
    }
    if sigma <= 0.0 {
        return if is_call {
            (spot_pv - strike_pv).max(0.0)
        } else {
            (strike_pv - spot_pv).max(0.0)
        };
    }

    let sqrt_t = t.sqrt();
    let vol_sqrt_t = sigma * sqrt_t;
    let d1 = ((spot / strike).ln() + (r - q + 0.5 * sigma * sigma) * t) / vol_sqrt_t;
    let d2 = d1 - vol_sqrt_t;

    let price = if is_call {
        spot_pv * norm_cdf(d1) - strike_pv * norm_cdf(d2)
    } else {
        strike_pv * norm_cdf(-d2) - spot_pv * norm_cdf(-d1)
    };
    if price.is_finite() { price.max(0.0) } else { 0.0 }
}

/// Computes Black-Scholes-Merton price and all five Greeks.
///
/// Conventions (matching HKUDS/Vibe-Trading `quantlib/options.py`):
/// - `delta` and `gamma` are per 1.0 unit of spot.
/// - `theta` is per calendar day (`/ 365.0`).
/// - `vega` and `rho` are per 1 percentage point (`/ 100.0`).
/// - Degenerate `t <= 0.0` returns immediate-intrinsic delta (with ATM midpoint `±0.5`).
/// - Degenerate `sigma <= 0.0` with `t > 0.0` returns discounted-forward-intrinsic sensitivities.
pub fn bs_greeks(
    spot: f64,
    strike: f64,
    t: f64,
    r: f64,
    q: f64,
    sigma: f64,
    is_call: bool,
) -> OptionGreeks {
    if !(spot.is_finite()
        && strike.is_finite()
        && t.is_finite()
        && r.is_finite()
        && q.is_finite()
        && sigma.is_finite())
    {
        return OptionGreeks::default();
    }

    if t <= 0.0 || spot <= 0.0 || strike <= 0.0 {
        let delta = if (spot - strike).abs() <= f64::EPSILON * spot.abs().max(strike.abs()).max(1.0)
        {
            if is_call { 0.5 } else { -0.5 }
        } else if is_call {
            if spot > strike { 1.0 } else { 0.0 }
        } else if spot < strike {
            -1.0
        } else {
            0.0
        };
        return OptionGreeks {
            price: immediate_intrinsic(spot, strike, is_call),
            delta,
            gamma: 0.0,
            vega: 0.0,
            theta: 0.0,
            rho: 0.0,
        };
    }

    let disc_q = (-q * t).exp();
    let disc_r = (-r * t).exp();
    let spot_pv = spot * disc_q;
    let strike_pv = strike * disc_r;
    if !(disc_q.is_finite() && disc_r.is_finite() && spot_pv.is_finite() && strike_pv.is_finite()) {
        return OptionGreeks::default();
    }

    if sigma <= 0.0 {
        let forward_moneyness = spot_pv - strike_pv;
        let exercise_weight = if forward_moneyness == 0.0 {
            0.5
        } else if is_call {
            if forward_moneyness > 0.0 { 1.0 } else { 0.0 }
        } else if forward_moneyness < 0.0 {
            1.0
        } else {
            0.0
        };

        let rho_scale = strike * t * disc_r / 100.0;
        let carry = (q * spot_pv - r * strike_pv) / 365.0;
        let (price, delta, theta, rho) = if is_call {
            (
                forward_moneyness.max(0.0),
                exercise_weight * disc_q,
                exercise_weight * carry,
                exercise_weight * rho_scale,
            )
        } else {
            (
                (-forward_moneyness).max(0.0),
                -exercise_weight * disc_q,
                -exercise_weight * carry,
                -exercise_weight * rho_scale,
            )
        };
        return OptionGreeks {
            price: sanitize_finite(price, 0.0),
            delta: sanitize_finite(delta, 0.0),
            gamma: 0.0,
            vega: 0.0,
            theta: sanitize_finite(theta, 0.0),
            rho: sanitize_finite(rho, 0.0),
        };
    }

    let sqrt_t = t.sqrt();
    let vol_sqrt_t = sigma * sqrt_t;
    let d1 = ((spot / strike).ln() + (r - q + 0.5 * sigma * sigma) * t) / vol_sqrt_t;
    let d2 = d1 - vol_sqrt_t;
    let pdf_d1 = norm_pdf(d1);

    let carry_theta = -(spot * disc_q * pdf_d1 * sigma) / (2.0 * sqrt_t);
    let (price, delta, theta_annual, rho) = if is_call {
        let nd1 = norm_cdf(d1);
        let nd2 = norm_cdf(d2);
        let p = (spot_pv * nd1 - strike_pv * nd2).max(0.0);
        let d = disc_q * nd1;
        let th = carry_theta - r * strike_pv * nd2 + q * spot_pv * nd1;
        let rh = strike * t * disc_r * nd2 / 100.0;
        (p, d, th, rh)
    } else {
        let nd1 = norm_cdf(d1);
        let n_neg_d1 = norm_cdf(-d1);
        let n_neg_d2 = norm_cdf(-d2);
        let p = (strike_pv * n_neg_d2 - spot_pv * n_neg_d1).max(0.0);
        let d = disc_q * (nd1 - 1.0);
        let th = carry_theta + r * strike_pv * n_neg_d2 - q * spot_pv * n_neg_d1;
        let rh = -strike * t * disc_r * n_neg_d2 / 100.0;
        (p, d, th, rh)
    };

    let gamma = disc_q * pdf_d1 / (spot * vol_sqrt_t);
    let vega = spot * disc_q * pdf_d1 * sqrt_t / 100.0;

    OptionGreeks {
        price: sanitize_finite(price, 0.0),
        delta: sanitize_finite(delta, 0.0),
        gamma: sanitize_finite(gamma, 0.0),
        vega: sanitize_finite(vega, 0.0),
        theta: sanitize_finite(theta_annual / 365.0, 0.0),
        rho: sanitize_finite(rho, 0.0),
    }
}

/// Inverts Black-Scholes-Merton for implied volatility.
///
/// Uses a clamped Brenner-Subrahmanyam ATM seed, Newton-Raphson iteration, and bracketed
/// bisection fallback on `[MIN_SIGMA, MAX_SIGMA]`. Enforces no-arbitrage price bounds and
/// Vibe-Trading's `SIGMA_RESOLUTION = 0.01` identifiability check — returns `None` whenever
/// the quote lies outside no-arbitrage bounds or fails to pin down volatility.
pub fn implied_volatility(
    market_price: f64,
    spot: f64,
    strike: f64,
    t: f64,
    r: f64,
    q: f64,
    is_call: bool,
) -> Option<f64> {
    if !(market_price.is_finite()
        && spot.is_finite()
        && strike.is_finite()
        && t.is_finite()
        && r.is_finite()
        && q.is_finite())
    {
        return None;
    }
    if t <= 0.0 || spot <= 0.0 || strike <= 0.0 || market_price < 0.0 {
        return None;
    }

    let (lower, upper) = no_arbitrage_bounds(spot, strike, t, r, q, is_call);
    if !(lower.is_finite() && upper.is_finite()) {
        return None;
    }
    if market_price < lower - IV_SOLVE_TOL || market_price >= upper {
        return None;
    }

    let check_identified = |candidate: f64| -> Option<f64> {
        if !candidate.is_finite() || !(MIN_SIGMA..=MAX_SIGMA).contains(&candidate) {
            return None;
        }
        let vega_per_unit = bs_greeks(spot, strike, t, r, q, candidate, is_call).vega * 100.0;
        if vega_per_unit.is_finite() && vega_per_unit.abs() * SIGMA_RESOLUTION >= IV_SOLVE_TOL {
            Some(candidate)
        } else {
            None
        }
    };

    // Brenner-Subrahmanyam clamped ATM seed
    let raw_seed = (2.0 * PI / t).sqrt() * market_price / spot;
    let mut sigma = if raw_seed.is_finite() {
        raw_seed.clamp(MIN_SEED_SIGMA, MAX_SEED_SIGMA)
    } else {
        0.25
    };

    for _ in 0..IV_MAX_NEWTON_ITER {
        let diff = bs_price(spot, strike, t, r, q, sigma, is_call) - market_price;
        if !diff.is_finite() {
            break;
        }
        if diff.abs() < IV_SOLVE_TOL {
            return check_identified(sigma);
        }
        let vega_per_unit = bs_greeks(spot, strike, t, r, q, sigma, is_call).vega * 100.0;
        if !vega_per_unit.is_finite() || vega_per_unit.abs() < MIN_VEGA {
            break;
        }
        let next = (sigma - diff / vega_per_unit).clamp(MIN_SIGMA, MAX_SIGMA);
        if (next - sigma).abs() < 1e-13 {
            let final_diff = bs_price(spot, strike, t, r, q, next, is_call) - market_price;
            if final_diff.is_finite() && final_diff.abs() < IV_SOLVE_TOL {
                return check_identified(next);
            }
            break;
        }
        sigma = next;
    }

    // Bracketed bisection fallback on [MIN_SIGMA, MAX_SIGMA]
    let mut lo = MIN_SIGMA;
    let mut hi = MAX_SIGMA;
    let mut f_lo = bs_price(spot, strike, t, r, q, lo, is_call) - market_price;
    let f_hi = bs_price(spot, strike, t, r, q, hi, is_call) - market_price;
    if !(f_lo.is_finite() && f_hi.is_finite()) {
        return None;
    }
    if f_lo.abs() < IV_SOLVE_TOL {
        return check_identified(lo);
    }
    if f_hi.abs() < IV_SOLVE_TOL {
        return check_identified(hi);
    }
    if f_lo * f_hi > 0.0 {
        return None;
    }

    let mut mid = 0.5 * (lo + hi);
    for _ in 0..IV_MAX_BISECTION_ITER {
        mid = 0.5 * (lo + hi);
        let f_mid = bs_price(spot, strike, t, r, q, mid, is_call) - market_price;
        if !f_mid.is_finite() {
            return None;
        }
        if f_mid.abs() < IV_SOLVE_TOL || (hi - lo) <= f64::EPSILON * hi.max(1.0) {
            break;
        }
        if f_lo * f_mid <= 0.0 {
            hi = mid;
        } else {
            lo = mid;
            f_lo = f_mid;
        }
    }

    let residual = (bs_price(spot, strike, t, r, q, mid, is_call) - market_price).abs();
    if residual < IV_SOLVE_TOL {
        check_identified(mid)
    } else {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OptionsPayoffReport {
    pub primary_name: String,
    pub alternative_name: Option<String>,
    pub spot: f64,
    pub net_greeks: OptionGreeks,
    pub alternative_net_greeks: Option<OptionGreeks>,
    pub entry_cost: f64,
    pub alternative_entry_cost: Option<f64>,
    pub breakevens: Vec<f64>,
    pub alternative_breakevens: Option<Vec<f64>>,
    pub max_profit: f64,
    pub max_loss: f64,
    pub profit_unbounded: bool,
    pub loss_unbounded: bool,
    pub alternative_max_profit: Option<f64>,
    pub alternative_max_loss: Option<f64>,
    pub spot_grid: Vec<f64>,
    pub expiry_payoff_curve: Vec<f64>,
    pub pre_expiry_payoff_curve: Vec<f64>,
    pub alternative_expiry_payoff_curve: Option<Vec<f64>>,
    pub alternative_pre_expiry_payoff_curve: Option<Vec<f64>>,
    pub iv_shifts: Vec<f64>,
    pub pnl_grid: Vec<Vec<f64>>,
    pub relative_pnl_grid: Option<Vec<Vec<f64>>>,
    pub limitations: Vec<String>,
}

fn leg_resolved_entry_price(leg: &OptionLeg, spec: &OptionsStrategySpec) -> f64 {
    if let Some(ep) = leg.entry_price {
        if ep.is_finite() && ep >= 0.0 {
            return ep;
        }
    }
    match leg.kind {
        OptionKind::Underlying => spec.spot.max(0.0),
        OptionKind::Call => bs_price(
            spec.spot,
            leg.strike,
            leg.expiry_years,
            spec.risk_free_rate,
            spec.dividend_yield,
            leg.iv,
            true,
        ),
        OptionKind::Put => bs_price(
            spec.spot,
            leg.strike,
            leg.expiry_years,
            spec.risk_free_rate,
            spec.dividend_yield,
            leg.iv,
            false,
        ),
    }
}

fn strategy_net_greeks_and_cost(spec: &OptionsStrategySpec) -> (OptionGreeks, f64, Vec<f64>) {
    let mut net = OptionGreeks::default();
    let mut total_entry_cost = 0.0;
    let mut resolved_entries = Vec::with_capacity(spec.legs.len());

    for leg in &spec.legs {
        let qty = sanitize_finite(leg.quantity, 0.0);
        let entry = leg_resolved_entry_price(leg, spec);
        resolved_entries.push(entry);
        total_entry_cost += qty * entry;

        let g = match leg.kind {
            OptionKind::Underlying => OptionGreeks {
                price: sanitize_finite(spec.spot, 0.0),
                delta: 1.0,
                gamma: 0.0,
                vega: 0.0,
                theta: 0.0,
                rho: 0.0,
            },
            OptionKind::Call => bs_greeks(
                spec.spot,
                leg.strike,
                leg.expiry_years,
                spec.risk_free_rate,
                spec.dividend_yield,
                leg.iv,
                true,
            ),
            OptionKind::Put => bs_greeks(
                spec.spot,
                leg.strike,
                leg.expiry_years,
                spec.risk_free_rate,
                spec.dividend_yield,
                leg.iv,
                false,
            ),
        };
        net.price += qty * g.price;
        net.delta += qty * g.delta;
        net.gamma += qty * g.gamma;
        net.vega += qty * g.vega;
        net.theta += qty * g.theta;
        net.rho += qty * g.rho;
    }

    net.price = sanitize_finite(net.price, 0.0);
    net.delta = sanitize_finite(net.delta, 0.0);
    net.gamma = sanitize_finite(net.gamma, 0.0);
    net.vega = sanitize_finite(net.vega, 0.0);
    net.theta = sanitize_finite(net.theta, 0.0);
    net.rho = sanitize_finite(net.rho, 0.0);
    (net, sanitize_finite(total_entry_cost, 0.0), resolved_entries)
}

fn strategy_expiry_pnl_at(spec: &OptionsStrategySpec, entries: &[f64], spot: f64) -> f64 {
    let mut pnl = 0.0;
    for (leg, &entry) in spec.legs.iter().zip(entries.iter()) {
        let qty = sanitize_finite(leg.quantity, 0.0);
        let terminal = match leg.kind {
            OptionKind::Underlying => spot.max(0.0),
            OptionKind::Call => immediate_intrinsic(spot, leg.strike, true),
            OptionKind::Put => immediate_intrinsic(spot, leg.strike, false),
        };
        pnl += qty * (terminal - entry);
    }
    sanitize_finite(pnl, 0.0)
}

fn strategy_pre_expiry_pnl_at(
    spec: &OptionsStrategySpec,
    entries: &[f64],
    spot: f64,
    iv_shift: f64,
) -> f64 {
    let mut pnl = 0.0;
    for (leg, &entry) in spec.legs.iter().zip(entries.iter()) {
        let qty = sanitize_finite(leg.quantity, 0.0);
        let mark = match leg.kind {
            OptionKind::Underlying => spot.max(0.0),
            OptionKind::Call => {
                let shifted_iv = (sanitize_finite(leg.iv, 0.2) + iv_shift).max(1e-4);
                bs_price(
                    spot,
                    leg.strike,
                    leg.expiry_years,
                    spec.risk_free_rate,
                    spec.dividend_yield,
                    shifted_iv,
                    true,
                )
            }
            OptionKind::Put => {
                let shifted_iv = (sanitize_finite(leg.iv, 0.2) + iv_shift).max(1e-4);
                bs_price(
                    spot,
                    leg.strike,
                    leg.expiry_years,
                    spec.risk_free_rate,
                    spec.dividend_yield,
                    shifted_iv,
                    false,
                )
            }
        };
        pnl += qty * (mark - entry);
    }
    sanitize_finite(pnl, 0.0)
}

fn analytic_expiry_summary(
    spec: &OptionsStrategySpec,
    entries: &[f64],
    expiry_curve: &[f64],
) -> (Vec<f64>, f64, f64, bool, bool) {
    let mut critical: Vec<f64> = vec![0.0];
    for leg in &spec.legs {
        if leg.kind != OptionKind::Underlying && leg.strike.is_finite() && leg.strike > 0.0 {
            critical.push(leg.strike);
        }
    }
    critical.sort_by(|a, b| a.total_cmp(b));
    critical.dedup_by(|a, b| (*a - *b).abs() <= BREAKEVEN_TOL);

    let vals: Vec<f64> = critical
        .iter()
        .map(|&s| strategy_expiry_pnl_at(spec, entries, s))
        .collect();

    let right_slope: f64 = spec
        .legs
        .iter()
        .filter(|l| matches!(l.kind, OptionKind::Call | OptionKind::Underlying))
        .map(|l| sanitize_finite(l.quantity, 0.0))
        .sum();

    let mut roots = Vec::new();
    for i in 0..critical.len().saturating_sub(1) {
        let s0 = critical[i];
        let s1 = critical[i + 1];
        let v0 = vals[i];
        let v1 = vals[i + 1];
        if v0.abs() <= BREAKEVEN_TOL && v1.abs() <= BREAKEVEN_TOL {
            continue;
        }
        if v0 * v1 < 0.0 {
            let frac = v0 / (v0 - v1);
            let root = s0 + frac * (s1 - s0);
            if root.is_finite() && root >= 0.0 {
                roots.push(root);
            }
        }
    }
    if let (Some(&last_s), Some(&last_v)) = (critical.last(), vals.last()) {
        if right_slope.abs() > BREAKEVEN_TOL {
            let right_root = last_s - last_v / right_slope;
            if right_root.is_finite() && right_root > last_s + BREAKEVEN_TOL {
                roots.push(right_root);
            }
        }
    }
    for (&s, &v) in critical.iter().zip(vals.iter()) {
        if v.abs() <= BREAKEVEN_TOL {
            roots.push(s);
        }
    }
    roots.sort_by(|a, b| a.total_cmp(b));
    roots.dedup_by(|a, b| (*a - *b).abs() <= 1e-6);
    let breakevens: Vec<f64> = roots.into_iter().map(round6).collect();

    let profit_unbounded = right_slope > BREAKEVEN_TOL;
    let loss_unbounded = right_slope < -BREAKEVEN_TOL;

    let mut max_p = f64::NEG_INFINITY;
    let mut min_p = f64::INFINITY;
    for &v in expiry_curve.iter().chain(vals.iter()) {
        if v.is_finite() {
            if v > max_p {
                max_p = v;
            }
            if v < min_p {
                min_p = v;
            }
        }
    }
    let max_profit = if max_p.is_finite() { round6(max_p) } else { 0.0 };
    let max_loss = if min_p.is_finite() { round6(min_p) } else { 0.0 };

    (breakevens, max_profit, max_loss, profit_unbounded, loss_unbounded)
}

/// Evaluates multi-leg option strategy payoffs, Greeks, analytic breakevens, and a Spot×IV P&L heat grid,
/// optionally comparing against an alternative strategy on the exact same grid.
pub fn analyze_options_payoff(
    primary: &OptionsStrategySpec,
    alternative: Option<&OptionsStrategySpec>,
    spot_steps: usize,
    iv_shifts: &[f64],
) -> OptionsPayoffReport {
    let base_spot = if primary.spot.is_finite() && primary.spot > 0.0 {
        primary.spot
    } else {
        100.0
    };
    let steps = spot_steps.clamp(11, 501);

    let mut ref_spots = vec![base_spot];
    for leg in &primary.legs {
        if leg.kind != OptionKind::Underlying && leg.strike.is_finite() && leg.strike > 0.0 {
            ref_spots.push(leg.strike);
        }
    }
    if let Some(alt) = alternative {
        if alt.spot.is_finite() && alt.spot > 0.0 {
            ref_spots.push(alt.spot);
        }
        for leg in &alt.legs {
            if leg.kind != OptionKind::Underlying && leg.strike.is_finite() && leg.strike > 0.0 {
                ref_spots.push(leg.strike);
            }
        }
    }

    let min_ref = ref_spots.iter().copied().fold(f64::INFINITY, f64::min);
    let max_ref = ref_spots.iter().copied().fold(0.0_f64, f64::max);
    let spot_min = (min_ref * 0.70).max(0.01);
    let spot_max = (max_ref * 1.30).max(spot_min + 1.0);
    let step_size = (spot_max - spot_min) / ((steps - 1) as f64);
    let spot_grid: Vec<f64> = (0..steps)
        .map(|i| round6(spot_min + step_size * (i as f64)))
        .collect();

    let clean_shifts: Vec<f64> = if iv_shifts.is_empty() {
        vec![-0.10, -0.05, 0.0, 0.05, 0.10]
    } else {
        let mut s: Vec<f64> = iv_shifts
            .iter()
            .copied()
            .filter(|v| v.is_finite())
            .take(15)
            .collect();
        if s.is_empty() {
            s = vec![-0.10, -0.05, 0.0, 0.05, 0.10];
        }
        s
    };

    let (net_greeks, entry_cost, primary_entries) = strategy_net_greeks_and_cost(primary);
    let expiry_payoff_curve: Vec<f64> = spot_grid
        .iter()
        .map(|&s| round6(strategy_expiry_pnl_at(primary, &primary_entries, s)))
        .collect();
    let pre_expiry_payoff_curve: Vec<f64> = spot_grid
        .iter()
        .map(|&s| round6(strategy_pre_expiry_pnl_at(primary, &primary_entries, s, 0.0)))
        .collect();
    let (breakevens, max_profit, max_loss, profit_unbounded, loss_unbounded) =
        analytic_expiry_summary(primary, &primary_entries, &expiry_payoff_curve);

    let pnl_grid: Vec<Vec<f64>> = clean_shifts
        .iter()
        .map(|&shift| {
            spot_grid
                .iter()
                .map(|&s| round6(strategy_pre_expiry_pnl_at(primary, &primary_entries, s, shift)))
                .collect()
        })
        .collect();

    let (
        alternative_name,
        alternative_net_greeks,
        alternative_entry_cost,
        alternative_breakevens,
        alternative_max_profit,
        alternative_max_loss,
        alternative_expiry_payoff_curve,
        alternative_pre_expiry_payoff_curve,
        relative_pnl_grid,
    ) = if let Some(alt) = alternative {
        let (alt_greeks, alt_cost, alt_entries) = strategy_net_greeks_and_cost(alt);
        let alt_expiry: Vec<f64> = spot_grid
            .iter()
            .map(|&s| round6(strategy_expiry_pnl_at(alt, &alt_entries, s)))
            .collect();
        let alt_pre: Vec<f64> = spot_grid
            .iter()
            .map(|&s| round6(strategy_pre_expiry_pnl_at(alt, &alt_entries, s, 0.0)))
            .collect();
        let (alt_be, alt_max_p, alt_max_l, _, _) =
            analytic_expiry_summary(alt, &alt_entries, &alt_expiry);

        let rel_grid: Vec<Vec<f64>> = clean_shifts
            .iter()
            .enumerate()
            .map(|(row_idx, &shift)| {
                spot_grid
                    .iter()
                    .enumerate()
                    .map(|(col_idx, &s)| {
                        let alt_pnl = strategy_pre_expiry_pnl_at(alt, &alt_entries, s, shift);
                        let pri_pnl = pnl_grid[row_idx][col_idx];
                        round6(pri_pnl - alt_pnl)
                    })
                    .collect()
            })
            .collect();

        (
            Some(alt.name.clone()),
            Some(alt_greeks),
            Some(round6(alt_cost)),
            Some(alt_be),
            Some(alt_max_p),
            Some(alt_max_l),
            Some(alt_expiry),
            Some(alt_pre),
            Some(rel_grid),
        )
    } else {
        (None, None, None, None, None, None, None, None, None)
    };

    OptionsPayoffReport {
        primary_name: primary.name.clone(),
        alternative_name,
        spot: round6(base_spot),
        net_greeks,
        alternative_net_greeks,
        entry_cost: round6(entry_cost),
        alternative_entry_cost,
        breakevens,
        alternative_breakevens,
        max_profit,
        max_loss,
        profit_unbounded,
        loss_unbounded,
        alternative_max_profit,
        alternative_max_loss,
        spot_grid,
        expiry_payoff_curve,
        pre_expiry_payoff_curve,
        alternative_expiry_payoff_curve,
        alternative_pre_expiry_payoff_curve,
        iv_shifts: clean_shifts,
        pnl_grid,
        relative_pnl_grid,
        limitations: vec![
            "European Black-Scholes-Merton model marks with constant rate and dividend yield per scenario.".into(),
            "No early exercise, assignment risk, margin requirements, or exit commissions modeled.".into(),
        ],
    }
}

/// Returns 5 standard multi-leg options strategy presets scaled around `spot`:
/// `iron_condor`, `bull_call_spread`, `long_straddle`, `protective_collar`, `covered_call`.
pub fn default_options_presets(spot: f64) -> Vec<OptionsStrategySpec> {
    let s = if spot.is_finite() && spot > 0.0 {
        spot
    } else {
        100.0
    };
    let r = 0.045;
    let q = 0.0;
    let t = 30.0 / 365.0;
    let round_strike = |x: f64| -> f64 {
        if s >= 500.0 {
            (x / 5.0).round() * 5.0
        } else if s >= 50.0 {
            x.round()
        } else {
            (x * 2.0).round() / 2.0
        }
    };

    vec![
        OptionsStrategySpec {
            name: "iron_condor".into(),
            spot: s,
            risk_free_rate: r,
            dividend_yield: q,
            legs: vec![
                OptionLeg {
                    kind: OptionKind::Put,
                    strike: round_strike(s * 0.90),
                    expiry_years: t,
                    iv: 0.28,
                    quantity: 1.0,
                    entry_price: None,
                },
                OptionLeg {
                    kind: OptionKind::Put,
                    strike: round_strike(s * 0.95),
                    expiry_years: t,
                    iv: 0.26,
                    quantity: -1.0,
                    entry_price: None,
                },
                OptionLeg {
                    kind: OptionKind::Call,
                    strike: round_strike(s * 1.05),
                    expiry_years: t,
                    iv: 0.23,
                    quantity: -1.0,
                    entry_price: None,
                },
                OptionLeg {
                    kind: OptionKind::Call,
                    strike: round_strike(s * 1.10),
                    expiry_years: t,
                    iv: 0.22,
                    quantity: 1.0,
                    entry_price: None,
                },
            ],
        },
        OptionsStrategySpec {
            name: "bull_call_spread".into(),
            spot: s,
            risk_free_rate: r,
            dividend_yield: q,
            legs: vec![
                OptionLeg {
                    kind: OptionKind::Call,
                    strike: round_strike(s),
                    expiry_years: t,
                    iv: 0.24,
                    quantity: 1.0,
                    entry_price: None,
                },
                OptionLeg {
                    kind: OptionKind::Call,
                    strike: round_strike(s * 1.06),
                    expiry_years: t,
                    iv: 0.22,
                    quantity: -1.0,
                    entry_price: None,
                },
            ],
        },
        OptionsStrategySpec {
            name: "long_straddle".into(),
            spot: s,
            risk_free_rate: r,
            dividend_yield: q,
            legs: vec![
                OptionLeg {
                    kind: OptionKind::Call,
                    strike: round_strike(s),
                    expiry_years: t,
                    iv: 0.25,
                    quantity: 1.0,
                    entry_price: None,
                },
                OptionLeg {
                    kind: OptionKind::Put,
                    strike: round_strike(s),
                    expiry_years: t,
                    iv: 0.25,
                    quantity: 1.0,
                    entry_price: None,
                },
            ],
        },
        OptionsStrategySpec {
            name: "protective_collar".into(),
            spot: s,
            risk_free_rate: r,
            dividend_yield: q,
            legs: vec![
                OptionLeg {
                    kind: OptionKind::Underlying,
                    strike: s,
                    expiry_years: t,
                    iv: 0.0,
                    quantity: 1.0,
                    entry_price: Some(s),
                },
                OptionLeg {
                    kind: OptionKind::Put,
                    strike: round_strike(s * 0.95),
                    expiry_years: t,
                    iv: 0.26,
                    quantity: 1.0,
                    entry_price: None,
                },
                OptionLeg {
                    kind: OptionKind::Call,
                    strike: round_strike(s * 1.05),
                    expiry_years: t,
                    iv: 0.22,
                    quantity: -1.0,
                    entry_price: None,
                },
            ],
        },
        OptionsStrategySpec {
            name: "covered_call".into(),
            spot: s,
            risk_free_rate: r,
            dividend_yield: q,
            legs: vec![
                OptionLeg {
                    kind: OptionKind::Underlying,
                    strike: s,
                    expiry_years: t,
                    iv: 0.0,
                    quantity: 1.0,
                    entry_price: Some(s),
                },
                OptionLeg {
                    kind: OptionKind::Call,
                    strike: round_strike(s * 1.05),
                    expiry_years: t,
                    iv: 0.23,
                    quantity: -1.0,
                    entry_price: None,
                },
            ],
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct IvObservation {
    pub strike: f64,
    pub time_to_expiry: f64,
    pub implied_volatility: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IvSliceDiagnostic {
    pub time_to_expiry: f64,
    pub observations: usize,
    pub status: String,
    pub reason: Option<String>,
    pub tolerance: Option<f64>,
    pub vertical_spreads: usize,
    pub butterflies: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IvSurfaceFinding {
    pub kind: String,
    pub time_to_expiry: f64,
    pub strikes: Vec<f64>,
    pub value: f64,
    pub lower_bound: f64,
    pub upper_bound: Option<f64>,
    pub tolerance: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IvSurfaceDiagnostics {
    pub basis: String,
    pub scope: String,
    pub spot: f64,
    pub risk_free_rate: f64,
    pub dividend_yield: f64,
    pub vertical_spreads: usize,
    pub butterflies: usize,
    pub violation_count: usize,
    pub findings_limit: usize,
    pub clean: bool,
    pub slices: Vec<IvSliceDiagnostic>,
    pub findings: Vec<IvSurfaceFinding>,
    pub model_price_note: String,
}

/// Checks observed IV slices against European BSM call-price no-arbitrage inequalities:
/// - Adjacent vertical spread slope bounds: `0 <= (C(K1) - C(K2)) / (K2 - K1) <= exp(-rT)`
/// - Three-strike butterfly convexity: `(1 - w) * C(K1) + w * C(K3) - C(K2) >= 0`
///   where `w = (K2 - K1) / (K3 - K1)`.
///
/// Matches HKUDS/Vibe-Trading `quantlib/volatility.py::diagnose_iv_surface`, using tolerance
/// `max(1e-9 * spot_pv, 8.0 * f64::EPSILON * spot_pv)` and capping returned findings at 20 while
/// reporting the complete `violation_count`.
pub fn diagnose_iv_surface(
    observations: &[IvObservation],
    spot: f64,
    r: f64,
    q: f64,
) -> IvSurfaceDiagnostics {
    let model_price_note = "Model-price diagnostic only: call prices are reconstructed from input IVs via European Black-Scholes-Merton, not executable market quotes. Calendar arbitrage and trading frictions are outside this slice check.".to_string();

    if !(spot.is_finite() && spot > 0.0 && r.is_finite() && q.is_finite()) {
        return IvSurfaceDiagnostics {
            basis: "european_bsm_calls".into(),
            scope: "observed_strikes_per_expiry".into(),
            spot: sanitize_finite(spot, 0.0),
            risk_free_rate: sanitize_finite(r, 0.0),
            dividend_yield: sanitize_finite(q, 0.0),
            vertical_spreads: 0,
            butterflies: 0,
            violation_count: 0,
            findings_limit: SURFACE_FINDING_LIMIT,
            clean: false,
            slices: vec![],
            findings: vec![],
            model_price_note,
        };
    }

    // Group valid observations by quantized expiry bits while keeping exact expiry f64.
    let mut groups: BTreeMap<u64, (f64, Vec<(f64, f64)>)> = BTreeMap::new();
    for obs in observations.iter().take(SURFACE_OBSERVATION_LIMIT) {
        if !(obs.strike.is_finite()
            && obs.strike > 0.0
            && obs.time_to_expiry.is_finite()
            && obs.time_to_expiry > 0.0
            && obs.implied_volatility.is_finite()
            && obs.implied_volatility >= 0.0)
        {
            continue;
        }
        let key = obs.time_to_expiry.to_bits();
        let entry = groups
            .entry(key)
            .or_insert_with(|| (obs.time_to_expiry, Vec::new()));
        entry.1.push((obs.strike, obs.implied_volatility));
    }

    let mut ordered_slices: Vec<(f64, Vec<(f64, f64)>)> = groups.into_values().collect();
    ordered_slices.sort_by(|a, b| a.0.total_cmp(&b.0));

    let mut slices = Vec::with_capacity(ordered_slices.len());
    let mut all_findings = Vec::new();
    let mut total_verticals = 0usize;
    let mut total_butterflies = 0usize;

    for (expiry, mut quotes) in ordered_slices {
        quotes.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Deduplicate identical strikes within the same slice (retain first finite entry).
        quotes.dedup_by(|a, b| (a.0 - b.0).abs() <= f64::EPSILON * a.0.max(b.0).max(1.0));

        if quotes.len() < 2 {
            slices.push(IvSliceDiagnostic {
                time_to_expiry: expiry,
                observations: quotes.len(),
                status: "insufficient_points".into(),
                reason: None,
                tolerance: None,
                vertical_spreads: 0,
                butterflies: 0,
            });
            continue;
        }

        let discount = (-r * expiry).exp();
        let spot_pv = spot * (-q * expiry).exp();
        let tolerance = (SURFACE_PRICE_RTOL * spot_pv).max(8.0 * f64::EPSILON * spot_pv);

        if !(discount.is_finite()
            && discount > 0.0
            && spot_pv.is_finite()
            && tolerance.is_finite()
            && spot_pv > tolerance)
        {
            slices.push(IvSliceDiagnostic {
                time_to_expiry: expiry,
                observations: quotes.len(),
                status: "unavailable".into(),
                reason: Some("model_price_out_of_range".into()),
                tolerance: None,
                vertical_spreads: 0,
                butterflies: 0,
            });
            continue;
        }

        let mut prices = Vec::with_capacity(quotes.len());
        let mut out_of_range = false;
        for &(strike, iv) in &quotes {
            let scaled = iv * expiry.sqrt();
            let total_var = scaled * scaled;
            if !total_var.is_finite() || (iv > 0.0 && total_var == 0.0) {
                out_of_range = true;
                break;
            }
            let price = bs_price(spot, strike, expiry, r, q, iv, true);
            let (lower, upper) = no_arbitrage_bounds(spot, strike, expiry, r, q, true);
            if !(price.is_finite() && lower.is_finite() && upper.is_finite())
                || price < lower - tolerance
                || price > upper + tolerance
            {
                out_of_range = true;
                break;
            }
            prices.push(price);
        }

        if out_of_range {
            slices.push(IvSliceDiagnostic {
                time_to_expiry: expiry,
                observations: quotes.len(),
                status: "unavailable".into(),
                reason: Some("model_price_out_of_range".into()),
                tolerance: None,
                vertical_spreads: 0,
                butterflies: 0,
            });
            continue;
        }

        let mut slice_checks: Vec<(&'static str, Vec<f64>, f64, Option<f64>)> = Vec::new();
        for i in 0..quotes.len() - 1 {
            let k1 = quotes[i].0;
            let k2 = quotes[i + 1].0;
            let upper = discount * (k2 - k1);
            let spread_val = prices[i] - prices[i + 1];
            if !(upper.is_finite() && spread_val.is_finite()) {
                out_of_range = true;
                break;
            }
            slice_checks.push(("vertical_spread_bounds", vec![k1, k2], spread_val, Some(upper)));
        }

        if !out_of_range {
            for i in 1..quotes.len() - 1 {
                let k_left = quotes[i - 1].0;
                let k_mid = quotes[i].0;
                let k_right = quotes[i + 1].0;
                let denom = k_right - k_left;
                if denom <= 0.0 {
                    out_of_range = true;
                    break;
                }
                let weight = (k_mid - k_left) / denom;
                let bfly = (1.0 - weight) * prices[i - 1] + weight * prices[i + 1] - prices[i];
                if !bfly.is_finite() {
                    out_of_range = true;
                    break;
                }
                slice_checks.push((
                    "butterfly_convexity",
                    vec![k_left, k_mid, k_right],
                    bfly,
                    None,
                ));
            }
        }

        if out_of_range {
            slices.push(IvSliceDiagnostic {
                time_to_expiry: expiry,
                observations: quotes.len(),
                status: "unavailable".into(),
                reason: Some("model_price_out_of_range".into()),
                tolerance: None,
                vertical_spreads: 0,
                butterflies: 0,
            });
            continue;
        }

        let n_vert = quotes.len() - 1;
        let n_bfly = quotes.len().saturating_sub(2);
        total_verticals += n_vert;
        total_butterflies += n_bfly;

        slices.push(IvSliceDiagnostic {
            time_to_expiry: expiry,
            observations: quotes.len(),
            status: "checked".into(),
            reason: None,
            tolerance: Some(tolerance),
            vertical_spreads: n_vert,
            butterflies: n_bfly,
        });

        for (kind, strikes, value, upper) in slice_checks {
            let below = value < -tolerance;
            let above = upper.is_some_and(|u| value > u + tolerance);
            if below || above {
                all_findings.push(IvSurfaceFinding {
                    kind: kind.into(),
                    time_to_expiry: expiry,
                    strikes,
                    value,
                    lower_bound: 0.0,
                    upper_bound: upper,
                    tolerance,
                });
            }
        }
    }

    let violation_count = all_findings.len();
    let findings: Vec<IvSurfaceFinding> = all_findings
        .into_iter()
        .take(SURFACE_FINDING_LIMIT)
        .collect();
    let clean = violation_count == 0 && (total_verticals > 0 || total_butterflies > 0);

    IvSurfaceDiagnostics {
        basis: "european_bsm_calls".into(),
        scope: "observed_strikes_per_expiry".into(),
        spot,
        risk_free_rate: r,
        dividend_yield: q,
        vertical_spreads: total_verticals,
        butterflies: total_butterflies,
        violation_count,
        findings_limit: SURFACE_FINDING_LIMIT,
        clean,
        slices,
        findings,
        model_price_note,
    }
}

// ============================================================================
// Section 2: Alpha Factor Zoo, Cost Replay, Strategy Comparison & Decay Scanner
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AlphaFamily {
    Alpha101,
    Qlib158,
    Gtja191,
    Academic,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AlphaStatus {
    Alive,
    Reversed,
    Dead,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AlphaFactorMeta {
    pub id: String,
    pub family: AlphaFamily,
    pub name: String,
    pub formula: String,
    pub warmup_bars: usize,
}

/// Returns the catalog of all 16 strictly causal OHLCV Alpha Zoo factors.
pub fn alpha_zoo_catalog() -> Vec<AlphaFactorMeta> {
    vec![
        AlphaFactorMeta {
            id: "alpha101_006".into(),
            family: AlphaFamily::Alpha101,
            name: "Alpha101 #006 (Open-Volume Neg Corr)".into(),
            formula: "-corr(open, volume, 10)".into(),
            warmup_bars: 10,
        },
        AlphaFactorMeta {
            id: "alpha101_012".into(),
            family: AlphaFamily::Alpha101,
            name: "Alpha101 #012 (Vol Sign Reversal)".into(),
            formula: "sign(delta(volume, 1)) * -delta(close, 1)".into(),
            warmup_bars: 2,
        },
        AlphaFactorMeta {
            id: "alpha101_101".into(),
            family: AlphaFamily::Alpha101,
            name: "Alpha101 #101 (Body-to-Range)".into(),
            formula: "(close - open) / (high - low + 1e-6)".into(),
            warmup_bars: 1,
        },
        AlphaFactorMeta {
            id: "alpha101_041".into(),
            family: AlphaFamily::Alpha101,
            name: "Alpha101 #041 (GeoMid - VWAP)".into(),
            formula: "sqrt(high * low) - vwap".into(),
            warmup_bars: 1,
        },
        AlphaFactorMeta {
            id: "qlib158_kmid".into(),
            family: AlphaFamily::Qlib158,
            name: "Qlib158 KMID".into(),
            formula: "(close - open) / open".into(),
            warmup_bars: 1,
        },
        AlphaFactorMeta {
            id: "qlib158_klen".into(),
            family: AlphaFamily::Qlib158,
            name: "Qlib158 KLEN".into(),
            formula: "(high - low) / open".into(),
            warmup_bars: 1,
        },
        AlphaFactorMeta {
            id: "qlib158_roc5".into(),
            family: AlphaFamily::Qlib158,
            name: "Qlib158 ROC5".into(),
            formula: "close[t-5] / close[t]".into(),
            warmup_bars: 6,
        },
        AlphaFactorMeta {
            id: "qlib158_roc20".into(),
            family: AlphaFamily::Qlib158,
            name: "Qlib158 ROC20".into(),
            formula: "close[t-20] / close[t]".into(),
            warmup_bars: 21,
        },
        AlphaFactorMeta {
            id: "qlib158_std20".into(),
            family: AlphaFamily::Qlib158,
            name: "Qlib158 STD20".into(),
            formula: "std(close, 20) / close".into(),
            warmup_bars: 20,
        },
        AlphaFactorMeta {
            id: "qlib158_rsv12".into(),
            family: AlphaFamily::Qlib158,
            name: "Qlib158 RSV12".into(),
            formula: "(close - min(low, 12)) / (max(high, 12) - min(low, 12))".into(),
            warmup_bars: 12,
        },
        AlphaFactorMeta {
            id: "gtja191_003".into(),
            family: AlphaFamily::Gtja191,
            name: "GTJA191 #003 (Wilder 6-Bar Accum)".into(),
            formula: "sum_6(close - ref_true_level)".into(),
            warmup_bars: 7,
        },
        AlphaFactorMeta {
            id: "gtja191_014".into(),
            family: AlphaFamily::Gtja191,
            name: "GTJA191 #014 (5-Bar Close Diff)".into(),
            formula: "close[t] - close[t-5]".into(),
            warmup_bars: 6,
        },
        AlphaFactorMeta {
            id: "acad_mom_20_5".into(),
            family: AlphaFamily::Academic,
            name: "Carhart Skip Momentum (20, 5)".into(),
            formula: "(close[t-5] - close[t-20]) / close[t-20]".into(),
            warmup_bars: 21,
        },
        AlphaFactorMeta {
            id: "acad_rev_3".into(),
            family: AlphaFamily::Academic,
            name: "Jegadeesh 3-Bar Reversal".into(),
            formula: "-(close[t] - close[t-3]) / close[t-3]".into(),
            warmup_bars: 4,
        },
        AlphaFactorMeta {
            id: "acad_amihud_20".into(),
            family: AlphaFamily::Academic,
            name: "Amihud 20-Bar Illiquidity".into(),
            formula: "mean_20(|ret| / (close * volume))".into(),
            warmup_bars: 21,
        },
        AlphaFactorMeta {
            id: "acad_skew_20".into(),
            family: AlphaFamily::Academic,
            name: "Harvey-Siddique 20-Bar Return Skew".into(),
            formula: "-skew_20(ret)".into(),
            warmup_bars: 21,
        },
    ]
}

#[inline]
fn bar_ohlcv(bar: &Candle) -> Option<(f64, f64, f64, f64, f64)> {
    let o = bar.open.to_f64()?;
    let h = bar.high.to_f64()?;
    let l = bar.low.to_f64()?;
    let c = bar.close.to_f64()?;
    let v = bar.volume.to_f64()?;
    if o.is_finite() && h.is_finite() && l.is_finite() && c.is_finite() && v.is_finite() {
        Some((o, h, l, c, v))
    } else {
        None
    }
}

#[inline]
fn safe_div(num: f64, den: f64) -> Option<f64> {
    if !num.is_finite() || !den.is_finite() || den.abs() < 1e-12 {
        return None;
    }
    let out = num / den;
    if out.is_finite() { Some(out) } else { None }
}

fn pearson_corr(xs: &[f64], ys: &[f64]) -> Option<f64> {
    if xs.len() != ys.len() || xs.len() < 2 {
        return None;
    }
    let n = xs.len() as f64;
    let mx = xs.iter().sum::<f64>() / n;
    let my = ys.iter().sum::<f64>() / n;
    let mut cov = 0.0;
    let mut vx = 0.0;
    let mut vy = 0.0;
    for (&x, &y) in xs.iter().zip(ys.iter()) {
        let dx = x - mx;
        let dy = y - my;
        cov += dx * dy;
        vx += dx * dx;
        vy += dy * dy;
    }
    let denom = (vx * vy).sqrt();
    if !denom.is_finite() || denom < 1e-12 {
        return None;
    }
    let corr = (cov / denom).clamp(-1.0, 1.0);
    if corr.is_finite() { Some(corr) } else { None }
}

fn average_ranks(values: &[f64]) -> Vec<f64> {
    let n = values.len();
    let mut indexed: Vec<(usize, f64)> = values.iter().copied().enumerate().collect();
    indexed.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut ranks = vec![0.0; n];
    let mut i = 0;
    while i < n {
        let mut j = i;
        while j + 1 < n && (indexed[j + 1].1 - indexed[i].1).abs() <= 1e-15 {
            j += 1;
        }
        let avg_rank = 0.5 * ((i + 1) as f64 + (j + 1) as f64);
        for &(orig_idx, _) in &indexed[i..=j] {
            ranks[orig_idx] = avg_rank;
        }
        i = j + 1;
    }
    ranks
}

fn spearman_corr(xs: &[f64], ys: &[f64]) -> Option<f64> {
    if xs.len() != ys.len() || xs.len() < 2 {
        return None;
    }
    let rx = average_ranks(xs);
    let ry = average_ranks(ys);
    pearson_corr(&rx, &ry)
}

fn sample_std(values: &[f64]) -> Option<f64> {
    if values.len() < 2 {
        return None;
    }
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let var = values.iter().map(|&v| (v - mean) * (v - mean)).sum::<f64>() / (n - 1.0);
    if var.is_finite() && var >= 0.0 {
        Some(var.sqrt())
    } else {
        None
    }
}

fn sample_skew(values: &[f64]) -> Option<f64> {
    let n = values.len();
    if n < 3 {
        return None;
    }
    let nf = n as f64;
    let mean = values.iter().sum::<f64>() / nf;
    let m2 = values.iter().map(|&v| (v - mean).powi(2)).sum::<f64>() / (nf - 1.0);
    if !m2.is_finite() || m2 <= 1e-24 {
        return None;
    }
    let s = m2.sqrt();
    let sum_cubed = values.iter().map(|&v| ((v - mean) / s).powi(3)).sum::<f64>();
    let skew = (nf / ((nf - 1.0) * (nf - 2.0))) * sum_cubed;
    if skew.is_finite() { Some(skew) } else { None }
}

/// Computes one Alpha Zoo factor strictly causally at the final bar of `prefix_bars`.
///
/// By construction, this function only accepts `&bars[..=t]` and therefore can never inspect
/// future bars `bars[t+1..]`.
pub fn compute_alpha_factor_at(factor_id: &str, prefix_bars: &[Candle]) -> Option<f64> {
    let n = prefix_bars.len();
    if n == 0 {
        return None;
    }
    let last = n - 1;
    let (o, h, l, c, v) = bar_ohlcv(&prefix_bars[last])?;

    let val = match factor_id {
        "alpha101_006" => {
            if n < 10 {
                return None;
            }
            let mut opens = Vec::with_capacity(10);
            let mut vols = Vec::with_capacity(10);
            for b in &prefix_bars[n - 10..n] {
                let (bo, _, _, _, bv) = bar_ohlcv(b)?;
                opens.push(bo);
                vols.push(bv);
            }
            Some(-pearson_corr(&opens, &vols)?)
        }
        "alpha101_012" => {
            if n < 2 {
                return None;
            }
            let (_, _, _, prev_c, prev_v) = bar_ohlcv(&prefix_bars[last - 1])?;
            let dv = v - prev_v;
            let dc = c - prev_c;
            let sign_dv = if dv > 0.0 {
                1.0
            } else if dv < 0.0 {
                -1.0
            } else {
                0.0
            };
            Some(sign_dv * (-dc))
        }
        "alpha101_101" => safe_div(c - o, (h - l) + 1e-6),
        "alpha101_041" => {
            if h < 0.0 || l < 0.0 {
                return None;
            }
            let vwap_proxy = (h + l + c) / 3.0;
            Some((h * l).sqrt() - vwap_proxy)
        }
        "qlib158_kmid" => safe_div(c - o, o),
        "qlib158_klen" => safe_div(h - l, o),
        "qlib158_roc5" => {
            if n < 6 {
                return None;
            }
            let (_, _, _, c5, _) = bar_ohlcv(&prefix_bars[last - 5])?;
            safe_div(c5, c)
        }
        "qlib158_roc20" => {
            if n < 21 {
                return None;
            }
            let (_, _, _, c20, _) = bar_ohlcv(&prefix_bars[last - 20])?;
            safe_div(c20, c)
        }
        "qlib158_std20" => {
            if n < 20 {
                return None;
            }
            let mut closes = Vec::with_capacity(20);
            for b in &prefix_bars[n - 20..n] {
                let (_, _, _, bc, _) = bar_ohlcv(b)?;
                closes.push(bc);
            }
            safe_div(sample_std(&closes)?, c)
        }
        "qlib158_rsv12" => {
            if n < 12 {
                return None;
            }
            let mut hh = f64::NEG_INFINITY;
            let mut ll = f64::INFINITY;
            for b in &prefix_bars[n - 12..n] {
                let (_, bh, bl, _, _) = bar_ohlcv(b)?;
                if bh > hh {
                    hh = bh;
                }
                if bl < ll {
                    ll = bl;
                }
            }
            safe_div(c - ll, hh - ll)
        }
        "gtja191_003" => {
            if n < 7 {
                return None;
            }
            let mut acc = 0.0;
            for idx in (n - 6)..n {
                let (_, bh, bl, bc, _) = bar_ohlcv(&prefix_bars[idx])?;
                let (_, _, _, pc, _) = bar_ohlcv(&prefix_bars[idx - 1])?;
                let mv = if bc > pc {
                    bc - bl.min(pc)
                } else if bc < pc {
                    bc - bh.max(pc)
                } else {
                    0.0
                };
                acc += mv;
            }
            Some(acc)
        }
        "gtja191_014" => {
            if n < 6 {
                return None;
            }
            let (_, _, _, c5, _) = bar_ohlcv(&prefix_bars[last - 5])?;
            Some(c - c5)
        }
        "acad_mom_20_5" => {
            if n < 21 {
                return None;
            }
            let (_, _, _, c5, _) = bar_ohlcv(&prefix_bars[last - 5])?;
            let (_, _, _, c20, _) = bar_ohlcv(&prefix_bars[last - 20])?;
            safe_div(c5 - c20, c20)
        }
        "acad_rev_3" => {
            if n < 4 {
                return None;
            }
            let (_, _, _, c3, _) = bar_ohlcv(&prefix_bars[last - 3])?;
            safe_div(-(c - c3), c3)
        }
        "acad_amihud_20" => {
            if n < 21 {
                return None;
            }
            let mut sum = 0.0;
            for idx in (n - 20)..n {
                let (_, _, _, bc, bv) = bar_ohlcv(&prefix_bars[idx])?;
                let (_, _, _, pc, _) = bar_ohlcv(&prefix_bars[idx - 1])?;
                let ret = safe_div(bc - pc, pc)?;
                let dollar_vol = bc * bv;
                sum += safe_div(ret.abs(), dollar_vol)?;
            }
            Some(sum / 20.0)
        }
        "acad_skew_20" => {
            if n < 21 {
                return None;
            }
            let mut rets = Vec::with_capacity(20);
            for idx in (n - 20)..n {
                let (_, _, _, bc, _) = bar_ohlcv(&prefix_bars[idx])?;
                let (_, _, _, pc, _) = bar_ohlcv(&prefix_bars[idx - 1])?;
                rets.push(safe_div(bc - pc, pc)?);
            }
            Some(-sample_skew(&rets)?)
        }
        _ => None,
    }?;

    if val.is_finite() { Some(val) } else { None }
}

/// Evaluates an Alpha Zoo factor across every bar `t` strictly using prefix `&bars[..=t]`.
pub fn compute_alpha_factor_series(factor_id: &str, bars: &[Candle]) -> Vec<Option<f64>> {
    (0..bars.len())
        .map(|t| compute_alpha_factor_at(factor_id, &bars[..=t]))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FactorCostScenario {
    pub capital: f64,
    pub slippage_bps: f64,
    pub impact_coefficient: f64,
    pub borrow_rate: f64,
    pub max_participation: f64,
    pub adv_window: usize,
    pub periods_per_year: f64,
}

impl Default for FactorCostScenario {
    fn default() -> Self {
        Self {
            capital: 100_000.0,
            slippage_bps: 5.0,
            impact_coefficient: 0.10,
            borrow_rate: 0.03,
            max_participation: 0.10,
            adv_window: 20,
            periods_per_year: 252.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlphaHorizonMetrics {
    pub horizon_bars: usize,
    pub pearson_ic: f64,
    pub spearman_rank_ic: f64,
    pub icir: f64,
    pub sample_size: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlphaFactorScore {
    pub id: String,
    pub family: AlphaFamily,
    pub name: String,
    pub formula: String,
    pub best_horizon_bars: usize,
    pub best_pearson_ic: f64,
    pub best_spearman_rank_ic: f64,
    pub best_icir: f64,
    pub status: AlphaStatus,
    pub horizons: Vec<AlphaHorizonMetrics>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FactorCostReplayReport {
    pub factor_id: String,
    pub direction: f64,
    pub periods: usize,
    pub gross_return_pct: f64,
    pub net_return_pct: f64,
    pub gross_sharpe: f64,
    pub net_sharpe: f64,
    pub cost_drag_bps: f64,
    pub turnover_pct: f64,
    pub adv_utilization_pct: f64,
    pub capped_rebalances: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlphaZooReport {
    pub symbol: String,
    pub bar_count: usize,
    pub horizons: Vec<usize>,
    pub factors: Vec<AlphaFactorScore>,
    pub top_factor_id: Option<String>,
    pub cost_replay: Option<FactorCostReplayReport>,
}

fn compute_icir(xs: &[f64], ys: &[f64], overall_rank_ic: f64) -> f64 {
    let n = xs.len();
    if n < 6 {
        return 0.0;
    }
    let block_size = (n / 6).clamp(8, 30);
    let mut block_ics = Vec::new();
    let mut start = 0;
    while start + block_size <= n {
        if let Some(ic) = spearman_corr(&xs[start..start + block_size], &ys[start..start + block_size])
        {
            block_ics.push(ic);
        }
        start += block_size;
    }
    if block_ics.len() >= 3 {
        let mean = block_ics.iter().sum::<f64>() / (block_ics.len() as f64);
        if let Some(std) = sample_std(&block_ics) {
            if std > 1e-9 {
                return sanitize_finite((mean / std).clamp(-10.0, 10.0), 0.0);
            }
        }
    }
    let t_stat = overall_rank_ic * ((n as f64 - 2.0).max(1.0)).sqrt()
        / (1.0 - overall_rank_ic * overall_rank_ic).max(1e-6).sqrt();
    sanitize_finite((t_stat / (n as f64).sqrt()).clamp(-10.0, 10.0), 0.0)
}

fn compute_sharpe(returns: &[f64], periods_per_year: f64) -> f64 {
    if returns.len() < 2 {
        return 0.0;
    }
    let n = returns.len() as f64;
    let mean = returns.iter().sum::<f64>() / n;
    let Some(std) = sample_std(returns) else {
        return 0.0;
    };
    if std <= 1e-12 {
        return 0.0;
    }
    let ann = if periods_per_year.is_finite() && periods_per_year > 0.0 {
        periods_per_year.sqrt()
    } else {
        252.0_f64.sqrt()
    };
    sanitize_finite((mean / std) * ann, 0.0)
}

fn run_causal_cost_replay(
    factor_id: &str,
    signal: &[Option<f64>],
    direction: f64,
    bars: &[Candle],
    cost: &FactorCostScenario,
) -> Option<FactorCostReplayReport> {
    let capital = if cost.capital.is_finite() && cost.capital > 0.0 {
        cost.capital
    } else {
        100_000.0
    };
    let slippage_bps = sanitize_finite(cost.slippage_bps, 5.0).max(0.0);
    let impact_coeff = sanitize_finite(cost.impact_coefficient, 0.1).max(0.0);
    let borrow_rate = sanitize_finite(cost.borrow_rate, 0.03).max(0.0);
    let max_part = sanitize_finite(cost.max_participation, 0.10).clamp(1e-4, 1.0);
    let adv_window = cost.adv_window.clamp(5, 60);
    let ppy = if cost.periods_per_year.is_finite() && cost.periods_per_year > 0.0 {
        cost.periods_per_year
    } else {
        252.0
    };

    let n = bars.len();
    if n < adv_window + 3 || signal.len() != n {
        return None;
    }

    let closes: Vec<f64> = bars
        .iter()
        .map(|b| b.close.to_f64().unwrap_or(0.0))
        .collect();
    let dollar_vols: Vec<f64> = bars
        .iter()
        .map(|b| {
            let c = b.close.to_f64().unwrap_or(0.0);
            let v = b.volume.to_f64().unwrap_or(0.0);
            if c.is_finite() && v.is_finite() && c > 0.0 && v >= 0.0 {
                c * v
            } else {
                0.0
            }
        })
        .collect();

    let mut current_weight = 0.0_f64;
    let mut gross_nav = capital;
    let mut net_nav = capital;
    let mut gross_rets = Vec::new();
    let mut net_rets = Vec::new();
    let mut total_turnover = 0.0_f64;
    let mut total_part = 0.0_f64;
    let mut capped_rebalances = 0usize;
    let mut causal_scores: Vec<f64> = Vec::new();

    // Strictly causal lagged schedule (matching Vibe-Trading cost_replay.py):
    // observe signal at bar t, trade at bar t+1, mark return from t+1 to t+2.
    for t in 0..(n - 2) {
        if let Some(raw) = signal[t] {
            if raw.is_finite() {
                causal_scores.push(raw);
            }
        }
        if t + 1 < adv_window {
            continue;
        }
        let adv_slice = &dollar_vols[t + 1 - adv_window..=t];
        let adv = adv_slice.iter().sum::<f64>() / (adv_window as f64);

        let target_weight = match signal[t] {
            Some(raw) if raw.is_finite() && causal_scores.len() >= 5 => {
                let win_start = causal_scores.len().saturating_sub(20);
                let win = &causal_scores[win_start..];
                let mean = win.iter().sum::<f64>() / (win.len() as f64);
                let std = sample_std(win).unwrap_or(0.0);
                if std > 1e-12 {
                    let z = ((raw - mean) / std) * direction;
                    if z.abs() >= 0.25 {
                        (z / 2.0).clamp(-1.0, 1.0)
                    } else {
                        0.0
                    }
                } else {
                    0.0
                }
            }
            _ => 0.0,
        };

        let c1 = closes[t + 1];
        let c2 = closes[t + 2];
        if !(c1.is_finite() && c2.is_finite() && c1 > 0.0 && c2 > 0.0) {
            continue;
        }
        let next_liq = if dollar_vols[t + 1] > 0.0 { adv } else { 0.0 };

        let req_change = target_weight - current_weight;
        let cap_weight = if next_liq > 0.0 && net_nav > 0.0 {
            (next_liq * max_part / net_nav).max(0.0)
        } else {
            0.0
        };
        let allowed_change = req_change.clamp(-cap_weight, cap_weight);
        if req_change.abs() > cap_weight + 1e-12 && req_change.abs() > 0.0 {
            capped_rebalances += 1;
        }
        let held = current_weight + allowed_change;
        let traded = allowed_change.abs();
        let participation = if next_liq > 0.0 && net_nav > 0.0 {
            (traded * net_nav / next_liq).clamp(0.0, 1.0)
        } else {
            0.0
        };

        let spread_cost = traded * slippage_bps / 10_000.0;
        let impact_cost = traded * participation * impact_coeff;
        let borrow_cost = if held < 0.0 {
            (-held) * borrow_rate / ppy
        } else {
            0.0
        };
        let total_cost = spread_cost + impact_cost + borrow_cost;

        let bar_ret = (c2 - c1) / c1;
        let gross_r = held * bar_ret;
        let net_r = gross_r - total_cost;

        if !(gross_r.is_finite() && net_r.is_finite()) {
            continue;
        }

        let gross_growth = (1.0 + gross_r).max(1e-6);
        let net_growth = (1.0 + net_r).max(1e-6);
        gross_nav *= gross_growth;
        net_nav *= net_growth;
        current_weight = (held * (1.0 + bar_ret) / net_growth).clamp(-2.0, 2.0);

        total_turnover += traded;
        total_part += participation;
        gross_rets.push(gross_r);
        net_rets.push(net_r);
    }

    if gross_rets.is_empty() {
        return None;
    }

    let periods = gross_rets.len();
    let gross_return_pct = (gross_nav / capital - 1.0) * 100.0;
    let net_return_pct = (net_nav / capital - 1.0) * 100.0;
    let gross_sharpe = compute_sharpe(&gross_rets, ppy);
    let net_sharpe = compute_sharpe(&net_rets, ppy);
    let cost_drag_bps = (gross_return_pct - net_return_pct) * 100.0;
    let turnover_pct = (total_turnover / (periods as f64)) * 100.0;
    let adv_utilization_pct = ((total_part / (periods as f64)) / max_part).clamp(0.0, 1.0) * 100.0;

    Some(FactorCostReplayReport {
        factor_id: factor_id.into(),
        direction,
        periods,
        gross_return_pct: round6(gross_return_pct),
        net_return_pct: round6(net_return_pct),
        gross_sharpe: round6(gross_sharpe),
        net_sharpe: round6(net_sharpe),
        cost_drag_bps: round6(cost_drag_bps),
        turnover_pct: round6(turnover_pct),
        adv_utilization_pct: round6(adv_utilization_pct),
        capped_rebalances,
    })
}

/// Benchmarks all 16 strictly causal Alpha Zoo factors across horizons `[1, 3, 6, 12]`
/// and runs a causal lagged long-short cost replay on the top-ranked factor.
pub fn run_alpha_zoo_bench(
    symbol: &str,
    bars: &[Candle],
    cost: &FactorCostScenario,
) -> AlphaZooReport {
    let horizons = vec![1usize, 3, 6, 12];
    let catalog = alpha_zoo_catalog();
    let closes: Vec<Option<f64>> = bars
        .iter()
        .map(|b| b.close.to_f64().filter(|c| c.is_finite() && *c > 0.0))
        .collect();

    let mut factor_series_map: HashMap<String, Vec<Option<f64>>> = HashMap::new();
    let mut scores = Vec::with_capacity(catalog.len());

    for meta in catalog {
        let series = compute_alpha_factor_series(&meta.id, bars);
        let mut horizon_metrics = Vec::with_capacity(horizons.len());

        for &h in &horizons {
            let mut fx = Vec::new();
            let mut ry = Vec::new();
            for t in 0..bars.len().saturating_sub(h) {
                if let (Some(fv), Some(c0), Some(ch)) = (series[t], closes[t], closes[t + h]) {
                    if let Some(fwd_ret) = safe_div(ch - c0, c0) {
                        fx.push(fv);
                        ry.push(fwd_ret);
                    }
                }
            }
            let p_ic = pearson_corr(&fx, &ry).unwrap_or(0.0);
            let s_ic = spearman_corr(&fx, &ry).unwrap_or(0.0);
            let icir = compute_icir(&fx, &ry, s_ic);
            horizon_metrics.push(AlphaHorizonMetrics {
                horizon_bars: h,
                pearson_ic: round6(p_ic),
                spearman_rank_ic: round6(s_ic),
                icir: round6(icir),
                sample_size: fx.len(),
            });
        }

        let best = horizon_metrics
            .iter()
            .max_by(|a, b| {
                a.icir
                    .abs()
                    .total_cmp(&b.icir.abs())
                    .then_with(|| a.spearman_rank_ic.abs().total_cmp(&b.spearman_rank_ic.abs()))
            })
            .cloned()
            .unwrap_or(AlphaHorizonMetrics {
                horizon_bars: 1,
                pearson_ic: 0.0,
                spearman_rank_ic: 0.0,
                icir: 0.0,
                sample_size: 0,
            });

        let status = if best.sample_size >= 10 && best.spearman_rank_ic >= 0.03 && best.icir >= 0.25
        {
            AlphaStatus::Alive
        } else if best.sample_size >= 10 && best.spearman_rank_ic <= -0.03 && best.icir <= -0.25 {
            AlphaStatus::Reversed
        } else {
            AlphaStatus::Dead
        };

        factor_series_map.insert(meta.id.clone(), series);
        scores.push(AlphaFactorScore {
            id: meta.id,
            family: meta.family,
            name: meta.name,
            formula: meta.formula,
            best_horizon_bars: best.horizon_bars,
            best_pearson_ic: best.pearson_ic,
            best_spearman_rank_ic: best.spearman_rank_ic,
            best_icir: best.icir,
            status,
            horizons: horizon_metrics,
        });
    }

    scores.sort_by(|a, b| {
        b.best_icir
            .abs()
            .total_cmp(&a.best_icir.abs())
            .then_with(|| {
                b.best_spearman_rank_ic
                    .abs()
                    .total_cmp(&a.best_spearman_rank_ic.abs())
            })
            .then_with(|| a.id.cmp(&b.id))
    });

    let top_factor_id = scores.first().map(|s| s.id.clone());
    let cost_replay = scores.first().and_then(|top| {
        let sig = factor_series_map.get(&top.id)?;
        let dir = if top.best_spearman_rank_ic < 0.0 {
            -1.0
        } else {
            1.0
        };
        run_causal_cost_replay(&top.id, sig, dir, bars, cost)
    });

    AlphaZooReport {
        symbol: symbol.into(),
        bar_count: bars.len(),
        horizons,
        factors: scores,
        top_factor_id,
        cost_replay,
    }
}

// ============================================================================
// Shared-Date Strategy Comparison
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StrategyEquityPoint {
    pub timestamp_ms: i64,
    pub equity: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrategyEquitySeries {
    pub strategy_id: String,
    pub name: String,
    pub points: Vec<StrategyEquityPoint>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrategyWindowMetrics {
    pub strategy_id: String,
    pub name: String,
    pub period_return_pct: f64,
    /// Signed negative loss convention (e.g., `-4.2` is better than `-11.5`).
    pub max_drawdown_pct: f64,
    pub sharpe: f64,
    pub calmar: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AlignedComparisonPoint {
    pub timestamp_ms: i64,
    pub normalized_a: f64,
    pub normalized_b: f64,
    pub spread_pp: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrategyComparisonReport {
    pub aligned_points: usize,
    pub start_timestamp_ms: Option<i64>,
    pub end_timestamp_ms: Option<i64>,
    pub strategy_a: StrategyWindowMetrics,
    pub strategy_b: StrategyWindowMetrics,
    /// `strategy_a.period_return_pct - strategy_b.period_return_pct` in percentage points.
    pub return_gap_pp: f64,
    /// `strategy_a.max_drawdown_pct - strategy_b.max_drawdown_pct` (positive means A had shallower DD).
    pub max_drawdown_gap_pp: f64,
    pub sharpe_gap: f64,
    pub normalized_curve: Vec<AlignedComparisonPoint>,
}

/// Computes signed max drawdown % (always `<= 0.0`, e.g., `-4.2` for a 4.2% drawdown).
fn signed_max_drawdown_pct(equity: &[f64]) -> f64 {
    let mut peak = f64::NEG_INFINITY;
    let mut max_dd = 0.0_f64;
    for &eq in equity {
        if !eq.is_finite() || eq <= 0.0 {
            continue;
        }
        if eq > peak {
            peak = eq;
        }
        if peak > 0.0 {
            let dd = ((eq - peak) / peak) * 100.0;
            if dd < max_dd {
                max_dd = dd;
            }
        }
    }
    sanitize_finite(max_dd.min(0.0), 0.0)
}

fn equity_returns(equity: &[f64]) -> Vec<f64> {
    let mut rets = Vec::with_capacity(equity.len().saturating_sub(1));
    for w in equity.windows(2) {
        if w[0].is_finite() && w[1].is_finite() && w[0] > 0.0 {
            let r = (w[1] - w[0]) / w[0];
            if r.is_finite() {
                rets.push(r);
            }
        }
    }
    rets
}

fn compute_window_metrics(id: &str, name: &str, equity: &[f64]) -> StrategyWindowMetrics {
    let period_return_pct = match (equity.first(), equity.last()) {
        (Some(&start), Some(&end)) if start.is_finite() && end.is_finite() && start > 0.0 => {
            ((end / start) - 1.0) * 100.0
        }
        _ => 0.0,
    };
    let max_drawdown_pct = signed_max_drawdown_pct(equity);
    let rets = equity_returns(equity);
    let sharpe = compute_sharpe(&rets, 252.0);
    let calmar = if max_drawdown_pct.abs() > 1e-9 {
        period_return_pct / max_drawdown_pct.abs()
    } else {
        0.0
    };
    StrategyWindowMetrics {
        strategy_id: id.into(),
        name: name.into(),
        period_return_pct: round6(period_return_pct),
        max_drawdown_pct: round6(max_drawdown_pct),
        sharpe: round6(sharpe),
        calmar: round6(calmar),
    }
}

/// Aligns two equity series on exact shared timestamps within `[start_idx..=end_idx]`,
/// computes period return %, return gap in percentage points, signed max drawdown %,
/// Sharpe, Calmar, and base-100 normalized comparison curves.
pub fn compare_strategies_shared_dates(
    series_a: &StrategyEquitySeries,
    series_b: &StrategyEquitySeries,
    start_idx: Option<usize>,
    end_idx: Option<usize>,
) -> StrategyComparisonReport {
    let mut map_a: BTreeMap<i64, f64> = BTreeMap::new();
    for p in &series_a.points {
        if p.equity.is_finite() && p.equity > 0.0 {
            map_a.insert(p.timestamp_ms, p.equity);
        }
    }
    let mut map_b: BTreeMap<i64, f64> = BTreeMap::new();
    for p in &series_b.points {
        if p.equity.is_finite() && p.equity > 0.0 {
            map_b.insert(p.timestamp_ms, p.equity);
        }
    }

    let mut shared: Vec<(i64, f64, f64)> = Vec::new();
    for (ts, eq_a) in map_a {
        if let Some(&eq_b) = map_b.get(&ts) {
            shared.push((ts, eq_a, eq_b));
        }
    }

    if shared.is_empty() {
        return StrategyComparisonReport {
            aligned_points: 0,
            start_timestamp_ms: None,
            end_timestamp_ms: None,
            strategy_a: compute_window_metrics(&series_a.strategy_id, &series_a.name, &[]),
            strategy_b: compute_window_metrics(&series_b.strategy_id, &series_b.name, &[]),
            return_gap_pp: 0.0,
            max_drawdown_gap_pp: 0.0,
            sharpe_gap: 0.0,
            normalized_curve: Vec::new(),
        };
    }

    let max_idx = shared.len() - 1;
    let lo = start_idx.unwrap_or(0).min(max_idx);
    let hi = end_idx.unwrap_or(max_idx).min(max_idx);
    let slice = if lo <= hi { &shared[lo..=hi] } else { &[] };

    let eq_a: Vec<f64> = slice.iter().map(|x| x.1).collect();
    let eq_b: Vec<f64> = slice.iter().map(|x| x.2).collect();

    let metrics_a = compute_window_metrics(&series_a.strategy_id, &series_a.name, &eq_a);
    let metrics_b = compute_window_metrics(&series_b.strategy_id, &series_b.name, &eq_b);

    let base_a = eq_a.first().copied().unwrap_or(1.0);
    let base_b = eq_b.first().copied().unwrap_or(1.0);
    let normalized_curve: Vec<AlignedComparisonPoint> = slice
        .iter()
        .map(|&(ts, a, b)| {
            let na = (a / base_a) * 100.0;
            let nb = (b / base_b) * 100.0;
            AlignedComparisonPoint {
                timestamp_ms: ts,
                normalized_a: round6(na),
                normalized_b: round6(nb),
                spread_pp: round6(na - nb),
            }
        })
        .collect();

    StrategyComparisonReport {
        aligned_points: slice.len(),
        start_timestamp_ms: slice.first().map(|x| x.0),
        end_timestamp_ms: slice.last().map(|x| x.0),
        return_gap_pp: round6(metrics_a.period_return_pct - metrics_b.period_return_pct),
        max_drawdown_gap_pp: round6(metrics_a.max_drawdown_pct - metrics_b.max_drawdown_pct),
        sharpe_gap: round6(metrics_a.sharpe - metrics_b.sharpe),
        strategy_a: metrics_a,
        strategy_b: metrics_b,
        normalized_curve,
    }
}

// ============================================================================
// Strategy Decay Scanner
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DecayStatus {
    Healthy,
    Watch,
    Decaying,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DecayRecommendationGate {
    Recommendable,
    CautionMonitor,
    PausedDecay,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StrategyDecayReport {
    pub strategy_id: String,
    pub name: String,
    pub sample_points: usize,
    pub full_sample_sharpe: f64,
    pub recent_window_sharpe: f64,
    pub full_max_drawdown_pct: f64,
    pub recent_max_drawdown_pct: f64,
    /// Signed change in max drawdown (`recent - earlier`); negative indicates worsening drawdown.
    pub rolling_drawdown_trend_pp: f64,
    pub edge_retention_ratio: f64,
    pub estimated_half_life_bars: Option<f64>,
    pub status: DecayStatus,
    pub recommendation_gate: DecayRecommendationGate,
    pub diagnostic_note: String,
}

/// Scans a strategy equity curve for performance decay (Sharpe degradation, worsening rolling
/// drawdown, edge retention ratio, and estimated edge half-life in bars).
pub fn scan_strategy_decay(
    strategy_id: &str,
    name: &str,
    equity_points: &[f64],
) -> StrategyDecayReport {
    let clean: Vec<f64> = equity_points
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v > 0.0)
        .collect();

    if clean.len() < 6 {
        return StrategyDecayReport {
            strategy_id: strategy_id.into(),
            name: name.into(),
            sample_points: clean.len(),
            full_sample_sharpe: 0.0,
            recent_window_sharpe: 0.0,
            full_max_drawdown_pct: 0.0,
            recent_max_drawdown_pct: 0.0,
            rolling_drawdown_trend_pp: 0.0,
            edge_retention_ratio: 0.0,
            estimated_half_life_bars: None,
            status: DecayStatus::Watch,
            recommendation_gate: DecayRecommendationGate::CautionMonitor,
            diagnostic_note: "Insufficient equity points (<6) for statistical decay scan.".into(),
        };
    }

    let full_rets = equity_returns(&clean);
    let full_sharpe = compute_sharpe(&full_rets, 252.0);
    let full_dd = signed_max_drawdown_pct(&clean);

    let split = clean.len() / 2;
    let recent_len = (clean.len() / 3).max(4).min(clean.len() - 1);
    let recent_slice = &clean[clean.len() - recent_len..];
    let earlier_slice = &clean[..split.max(2)];

    let earlier_rets = equity_returns(earlier_slice);
    let recent_rets = equity_returns(recent_slice);
    let baseline_sharpe = compute_sharpe(&earlier_rets, 252.0);
    let recent_sharpe = compute_sharpe(&recent_rets, 252.0);

    let earlier_dd = signed_max_drawdown_pct(earlier_slice);
    let recent_dd = signed_max_drawdown_pct(recent_slice);
    let dd_trend_pp = recent_dd - earlier_dd;

    let ref_sharpe = if baseline_sharpe > 1e-6 {
        baseline_sharpe
    } else if full_sharpe > 1e-6 {
        full_sharpe
    } else {
        0.0
    };

    let edge_retention_ratio = if ref_sharpe > 1e-6 {
        (recent_sharpe / ref_sharpe).clamp(-2.0, 2.0)
    } else {
        0.0
    };

    let elapsed_bars = ((clean.len() as f64) * 0.5).max(1.0);
    let estimated_half_life_bars = if edge_retention_ratio > 0.01 && edge_retention_ratio < 0.99 {
        let hl = -elapsed_bars * 2.0_f64.ln() / edge_retention_ratio.ln();
        if hl.is_finite() && hl > 0.0 {
            Some(round6(hl))
        } else {
            None
        }
    } else {
        None
    };

    let (status, gate, note) = if ref_sharpe > 1e-6 {
        if edge_retention_ratio > 0.70 && recent_sharpe > 0.50 && dd_trend_pp > -5.0 {
            (
                DecayStatus::Healthy,
                DecayRecommendationGate::Recommendable,
                "Edge retention > 70% with stable recent Sharpe and controlled drawdown.",
            )
        } else if edge_retention_ratio >= 0.45 && recent_sharpe > 0.0 {
            (
                DecayStatus::Watch,
                DecayRecommendationGate::CautionMonitor,
                "Moderate Sharpe or drawdown drift detected; monitor before scaling allocation.",
            )
        } else {
            (
                DecayStatus::Decaying,
                DecayRecommendationGate::PausedDecay,
                "Material edge decay detected (retention < 45% or negative recent Sharpe); pause new allocations.",
            )
        }
    } else if recent_sharpe > 1.0 {
        (
            DecayStatus::Healthy,
            DecayRecommendationGate::Recommendable,
            "Positive recent Sharpe recovery above 1.0 threshold.",
        )
    } else if recent_sharpe > 0.25 {
        (
            DecayStatus::Watch,
            DecayRecommendationGate::CautionMonitor,
            "Weak historical baseline; recent performance marginal.",
        )
    } else {
        (
            DecayStatus::Decaying,
            DecayRecommendationGate::PausedDecay,
            "Non-positive baseline and recent Sharpe; strategy lacks active edge.",
        )
    };

    StrategyDecayReport {
        strategy_id: strategy_id.into(),
        name: name.into(),
        sample_points: clean.len(),
        full_sample_sharpe: round6(full_sharpe),
        recent_window_sharpe: round6(recent_sharpe),
        full_max_drawdown_pct: round6(full_dd),
        recent_max_drawdown_pct: round6(recent_dd),
        rolling_drawdown_trend_pp: round6(dd_trend_pp),
        edge_retention_ratio: round6(edge_retention_ratio),
        estimated_half_life_bars,
        status,
        recommendation_gate: gate,
        diagnostic_note: note.into(),
    }
}

// ============================================================================
// Section 3: Shadow Account ("Actual Trades vs. Rule-Gated Shadow ICC Replay")
// ============================================================================

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadowTradeInput {
    pub trade_id: String,
    pub timestamp: i64,
    pub symbol: String,
    pub side: String,
    pub session: String,
    pub entry_price: f64,
    pub stop_price: f64,
    pub exit_price: f64,
    pub size: f64,
    pub pnl_usd: f64,
    pub r_multiple: f64,
    pub fees_usd: f64,
    #[serde(default)]
    pub mistake_tags: Vec<String>,
    pub rule_aligned: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ShadowTradeAction {
    Kept,
    FilteredOut,
    RiskCapped,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadowTradeDiff {
    pub trade_id: String,
    pub timestamp: i64,
    pub symbol: String,
    pub side: String,
    pub session: String,
    pub action: ShadowTradeAction,
    pub reason_codes: Vec<String>,
    pub actual_net_pnl_usd: f64,
    pub shadow_net_pnl_usd: f64,
    pub pnl_delta_usd: f64,
    pub actual_r: f64,
    pub shadow_r: f64,
    pub actual_fees_usd: f64,
    pub shadow_fees_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BehavioralLeakSummary {
    pub tag: String,
    pub trade_count: usize,
    pub total_pnl_impact_usd: f64,
    pub total_r_impact: f64,
    pub fees_wasted_usd: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadowEquityPoint {
    pub timestamp: i64,
    pub trade_id: String,
    pub equity: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadowAccountReport {
    pub starting_equity: f64,
    pub total_trades: usize,
    pub kept_trades: usize,
    pub filtered_trades: usize,
    pub risk_capped_trades: usize,
    pub actual_net_pnl: f64,
    pub shadow_net_pnl: f64,
    /// `shadow_net_pnl - actual_net_pnl` (positive means disciplined rules outperformed actual execution).
    pub behavioral_alpha_usd: f64,
    pub behavioral_alpha_r: f64,
    pub actual_fees: f64,
    pub shadow_fees: f64,
    pub fees_saved_usd: f64,
    pub actual_win_rate: f64,
    pub shadow_win_rate: f64,
    /// Signed negative loss convention (`<= 0.0`).
    pub actual_max_dd_pct: f64,
    /// Signed negative loss convention (`<= 0.0`).
    pub shadow_max_dd_pct: f64,
    pub actual_curve: Vec<ShadowEquityPoint>,
    pub shadow_curve: Vec<ShadowEquityPoint>,
    pub top_behavioral_leaks: Vec<BehavioralLeakSummary>,
    pub trade_diffs: Vec<ShadowTradeDiff>,
}

const BLOCKING_ICC_TAGS: [&str; 5] = [
    "NO_TRADE_ZONE",
    "OFF_SESSION",
    "WICK_SWEEP_TRAP",
    "OVERLEVERAGED",
    "REVENGE_TRADE",
];

fn normalize_tag(raw: &str) -> String {
    raw.trim().to_ascii_uppercase().replace(['-', ' '], "_")
}

/// Replays an actual trade history through deterministic ICC behavioral rule-gates:
/// - Filters out trades tagged with `NO_TRADE_ZONE`, `OFF_SESSION`, `WICK_SWEEP_TRAP`,
///   `OVERLEVERAGED`, `REVENGE_TRADE`, trades taken in an `OFF_SESSION` window, or trades
///   marked `rule_aligned == false`.
/// - Caps adverse stop slippage at `-1.0R` for otherwise compliant trades where `r_multiple < -1.0`.
pub fn run_shadow_account_replay(
    trades: &[ShadowTradeInput],
    starting_equity: f64,
) -> ShadowAccountReport {
    let start_eq = if starting_equity.is_finite() && starting_equity > 0.0 {
        starting_equity
    } else {
        10_000.0
    };

    let mut ordered: Vec<&ShadowTradeInput> = trades.iter().collect();
    ordered.sort_by_key(|t| t.timestamp);

    let mut actual_eq = start_eq;
    let mut shadow_eq = start_eq;
    let mut actual_eq_series = vec![start_eq];
    let mut shadow_eq_series = vec![start_eq];

    let mut actual_curve = Vec::with_capacity(ordered.len());
    let mut shadow_curve = Vec::with_capacity(ordered.len());
    let mut trade_diffs = Vec::with_capacity(ordered.len());

    let mut actual_net_pnl = 0.0_f64;
    let mut shadow_net_pnl = 0.0_f64;
    let mut actual_total_r = 0.0_f64;
    let mut shadow_total_r = 0.0_f64;
    let mut actual_fees = 0.0_f64;
    let mut shadow_fees = 0.0_f64;

    let mut actual_wins = 0usize;
    let mut shadow_wins = 0usize;
    let mut shadow_taken = 0usize;
    let mut kept_trades = 0usize;
    let mut filtered_trades = 0usize;
    let mut risk_capped_trades = 0usize;

    // tag -> (count, total_pnl_impact_usd, total_r_impact, fees_wasted_usd)
    let mut leaks: HashMap<String, (usize, f64, f64, f64)> = HashMap::new();

    for trade in ordered {
        let gross_pnl = sanitize_finite(trade.pnl_usd, 0.0);
        let fees = sanitize_finite(trade.fees_usd, 0.0).max(0.0);
        let r_mult = sanitize_finite(trade.r_multiple, 0.0);
        let actual_net = gross_pnl - fees;

        let mut blocking_reasons: Vec<String> = Vec::new();
        for raw_tag in &trade.mistake_tags {
            let norm = normalize_tag(raw_tag);
            if BLOCKING_ICC_TAGS.contains(&norm.as_str()) && !blocking_reasons.contains(&norm) {
                blocking_reasons.push(norm);
            }
        }
        let norm_session = normalize_tag(&trade.session);
        if norm_session == "OFF_SESSION" && !blocking_reasons.iter().any(|r| r == "OFF_SESSION") {
            blocking_reasons.push("OFF_SESSION".into());
        }
        if !trade.rule_aligned && !blocking_reasons.iter().any(|r| r == "RULE_UNALIGNED") {
            blocking_reasons.push("RULE_UNALIGNED".into());
        }

        let (action, shadow_net, shadow_r, s_fees, reasons) = if !blocking_reasons.is_empty() {
            filtered_trades += 1;
            (
                ShadowTradeAction::FilteredOut,
                0.0,
                0.0,
                0.0,
                blocking_reasons,
            )
        } else if r_mult < -1.0 {
            risk_capped_trades += 1;
            shadow_taken += 1;
            let capped_gross = if gross_pnl < 0.0 {
                gross_pnl / r_mult.abs()
            } else {
                gross_pnl
            };
            let capped_net = capped_gross - fees;
            (
                ShadowTradeAction::RiskCapped,
                capped_net,
                -1.0,
                fees,
                vec!["ADVERSE_STOP_SLIP_CAPPED_1R".into()],
            )
        } else {
            kept_trades += 1;
            shadow_taken += 1;
            (ShadowTradeAction::Kept, actual_net, r_mult, fees, Vec::new())
        };

        let pnl_delta = shadow_net - actual_net;
        let r_delta = shadow_r - r_mult;
        let fee_saved = fees - s_fees;

        if action != ShadowTradeAction::Kept {
            let attribution_tags: Vec<String> = if reasons.is_empty() {
                vec!["RULE_UNALIGNED".into()]
            } else {
                reasons.clone()
            };
            let weight = 1.0 / (attribution_tags.len() as f64);
            for tag in attribution_tags {
                let entry = leaks.entry(tag).or_insert((0, 0.0, 0.0, 0.0));
                entry.0 += 1;
                entry.1 += pnl_delta * weight;
                entry.2 += r_delta * weight;
                entry.3 += fee_saved * weight;
            }
        }

        if actual_net > 0.0 {
            actual_wins += 1;
        }
        if action != ShadowTradeAction::FilteredOut && shadow_net > 0.0 {
            shadow_wins += 1;
        }

        actual_net_pnl += actual_net;
        shadow_net_pnl += shadow_net;
        actual_total_r += r_mult;
        shadow_total_r += shadow_r;
        actual_fees += fees;
        shadow_fees += s_fees;

        actual_eq = (actual_eq + actual_net).max(0.0);
        shadow_eq = (shadow_eq + shadow_net).max(0.0);
        actual_eq_series.push(actual_eq);
        shadow_eq_series.push(shadow_eq);

        actual_curve.push(ShadowEquityPoint {
            timestamp: trade.timestamp,
            trade_id: trade.trade_id.clone(),
            equity: round6(actual_eq),
        });
        shadow_curve.push(ShadowEquityPoint {
            timestamp: trade.timestamp,
            trade_id: trade.trade_id.clone(),
            equity: round6(shadow_eq),
        });
        trade_diffs.push(ShadowTradeDiff {
            trade_id: trade.trade_id.clone(),
            timestamp: trade.timestamp,
            symbol: trade.symbol.clone(),
            side: trade.side.clone(),
            session: trade.session.clone(),
            action,
            reason_codes: reasons,
            actual_net_pnl_usd: round6(actual_net),
            shadow_net_pnl_usd: round6(shadow_net),
            pnl_delta_usd: round6(pnl_delta),
            actual_r: round6(r_mult),
            shadow_r: round6(shadow_r),
            actual_fees_usd: round6(fees),
            shadow_fees_usd: round6(s_fees),
        });
    }

    let total_trades = trade_diffs.len();
    let actual_win_rate = if total_trades > 0 {
        (actual_wins as f64) / (total_trades as f64)
    } else {
        0.0
    };
    let shadow_win_rate = if shadow_taken > 0 {
        (shadow_wins as f64) / (shadow_taken as f64)
    } else {
        0.0
    };

    let mut top_behavioral_leaks: Vec<BehavioralLeakSummary> = leaks
        .into_iter()
        .map(|(tag, (count, pnl_imp, r_imp, fees_w))| BehavioralLeakSummary {
            tag,
            trade_count: count,
            total_pnl_impact_usd: round6(pnl_imp),
            total_r_impact: round6(r_imp),
            fees_wasted_usd: round6(fees_w),
        })
        .collect();
    top_behavioral_leaks.sort_by(|a, b| {
        b.total_pnl_impact_usd
            .total_cmp(&a.total_pnl_impact_usd)
            .then_with(|| a.tag.cmp(&b.tag))
    });

    ShadowAccountReport {
        starting_equity: round6(start_eq),
        total_trades,
        kept_trades,
        filtered_trades,
        risk_capped_trades,
        actual_net_pnl: round6(actual_net_pnl),
        shadow_net_pnl: round6(shadow_net_pnl),
        behavioral_alpha_usd: round6(shadow_net_pnl - actual_net_pnl),
        behavioral_alpha_r: round6(shadow_total_r - actual_total_r),
        actual_fees: round6(actual_fees),
        shadow_fees: round6(shadow_fees),
        fees_saved_usd: round6(actual_fees - shadow_fees),
        actual_win_rate: round6(actual_win_rate),
        shadow_win_rate: round6(shadow_win_rate),
        actual_max_dd_pct: round6(signed_max_drawdown_pct(&actual_eq_series)),
        shadow_max_dd_pct: round6(signed_max_drawdown_pct(&shadow_eq_series)),
        actual_curve,
        shadow_curve,
        top_behavioral_leaks,
        trade_diffs,
    }
}

// ============================================================================
// Comprehensive Unit Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;
    use traddy_domain::Timeframe;

    fn make_synthetic_bars(count: usize) -> Vec<Candle> {
        let mut bars = Vec::with_capacity(count);
        let mut px = 2600.0_f64;
        for i in 0..count {
            let t = i as f64;
            let drift = (t * 0.23).sin() * 6.5 + (t * 0.07).cos() * 3.0 + 0.35;
            let open = px;
            let close = (open + drift).max(10.0);
            let high = open.max(close) + 2.5 + (t * 0.31).sin().abs() * 2.0;
            let low = (open.min(close) - 2.2 - (t * 0.19).cos().abs() * 1.8).max(1.0);
            let vol = 150.0 + ((i * 37) % 120) as f64 + (t * 0.41).sin().abs() * 80.0;
            px = close;
            bars.push(Candle {
                symbol: "XAUUSD".into(),
                timeframe: Timeframe::M15,
                open_time_ms: (i as i64) * 900_000,
                close_time_ms: ((i + 1) as i64) * 900_000,
                open: Decimal::from_f64_retain(open).unwrap().round_dp(4),
                high: Decimal::from_f64_retain(high).unwrap().round_dp(4),
                low: Decimal::from_f64_retain(low).unwrap().round_dp(4),
                close: Decimal::from_f64_retain(close).unwrap().round_dp(4),
                volume: Decimal::from_f64_retain(vol).unwrap().round_dp(2),
                spread_ticks: 10,
                is_closed: true,
                source: "SYNTHETIC_TEST".into(),
                is_synthetic: true,
            });
        }
        bars
    }

    #[test]
    fn bsm_put_call_parity_and_degenerate_conventions_hold() {
        let cases = [
            (100.0, 100.0, 1.0, 0.05, 0.0, 0.20),
            (100.0, 115.0, 0.5, 0.04, 0.02, 0.35),
            (2650.0, 2500.0, 0.25, 0.045, 0.01, 0.18),
            (50.0, 65.0, 2.0, 0.03, 0.015, 0.60),
        ];

        for (s, k, t, r, q, sigma) in cases {
            let call = bs_price(s, k, t, r, q, sigma, true);
            let put = bs_price(s, k, t, r, q, sigma, false);
            let rhs = s * (-q * t).exp() - k * (-r * t).exp();
            assert!(
                ((call - put) - rhs).abs() < 1e-6,
                "put-call parity failed for S={s}, K={k}, T={t}: C-P={}, rhs={}",
                call - put,
                rhs
            );

            let cg = bs_greeks(s, k, t, r, q, sigma, true);
            let pg = bs_greeks(s, k, t, r, q, sigma, false);
            assert!((cg.delta - pg.delta - (-q * t).exp()).abs() < 1e-6);
            assert!((cg.gamma - pg.gamma).abs() < 1e-9);
            assert!((cg.vega - pg.vega).abs() < 1e-9);
        }

        // Known textbook benchmark: BS(100, 100, 1.0, 0.05, 0.0, 0.20, call) == 10.45058...
        let bench_call = bs_price(100.0, 100.0, 1.0, 0.05, 0.0, 0.20, true);
        assert!((bench_call - 10.45058357).abs() < 1e-5);

        // Degenerate T == 0 ATM midpoint delta preserves call_delta - put_delta == 1.0
        let exp_c = bs_greeks(100.0, 100.0, 0.0, 0.05, 0.0, 0.2, true);
        let exp_p = bs_greeks(100.0, 100.0, 0.0, 0.05, 0.0, 0.2, false);
        assert_eq!(exp_c.delta, 0.5);
        assert_eq!(exp_p.delta, -0.5);

        // Degenerate sigma == 0 returns discounted forward intrinsic
        let zero_vol_c = bs_price(100.0, 100.0, 1.0, 0.05, 0.0, 0.0, true);
        let expected_fwd = 100.0 - 100.0 * (-0.05_f64).exp();
        assert!((zero_vol_c - expected_fwd).abs() < 1e-9);
    }

    #[test]
    fn implied_volatility_round_trips_and_rejects_unidentifiable_or_out_of_bounds() {
        for &(s, k, t, r, q, sigma, is_call) in &[
            (100.0, 100.0, 0.5, 0.05, 0.0, 0.25, true),
            (100.0, 95.0, 0.25, 0.04, 0.01, 0.42, false),
            (2650.0, 2700.0, 30.0 / 365.0, 0.045, 0.0, 0.18, true),
            (100.0, 130.0, 1.0, 0.03, 0.0, 0.85, true),
        ] {
            let price = bs_price(s, k, t, r, q, sigma, is_call);
            let recovered = implied_volatility(price, s, k, t, r, q, is_call)
                .expect("identifiable option price must recover IV");
            assert!(
                (recovered - sigma).abs() < 1e-5,
                "IV round-trip mismatch: expected {sigma}, got {recovered}"
            );
        }

        // Below intrinsic -> None
        assert!(implied_volatility(2.0, 100.0, 90.0, 0.5, 0.05, 0.0, true).is_none());
        // At or above no-arbitrage ceiling S*exp(-qT) -> None
        assert!(implied_volatility(100.0, 100.0, 100.0, 0.5, 0.05, 0.0, true).is_none());
        // Deep ITM near-expiry flat-vega call -> unidentifiable, must NOT fabricate IV
        let deep_itm_price = bs_price(100.0, 50.0, 20.0 / 365.0, 0.05, 0.0, 0.20, true);
        assert!(implied_volatility(deep_itm_price, 100.0, 50.0, 20.0 / 365.0, 0.05, 0.0, true).is_none());
    }

    #[test]
    fn options_payoff_presets_and_relative_grid_work() {
        let presets = default_options_presets(100.0);
        assert_eq!(presets.len(), 5);
        let report = analyze_options_payoff(
            &presets[0],
            Some(&presets[1]),
            41,
            &[-0.05, 0.0, 0.05],
        );
        assert_eq!(report.spot_grid.len(), 41);
        assert_eq!(report.pnl_grid.len(), 3);
        assert_eq!(report.pnl_grid[0].len(), 41);
        let rel = report.relative_pnl_grid.as_ref().unwrap();
        assert_eq!(rel.len(), 3);
        assert_eq!(rel[0].len(), 41);
        assert!(!report.breakevens.is_empty());
        assert!(!report.profit_unbounded);
        assert!(!report.loss_unbounded);
    }

    #[test]
    fn diagnose_iv_surface_passes_clean_and_catches_vertical_and_butterfly_violations() {
        let spot = 100.0;
        let t = 0.25;
        let r = 0.05;
        let q = 0.0;

        // 1. Clean flat IV surface passes with 0 violations
        let clean_obs = vec![
            IvObservation { strike: 90.0, time_to_expiry: t, implied_volatility: 0.25 },
            IvObservation { strike: 100.0, time_to_expiry: t, implied_volatility: 0.25 },
            IvObservation { strike: 110.0, time_to_expiry: t, implied_volatility: 0.25 },
        ];
        let clean_diag = diagnose_iv_surface(&clean_obs, spot, r, q);
        assert!(clean_diag.clean);
        assert_eq!(clean_diag.violation_count, 0);
        assert_eq!(clean_diag.vertical_spreads, 2);
        assert_eq!(clean_diag.butterflies, 1);

        // 2. Inject vertical spread monotonicity violation (higher strike has huge IV so C(105) > C(100))
        let vert_obs = vec![
            IvObservation { strike: 100.0, time_to_expiry: t, implied_volatility: 0.05 },
            IvObservation { strike: 105.0, time_to_expiry: t, implied_volatility: 0.90 },
        ];
        let vert_diag = diagnose_iv_surface(&vert_obs, spot, r, q);
        assert!(!vert_diag.clean);
        assert!(vert_diag.violation_count >= 1);
        assert!(
            vert_diag
                .findings
                .iter()
                .any(|f| f.kind == "vertical_spread_bounds")
        );

        // 3. Inject butterfly convexity violation (middle strike bumped up in IV)
        let bfly_obs = vec![
            IvObservation { strike: 90.0, time_to_expiry: t, implied_volatility: 0.15 },
            IvObservation { strike: 100.0, time_to_expiry: t, implied_volatility: 0.65 },
            IvObservation { strike: 110.0, time_to_expiry: t, implied_volatility: 0.15 },
        ];
        let bfly_diag = diagnose_iv_surface(&bfly_obs, spot, r, q);
        assert!(!bfly_diag.clean);
        assert!(
            bfly_diag
                .findings
                .iter()
                .any(|f| f.kind == "butterfly_convexity")
        );
        assert!(bfly_diag.model_price_note.contains("Model-price diagnostic"));
    }

    #[test]
    fn all_16_alpha_zoo_factors_are_strictly_causal_zero_lookahead() {
        let base_bars = make_synthetic_bars(80);
        let mut mutated_bars = base_bars.clone();
        let pivot = 45usize;

        // Radically mutate ALL future bars strictly after `pivot`
        for bar in &mut mutated_bars[(pivot + 1)..] {
            bar.open = dec!(9999.0);
            bar.high = dec!(12000.0);
            bar.low = dec!(100.0);
            bar.close = dec!(500.0);
            bar.volume = dec!(999999.0);
        }

        let catalog = alpha_zoo_catalog();
        assert_eq!(catalog.len(), 16);

        for meta in &catalog {
            let s_base = compute_alpha_factor_series(&meta.id, &base_bars);
            let s_mut = compute_alpha_factor_series(&meta.id, &mutated_bars);

            // Must produce a valid finite value at `pivot` (well past max warmup 21)
            assert!(
                s_base[pivot].is_some(),
                "factor {} must be defined at bar {pivot}",
                meta.id
            );
            // Every bar <= pivot MUST be bit-for-bit identical!
            for t in 0..=pivot {
                assert_eq!(
                    s_base[t], s_mut[t],
                    "LOOKAHEAD VIOLATION in factor {} at bar {t}: base={:?}, mutated={:?}",
                    meta.id, s_base[t], s_mut[t]
                );
            }
        }

        let bench = run_alpha_zoo_bench("XAUUSD", &base_bars, &FactorCostScenario::default());
        assert_eq!(bench.factors.len(), 16);
        assert!(bench.top_factor_id.is_some());
        let replay = bench.cost_replay.expect("cost replay must succeed on 80 bars");
        assert!(replay.periods > 0);
        assert!(replay.cost_drag_bps >= 0.0);
        assert!(replay.gross_return_pct >= replay.net_return_pct - 1e-6);
    }

    #[test]
    fn shared_date_comparison_and_decay_scanner_math_are_exact() {
        let a = StrategyEquitySeries {
            strategy_id: "STRAT-A".into(),
            name: "ICC Wave v1".into(),
            points: vec![
                StrategyEquityPoint { timestamp_ms: 1000, equity: 10_000.0 }, // A-only
                StrategyEquityPoint { timestamp_ms: 2000, equity: 10_000.0 },
                StrategyEquityPoint { timestamp_ms: 3000, equity: 11_000.0 },
                StrategyEquityPoint { timestamp_ms: 4000, equity: 10_450.0 }, // -5.0% DD from 11,000
                StrategyEquityPoint { timestamp_ms: 5000, equity: 11_500.0 }, // +15.0% return over shared
            ],
        };
        let b = StrategyEquitySeries {
            strategy_id: "STRAT-B".into(),
            name: "Baseline".into(),
            points: vec![
                StrategyEquityPoint { timestamp_ms: 2000, equity: 20_000.0 },
                StrategyEquityPoint { timestamp_ms: 3000, equity: 21_000.0 },
                StrategyEquityPoint { timestamp_ms: 4000, equity: 18_900.0 }, // -10.0% DD from 21,000
                StrategyEquityPoint { timestamp_ms: 5000, equity: 21_000.0 }, // +5.0% return over shared
                StrategyEquityPoint { timestamp_ms: 6000, equity: 25_000.0 }, // B-only
            ],
        };

        let cmp = compare_strategies_shared_dates(&a, &b, None, None);
        assert_eq!(cmp.aligned_points, 4);
        assert_eq!(cmp.start_timestamp_ms, Some(2000));
        assert_eq!(cmp.end_timestamp_ms, Some(5000));
        assert!((cmp.strategy_a.period_return_pct - 15.0).abs() < 1e-6);
        assert!((cmp.strategy_b.period_return_pct - 5.0).abs() < 1e-6);
        assert!((cmp.return_gap_pp - 10.0).abs() < 1e-6);
        assert!((cmp.strategy_a.max_drawdown_pct - (-5.0)).abs() < 1e-6);
        assert!((cmp.strategy_b.max_drawdown_pct - (-10.0)).abs() < 1e-6);
        assert!((cmp.max_drawdown_gap_pp - 5.0).abs() < 1e-6);
        assert_eq!(cmp.normalized_curve[0].normalized_a, 100.0);
        assert_eq!(cmp.normalized_curve[0].normalized_b, 100.0);

        // Sub-window slice [1..=3] on shared dates (timestamps 3000..=5000)
        let sub = compare_strategies_shared_dates(&a, &b, Some(1), Some(3));
        assert_eq!(sub.aligned_points, 3);
        assert_eq!(sub.start_timestamp_ms, Some(3000));
        assert_eq!(sub.end_timestamp_ms, Some(5000));

        // Decay scanner: strong early uptrend followed by noisy reversal -> DECAYING / PAUSED_DECAY
        let mut decaying_curve = Vec::new();
        let mut eq = 10_000.0;
        for i in 0..24 {
            let mult = if i < 14 {
                if i % 2 == 0 { 1.018 } else { 1.007 }
            } else if i % 2 == 0 {
                0.982
            } else {
                0.991
            };
            eq *= mult;
            decaying_curve.push(eq);
        }
        let decay = scan_strategy_decay("STRAT-DECAY", "Fading Edge", &decaying_curve);
        assert_eq!(decay.status, DecayStatus::Decaying);
        assert_eq!(decay.recommendation_gate, DecayRecommendationGate::PausedDecay);
        assert!(decay.recent_window_sharpe < 0.0);

        // Healthy consistent uptrend -> HEALTHY / RECOMMENDABLE
        let mut healthy_curve = Vec::new();
        let mut eq_h = 10_000.0;
        for i in 0..24 {
            eq_h *= if i % 2 == 0 { 1.014 } else { 1.005 };
            healthy_curve.push(eq_h);
        }
        let healthy = scan_strategy_decay("STRAT-HEALTHY", "Steady Edge", &healthy_curve);
        assert_eq!(healthy.status, DecayStatus::Healthy);
        assert_eq!(healthy.recommendation_gate, DecayRecommendationGate::Recommendable);
        assert!(healthy.edge_retention_ratio > 0.70);
    }

    #[test]
    fn shadow_account_replay_quantifies_behavioral_alpha_fees_and_risk_cap() {
        let trades = vec![
            // 1. Clean ICC winner: KEPT (+$300 gross - $5 fees = +$295 net, +3.0R)
            ShadowTradeInput {
                trade_id: "T1".into(),
                timestamp: 1000,
                symbol: "XAUUSD".into(),
                side: "BUY".into(),
                session: "NEW_YORK_OPEN".into(),
                entry_price: 2650.0,
                stop_price: 2645.0,
                exit_price: 2665.0,
                size: 1.0,
                pnl_usd: 300.0,
                r_multiple: 3.0,
                fees_usd: 5.0,
                mistake_tags: vec![],
                rule_aligned: true,
            },
            // 2. Revenge trade in off-session: FILTERED_OUT (-$200 gross - $8 fees = -$208 net, -2.0R)
            ShadowTradeInput {
                trade_id: "T2".into(),
                timestamp: 2000,
                symbol: "XAUUSD".into(),
                side: "SELL".into(),
                session: "OFF_SESSION".into(),
                entry_price: 2660.0,
                stop_price: 2665.0,
                exit_price: 2670.0,
                size: 1.0,
                pnl_usd: -200.0,
                r_multiple: -2.0,
                fees_usd: 8.0,
                mistake_tags: vec!["REVENGE_TRADE".into()],
                rule_aligned: false,
            },
            // 3. Compliant trade but widened stop to -2.0R (-$200 gross, $5 fees) -> RISK_CAPPED to -1.0R (-$100 gross, $5 fees)
            ShadowTradeInput {
                trade_id: "T3".into(),
                timestamp: 3000,
                symbol: "MNQ".into(),
                side: "BUY".into(),
                session: "LONDON_OPEN".into(),
                entry_price: 21000.0,
                stop_price: 20990.0,
                exit_price: 20980.0,
                size: 1.0,
                pnl_usd: -200.0,
                r_multiple: -2.0,
                fees_usd: 5.0,
                mistake_tags: vec![],
                rule_aligned: true,
            },
        ];

        let rep = run_shadow_account_replay(&trades, 10_000.0);
        assert_eq!(rep.total_trades, 3);
        assert_eq!(rep.kept_trades, 1);
        assert_eq!(rep.filtered_trades, 1);
        assert_eq!(rep.risk_capped_trades, 1);

        // Actual net: (300 - 5) + (-200 - 8) + (-200 - 5) = 295 - 208 - 205 = -118.0
        // Shadow net: (300 - 5) + 0 + (-100 - 5) = 295 - 105 = +190.0
        // Behavioral alpha: 190.0 - (-118.0) = +308.0
        assert!((rep.actual_net_pnl - (-118.0)).abs() < 1e-6);
        assert!((rep.shadow_net_pnl - 190.0).abs() < 1e-6);
        assert!((rep.behavioral_alpha_usd - 308.0).abs() < 1e-6);
        // Actual R: 3.0 - 2.0 - 2.0 = -1.0; Shadow R: 3.0 + 0.0 - 1.0 = +2.0 -> delta = +3.0R
        assert!((rep.behavioral_alpha_r - 3.0).abs() < 1e-6);
        // Fees saved: $8.0 from filtered trade T2
        assert!((rep.actual_fees - 18.0).abs() < 1e-6);
        assert!((rep.shadow_fees - 10.0).abs() < 1e-6);
        assert!((rep.fees_saved_usd - 8.0).abs() < 1e-6);
        assert!((rep.shadow_win_rate - 0.5).abs() < 1e-6);
        assert!(rep.shadow_max_dd_pct > rep.actual_max_dd_pct);
        assert!(!rep.top_behavioral_leaks.is_empty());
        assert_eq!(rep.trade_diffs[0].action, ShadowTradeAction::Kept);
        assert_eq!(rep.trade_diffs[1].action, ShadowTradeAction::FilteredOut);
        assert_eq!(rep.trade_diffs[2].action, ShadowTradeAction::RiskCapped);
    }
}
