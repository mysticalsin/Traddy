//! Vibe-Trading Institutional Upgrade REST API & Shared MCP Engine Execution Layer.
//!
//! Wires pure-Rust quantitative analytics (`traddy-strategy::vibe_quant`,
//! `traddy-risk::portfolio_xray`) and the tenant-isolated multi-agent committee &
//! scheduled brief store (`crate::vibe_desk`) into `traddy-supervisor` and `traddy-mcp`.
//!
//! Safety & architecture invariants:
//! - Heavy compute is offloaded to `tokio::task::spawn_blocking`; `lock_state` is never held
//!   across multi-bar analytics or backtests.
//! - Multi-tenant isolation: every Desk & Schedule endpoint keys strictly by `ctx.tenant_id`
//!   against the tenant-scoped `SupervisorEngine::desk_store`.
//! - Journal Shadow Account strictly segregates `simulated`, `paper`, and `actual` streams.
//! - Live order execution is structurally barred off MCP (`live_orders_barred_off_mcp: true`).

use crate::vibe_desk::{
    list_desk_presets, list_research_playbooks, validate_preset_name, AlertRule, AlertTriggerKind,
    DeliveryChannel, DeskRunContext,
};
use crate::{
    build_live_account_state, lock_state, resolve_canonical_twin_symbol, EnterpriseContext,
    EnterpriseRuntime, SharedSupervisor, SupervisorEngine, TenantState,
};
use axum::{
    extract::Query,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use traddy_domain::{Candle, SessionKind, Side, Timeframe};
use traddy_indicators::compute_microstructure_footprint;
use traddy_market_data::resample_causal;
use traddy_memory::RecallQuery;
use traddy_paper_broker::OrderType;
use traddy_replay::{
    run_deterministic_backtest, run_research_ablation_matrix_excluding_holdout, SimulationCostModel,
};
use traddy_risk::portfolio_xray::{
    brinson_fachler, carino_link, compute_correlation_regime_matrix, compute_portfolio_risk_xray,
    parametric_var, propose_portfolio_rebalance, run_var_backtest, AssetReturnSeries, BaselZone,
    BrinsonResult, CorrelationRegimeReport, LinkedAttribution, PortfolioRiskXray,
    RebalanceProposalReport, VarBacktestReport,
};
use traddy_risk::{evaluate_funded_account_health, RiskDecision, RiskGate, TradeIntent};
use traddy_strategy::confluence::AblationMode;
use traddy_strategy::evolution::{
    block_bootstrap_monte_carlo, compute_cscv_pbo, compute_deflated_sharpe_ratio,
};
use traddy_strategy::ide::{compile_to_pine_v6, compile_to_rust_research};
use traddy_strategy::vibe_quant::{
    alpha_zoo_catalog, analyze_options_payoff, compare_strategies_shared_dates,
    default_options_presets, diagnose_iv_surface, run_alpha_zoo_bench, run_shadow_account_replay,
    scan_strategy_decay, AlphaZooReport, FactorCostScenario, IvObservation, IvSurfaceDiagnostics,
    OptionsPayoffReport, OptionsStrategySpec, ShadowAccountReport, ShadowTradeInput,
    StrategyComparisonReport, StrategyDecayReport, StrategyEquityPoint, StrategyEquitySeries,
};

const DEFAULT_CONFIDENCE: f64 = 0.95;
const DEFAULT_RISK_FREE_RATE: f64 = 0.045;
const DEFAULT_DIVIDEND_YIELD: f64 = 0.0;
const DEFAULT_SPOT_FALLBACK: f64 = 2700.0;
const DEFAULT_CORR_RECENT_WINDOW: usize = 40;
const DEFAULT_VAR_ROLLING_WINDOW: usize = 20;
const DEFAULT_PERIODS_PER_YEAR: f64 = 252.0;

/// Mounts all Vibe-Trading upgrade REST API routes inside the authenticated, tenant-scoped router.
pub fn routes() -> Router<Arc<EnterpriseRuntime>> {
    Router::new()
        .route("/api/risk/xray", get(get_risk_xray).post(post_risk_xray))
        .route("/api/risk/correlations", get(get_risk_correlations))
        .route(
            "/api/risk/attribution",
            get(get_risk_attribution).post(post_risk_attribution),
        )
        .route("/api/portfolio/rebalance", post(post_portfolio_rebalance))
        .route("/api/openapi.json", get(get_openapi_spec))
        .route("/api/options/lab", get(get_options_lab))
        .route("/api/options/payoff", post(post_options_payoff))
        .route(
            "/api/options/iv-diagnostics",
            post(post_options_iv_diagnostics),
        )
        .route("/api/alpha/zoo", get(get_alpha_zoo))
        .route("/api/alpha/bench", post(post_alpha_bench))
        .route("/api/strategy/compare", get(get_strategy_compare))
        .route("/api/journal/shadow", get(get_journal_shadow))
        .route("/api/desk/presets", get(get_desk_presets))
        .route("/api/desk/runs", get(get_desk_runs))
        .route("/api/desk/run", post(post_desk_run))
        .route("/api/schedule/state", get(get_schedule_state))
        .route("/api/schedule/playbooks/run", post(post_schedule_playbook_run))
        .route("/api/schedule/alerts", post(post_schedule_alert))
        .route(
            "/api/schedule/alerts/evaluate",
            post(post_schedule_alerts_evaluate),
        )
        .route("/api/mcp/manifest", get(get_mcp_manifest))
        .merge(crate::live_intel::routes())
}

// ============================================================================
// Shared Pure-Rust Computation Helpers (reused by both REST API and traddy-mcp)
// ============================================================================

/// Preferred deterministic ordering of Traddy multi-asset symbols.
const PREFERRED_SYMBOL_ORDER: [&str; 10] = [
    "XAUUSD", "XAGUSD", "EURUSD", "GBPUSD", "USDJPY", "US30", "MNQ", "NAS100", "SPX500", "BTCUSD",
];

fn default_desk_weight(symbol: &str) -> f64 {
    match symbol {
        "XAUUSD" => 0.30,
        "EURUSD" => 0.15,
        "XAGUSD" => 0.15,
        "USDJPY" => -0.15,
        "US30" => 0.25,
        "NAS100" | "MNQ" => 0.25,
        "BTCUSD" => 0.10,
        "GBPUSD" => 0.05,
        "SPX500" => 0.05,
        _ => 0.05,
    }
}

/// Extracts strictly causal research bars (M15 if >= 40 bars, else M5) for a symbol.
pub fn extract_research_bars_m15_or_m5(bars_m5: &[Candle]) -> Vec<Candle> {
    let m15 = resample_causal(bars_m5, Timeframe::M15);
    if m15.len() >= 40 {
        m15
    } else {
        bars_m5.to_vec()
    }
}

fn close_to_close_returns(bars: &[Candle]) -> Vec<f64> {
    let mut out = Vec::with_capacity(bars.len().saturating_sub(1));
    for w in bars.windows(2) {
        let c0 = w[0].close.to_f64().unwrap_or(0.0);
        let c1 = w[1].close.to_f64().unwrap_or(0.0);
        if c0.is_finite() && c1.is_finite() && c0 > 0.0 {
            let r = (c1 - c0) / c0;
            if r.is_finite() {
                out.push(r);
            }
        }
    }
    out
}

/// Snapshot of multi-asset bar return series cloned out of `SupervisorEngine` under a short lock.
pub fn snapshot_multi_asset_returns(guard: &SupervisorEngine) -> Vec<(String, Vec<f64>)> {
    let mut keys: Vec<String> = guard.twins.keys().cloned().collect();
    keys.sort_by(|a, b| {
        let pa = PREFERRED_SYMBOL_ORDER
            .iter()
            .position(|&s| s == a.as_str())
            .unwrap_or(usize::MAX);
        let pb = PREFERRED_SYMBOL_ORDER
            .iter()
            .position(|&s| s == b.as_str())
            .unwrap_or(usize::MAX);
        pa.cmp(&pb).then_with(|| a.cmp(b))
    });

    let mut out = Vec::with_capacity(keys.len());
    for sym in keys {
        if let Some(twin) = guard.twins.get(&sym) {
            let research_m5 = twin.research_bars_excluding_holdout(0.20);
            let bars = extract_research_bars_m15_or_m5(research_m5);
            let returns = close_to_close_returns(&bars);
            if !returns.is_empty() {
                out.push((sym, returns));
            }
        }
    }
    out
}

#[derive(Debug, Clone, Serialize)]
pub struct RiskXrayBundle {
    pub xray: PortfolioRiskXray,
    pub var_backtest: VarBacktestReport,
    pub correlations: CorrelationRegimeReport,
    pub active_weights: BTreeMap<String, f64>,
    pub symbols: Vec<String>,
    pub provenance: String,
}

/// Computes Portfolio Risk X-Ray, rolling 20-bar parametric VaR backtest, and 40-bar correlation matrix.
pub fn compute_risk_xray_bundle(
    series: &[(String, Vec<f64>)],
    custom_weights: Option<&HashMap<String, f64>>,
    confidence: f64,
) -> RiskXrayBundle {
    let conf = if confidence.is_finite() && confidence > 0.0 && confidence < 1.0 {
        confidence
    } else {
        DEFAULT_CONFIDENCE
    };

    let normalized_custom: Option<HashMap<String, f64>> = custom_weights.map(|w| {
        w.iter()
            .map(|(k, v)| (k.trim().to_ascii_uppercase(), *v))
            .collect()
    });

    let mut active_weights = BTreeMap::new();
    let mut assets = Vec::with_capacity(series.len());
    let mut symbols = Vec::with_capacity(series.len());

    for (sym, rets) in series {
        let weight = match &normalized_custom {
            Some(map) => map.get(sym).copied().unwrap_or(0.0),
            None => default_desk_weight(sym),
        };
        symbols.push(sym.clone());
        if weight.is_finite() && weight != 0.0 {
            active_weights.insert(sym.clone(), weight);
        }
        assets.push(AssetReturnSeries {
            symbol: sym.clone(),
            weight,
            returns: rets.clone(),
        });
    }

    let xray = compute_portfolio_risk_xray(&assets, conf, DEFAULT_PERIODS_PER_YEAR);

    // Build aligned active portfolio returns for rolling 20-bar parametric VaR backtest.
    let active_assets: Vec<&AssetReturnSeries> = assets
        .iter()
        .filter(|a| a.weight.is_finite() && a.weight != 0.0)
        .collect();
    let min_len = active_assets
        .iter()
        .map(|a| a.returns.len())
        .min()
        .unwrap_or(0);
    let mut port_returns = Vec::with_capacity(min_len);
    for t in 0..min_len {
        let mut rp = 0.0_f64;
        let mut ok = true;
        for a in &active_assets {
            match a.returns.get(t).copied() {
                Some(r) if r.is_finite() => rp += a.weight * r,
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && rp.is_finite() {
            port_returns.push(rp);
        }
    }

    let mut realized: Vec<Option<f64>> = Vec::new();
    let mut forecasts: Vec<Option<f64>> = Vec::new();
    if port_returns.len() > DEFAULT_VAR_ROLLING_WINDOW {
        for t in DEFAULT_VAR_ROLLING_WINDOW..port_returns.len() {
            let window = &port_returns[t - DEFAULT_VAR_ROLLING_WINDOW..t];
            forecasts.push(parametric_var(window, conf));
            realized.push(Some(port_returns[t]));
        }
    }

    let var_backtest = run_var_backtest(&realized, &forecasts, conf);
    let correlations = compute_correlation_regime_matrix(series, DEFAULT_CORR_RECENT_WINDOW);

    RiskXrayBundle {
        xray,
        var_backtest,
        correlations,
        active_weights,
        symbols,
        provenance: "SYNTHETIC_MULTI_ASSET_BASKET".to_string(),
    }
}

fn round_option_strike(spot: f64, mult: f64) -> f64 {
    let raw = spot * mult;
    if spot >= 500.0 {
        (raw / 5.0).round() * 5.0
    } else if spot >= 50.0 {
        raw.round()
    } else {
        (raw * 2.0).round() / 2.0
    }
}

/// Builds a realistic 2-expiry arbitrage-free IV surface sample around `spot`
/// (1 clean near-term expiry + 1 medium-term expiry with a gentle smile).
pub fn default_iv_observations(spot: f64) -> Vec<IvObservation> {
    let s = if spot.is_finite() && spot > 0.0 {
        spot
    } else {
        DEFAULT_SPOT_FALLBACK
    };
    let mults = [0.90, 0.95, 1.00, 1.05, 1.10];
    let near_t = 30.0 / 365.0;
    let far_t = 90.0 / 365.0;
    let near_ivs = [0.245, 0.240, 0.236, 0.238, 0.244];
    let far_ivs = [0.235, 0.230, 0.226, 0.228, 0.233];

    let mut obs = Vec::with_capacity(mults.len() * 2);
    for (&m, &iv) in mults.iter().zip(near_ivs.iter()) {
        obs.push(IvObservation {
            strike: round_option_strike(s, m),
            time_to_expiry: near_t,
            implied_volatility: iv,
        });
    }
    for (&m, &iv) in mults.iter().zip(far_ivs.iter()) {
        obs.push(IvObservation {
            strike: round_option_strike(s, m),
            time_to_expiry: far_t,
            implied_volatility: iv,
        });
    }
    obs
}

#[derive(Debug, Clone, Serialize)]
pub struct StrategyMeta {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StrategyCompareBundle {
    pub symbol: String,
    pub available_strategies: Vec<StrategyMeta>,
    pub strategy_a_id: String,
    pub strategy_b_id: String,
    pub total_shared_bars: usize,
    pub comparison: StrategyComparisonReport,
    pub decay_reports: Vec<StrategyDecayReport>,
}

/// Builds 4 strictly causal, zero-fabrication strategy equity curves over shared bar timestamps
/// for `symbol`, runs shared-date comparison on `(a_id, b_id)` and decay scans on all 4.
pub fn compute_strategy_compare_bundle(
    symbol: &str,
    research_m5: &[Candle],
    wave_cfg: traddy_domain::WaveConfig,
    a_id: &str,
    b_id: &str,
    start_idx: Option<usize>,
    end_idx: Option<usize>,
) -> StrategyCompareBundle {
    let shared_bars = extract_research_bars_m15_or_m5(research_m5);
    let cost = SimulationCostModel::default();
    let bt = run_deterministic_backtest(
        symbol,
        research_m5,
        dec!(100000),
        &cost,
        AblationMode::ConfluenceFull,
        wave_cfg,
    );

    let start_eq = 100_000.0_f64;

    // 1. icc_canonical: cumulative realized PnL from deterministic ICC backtest mapped causally onto shared bar timestamps.
    let mut icc_trades: Vec<(i64, f64)> = bt
        .trades
        .iter()
        .map(|t| (t.exit_time_ms, t.net_pnl_usd.to_f64().unwrap_or(0.0)))
        .collect();
    icc_trades.sort_by_key(|(ts, _)| *ts);

    let mut icc_points = Vec::with_capacity(shared_bars.len());
    let mut trade_cursor = 0usize;
    let mut realized_pnl = 0.0_f64;
    for bar in &shared_bars {
        while trade_cursor < icc_trades.len() && icc_trades[trade_cursor].0 <= bar.close_time_ms {
            realized_pnl += icc_trades[trade_cursor].1;
            trade_cursor += 1;
        }
        icc_points.push(StrategyEquityPoint {
            timestamp_ms: bar.close_time_ms,
            equity: (start_eq + realized_pnl).max(1.0),
        });
    }

    // Extract closes for causal baseline strategies (zero lookahead: position decided at t-1, earned on t-1 -> t).
    let closes: Vec<f64> = shared_bars
        .iter()
        .map(|b| b.close.to_f64().unwrap_or(0.0))
        .collect();

    // 2. trend_baseline: causal EMA(10) vs EMA(30) crossover with 5 bps transaction cost per unit turnover.
    let mut trend_points = Vec::with_capacity(shared_bars.len());
    let mut ema_fast = closes.first().copied().unwrap_or(1.0);
    let mut ema_slow = ema_fast;
    let alpha_fast = 2.0 / (10.0 + 1.0);
    let alpha_slow = 2.0 / (30.0 + 1.0);
    let mut trend_pos = 0.0_f64;
    let mut trend_eq = start_eq;

    // 3. mean_reversion: causal 20-bar z-score mean reversion with 5 bps transaction cost.
    let mut mr_points = Vec::with_capacity(shared_bars.len());
    let mut mr_pos = 0.0_f64;
    let mut mr_eq = start_eq;

    // 4. buy_and_hold: passive 1.0 long from bar 0.
    let mut bh_points = Vec::with_capacity(shared_bars.len());
    let mut bh_eq = start_eq;

    let cost_per_turn = 5.0 / 10_000.0;

    for (i, bar) in shared_bars.iter().enumerate() {
        if i > 0 {
            let c_prev = closes[i - 1];
            let c_curr = closes[i];
            let r = if c_prev.is_finite() && c_curr.is_finite() && c_prev > 0.0 {
                (c_curr - c_prev) / c_prev
            } else {
                0.0
            };

            // Causal target position from bar i-1 state:
            let next_trend_pos = if i >= 10 {
                if ema_fast > ema_slow {
                    1.0
                } else if ema_fast < ema_slow {
                    -1.0
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let trend_turn = (next_trend_pos - trend_pos).abs();
            let trend_r = next_trend_pos * r - trend_turn * cost_per_turn;
            trend_eq = (trend_eq * (1.0 + trend_r).max(1e-6)).max(1.0);
            trend_pos = next_trend_pos;

            let next_mr_pos = if i >= 20 {
                let win = &closes[i - 20..i];
                let mean = win.iter().sum::<f64>() / (win.len() as f64);
                let var = win
                    .iter()
                    .map(|x| {
                        let d = *x - mean;
                        d * d
                    })
                    .sum::<f64>()
                    / ((win.len() - 1) as f64);
                let std = var.sqrt();
                if std > 1e-12 {
                    let z = (c_prev - mean) / std;
                    if z < -1.0 {
                        1.0
                    } else if z > 1.0 {
                        -1.0
                    } else {
                        0.0
                    }
                } else {
                    0.0
                }
            } else {
                0.0
            };
            let mr_turn = (next_mr_pos - mr_pos).abs();
            let mr_r = next_mr_pos * r - mr_turn * cost_per_turn;
            mr_eq = (mr_eq * (1.0 + mr_r).max(1e-6)).max(1.0);
            mr_pos = next_mr_pos;

            bh_eq = (bh_eq * (1.0 + r).max(1e-6)).max(1.0);

            if c_curr.is_finite() && c_curr > 0.0 {
                ema_fast = alpha_fast * c_curr + (1.0 - alpha_fast) * ema_fast;
                ema_slow = alpha_slow * c_curr + (1.0 - alpha_slow) * ema_slow;
            }
        }

        trend_points.push(StrategyEquityPoint {
            timestamp_ms: bar.close_time_ms,
            equity: trend_eq,
        });
        mr_points.push(StrategyEquityPoint {
            timestamp_ms: bar.close_time_ms,
            equity: mr_eq,
        });
        bh_points.push(StrategyEquityPoint {
            timestamp_ms: bar.close_time_ms,
            equity: bh_eq,
        });
    }

    let all_series = [
        StrategyEquitySeries {
            strategy_id: "icc_canonical".to_string(),
            name: "ICC Canonical (15m BOS + FVG + 5m CHoCH)".to_string(),
            points: icc_points,
        },
        StrategyEquitySeries {
            strategy_id: "trend_baseline".to_string(),
            name: "Causal EMA Trend Baseline (10/30)".to_string(),
            points: trend_points,
        },
        StrategyEquitySeries {
            strategy_id: "mean_reversion".to_string(),
            name: "Causal Z-Score Mean Reversion (20-bar)".to_string(),
            points: mr_points,
        },
        StrategyEquitySeries {
            strategy_id: "buy_and_hold".to_string(),
            name: "Buy & Hold Benchmark".to_string(),
            points: bh_points,
        },
    ];

    let available_strategies: Vec<StrategyMeta> = all_series
        .iter()
        .map(|s| StrategyMeta {
            id: s.strategy_id.clone(),
            name: s.name.clone(),
        })
        .collect();

    let series_a = all_series
        .iter()
        .find(|s| s.strategy_id.eq_ignore_ascii_case(a_id))
        .unwrap_or(&all_series[0]);
    let series_b = all_series
        .iter()
        .find(|s| s.strategy_id.eq_ignore_ascii_case(b_id))
        .unwrap_or(&all_series[1]);

    let comparison = compare_strategies_shared_dates(series_a, series_b, start_idx, end_idx);
    let decay_reports: Vec<StrategyDecayReport> = all_series
        .iter()
        .map(|s| {
            let eq: Vec<f64> = s.points.iter().map(|p| p.equity).collect();
            scan_strategy_decay(&s.strategy_id, &s.name, &eq)
        })
        .collect();

    StrategyCompareBundle {
        symbol: symbol.to_string(),
        available_strategies,
        strategy_a_id: series_a.strategy_id.clone(),
        strategy_b_id: series_b.strategy_id.clone(),
        total_shared_bars: shared_bars.len(),
        comparison,
        decay_reports,
    }
}

fn parse_timestamp_ms(raw: &str) -> i64 {
    if let Ok(ms) = raw.trim().parse::<i64>() {
        return ms;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw.trim()) {
        return dt.timestamp_millis();
    }
    0
}

/// Strictly segregated shadow-account trade collector (NEVER mixes `simulated`, `paper`, and `actual`).
pub fn compute_shadow_account_for_stream(
    symbol: &str,
    stream: &str,
    research_m5: Vec<Candle>,
    wave_cfg: traddy_domain::WaveConfig,
    paper_trades: Vec<traddy_paper_broker::PaperClosedTrade>,
    actual_fills: Vec<crate::ActualBrokerFill>,
    annotations: HashMap<String, crate::TradeAnnotation>,
) -> Result<ShadowAccountReport, String> {
    let inputs: Vec<ShadowTradeInput> = match stream {
        "simulated" => {
            let cost = SimulationCostModel::default();
            let bt = run_deterministic_backtest(
                symbol,
                &research_m5,
                dec!(100000),
                &cost,
                AblationMode::ConfluenceFull,
                wave_cfg,
            );
            bt.trades
                .into_iter()
                .map(|t| {
                    let mut tags = t.tags.clone();
                    if let Some(ann) = annotations.get(&t.trade_id) {
                        tags.extend(ann.mistake_tags.clone());
                    }
                    if t.session == SessionKind::OffSession
                        && !tags.iter().any(|x| x.eq_ignore_ascii_case("OFF_SESSION"))
                    {
                        tags.push("OFF_SESSION".to_string());
                    }
                    ShadowTradeInput {
                        trade_id: t.trade_id,
                        timestamp: t.exit_time_ms,
                        symbol: t.symbol,
                        side: format!("{:?}", t.side).to_ascii_uppercase(),
                        session: format!("{:?}", t.session).to_ascii_uppercase(),
                        entry_price: t.entry_price.to_f64().unwrap_or(0.0),
                        stop_price: t.stop_loss.to_f64().unwrap_or(0.0),
                        exit_price: t.exit_price.to_f64().unwrap_or(0.0),
                        size: t.quantity.to_f64().unwrap_or(0.0),
                        pnl_usd: t.gross_pnl_usd.to_f64().unwrap_or(0.0),
                        r_multiple: t.r_multiple,
                        fees_usd: t.costs_usd.to_f64().unwrap_or(0.0).max(0.0),
                        rule_aligned: !t.source_rule_ids.is_empty(),
                        mistake_tags: tags,
                    }
                })
                .collect()
        }
        "paper" => paper_trades
            .into_iter()
            .filter(|t| {
                symbol.eq_ignore_ascii_case("ALL") || t.symbol.eq_ignore_ascii_case(symbol)
            })
            .map(|t| {
                let mut tags = Vec::new();
                if let Some(ann) = annotations.get(&t.trade_id) {
                    tags.extend(ann.mistake_tags.clone());
                }
                let session = traddy_domain::classify_session(t.entry_time_ms);
                ShadowTradeInput {
                    trade_id: t.trade_id,
                    timestamp: t.exit_time_ms,
                    symbol: t.symbol,
                    side: format!("{:?}", t.side).to_ascii_uppercase(),
                    session: format!("{session:?}").to_ascii_uppercase(),
                    entry_price: t.entry_price.to_f64().unwrap_or(0.0),
                    stop_price: t.stop_loss.to_f64().unwrap_or(0.0),
                    exit_price: t.exit_price.to_f64().unwrap_or(0.0),
                    size: t.quantity.to_f64().unwrap_or(0.0),
                    pnl_usd: t.gross_pnl_usd.to_f64().unwrap_or(0.0),
                    r_multiple: t.r_multiple,
                    fees_usd: t.costs_usd.to_f64().unwrap_or(0.0).max(0.0),
                    rule_aligned: tags.is_empty(),
                    mistake_tags: tags,
                }
            })
            .collect(),
        "actual" => actual_fills
            .into_iter()
            .filter(|f| {
                symbol.eq_ignore_ascii_case("ALL") || f.symbol.eq_ignore_ascii_case(symbol)
            })
            .map(|f| {
                let mut tags = Vec::new();
                if let Some(ann) = annotations.get(&f.fill_id) {
                    tags.extend(ann.mistake_tags.clone());
                }
                let ts = parse_timestamp_ms(&f.timestamp);
                let session = if ts > 0 {
                    traddy_domain::classify_session(ts)
                } else {
                    SessionKind::NewYorkOpen
                };
                let fees = f.commission_usd.to_f64().unwrap_or(0.0).max(0.0);
                let net = f.net_pnl_usd.to_f64().unwrap_or(0.0);
                let gross = net + fees;
                // Estimate R-multiple relative to 0.5% ($500) unit risk on $100k reference equity.
                let r_est = net / 500.0;
                ShadowTradeInput {
                    trade_id: f.fill_id,
                    timestamp: ts,
                    symbol: f.symbol,
                    side: f.side.to_ascii_uppercase(),
                    session: format!("{session:?}").to_ascii_uppercase(),
                    entry_price: f.entry_price.to_f64().unwrap_or(0.0),
                    stop_price: f.entry_price.to_f64().unwrap_or(0.0),
                    exit_price: f.exit_price.to_f64().unwrap_or(0.0),
                    size: f.quantity.to_f64().unwrap_or(0.0),
                    pnl_usd: gross,
                    r_multiple: r_est,
                    fees_usd: fees,
                    rule_aligned: tags.is_empty(),
                    mistake_tags: tags,
                }
            })
            .collect(),
        other => {
            return Err(format!(
                "unsupported journal stream '{other}': expected one of simulated, paper, actual"
            ));
        }
    };

    Ok(run_shadow_account_replay(&inputs, 100_000.0))
}

/// Captures minimal inputs needed to build a live `DeskRunContext` off-lock.
struct DeskContextInputs {
    symbol: String,
    bias: String,
    score: f64,
    verdict: String,
    funded_dd_headroom_pct: f64,
    macro_regime: String,
    multi_asset_returns: Vec<(String, Vec<f64>)>,
    all_bars: Vec<Candle>,
    research_bars: Vec<Candle>,
    wave_cfg: traddy_domain::WaveConfig,
    annotations: HashMap<String, crate::TradeAnnotation>,
}

fn snapshot_desk_context_inputs(
    guard: &SupervisorEngine,
    requested_symbol: Option<&str>,
) -> Result<DeskContextInputs, (StatusCode, Json<serde_json::Value>)> {
    let symbol = resolve_canonical_twin_symbol(guard, requested_symbol)?;
    let pipe = guard.evaluate_current_pipeline(&symbol);
    let twin = guard.twins.get(&symbol).ok_or_else(|| {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(serde_json::json!({ "error": format!("No active twin for {symbol}") })),
        )
    })?;

    let bias = format!("{:?}", pipe.snapshot.htf_bias).to_ascii_uppercase();
    let score = pipe.snapshot.confluence.diagnostic_score;
    let verdict = if pipe.adversarial.veto_count > 0 {
        "VETO".to_string()
    } else {
        format!("{:?}", pipe.snapshot.confluence.posture).to_ascii_uppercase()
    };

    let acc = build_live_account_state(guard, &guard.active_account_id, twin.virtual_clock_ms);
    let funded_dd_headroom_pct = guard
        .funded_accounts
        .get(&guard.active_account_id)
        .and_then(|pol| {
            let health = evaluate_funded_account_health(&acc, pol);
            health
                .drawdown_used_pct
                .and_then(|u| u.to_f64())
                .map(|used| (100.0 - used).clamp(0.0, 100.0))
        })
        .unwrap_or(100.0);

    let has_high_news = pipe.snapshot.active_news_context.iter().any(|s| {
        let up = s.to_ascii_uppercase();
        up.contains("CPI")
            || up.contains("FOMC")
            || up.contains("NFP")
            || up.contains("HIGH")
            || up.contains("TEMPETE")
    });
    let macro_regime = if has_high_news {
        "HIGH_VOL_EVENT".to_string()
    } else {
        "CALM".to_string()
    };

    Ok(DeskContextInputs {
        symbol,
        bias,
        score,
        verdict,
        funded_dd_headroom_pct,
        macro_regime,
        multi_asset_returns: snapshot_multi_asset_returns(guard),
        all_bars: twin.all_m5_bars_for_sealed_audit().to_vec(),
        research_bars: twin.research_bars_excluding_holdout(0.20).to_vec(),
        wave_cfg: guard.wave_config.clone(),
        annotations: guard.journal_annotations.clone(),
    })
}

fn compute_live_desk_context(inputs: DeskContextInputs) -> DeskRunContext {
    let xray_bundle =
        compute_risk_xray_bundle(&inputs.multi_asset_returns, None, DEFAULT_CONFIDENCE);
    let var_status = match xray_bundle
        .var_backtest
        .traffic_light
        .as_ref()
        .map(|t| t.zone)
    {
        Some(BaselZone::Green) => "GREEN",
        Some(BaselZone::Yellow) => "YELLOW",
        Some(BaselZone::Red) => "RED",
        None => "YELLOW",
    }
    .to_string();
    let correlation_stress = xray_bundle
        .correlations
        .recent_stress_index
        .or(xray_bundle.correlations.baseline_stress_index)
        .unwrap_or(0.35);

    let cost = SimulationCostModel::default();
    let (ablation_matrix, _) = run_research_ablation_matrix_excluding_holdout(
        &inputs.symbol,
        &inputs.all_bars,
        3,
        0.20,
        12,
        6,
        dec!(100000),
        &cost,
        inputs.wave_cfg.clone(),
    );
    let primary_r: Vec<f64> = ablation_matrix
        .iter()
        .find(|r| r.ablation_mode == AblationMode::ConfluenceFull)
        .map(|r| r.trades.iter().map(|t| t.r_multiple).collect())
        .unwrap_or_default();
    let dsr_report = compute_deflated_sharpe_ratio(&primary_r, ablation_matrix.len().max(1), None);

    let candidate_streams: Vec<Vec<f64>> = ablation_matrix
        .iter()
        .map(|r| r.trades.iter().map(|t| t.r_multiple).collect())
        .collect();
    let pbo_report = compute_cscv_pbo(&candidate_streams, 8);

    let shadow_report = compute_shadow_account_for_stream(
        &inputs.symbol,
        "simulated",
        inputs.research_bars,
        inputs.wave_cfg,
        Vec::new(),
        Vec::new(),
        inputs.annotations,
    )
    .ok();
    let behavioral_alpha_usd = shadow_report
        .map(|r| r.behavioral_alpha_usd)
        .unwrap_or(0.0);

    DeskRunContext {
        symbol: inputs.symbol,
        bias: inputs.bias,
        score: inputs.score,
        verdict: inputs.verdict,
        dsr: dsr_report.deflated_sharpe_dsr,
        pbo: pbo_report.pbo,
        var_status,
        correlation_stress,
        behavioral_alpha_usd,
        funded_dd_headroom_pct: inputs.funded_dd_headroom_pct,
        macro_regime: inputs.macro_regime,
    }
}

/// Synchronous live `DeskRunContext` builder for `traddy-mcp` tool calls.
pub fn build_live_desk_context_sync(
    guard: &SupervisorEngine,
    requested_symbol: Option<&str>,
) -> Result<DeskRunContext, String> {
    let inputs = snapshot_desk_context_inputs(guard, requested_symbol)
        .map_err(|(_, body)| body.0.to_string())?;
    Ok(compute_live_desk_context(inputs))
}

// ============================================================================
// REST API Request / Query Types & Handlers
// ============================================================================

#[derive(Debug, Deserialize)]
struct RiskXrayQuery {
    #[allow(dead_code)]
    symbol: Option<String>,
    confidence: Option<f64>,
}

#[derive(Debug, Deserialize, Default)]
struct RiskXrayPostReq {
    weights: Option<HashMap<String, f64>>,
    confidence: Option<f64>,
}

async fn get_risk_xray(
    TenantState(st): TenantState,
    Query(q): Query<RiskXrayQuery>,
) -> impl IntoResponse {
    let series = {
        let guard = lock_state(&st);
        snapshot_multi_asset_returns(&guard)
    };
    let confidence = q.confidence.unwrap_or(DEFAULT_CONFIDENCE);
    match tokio::task::spawn_blocking(move || compute_risk_xray_bundle(&series, None, confidence))
        .await
    {
        Ok(bundle) => Json(bundle).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("risk xray worker error: {e}") })),
        )
            .into_response(),
    }
}

async fn post_risk_xray(
    TenantState(st): TenantState,
    req: Option<Json<RiskXrayPostReq>>,
) -> impl IntoResponse {
    let body = req.map(|Json(v)| v).unwrap_or_default();
    let series = {
        let guard = lock_state(&st);
        snapshot_multi_asset_returns(&guard)
    };
    let confidence = body.confidence.unwrap_or(DEFAULT_CONFIDENCE);
    let weights = body.weights;
    match tokio::task::spawn_blocking(move || {
        compute_risk_xray_bundle(&series, weights.as_ref(), confidence)
    })
    .await
    {
        Ok(bundle) => Json(bundle).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("risk xray worker error: {e}") })),
        )
            .into_response(),
    }
}

async fn get_risk_correlations(TenantState(st): TenantState) -> impl IntoResponse {
    let series = {
        let guard = lock_state(&st);
        snapshot_multi_asset_returns(&guard)
    };
    match tokio::task::spawn_blocking(move || {
        compute_correlation_regime_matrix(&series, DEFAULT_CORR_RECENT_WINDOW)
    })
    .await
    {
        Ok(report) => Json(report).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("correlation worker error: {e}") })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct AttributionQuery {
    periods: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct AttributionPostReq {
    portfolio_weights: Option<BTreeMap<String, f64>>,
    benchmark_weights: Option<BTreeMap<String, f64>>,
    periods: Option<usize>,
}

#[derive(Debug, Clone, Serialize)]
pub struct BrinsonAttributionBundle {
    pub periods: Vec<BrinsonResult>,
    pub linked: LinkedAttribution,
    pub portfolio_weights: BTreeMap<String, f64>,
    pub benchmark_weights: BTreeMap<String, f64>,
    pub symbols: Vec<String>,
    pub provenance: String,
}

/// Computes chronological single-period Brinson-Fachler slices and exact Carino-linked
/// cumulative attribution directly from causal multi-asset research bar returns.
/// Portfolio sector returns reflect a deterministic causal 5-bar momentum timing overlay
/// against passive buy-and-hold benchmark returns (zero fabricated numbers).
pub fn compute_brinson_attribution_bundle(
    series: &[(String, Vec<f64>)],
    custom_portfolio_weights: Option<&BTreeMap<String, f64>>,
    custom_benchmark_weights: Option<&BTreeMap<String, f64>>,
    periods_requested: usize,
) -> Result<BrinsonAttributionBundle, String> {
    if series.is_empty() {
        return Err("no multi-asset return series loaded for Brinson attribution".to_string());
    }
    let min_len = series.iter().map(|(_, r)| r.len()).min().unwrap_or(0);
    if min_len < 8 {
        return Err(format!(
            "insufficient aligned bar returns ({min_len}) for multi-period attribution"
        ));
    }

    let symbols: Vec<String> = series.iter().map(|(s, _)| s.clone()).collect();
    let n_sym = symbols.len();

    let benchmark_weights: BTreeMap<String, f64> = match custom_benchmark_weights {
        Some(w) if !w.is_empty() => w
            .iter()
            .map(|(k, &v)| (k.trim().to_ascii_uppercase(), v))
            .collect(),
        _ => {
            let eq = 1.0 / (n_sym as f64);
            symbols.iter().map(|s| (s.clone(), eq)).collect()
        }
    };

    let portfolio_weights: BTreeMap<String, f64> = match custom_portfolio_weights {
        Some(w) if !w.is_empty() => w
            .iter()
            .map(|(k, &v)| (k.trim().to_ascii_uppercase(), v))
            .collect(),
        _ => {
            // Normalize positive magnitudes of desk weights so total sums cleanly to 1.0
            let raw: Vec<(String, f64)> = symbols
                .iter()
                .map(|s| {
                    let w = default_desk_weight(s).abs().max(0.05);
                    (s.clone(), w)
                })
                .collect();
            let total: f64 = raw.iter().map(|(_, w)| *w).sum();
            let denom = if total > 0.0 { total } else { 1.0 };
            raw.into_iter().map(|(s, w)| (s, w / denom)).collect()
        }
    };

    let num_periods = periods_requested.clamp(1, 8).min(min_len / 4).max(1);
    let slice_len = min_len / num_periods;

    let mut period_results = Vec::with_capacity(num_periods);
    for p_idx in 0..num_periods {
        let start = p_idx * slice_len;
        let end = if p_idx + 1 == num_periods {
            min_len
        } else {
            (p_idx + 1) * slice_len
        };
        let mut bench_rets = BTreeMap::new();
        let mut port_rets = BTreeMap::new();
        for (sym, rets) in series {
            let mut b_wealth = 1.0_f64;
            let mut p_wealth = 1.0_f64;
            for t in start..end {
                let r = rets[t];
                b_wealth *= 1.0 + r;
                // Strictly causal 5-bar trailing momentum selection filter (reads only < t)
                let exposure = if t >= 5 {
                    let trail: f64 = rets[t - 5..t].iter().copied().sum();
                    if trail >= 0.0 {
                        1.0
                    } else {
                        0.5
                    }
                } else {
                    1.0
                };
                p_wealth *= 1.0 + r * exposure;
            }
            bench_rets.insert(sym.clone(), b_wealth - 1.0);
            port_rets.insert(sym.clone(), p_wealth - 1.0);
        }
        let label = format!("P{} (bars {}..{})", p_idx + 1, start, end);
        let br = brinson_fachler(
            &label,
            &portfolio_weights,
            &benchmark_weights,
            &port_rets,
            &bench_rets,
            1e-4,
        )?;
        period_results.push(br);
    }

    let linked = carino_link(&period_results)?;
    Ok(BrinsonAttributionBundle {
        periods: period_results,
        linked,
        portfolio_weights,
        benchmark_weights,
        symbols,
        provenance: "SYNTHETIC_MULTI_ASSET_BASKET".to_string(),
    })
}

async fn get_risk_attribution(
    TenantState(st): TenantState,
    Query(q): Query<AttributionQuery>,
) -> impl IntoResponse {
    let periods = q.periods.unwrap_or(4);
    let series = {
        let guard = lock_state(&st);
        snapshot_multi_asset_returns(&guard)
    };
    match tokio::task::spawn_blocking(move || {
        compute_brinson_attribution_bundle(&series, None, None, periods)
    })
    .await
    {
        Ok(Ok(bundle)) => Json(bundle).into_response(),
        Ok(Err(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("attribution worker error: {e}") })),
        )
            .into_response(),
    }
}

async fn post_risk_attribution(
    TenantState(st): TenantState,
    Json(req): Json<AttributionPostReq>,
) -> impl IntoResponse {
    let periods = req.periods.unwrap_or(4);
    let pw = req.portfolio_weights;
    let bw = req.benchmark_weights;
    let series = {
        let guard = lock_state(&st);
        snapshot_multi_asset_returns(&guard)
    };
    match tokio::task::spawn_blocking(move || {
        compute_brinson_attribution_bundle(&series, pw.as_ref(), bw.as_ref(), periods)
    })
    .await
    {
        Ok(Ok(bundle)) => Json(bundle).into_response(),
        Ok(Err(msg)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("attribution worker error: {e}") })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct PortfolioRebalanceReq {
    total_equity_usd: Option<f64>,
    current_weights: Option<BTreeMap<String, f64>>,
    target_weights: BTreeMap<String, f64>,
    slippage_bps: Option<f64>,
}

async fn post_portfolio_rebalance(
    TenantState(st): TenantState,
    Json(req): Json<PortfolioRebalanceReq>,
) -> impl IntoResponse {
    let total_equity = req.total_equity_usd.unwrap_or(100_000.0);
    let slippage = req.slippage_bps.unwrap_or(5.0);
    let current = match req.current_weights {
        Some(w) if !w.is_empty() => w
            .into_iter()
            .map(|(k, v)| (k.trim().to_ascii_uppercase(), v))
            .collect(),
        _ => {
            let series = {
                let guard = lock_state(&st);
                snapshot_multi_asset_returns(&guard)
            };
            series
                .iter()
                .map(|(sym, _)| (sym.clone(), default_desk_weight(sym)))
                .collect()
        }
    };
    let target: BTreeMap<String, f64> = req
        .target_weights
        .into_iter()
        .map(|(k, v)| (k.trim().to_ascii_uppercase(), v))
        .collect();

    match propose_portfolio_rebalance(total_equity, &current, &target, slippage) {
        Ok(report) => Json(report).into_response(),
        Err(msg) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": msg })),
        )
            .into_response(),
    }
}

/// Generates a machine-readable OpenAPI 3.1.0 specification covering Traddy's core,
/// quant/risk, options, multi-agent desk, MCP manifest, and enterprise governance routes.
pub fn build_openapi_3_1_spec() -> serde_json::Value {
    let op = |summary: &str, tag: &str| {
        serde_json::json!({
            "summary": summary,
            "tags": [tag],
            "responses": {
                "200": { "description": "JSON response" },
                "400": { "description": "Validation error" },
                "401": { "description": "Unauthorized" },
                "403": { "description": "Forbidden (RBAC/tenant boundary)" }
            }
        })
    };

    let mut paths = serde_json::Map::new();
    let single_ops: &[(&str, &str, &str, &str)] = &[
        ("/api/livez", "get", "Lock-free O(1) Kubernetes liveness probe", "SRE"),
        ("/api/readyz", "get", "Lock-free O(1) Kubernetes readiness probe", "SRE"),
        ("/api/health", "get", "Supervisor health, storage mode & paper-only execution guards", "SRE"),
        ("/api/openapi.json", "get", "OpenAPI 3.1.0 specification document", "SRE"),
        ("/.well-known/jwks.json", "get", "Ed25519 JWKS public signing key ring", "Identity"),
        ("/api/overview", "get", "Command Center market, adversarial verdict & account overview", "Core"),
        ("/api/market", "get", "Multi-timeframe OHLCV, key levels, FVGs & microstructure footprint", "Market"),
        ("/api/market/import-csv", "post", "Import validated OHLCV CSV history", "Market"),
        ("/api/market/export-arrow", "get", "Export Apache Arrow IPC columnar bars", "Market"),
        ("/api/market/export-parquet", "get", "Export Apache Parquet Snappy columnar bars", "Market"),
        ("/api/market/query", "post", "Run sandboxed read-only SQL analytics over Parquet bars", "Market"),
        ("/api/news", "get", "Point-in-time macro calendar vintages & matched-control event studies", "Research"),
        ("/api/strategy-ide", "get", "Typed Strategy IR, Pine Script v6 & Rust parity compiler", "Research"),
        ("/api/backtest", "get", "Causal ICC backtest with sealed 20% holdout exclusion", "Research"),
        ("/api/backtest/sweep", "post", "Parallel Rayon parameter sweep", "Research"),
        ("/api/evolution", "get", "Nested purged walk-forward evolution, DSR, CSCV PBO & MC cones", "Research"),
        ("/api/alpha/zoo", "get", "16-factor lookahead-banned Alpha Zoo & lagged cost replay", "Quant"),
        ("/api/alpha/bench", "post", "Custom cost scenario Alpha Zoo replay", "Quant"),
        ("/api/strategy/compare", "get", "Shared-date strategy equity comparison & edge decay scanner", "Quant"),
        ("/api/risk/correlations", "get", "Cross-asset full-sample vs recent correlation regime matrix", "Risk & Options"),
        ("/api/portfolio/rebalance", "post", "Deterministic value-only portfolio rebalance proposal (zero orders)", "Risk & Options"),
        ("/api/options/lab", "get", "European BSM multi-leg options payoff presets & IV surface diagnostics", "Risk & Options"),
        ("/api/options/payoff", "post", "Evaluate custom multi-leg options strategy & Spot x IV heat grid", "Risk & Options"),
        ("/api/options/iv-diagnostics", "post", "European call vertical-spread & butterfly no-arbitrage slice check", "Risk & Options"),
        ("/api/journal/shadow", "get", "Shadow Account actual vs rule-gated ICC replay (segregated streams)", "Practice"),
        ("/api/coach/report", "get", "AI Trading Coach behavioral taxonomy & targeted drills", "Practice"),
        ("/api/funded-accounts", "get", "Funded account risk limits & mandatory Topstep V4 override status", "Governance"),
        ("/api/desk/presets", "get", "List 6 institutional Multi-Agent Desk committee presets", "Intelligence"),
        ("/api/desk/runs", "get", "List tenant-isolated Desk committee runs", "Intelligence"),
        ("/api/desk/run", "post", "Execute deterministic $0.00 Desk committee run with SHA-256 checkpoint", "Intelligence"),
        ("/api/schedule/state", "get", "List 5 research playbooks, alert rules & secret-masked DRY_RUN_OUTBOX", "Intelligence"),
        ("/api/schedule/playbooks/run", "post", "Run research playbook into local-first DRY_RUN_OUTBOX", "Intelligence"),
        ("/api/schedule/alerts", "post", "Upsert deterministic tenant alert rule", "Intelligence"),
        ("/api/schedule/alerts/evaluate", "post", "Evaluate enabled tenant alert rules into DRY_RUN_OUTBOX", "Intelligence"),
        ("/api/mcp/manifest", "get", "Native traddy-mcp 32-tool manifest & client setup configs", "Intelligence"),
        ("/api/intel/suite", "get", "Full 8-script causal TradingView arsenal, Manipulation & Crystal Ball suite", "Intelligence"),
        ("/api/intel/manipulation", "get", "Deep Manipulation, Judas Swing, Ghost Liquidity, EQH/EQL & Orderflow levels", "Intelligence"),
        ("/api/intel/radar", "get", "Unified multi-symbol God-Mode Setup Radar, Mistake Shield & Execution Blueprints", "Intelligence"),
        ("/api/intel/live-news", "get", "Fused multi-platform live macro calendar, Presidential/CB fast-edge wire & ForexLive /Orders", "Intelligence"),
        ("/api/intel/sync", "post", "Trigger SSRF-guarded multi-platform live news, Presidential/CB & Yahoo MTF OHLCV sync", "Intelligence"),
        ("/api/intel/feed-mode", "post", "Configure tenant LIVE_PUBLIC_DELAYED / SYNTHETIC_SANDBOX mode & Red-Folder Prop-Lock", "Intelligence"),
        ("/api/memory", "get", "Hindsight v2.0.0 episodic memory & 11-entity ACL Knowledge Graph", "Intelligence"),
        ("/api/v1/copilot/ask", "post", "Read-only $0.00 DLP-redacted Vesper Copilot (executes_orders=false)", "Intelligence"),
        ("/api/v1/compliance/attestation-pack", "get", "Generate Ed25519 signed compliance attestation pack", "Enterprise"),
        ("/api/v1/tenants", "get", "Tenant Directory & lifecycle FSM", "Identity"),
        ("/api/v1/telemetry/traces", "get", "Tenant-isolated W3C Request Traces waterfall", "SRE"),
    ];
    for &(path, method, summary, tag) in single_ops {
        let mut item = serde_json::Map::new();
        item.insert(method.to_string(), op(summary, tag));
        paths.insert(path.to_string(), serde_json::Value::Object(item));
    }
    paths.insert(
        "/api/v1/governance/proposals".to_string(),
        serde_json::json!({
            "get": op("List Four-Eyes Maker-Checker Separation of Duties proposals", "Enterprise"),
            "post": op("Create Four-Eyes Maker-Checker governance proposal", "Enterprise")
        }),
    );
    paths.insert(
        "/api/v1/governance/legal-holds".to_string(),
        serde_json::json!({
            "get": op("List SEC 17a-4(f) WORM Legal Holds", "Enterprise"),
            "post": op("Create SEC 17a-4(f) WORM Legal Hold", "Enterprise")
        }),
    );
    paths.insert(
        "/api/v1/scim/v2/Users".to_string(),
        serde_json::json!({
            "get": op("List RFC 7643/7644 SCIM 2.0 Users (tenant-scoped)", "Identity"),
            "post": op("Provision RFC 7643/7644 SCIM 2.0 User (tenant-scoped)", "Identity")
        }),
    );
    paths.insert(
        "/api/risk/xray".to_string(),
        serde_json::json!({
            "get": op("Portfolio Risk X-Ray (Euler risk contributions, VaR/CVaR, Basel Traffic Light)", "Risk & Options"),
            "post": op("Custom-weight Portfolio Risk X-Ray recalculation", "Risk & Options")
        }),
    );
    paths.insert(
        "/api/risk/attribution".to_string(),
        serde_json::json!({
            "get": op("Brinson-Fachler single-period & Carino multi-period linked attribution", "Risk & Options"),
            "post": op("Custom-weight Brinson-Fachler & Carino multi-period attribution", "Risk & Options")
        }),
    );

    serde_json::json!({
        "openapi": "3.1.0",
        "info": {
            "title": "Traddy — Neon Swarm V8 Enterprise Supervisor API",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Multi-tenant quantitative research, paper-only simulation, Brinson/Carino attribution, options & IV surface diagnostics, adversarial swarm, and banking-grade governance API. Live order execution is structurally barred by default.",
            "license": { "name": "MIT" },
            "x-paper-only-default": true,
            "x-live-orders-barred-off-mcp": true
        },
        "servers": [
            { "url": "http://127.0.0.1:8787", "description": "Local Desktop Supervisor (loopback)" }
        ],
        "components": {
            "securitySchemes": {
                "BearerAuth": { "type": "http", "scheme": "bearer", "bearerFormat": "JWT or trd_ API Key" },
                "ApiKeyHeader": { "type": "apiKey", "in": "header", "name": "x-api-key" }
            }
        },
        "paths": serde_json::Value::Object(paths)
    })
}

async fn get_openapi_spec() -> impl IntoResponse {
    Json(build_openapi_3_1_spec())
}

#[derive(Debug, Deserialize)]
struct OptionsLabQuery {
    symbol: Option<String>,
    preset: Option<String>,
    alt_preset: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OptionsPayoffPostReq {
    primary: OptionsStrategySpec,
    alternative: Option<OptionsStrategySpec>,
    spot_steps: Option<usize>,
    iv_shifts: Option<Vec<f64>>,
    symbol: Option<String>,
}

#[derive(Debug, Serialize)]
struct OptionsLabResponse {
    spot: f64,
    symbol: String,
    presets: Vec<OptionsStrategySpec>,
    payoff: OptionsPayoffReport,
    iv_diagnostics: IvSurfaceDiagnostics,
    default_iv_observations: Vec<IvObservation>,
}

fn latest_spot_for_symbol(guard: &SupervisorEngine, requested: Option<&str>) -> (String, f64) {
    let sym = resolve_canonical_twin_symbol(guard, requested)
        .unwrap_or_else(|_| guard.active_symbol.clone());
    let spot = guard
        .twins
        .get(&sym)
        .and_then(|twin| twin.latest_visible_bar(Timeframe::M5))
        .and_then(|bar| bar.close.to_f64())
        .filter(|v| v.is_finite() && *v > 0.0)
        .unwrap_or(DEFAULT_SPOT_FALLBACK);
    (sym, spot)
}

async fn get_options_lab(
    TenantState(st): TenantState,
    Query(q): Query<OptionsLabQuery>,
) -> impl IntoResponse {
    let (symbol, spot) = {
        let guard = lock_state(&st);
        latest_spot_for_symbol(&guard, q.symbol.as_deref())
    };
    let preset_name = q.preset.unwrap_or_else(|| "iron_condor".to_string());
    let alt_preset_name = q
        .alt_preset
        .unwrap_or_else(|| "bull_call_spread".to_string());

    match tokio::task::spawn_blocking(move || {
        let presets = default_options_presets(spot);
        let primary = presets
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(preset_name.trim()))
            .cloned()
            .unwrap_or_else(|| presets[0].clone());
        let alt_clean = alt_preset_name.trim();
        let alternative = if alt_clean.is_empty() || alt_clean.eq_ignore_ascii_case("none") {
            None
        } else {
            presets
                .iter()
                .find(|p| p.name.eq_ignore_ascii_case(alt_clean))
                .cloned()
        };
        let iv_shifts = [-0.10, -0.05, 0.0, 0.05, 0.10];
        let payoff = analyze_options_payoff(&primary, alternative.as_ref(), 81, &iv_shifts);
        let obs = default_iv_observations(spot);
        let iv_diagnostics =
            diagnose_iv_surface(&obs, spot, DEFAULT_RISK_FREE_RATE, DEFAULT_DIVIDEND_YIELD);
        OptionsLabResponse {
            spot,
            symbol,
            presets,
            payoff,
            iv_diagnostics,
            default_iv_observations: obs,
        }
    })
    .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("options lab worker error: {e}") })),
        )
            .into_response(),
    }
}

async fn post_options_payoff(
    TenantState(st): TenantState,
    Json(req): Json<OptionsPayoffPostReq>,
) -> impl IntoResponse {
    let (default_sym, fallback_spot) = {
        let guard = lock_state(&st);
        latest_spot_for_symbol(&guard, req.symbol.as_deref())
    };
    let spot = if req.primary.spot.is_finite() && req.primary.spot > 0.0 {
        req.primary.spot
    } else {
        fallback_spot
    };
    let symbol = req
        .symbol
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_ascii_uppercase())
        .unwrap_or(default_sym);

    match tokio::task::spawn_blocking(move || {
        let steps = req.spot_steps.unwrap_or(81);
        let shifts = req
            .iv_shifts
            .unwrap_or_else(|| vec![-0.10, -0.05, 0.0, 0.05, 0.10]);
        let payoff = analyze_options_payoff(&req.primary, req.alternative.as_ref(), steps, &shifts);
        let presets = default_options_presets(spot);
        let obs = default_iv_observations(spot);
        let iv_diagnostics = diagnose_iv_surface(
            &obs,
            spot,
            req.primary.risk_free_rate,
            req.primary.dividend_yield,
        );
        OptionsLabResponse {
            spot,
            symbol,
            presets,
            payoff,
            iv_diagnostics,
            default_iv_observations: obs,
        }
    })
    .await
    {
        Ok(resp) => Json(resp).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("options payoff worker error: {e}") })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct IvDiagnosticsPostReq {
    spot: f64,
    risk_free_rate: Option<f64>,
    dividend_yield: Option<f64>,
    observations: Vec<IvObservation>,
}

async fn post_options_iv_diagnostics(Json(req): Json<IvDiagnosticsPostReq>) -> impl IntoResponse {
    match tokio::task::spawn_blocking(move || {
        diagnose_iv_surface(
            &req.observations,
            req.spot,
            req.risk_free_rate.unwrap_or(DEFAULT_RISK_FREE_RATE),
            req.dividend_yield.unwrap_or(DEFAULT_DIVIDEND_YIELD),
        )
    })
    .await
    {
        Ok(diag) => Json(diag).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("iv diagnostics worker error: {e}") })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize, Default)]
struct AlphaZooQuery {
    symbol: Option<String>,
    capital: Option<f64>,
    slippage_bps: Option<f64>,
    impact_coefficient: Option<f64>,
    borrow_rate: Option<f64>,
    max_participation: Option<f64>,
}

fn build_factor_cost_scenario(q: &AlphaZooQuery) -> FactorCostScenario {
    let mut c = FactorCostScenario::default();
    if let Some(v) = q.capital {
        if v.is_finite() && v > 0.0 {
            c.capital = v;
        }
    }
    if let Some(v) = q.slippage_bps {
        if v.is_finite() && v >= 0.0 {
            c.slippage_bps = v;
        }
    }
    if let Some(v) = q.impact_coefficient {
        if v.is_finite() && v >= 0.0 {
            c.impact_coefficient = v;
        }
    }
    if let Some(v) = q.borrow_rate {
        if v.is_finite() && v >= 0.0 {
            c.borrow_rate = v;
        }
    }
    if let Some(v) = q.max_participation {
        if v.is_finite() && v > 0.0 {
            c.max_participation = v;
        }
    }
    c
}

async fn run_alpha_bench_for_state(
    st: SharedSupervisor,
    q: AlphaZooQuery,
) -> axum::response::Response {
    let (symbol, research_m5) = {
        let guard = lock_state(&st);
        let sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
            Ok(s) => s,
            Err(err) => return err.into_response(),
        };
        let Some(twin) = guard.twins.get(&sym) else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({ "error": format!("No twin for {sym}") })),
            )
                .into_response();
        };
        (sym, twin.research_bars_excluding_holdout(0.20).to_vec())
    };
    let cost = build_factor_cost_scenario(&q);
    match tokio::task::spawn_blocking(move || {
        let bars = extract_research_bars_m15_or_m5(&research_m5);
        run_alpha_zoo_bench(&symbol, &bars, &cost)
    })
    .await
    {
        Ok(report) => Json(report).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("alpha zoo worker error: {e}") })),
        )
            .into_response(),
    }
}

async fn get_alpha_zoo(
    TenantState(st): TenantState,
    Query(q): Query<AlphaZooQuery>,
) -> impl IntoResponse {
    run_alpha_bench_for_state(st, q).await
}

async fn post_alpha_bench(
    TenantState(st): TenantState,
    req: Option<Json<AlphaZooQuery>>,
) -> impl IntoResponse {
    run_alpha_bench_for_state(st, req.map(|Json(v)| v).unwrap_or_default()).await
}

#[derive(Debug, Deserialize)]
struct StrategyCompareQuery {
    symbol: Option<String>,
    a: Option<String>,
    b: Option<String>,
    start_idx: Option<usize>,
    end_idx: Option<usize>,
}

async fn get_strategy_compare(
    TenantState(st): TenantState,
    Query(q): Query<StrategyCompareQuery>,
) -> impl IntoResponse {
    let (symbol, research_m5, wave_cfg) = {
        let guard = lock_state(&st);
        let sym = match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
            Ok(s) => s,
            Err(err) => return err.into_response(),
        };
        let Some(twin) = guard.twins.get(&sym) else {
            return (
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(serde_json::json!({ "error": format!("No twin for {sym}") })),
            )
                .into_response();
        };
        (
            sym,
            twin.research_bars_excluding_holdout(0.20).to_vec(),
            guard.wave_config.clone(),
        )
    };
    let a = q.a.unwrap_or_else(|| "icc_canonical".to_string());
    let b = q.b.unwrap_or_else(|| "trend_baseline".to_string());
    let start_idx = q.start_idx;
    let end_idx = q.end_idx;

    match tokio::task::spawn_blocking(move || {
        compute_strategy_compare_bundle(&symbol, &research_m5, wave_cfg, &a, &b, start_idx, end_idx)
    })
    .await
    {
        Ok(bundle) => Json(bundle).into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("strategy compare worker error: {e}") })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct ShadowJournalQuery {
    symbol: Option<String>,
    stream: Option<String>,
}

async fn get_journal_shadow(
    TenantState(st): TenantState,
    Query(q): Query<ShadowJournalQuery>,
) -> impl IntoResponse {
    let stream = q
        .stream
        .unwrap_or_else(|| "simulated".to_string())
        .trim()
        .to_ascii_lowercase();
    if !matches!(stream.as_str(), "simulated" | "paper" | "actual") {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": format!("unsupported stream '{stream}': expected simulated, paper, or actual")
            })),
        )
            .into_response();
    }

    let (symbol, research_m5, wave_cfg, paper_trades, actual_fills, annotations) = {
        let guard = lock_state(&st);
        let sym = if q
            .symbol
            .as_deref()
            .is_some_and(|s| s.trim().eq_ignore_ascii_case("ALL"))
            && stream != "simulated"
        {
            "ALL".to_string()
        } else {
            match resolve_canonical_twin_symbol(&guard, q.symbol.as_deref()) {
                Ok(s) => s,
                Err(err) => return err.into_response(),
            }
        };
        let research_m5 = if stream == "simulated" {
            match guard.twins.get(&sym) {
                Some(t) => t.research_bars_excluding_holdout(0.20).to_vec(),
                None => {
                    return (
                        StatusCode::UNPROCESSABLE_ENTITY,
                        Json(serde_json::json!({ "error": format!("No twin for {sym}") })),
                    )
                        .into_response();
                }
            }
        } else {
            Vec::new()
        };
        let paper_trades = if stream == "paper" {
            guard.paper_broker.list_closed_trades()
        } else {
            Vec::new()
        };
        let actual_fills = if stream == "actual" {
            guard.imported_actual_fills.clone()
        } else {
            Vec::new()
        };
        (
            sym,
            research_m5,
            guard.wave_config.clone(),
            paper_trades,
            actual_fills,
            guard.journal_annotations.clone(),
        )
    };

    let sym_out = symbol.clone();
    let stream_out = stream.clone();
    match tokio::task::spawn_blocking(move || {
        compute_shadow_account_for_stream(
            &symbol,
            &stream,
            research_m5,
            wave_cfg,
            paper_trades,
            actual_fills,
            annotations,
        )
    })
    .await
    {
        Ok(Ok(report)) => Json(serde_json::json!({
            "symbol": sym_out,
            "stream": stream_out,
            "report": report,
        }))
        .into_response(),
        Ok(Err(e)) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("shadow replay worker error: {e}") })),
        )
            .into_response(),
    }
}

// ============================================================================
// Multi-Agent Desk & Scheduled Research Briefs Handlers (Tenant-Isolated)
// ============================================================================

async fn get_desk_presets() -> impl IntoResponse {
    Json(serde_json::json!({
        "presets": list_desk_presets(),
    }))
}

async fn get_desk_runs(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
) -> impl IntoResponse {
    let desk_store = {
        let guard = lock_state(&st);
        Arc::clone(&guard.desk_store)
    };
    let mut store = desk_store.lock().unwrap_or_else(|p| p.into_inner());
    match store.list_runs(ctx.tenant_id.as_str()) {
        Ok(runs) => Json(serde_json::json!({ "runs": runs })).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct DeskRunPostReq {
    preset_id: String,
    symbol: Option<String>,
    prompt: Option<String>,
}

async fn post_desk_run(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<DeskRunPostReq>,
) -> impl IntoResponse {
    let cleaned_preset = match validate_preset_name(&req.preset_id) {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": e })),
            )
                .into_response();
        }
    };
    if !list_desk_presets().iter().any(|p| p.id == cleaned_preset) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": format!("unknown desk preset_id '{cleaned_preset}'")
            })),
        )
            .into_response();
    }

    let (desk_store, inputs) = {
        let guard = lock_state(&st);
        let inputs = match snapshot_desk_context_inputs(&guard, req.symbol.as_deref()) {
            Ok(i) => i,
            Err(err) => return err.into_response(),
        };
        (Arc::clone(&guard.desk_store), inputs)
    };

    let symbol = inputs.symbol.clone();
    let desk_ctx = match tokio::task::spawn_blocking(move || compute_live_desk_context(inputs)).await
    {
        Ok(c) => c,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("desk context worker error: {e}") })),
            )
                .into_response();
        }
    };

    let prompt = req.prompt.unwrap_or_else(|| {
        format!("Evaluate paper-research thesis and risk posture on {symbol}.")
    });
    let mut store = desk_store.lock().unwrap_or_else(|p| p.into_inner());
    match store.run_desk(
        ctx.tenant_id.as_str(),
        &cleaned_preset,
        &symbol,
        &prompt,
        &desk_ctx,
    ) {
        Ok(record) => Json(record).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

async fn get_schedule_state(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
) -> impl IntoResponse {
    let desk_store = {
        let guard = lock_state(&st);
        Arc::clone(&guard.desk_store)
    };
    let mut store = desk_store.lock().unwrap_or_else(|p| p.into_inner());
    let tid = ctx.tenant_id.as_str();
    let alert_rules = match store.list_alert_rules(tid) {
        Ok(r) => r,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": e })),
            )
                .into_response();
        }
    };
    let outbox = match store.list_outbox(tid) {
        Ok(o) => o,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": e })),
            )
                .into_response();
        }
    };
    Json(serde_json::json!({
        "playbooks": list_research_playbooks(),
        "alert_rules": alert_rules,
        "outbox": outbox,
    }))
    .into_response()
}

#[derive(Debug, Deserialize)]
struct PlaybookRunPostReq {
    playbook_id: String,
    symbol: Option<String>,
}

async fn post_schedule_playbook_run(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<PlaybookRunPostReq>,
) -> impl IntoResponse {
    let cleaned_id = match validate_preset_name(&req.playbook_id) {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": e })),
            )
                .into_response();
        }
    };
    if !list_research_playbooks().iter().any(|p| p.id == cleaned_id) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": format!("unknown research playbook_id '{cleaned_id}'")
            })),
        )
            .into_response();
    }

    let (desk_store, inputs) = {
        let guard = lock_state(&st);
        let inputs = match snapshot_desk_context_inputs(&guard, req.symbol.as_deref()) {
            Ok(i) => i,
            Err(err) => return err.into_response(),
        };
        (Arc::clone(&guard.desk_store), inputs)
    };
    let symbol = inputs.symbol.clone();
    let desk_ctx = match tokio::task::spawn_blocking(move || compute_live_desk_context(inputs)).await
    {
        Ok(c) => c,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("playbook context worker error: {e}") })),
            )
                .into_response();
        }
    };

    let mut store = desk_store.lock().unwrap_or_else(|p| p.into_inner());
    match store.run_playbook(ctx.tenant_id.as_str(), &cleaned_id, &symbol, &desk_ctx) {
        Ok(delivery) => Json(delivery).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize)]
struct AlertRuleUpsertReq {
    id: Option<String>,
    name: String,
    trigger_kind: AlertTriggerKind,
    threshold: f64,
    #[serde(default)]
    channel: DeliveryChannel,
    enabled: bool,
}

async fn post_schedule_alert(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    Json(req): Json<AlertRuleUpsertReq>,
) -> impl IntoResponse {
    let desk_store = {
        let guard = lock_state(&st);
        Arc::clone(&guard.desk_store)
    };
    let rule = AlertRule {
        id: req.id.unwrap_or_default(),
        tenant_id: ctx.tenant_id.as_str().to_string(),
        name: req.name,
        trigger_kind: req.trigger_kind,
        threshold: req.threshold,
        channel: req.channel,
        enabled: req.enabled,
        last_triggered_at: None,
    };
    let mut store = desk_store.lock().unwrap_or_else(|p| p.into_inner());
    match store.upsert_alert_rule(ctx.tenant_id.as_str(), rule) {
        Ok(saved) => Json(saved).into_response(),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e })),
        )
            .into_response(),
    }
}

#[derive(Debug, Deserialize, Default)]
struct AlertEvaluateReq {
    symbol: Option<String>,
}

async fn post_schedule_alerts_evaluate(
    EnterpriseContext(ctx): EnterpriseContext,
    TenantState(st): TenantState,
    req: Option<Json<AlertEvaluateReq>>,
) -> impl IntoResponse {
    let body = req.map(|Json(v)| v).unwrap_or_default();
    let (desk_store, inputs) = {
        let guard = lock_state(&st);
        let inputs = match snapshot_desk_context_inputs(&guard, body.symbol.as_deref()) {
            Ok(i) => i,
            Err(err) => return err.into_response(),
        };
        (Arc::clone(&guard.desk_store), inputs)
    };
    let desk_ctx = match tokio::task::spawn_blocking(move || compute_live_desk_context(inputs)).await
    {
        Ok(c) => c,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("alert evaluation worker error: {e}") })),
            )
                .into_response();
        }
    };

    let mut store = desk_store.lock().unwrap_or_else(|p| p.into_inner());
    let tid = ctx.tenant_id.as_str();
    let triggered = match store.evaluate_and_record_alerts(tid, &desk_ctx) {
        Ok(t) => t,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": e })),
            )
                .into_response();
        }
    };
    let outbox_count = store.list_outbox(tid).map(|o| o.len()).unwrap_or(0);
    Json(serde_json::json!({
        "triggered": triggered,
        "outbox_count": outbox_count,
    }))
    .into_response()
}

// ============================================================================
// MCP Tool Catalog, Manifest & Live Local Engine Dispatch (26 Tools, $0.00 API)
// ============================================================================

fn mcp_tool_def(name: &str, description: &str, input_schema: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
    })
}

/// Canonical 24-tool catalog exposed identically by `GET /api/mcp/manifest` and `traddy-mcp` `tools/list`.
pub fn mcp_tool_catalog() -> Vec<serde_json::Value> {
    vec![
        mcp_tool_def(
            "get_market_state",
            "Returns live Traddy MarketStateSnapshot, quote, HTF bias, ICC wave state, confluence score, and active proposal for a canonical symbol.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string", "description": "Canonical symbol (e.g. XAUUSD, US30, MNQ, USDJPY, XAGUSD)" }
                }
            }),
        ),
        mcp_tool_def(
            "get_market_microstructure",
            "Computes causal orderflow & microstructure footprint diagnostics (delta, absorption, imbalances) for a symbol.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" }
                }
            }),
        ),
        mcp_tool_def(
            "run_backtest",
            "Runs a strictly causal deterministic ICC backtest on research bars (final 20% sealed holdout excluded).",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" },
                    "starting_equity_usd": { "type": "number", "default": 100000.0 }
                }
            }),
        ),
        mcp_tool_def(
            "run_overfit_diagnostics",
            "Runs research ablation matrix (sealed holdout excluded), Bailey/Lopez de Prado Deflated Sharpe Ratio (DSR), CSCV PBO, and block-bootstrap Monte Carlo.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" }
                }
            }),
        ),
        mcp_tool_def(
            "list_alpha_zoo",
            "Lists all 16 strictly causal OHLCV alpha factors across Alpha101, Qlib158, GTJA191, and Academic families.",
            serde_json::json!({
                "type": "object",
                "properties": {}
            }),
        ),
        mcp_tool_def(
            "run_alpha_bench",
            "Benchmarks all 16 Alpha Zoo factors across horizons [1,3,6,12] with Spearman IC, ICIR, and causal lagged long-short cost replay.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" },
                    "capital": { "type": "number" },
                    "slippage_bps": { "type": "number" },
                    "impact_coefficient": { "type": "number" },
                    "borrow_rate": { "type": "number" },
                    "max_participation": { "type": "number" }
                }
            }),
        ),
        mcp_tool_def(
            "compare_strategies",
            "Compares two deterministic causal strategies on exact shared bar timestamps with normalized curves, return/DD/Sharpe gaps.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" },
                    "a": { "type": "string", "default": "icc_canonical" },
                    "b": { "type": "string", "default": "trend_baseline" },
                    "start_idx": { "type": "integer" },
                    "end_idx": { "type": "integer" }
                }
            }),
        ),
        mcp_tool_def(
            "scan_strategy_decay",
            "Scans all 4 benchmark strategies for Sharpe decay, rolling drawdown degradation, edge retention ratio, and estimated half-life.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" }
                }
            }),
        ),
        mcp_tool_def(
            "analyze_options_payoff",
            "Computes Black-Scholes-Merton Greeks, analytic breakevens, expiry & pre-expiry payoff curves, and Spot x IV PnL heat grid.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" },
                    "preset": { "type": "string", "default": "iron_condor" },
                    "alt_preset": { "type": "string" },
                    "primary": { "type": "object" },
                    "alternative": { "type": "object" },
                    "spot_steps": { "type": "integer" }
                }
            }),
        ),
        mcp_tool_def(
            "diagnose_iv_surface",
            "Audits European call IV slices for vertical spread slope and three-strike butterfly convexity no-arbitrage violations.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" },
                    "spot": { "type": "number" },
                    "risk_free_rate": { "type": "number" },
                    "dividend_yield": { "type": "number" },
                    "observations": { "type": "array", "items": { "type": "object" } }
                }
            }),
        ),
        mcp_tool_def(
            "portfolio_risk_xray",
            "Runs Euler marginal volatility decomposition, Historical/Parametric VaR & CVaR, Ulcer/Pain index, VaR backtest, and correlation matrix.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "weights": { "type": "object", "additionalProperties": { "type": "number" } },
                    "confidence": { "type": "number", "default": 0.95 }
                }
            }),
        ),
        mcp_tool_def(
            "correlation_regime_matrix",
            "Computes full-sample vs recent-window cross-asset Pearson correlation matrices, regime shifts, natural hedges, and stress index.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "recent_window": { "type": "integer", "default": 40 }
                }
            }),
        ),
        mcp_tool_def(
            "var_backtest_audit",
            "Runs Kupiec POF, Christoffersen Markov independence & conditional coverage, and Basel Traffic Light VaR backtest audit.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "confidence": { "type": "number", "default": 0.95 },
                    "weights": { "type": "object", "additionalProperties": { "type": "number" } }
                }
            }),
        ),
        mcp_tool_def(
            "run_shadow_account",
            "Replays strictly segregated journal trades (simulated | paper | actual) through ICC rule-gates to quantify behavioral alpha and leaks.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" },
                    "stream": { "type": "string", "enum": ["simulated", "paper", "actual"], "default": "simulated" }
                }
            }),
        ),
        mcp_tool_def(
            "list_desk_presets",
            "Lists all 6 institutional multi-agent committee desk presets bundled with Traddy.",
            serde_json::json!({
                "type": "object",
                "properties": {}
            }),
        ),
        mcp_tool_def(
            "run_desk",
            "Executes a $0.00 deterministic multi-agent committee desk run grounded in live Traddy engine metrics with SHA-256 checkpointing.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "preset_id": { "type": "string", "default": "investment_committee" },
                    "symbol": { "type": "string" },
                    "prompt": { "type": "string" }
                },
                "required": ["preset_id"]
            }),
        ),
        mcp_tool_def(
            "get_swarm_verdict",
            "Returns the live 8+1 blinded adversarial panel verdict and calibrated probability for a symbol.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" }
                }
            }),
        ),
        mcp_tool_def(
            "compile_strategy_ir_pine",
            "Compiles the active typed Strategy IR into Pine Script v6 and Rust research code with deterministic SHA-256 IR hash.",
            serde_json::json!({
                "type": "object",
                "properties": {}
            }),
        ),
        mcp_tool_def(
            "query_hindsight_memory",
            "Performs strictly point-in-time (`as_of_ms`) recall across Traddy HindsightMemory banks.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "text": { "type": "string" },
                    "instrument": { "type": "string" },
                    "top_k": { "type": "integer", "default": 5 }
                },
                "required": ["text"]
            }),
        ),
        mcp_tool_def(
            "query_knowledge_graph",
            "Queries the public-research ACL tier of Traddy's verified KnowledgeGraph (private ACL strictly denied).",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "entity_type": { "type": "string" },
                    "namespace": { "type": "string" },
                    "text": { "type": "string" }
                }
            }),
        ),
        mcp_tool_def(
            "get_macro_news_intelligence",
            "Returns point-in-time macro news vintages and bar-driven event-study summaries (sealed holdout excluded).",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string" },
                    "regime": { "type": "string", "default": "ALL" },
                    "surprise": { "type": "string", "default": "ALL" }
                }
            }),
        ),
        mcp_tool_def(
            "get_funded_accounts_status",
            "Returns funded-account drawdown policies, live Topstep V4 headroom health, and mandatory remote-MCP order prohibition status.",
            serde_json::json!({
                "type": "object",
                "properties": {}
            }),
        ),
        mcp_tool_def(
            "list_scheduled_briefs",
            "Lists all 5 scheduled research playbooks, tenant alert rules, and local-first DRY_RUN_OUTBOX deliveries.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "run_playbook_id": { "type": "string" },
                    "symbol": { "type": "string" }
                }
            }),
        ),
        mcp_tool_def(
            "simulate_paper_order",
            "Simulates a local paper-only order through Traddy's deterministic RiskGate (LOCAL PAPER ONLY; live broker execution is structurally barred off MCP).",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string", "default": "XAUUSD" },
                    "side": { "type": "string", "enum": ["BUY", "SELL"], "default": "BUY" },
                    "stop_loss": { "type": "number" },
                    "take_profit": { "type": "number" },
                    "risk_pct": { "type": "number", "default": 0.5 }
                },
                "required": ["symbol", "side"]
            }),
        ),
        mcp_tool_def(
            "brinson_attribution",
            "Computes single-period Brinson-Fachler allocation/selection/interaction attribution and residual-free Carino multi-period linking across Traddy's multi-asset universe.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "periods": { "type": "integer", "minimum": 1, "maximum": 8, "default": 4 },
                    "portfolio_weights": { "type": "object", "additionalProperties": { "type": "number" } },
                    "benchmark_weights": { "type": "object", "additionalProperties": { "type": "number" } }
                }
            }),
        ),
        mcp_tool_def(
            "propose_portfolio_rebalance",
            "Computes a deterministic value-only allocation delta table and estimated turnover/cost between current and target weights (VALUE-ONLY PROPOSAL; never creates or submits broker orders).",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "total_equity_usd": { "type": "number", "default": 100000.0 },
                    "current_weights": { "type": "object", "additionalProperties": { "type": "number" } },
                    "target_weights": { "type": "object", "additionalProperties": { "type": "number" } },
                    "slippage_bps": { "type": "number", "default": 5.0 }
                },
                "required": ["target_weights"]
            }),
        ),
        mcp_tool_def(
            "get_manipulation_zones",
            "Evaluates causal SMC internal/swing structure, EQH/EQL stop pools, Asia/London Ghost Liquidity sweeps, Judas Manipulation Zones (0..100), Breaker Blocks, Golden Fib, Turk Imbalances, S/R Pro clusters, and ForexLive /Orders from local WAL.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string", "default": "XAUUSD" },
                    "tf": { "type": "string", "default": "M5" }
                }
            }),
        ),
        mcp_tool_def(
            "get_tony_apex_vfi",
            "Evaluates Tony VFI [Apex Predator 3%] (centered StochRSI, 3-pt Williams %R surgical sync, 1.5x StDev Adaptive Diamonds, 1H/4H Waterfall gates, and APEX BUY/SELL signals) from local WAL.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string", "default": "XAUUSD" },
                    "tf": { "type": "string", "default": "M5" }
                }
            }),
        ),
        mcp_tool_def(
            "get_crystal_ball_prediction",
            "Evaluates Sin Market Structure Crystal Ball [V2.0 DYNAMIC] 5-swing 40/25/20/15 historical similarity matcher, FVG Fill-% quality, Heikin-Ashi streak, HL%/HH%/LL%/LH% probabilities, and projected Target Zone from local WAL.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string", "default": "XAUUSD" },
                    "tf": { "type": "string", "default": "M5" }
                }
            }),
        ),
        mcp_tool_def(
            "get_sin_session_plans",
            "Evaluates Sin NY Trading Plan [Gold Standard] (08:00-08:15 ET NY Open Box, 1H EMA50 + Daily VWAP gates, 1:3.0 R:R) and Sin ICC Sniper Concepts (Kill Zones, ZLMA15, Auto-OTE 62%-79%, 1:2.0 R:R) from local WAL.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "symbol": { "type": "string", "default": "XAUUSD" },
                    "tf": { "type": "string", "default": "M5" },
                    "mode": { "type": "string", "enum": ["SNIPER", "BALANCED", "AGGRESSIVE"], "default": "BALANCED" }
                }
            }),
        ),
        mcp_tool_def(
            "get_setup_radar",
            "Evaluates the Unified multi-symbol God-Mode Setup Radar combining all 8 scripts, Manipulation scores, ForexLive /Orders, Presidential/CB shocks, Sami Macro fusion, Mistake Shield, and Funded-Headroom-Clamped paper blueprints from local WAL.",
            serde_json::json!({
                "type": "object",
                "properties": {}
            }),
        ),
        mcp_tool_def(
            "get_live_drive_news",
            "Reads persisted multi-platform macro news, Sami La Tempête/Le Calme fused calendar, Presidential/CB shock headlines, and ForexLive Institutional /Orders from local WAL (offline deterministic, zero outbound sockets).",
            serde_json::json!({
                "type": "object",
                "properties": {}
            }),
        ),
    ]
}

/// Builds the full `/api/mcp/manifest` JSON payload including ready-to-paste client configs.
pub fn mcp_manifest_json() -> serde_json::Value {
    let tools = mcp_tool_catalog();
    let claude_desktop = serde_json::json!({
        "mcpServers": {
            "traddy": {
                "command": "traddy-mcp",
                "args": ["--transport", "stdio"]
            }
        }
    });
    let cursor_http = serde_json::json!({
        "mcpServers": {
            "traddy": {
                "url": "http://127.0.0.1:9200/mcp"
            }
        }
    });
    let openclaw = serde_json::json!({
        "name": "traddy-mcp",
        "transport": "stdio",
        "command": "traddy-mcp",
        "args": ["--transport", "stdio"],
        "env": {
            "TRADDY_API_COST_USD": "0.00"
        }
    });

    serde_json::json!({
        "server_name": "traddy-mcp",
        "version": env!("CARGO_PKG_VERSION"),
        "transports": ["stdio", "http (/mcp)"],
        "live_orders_barred_off_mcp": true,
        "api_cost_usd": 0.0,
        "tool_count": tools.len(),
        "tools": tools,
        "client_configs": {
            "claude_desktop": serde_json::to_string_pretty(&claude_desktop).unwrap_or_default(),
            "cursor_http": serde_json::to_string_pretty(&cursor_http).unwrap_or_default(),
            "openclaw": serde_json::to_string_pretty(&openclaw).unwrap_or_default(),
        }
    })
}

async fn get_mcp_manifest() -> impl IntoResponse {
    Json(mcp_manifest_json())
}

/// Distinguishes blocked/unknown MCP methods (`-32601`) from invalid params (`-32602`).
#[derive(Debug, Clone)]
pub enum McpToolError {
    MethodNotFound(String),
    InvalidParams(String),
}

fn is_barred_live_order_tool(name: &str) -> bool {
    let low = name.trim().to_ascii_lowercase();
    low.contains("live_order")
        || low.contains("live_trade")
        || low.contains("place_live")
        || low.contains("execute_live")
        || low.contains("submit_live")
        || low.contains("broker_order")
        || low.contains("send_order_live")
        || low.contains("real_order")
}

/// Executes any of the 24 Traddy MCP tools locally against `SupervisorEngine` with `$0.00` external API keys.
/// Live order execution tools are structurally barred and return `McpToolError::MethodNotFound`.
pub fn execute_mcp_tool(
    st: &SharedSupervisor,
    tool_name: &str,
    args: &serde_json::Value,
) -> Result<serde_json::Value, McpToolError> {
    let name = tool_name.trim();
    if is_barred_live_order_tool(name) {
        return Err(McpToolError::MethodNotFound(format!(
            "Live order execution tool '{name}' is structurally barred off MCP (paper research only; zero live broker automation)."
        )));
    }

    let arg_str = |key: &str| -> Option<String> {
        args.get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let arg_f64 = |key: &str| -> Option<f64> { args.get(key).and_then(|v| v.as_f64()) };
    let arg_usize = |key: &str| -> Option<usize> {
        args.get(key)
            .and_then(|v| v.as_u64())
            .map(|u| u as usize)
    };

    match name {
        "get_market_state" => {
            let guard = lock_state(st);
            let sym = resolve_canonical_twin_symbol(&guard, arg_str("symbol").as_deref())
                .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
            let pipe = guard.evaluate_current_pipeline(&sym);
            let quote = guard.twins.get(&sym).map(|t| t.current_quote());
            Ok(serde_json::json!({
                "symbol": sym,
                "quote": quote,
                "snapshot": pipe.snapshot,
                "active_proposal": pipe.active_proposal,
                "recent_wave_transitions": pipe.wave_transitions.iter().rev().take(8).cloned().collect::<Vec<_>>(),
                "recent_rejections": pipe.rejected_setups.iter().rev().take(8).cloned().collect::<Vec<_>>(),
            }))
        }
        "get_market_microstructure" => {
            let guard = lock_state(st);
            let sym = resolve_canonical_twin_symbol(&guard, arg_str("symbol").as_deref())
                .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
            let twin = guard
                .twins
                .get(&sym)
                .ok_or_else(|| McpToolError::InvalidParams(format!("No twin for {sym}")))?;
            let tick = guard
                .instruments
                .resolve(&sym)
                .ok()
                .and_then(|i| i.tick_size.to_f64())
                .unwrap_or(0.01);
            let m5 = twin.visible_bars(Timeframe::M5);
            let m1 = twin.visible_m1_bars();
            let fp = compute_microstructure_footprint(&m5, m1.as_deref(), tick);
            Ok(serde_json::json!({
                "symbol": sym,
                "bar_count": m5.len(),
                "has_m1_bars": m1.is_some(),
                "microstructure": fp,
            }))
        }
        "run_backtest" => {
            let (sym, research_bars, wave_cfg) = {
                let guard = lock_state(st);
                let sym = resolve_canonical_twin_symbol(&guard, arg_str("symbol").as_deref())
                    .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
                let twin = guard
                    .twins
                    .get(&sym)
                    .ok_or_else(|| McpToolError::InvalidParams(format!("No twin for {sym}")))?;
                (
                    sym,
                    twin.research_bars_excluding_holdout(0.20).to_vec(),
                    guard.wave_config.clone(),
                )
            };
            let eq = arg_f64("starting_equity_usd")
                .and_then(Decimal::from_f64_retain)
                .filter(|d| *d > Decimal::ZERO)
                .unwrap_or(dec!(100000));
            let report = run_deterministic_backtest(
                &sym,
                &research_bars,
                eq,
                &SimulationCostModel::default(),
                AblationMode::ConfluenceFull,
                wave_cfg,
            );
            serde_json::to_value(report)
                .map_err(|e| McpToolError::InvalidParams(format!("serialize error: {e}")))
        }
        "run_overfit_diagnostics" => {
            let (sym, all_bars, wave_cfg) = {
                let guard = lock_state(st);
                let sym = resolve_canonical_twin_symbol(&guard, arg_str("symbol").as_deref())
                    .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
                let twin = guard
                    .twins
                    .get(&sym)
                    .ok_or_else(|| McpToolError::InvalidParams(format!("No twin for {sym}")))?;
                (
                    sym,
                    twin.all_m5_bars_for_sealed_audit().to_vec(),
                    guard.wave_config.clone(),
                )
            };
            let (ablation_matrix, split_plan) = run_research_ablation_matrix_excluding_holdout(
                &sym,
                &all_bars,
                3,
                0.20,
                12,
                6,
                dec!(100000),
                &SimulationCostModel::default(),
                wave_cfg,
            );
            let primary_r: Vec<f64> = ablation_matrix
                .iter()
                .find(|r| r.ablation_mode == AblationMode::ConfluenceFull)
                .map(|r| r.trades.iter().map(|t| t.r_multiple).collect())
                .unwrap_or_default();
            let dsr = compute_deflated_sharpe_ratio(&primary_r, ablation_matrix.len().max(1), None);
            let streams: Vec<Vec<f64>> = ablation_matrix
                .iter()
                .map(|r| r.trades.iter().map(|t| t.r_multiple).collect())
                .collect();
            let pbo = compute_cscv_pbo(&streams, 8);
            let mc = block_bootstrap_monte_carlo(&primary_r, 2, 250, 42);
            Ok(serde_json::json!({
                "symbol": sym,
                "split_plan": split_plan,
                "deflated_sharpe": dsr,
                "cscv_pbo": pbo,
                "monte_carlo": mc,
                "ablation_count": ablation_matrix.len(),
            }))
        }
        "list_alpha_zoo" => Ok(serde_json::json!({
            "count": alpha_zoo_catalog().len(),
            "factors": alpha_zoo_catalog(),
        })),
        "run_alpha_bench" => {
            let (sym, research_m5) = {
                let guard = lock_state(st);
                let sym = resolve_canonical_twin_symbol(&guard, arg_str("symbol").as_deref())
                    .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
                let twin = guard
                    .twins
                    .get(&sym)
                    .ok_or_else(|| McpToolError::InvalidParams(format!("No twin for {sym}")))?;
                (sym, twin.research_bars_excluding_holdout(0.20).to_vec())
            };
            let q = AlphaZooQuery {
                symbol: Some(sym.clone()),
                capital: arg_f64("capital"),
                slippage_bps: arg_f64("slippage_bps"),
                impact_coefficient: arg_f64("impact_coefficient"),
                borrow_rate: arg_f64("borrow_rate"),
                max_participation: arg_f64("max_participation"),
            };
            let cost = build_factor_cost_scenario(&q);
            let bars = extract_research_bars_m15_or_m5(&research_m5);
            let report: AlphaZooReport = run_alpha_zoo_bench(&sym, &bars, &cost);
            serde_json::to_value(report)
                .map_err(|e| McpToolError::InvalidParams(format!("serialize error: {e}")))
        }
        "compare_strategies" => {
            let (sym, research_m5, wave_cfg) = {
                let guard = lock_state(st);
                let sym = resolve_canonical_twin_symbol(&guard, arg_str("symbol").as_deref())
                    .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
                let twin = guard
                    .twins
                    .get(&sym)
                    .ok_or_else(|| McpToolError::InvalidParams(format!("No twin for {sym}")))?;
                (
                    sym,
                    twin.research_bars_excluding_holdout(0.20).to_vec(),
                    guard.wave_config.clone(),
                )
            };
            let a = arg_str("a").unwrap_or_else(|| "icc_canonical".to_string());
            let b = arg_str("b").unwrap_or_else(|| "trend_baseline".to_string());
            let bundle = compute_strategy_compare_bundle(
                &sym,
                &research_m5,
                wave_cfg,
                &a,
                &b,
                arg_usize("start_idx"),
                arg_usize("end_idx"),
            );
            serde_json::to_value(bundle)
                .map_err(|e| McpToolError::InvalidParams(format!("serialize error: {e}")))
        }
        "scan_strategy_decay" => {
            let (sym, research_m5, wave_cfg) = {
                let guard = lock_state(st);
                let sym = resolve_canonical_twin_symbol(&guard, arg_str("symbol").as_deref())
                    .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
                let twin = guard
                    .twins
                    .get(&sym)
                    .ok_or_else(|| McpToolError::InvalidParams(format!("No twin for {sym}")))?;
                (
                    sym,
                    twin.research_bars_excluding_holdout(0.20).to_vec(),
                    guard.wave_config.clone(),
                )
            };
            let bundle = compute_strategy_compare_bundle(
                &sym,
                &research_m5,
                wave_cfg,
                "icc_canonical",
                "trend_baseline",
                None,
                None,
            );
            Ok(serde_json::json!({
                "symbol": bundle.symbol,
                "total_shared_bars": bundle.total_shared_bars,
                "decay_reports": bundle.decay_reports,
            }))
        }
        "analyze_options_payoff" => {
            let (sym, spot) = {
                let guard = lock_state(st);
                latest_spot_for_symbol(&guard, arg_str("symbol").as_deref())
            };
            let presets = default_options_presets(spot);
            let primary: OptionsStrategySpec = if let Some(p_val) = args.get("primary") {
                serde_json::from_value(p_val.clone()).map_err(|e| {
                    McpToolError::InvalidParams(format!("invalid primary strategy: {e}"))
                })?
            } else {
                let preset = arg_str("preset").unwrap_or_else(|| "iron_condor".to_string());
                presets
                    .iter()
                    .find(|p| p.name.eq_ignore_ascii_case(&preset))
                    .cloned()
                    .unwrap_or_else(|| presets[0].clone())
            };
            let alternative: Option<OptionsStrategySpec> = if let Some(a_val) = args.get("alternative")
            {
                if a_val.is_null() {
                    None
                } else {
                    Some(serde_json::from_value(a_val.clone()).map_err(|e| {
                        McpToolError::InvalidParams(format!("invalid alternative strategy: {e}"))
                    })?)
                }
            } else {
                arg_str("alt_preset").and_then(|ap| {
                    presets
                        .iter()
                        .find(|p| p.name.eq_ignore_ascii_case(&ap))
                        .cloned()
                })
            };
            let steps = arg_usize("spot_steps").unwrap_or(81);
            let payoff = analyze_options_payoff(
                &primary,
                alternative.as_ref(),
                steps,
                &[-0.10, -0.05, 0.0, 0.05, 0.10],
            );
            Ok(serde_json::json!({
                "symbol": sym,
                "spot": primary.spot,
                "payoff": payoff,
            }))
        }
        "diagnose_iv_surface" => {
            let (_sym, default_spot) = {
                let guard = lock_state(st);
                latest_spot_for_symbol(&guard, arg_str("symbol").as_deref())
            };
            let spot = arg_f64("spot")
                .filter(|s| s.is_finite() && *s > 0.0)
                .unwrap_or(default_spot);
            let r = arg_f64("risk_free_rate").unwrap_or(DEFAULT_RISK_FREE_RATE);
            let q = arg_f64("dividend_yield").unwrap_or(DEFAULT_DIVIDEND_YIELD);
            let obs: Vec<IvObservation> = if let Some(arr) = args.get("observations") {
                serde_json::from_value(arr.clone())
                    .map_err(|e| McpToolError::InvalidParams(format!("invalid observations: {e}")))?
            } else {
                default_iv_observations(spot)
            };
            let diag = diagnose_iv_surface(&obs, spot, r, q);
            serde_json::to_value(diag)
                .map_err(|e| McpToolError::InvalidParams(format!("serialize error: {e}")))
        }
        "portfolio_risk_xray" => {
            let series = {
                let guard = lock_state(st);
                snapshot_multi_asset_returns(&guard)
            };
            let conf = arg_f64("confidence").unwrap_or(DEFAULT_CONFIDENCE);
            let weights: Option<HashMap<String, f64>> = args
                .get("weights")
                .filter(|v| !v.is_null())
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()
                .map_err(|e| McpToolError::InvalidParams(format!("invalid weights: {e}")))?;
            let bundle = compute_risk_xray_bundle(&series, weights.as_ref(), conf);
            serde_json::to_value(bundle)
                .map_err(|e| McpToolError::InvalidParams(format!("serialize error: {e}")))
        }
        "correlation_regime_matrix" => {
            let series = {
                let guard = lock_state(st);
                snapshot_multi_asset_returns(&guard)
            };
            let window = arg_usize("recent_window").unwrap_or(DEFAULT_CORR_RECENT_WINDOW);
            let report = compute_correlation_regime_matrix(&series, window);
            serde_json::to_value(report)
                .map_err(|e| McpToolError::InvalidParams(format!("serialize error: {e}")))
        }
        "var_backtest_audit" => {
            let series = {
                let guard = lock_state(st);
                snapshot_multi_asset_returns(&guard)
            };
            let conf = arg_f64("confidence").unwrap_or(DEFAULT_CONFIDENCE);
            let weights: Option<HashMap<String, f64>> = args
                .get("weights")
                .filter(|v| !v.is_null())
                .map(|v| serde_json::from_value(v.clone()))
                .transpose()
                .map_err(|e| McpToolError::InvalidParams(format!("invalid weights: {e}")))?;
            let bundle = compute_risk_xray_bundle(&series, weights.as_ref(), conf);
            serde_json::to_value(bundle.var_backtest)
                .map_err(|e| McpToolError::InvalidParams(format!("serialize error: {e}")))
        }
        "run_shadow_account" => {
            let stream = arg_str("stream")
                .unwrap_or_else(|| "simulated".to_string())
                .to_ascii_lowercase();
            let (sym, research_m5, wave_cfg, paper_trades, actual_fills, annotations) = {
                let guard = lock_state(st);
                let sym = resolve_canonical_twin_symbol(&guard, arg_str("symbol").as_deref())
                    .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
                let research_m5 = guard
                    .twins
                    .get(&sym)
                    .map(|t| t.research_bars_excluding_holdout(0.20).to_vec())
                    .unwrap_or_default();
                (
                    sym,
                    research_m5,
                    guard.wave_config.clone(),
                    guard.paper_broker.list_closed_trades(),
                    guard.imported_actual_fills.clone(),
                    guard.journal_annotations.clone(),
                )
            };
            let report = compute_shadow_account_for_stream(
                &sym,
                &stream,
                research_m5,
                wave_cfg,
                paper_trades,
                actual_fills,
                annotations,
            )
            .map_err(McpToolError::InvalidParams)?;
            Ok(serde_json::json!({
                "symbol": sym,
                "stream": stream,
                "report": report,
            }))
        }
        "list_desk_presets" => Ok(serde_json::json!({
            "presets": list_desk_presets(),
        })),
        "run_desk" => {
            let raw_preset = arg_str("preset_id").unwrap_or_else(|| "investment_committee".to_string());
            let preset_id = validate_preset_name(&raw_preset).map_err(McpToolError::InvalidParams)?;
            let (desk_store, tid, inputs) = {
                let guard = lock_state(st);
                let inputs = snapshot_desk_context_inputs(&guard, arg_str("symbol").as_deref())
                    .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
                (
                    Arc::clone(&guard.desk_store),
                    guard.tenant_id.as_str().to_string(),
                    inputs,
                )
            };
            let symbol = inputs.symbol.clone();
            let desk_ctx = compute_live_desk_context(inputs);
            let prompt = arg_str("prompt").unwrap_or_else(|| {
                format!("MCP committee audit on {symbol} (paper research only).")
            });
            let mut store = desk_store.lock().unwrap_or_else(|p| p.into_inner());
            let record = store
                .run_desk(&tid, &preset_id, &symbol, &prompt, &desk_ctx)
                .map_err(McpToolError::InvalidParams)?;
            serde_json::to_value(record)
                .map_err(|e| McpToolError::InvalidParams(format!("serialize error: {e}")))
        }
        "get_swarm_verdict" => {
            let guard = lock_state(st);
            let sym = resolve_canonical_twin_symbol(&guard, arg_str("symbol").as_deref())
                .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
            let pipe = guard.evaluate_current_pipeline(&sym);
            Ok(serde_json::json!({
                "symbol": sym,
                "adversarial_verdict": pipe.adversarial,
                "confluence": pipe.snapshot.confluence,
            }))
        }
        "compile_strategy_ir_pine" => {
            let guard = lock_state(st);
            let ir = &guard.strategy_ir;
            Ok(serde_json::json!({
                "ir_hash": ir.ir_hash(),
                "strategy_name": ir.name,
                "pine_v6": compile_to_pine_v6(ir),
                "rust_research": compile_to_rust_research(ir),
            }))
        }
        "query_hindsight_memory" => {
            let text = arg_str("text").unwrap_or_else(|| "ICC wave".to_string());
            let guard = lock_state(st);
            let as_of = guard
                .twins
                .get(&guard.active_symbol)
                .map(|t| t.virtual_clock_ms)
                .unwrap_or(i64::MAX);
            let (hits, receipt) = guard.memory.recall_with_receipt(&RecallQuery {
                text,
                banks: Vec::new(),
                instrument: arg_str("instrument"),
                timeframe: None,
                regime: None,
                as_of_ms: as_of,
                top_k: arg_usize("top_k").unwrap_or(5).clamp(1, 25),
            });
            Ok(serde_json::json!({
                "as_of_ms": as_of,
                "receipt": receipt,
                "hits": hits,
            }))
        }
        "query_knowledge_graph" => {
            let guard = lock_state(st);
            // Fail-closed: MCP never reads private ACL nodes (`allow_private_acl: false`).
            let snap = guard.knowledge_graph.query_graph(
                arg_str("entity_type").as_deref(),
                arg_str("namespace").as_deref(),
                arg_str("text").as_deref(),
                false,
            );
            serde_json::to_value(snap)
                .map_err(|e| McpToolError::InvalidParams(format!("serialize error: {e}")))
        }
        "get_macro_news_intelligence" => {
            let guard = lock_state(st);
            let sym = resolve_canonical_twin_symbol(&guard, arg_str("symbol").as_deref())
                .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
            let regime = arg_str("regime").unwrap_or_else(|| "ALL".to_string());
            let surprise = arg_str("surprise").unwrap_or_else(|| "ALL".to_string());
            let twin = guard
                .twins
                .get(&sym)
                .ok_or_else(|| McpToolError::InvalidParams(format!("No twin for {sym}")))?;
            let research = twin.research_bars_excluding_holdout(0.20);
            let as_of = research
                .last()
                .map(|b| b.close_time_ms)
                .unwrap_or(twin.virtual_clock_ms);
            let m1_vec = twin.visible_m1_bars();
            let study = guard.news.compute_bar_driven_event_study_with_m1(
                research,
                m1_vec.as_deref(),
                &sym,
                as_of,
                &regime,
                &surprise,
            );
            Ok(serde_json::json!({
                "symbol": sym,
                "as_of_research_ms": as_of,
                "sealed_holdout_excluded": true,
                "vintages": guard.news.events_as_of(as_of),
                "event_study_summary": study.summary,
                "observation_count": study.observations.len(),
            }))
        }
        "get_funded_accounts_status" => {
            let guard = lock_state(st);
            let now_ms = guard
                .twins
                .get(&guard.active_symbol)
                .map(|t| t.virtual_clock_ms)
                .unwrap_or(0);
            let policies = guard.funded_accounts.list();
            let health: Vec<_> = policies
                .iter()
                .map(|pol| {
                    let acc = build_live_account_state(&guard, &pol.account_id, now_ms);
                    evaluate_funded_account_health(&acc, pol)
                })
                .collect();
            Ok(serde_json::json!({
                "active_account_id": guard.active_account_id,
                "funded_health": health,
                "live_orders_barred_off_mcp": true,
                "topstep_mandatory_override": {
                    "remote_mcp_order_triggers": "HARD_DENIED",
                    "live_funded_projectx_api": "INELIGIBLE_OBSERVATION_ONLY",
                    "cross_firm_copier": "PROHIBITED"
                }
            }))
        }
        "list_scheduled_briefs" => {
            let maybe_playbook = arg_str("run_playbook_id");
            let maybe_sym = arg_str("symbol");
            let (desk_store, tid, maybe_inputs) = {
                let guard = lock_state(st);
                let inputs = if maybe_playbook.is_some() {
                    Some(
                        snapshot_desk_context_inputs(&guard, maybe_sym.as_deref())
                            .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?,
                    )
                } else {
                    None
                };
                (
                    Arc::clone(&guard.desk_store),
                    guard.tenant_id.as_str().to_string(),
                    inputs,
                )
            };

            let maybe_delivery = if let (Some(pb_id), Some(inputs)) = (maybe_playbook, maybe_inputs)
            {
                let sym = inputs.symbol.clone();
                let ctx = compute_live_desk_context(inputs);
                let mut store = desk_store.lock().unwrap_or_else(|p| p.into_inner());
                Some(
                    store
                        .run_playbook(&tid, &pb_id, &sym, &ctx)
                        .map_err(McpToolError::InvalidParams)?,
                )
            } else {
                None
            };

            let mut store = desk_store.lock().unwrap_or_else(|p| p.into_inner());
            let alert_rules = store
                .list_alert_rules(&tid)
                .map_err(McpToolError::InvalidParams)?;
            let outbox = store
                .list_outbox(&tid)
                .map_err(McpToolError::InvalidParams)?;
            Ok(serde_json::json!({
                "playbooks": list_research_playbooks(),
                "alert_rules": alert_rules,
                "outbox": outbox,
                "last_delivery": maybe_delivery,
            }))
        }
        "simulate_paper_order" => {
            // LOCAL PAPER SIMULATION ONLY — zero live broker execution!
            let guard = lock_state(st);
            let sym = resolve_canonical_twin_symbol(&guard, arg_str("symbol").as_deref())
                .map_err(|(_, b)| McpToolError::InvalidParams(b.0.to_string()))?;
            let inst = guard
                .instruments
                .resolve(&sym)
                .map_err(|e| McpToolError::InvalidParams(e.to_string()))?
                .clone();
            let twin = guard
                .twins
                .get(&sym)
                .ok_or_else(|| McpToolError::InvalidParams(format!("No twin for {sym}")))?;
            let quote = twin.current_quote_with_spec(&inst);
            let now_ms = twin.virtual_clock_ms + 10;

            let side_str = arg_str("side").unwrap_or_else(|| "BUY".to_string());
            let side = match side_str.to_ascii_uppercase().as_str() {
                "BUY" | "LONG" => Side::Buy,
                "SELL" | "SHORT" => Side::Sell,
                other => {
                    return Err(McpToolError::InvalidParams(format!(
                        "invalid side '{other}': expected BUY or SELL"
                    )));
                }
            };
            let entry_px = match side {
                Side::Buy => quote.ask,
                Side::Sell => quote.bid,
            };
            let default_dist = (inst.tick_size * dec!(100)).max(entry_px * dec!(0.0025));
            let stop_loss = arg_f64("stop_loss")
                .and_then(Decimal::from_f64_retain)
                .unwrap_or_else(|| match side {
                    Side::Buy => entry_px - default_dist,
                    Side::Sell => entry_px + default_dist,
                });
            let take_profit = arg_f64("take_profit")
                .and_then(Decimal::from_f64_retain)
                .unwrap_or_else(|| match side {
                    Side::Buy => entry_px + default_dist * dec!(2),
                    Side::Sell => entry_px - default_dist * dec!(2),
                });
            let risk_pct = arg_f64("risk_pct")
                .and_then(Decimal::from_f64_retain)
                .unwrap_or(dec!(0.5));

            let account_id = "LOCAL-PAPER-01";
            let acc_state = build_live_account_state(&guard, account_id, now_ms);
            let policy = guard.funded_accounts.get(account_id).cloned();
            let intent = TradeIntent {
                account_id: account_id.to_string(),
                symbol: sym.clone(),
                side,
                entry_price: entry_px,
                stop_loss,
                take_profit,
                requested_risk_pct: risk_pct,
                is_remote_trigger: false,
                is_cross_firm_copy: false,
                is_live_order_attempt: false,
            };

            let decision = RiskGate::evaluate(
                &intent,
                &inst,
                &quote,
                now_ms,
                &acc_state,
                &guard.risk_limits,
                policy.as_ref(),
                guard.kill_switch_engaged,
            );
            let (status, detail) = match decision {
                RiskDecision::Approved(sizing) => (
                    "SIMULATED_PAPER_APPROVED",
                    serde_json::json!({
                        "order_type": OrderType::Market,
                        "entry_price": entry_px,
                        "stop_loss": stop_loss,
                        "take_profit": take_profit,
                        "sizing": sizing,
                    }),
                ),
                RiskDecision::Vetoed(vetoes) => (
                    "SIMULATED_PAPER_VETOED",
                    serde_json::json!({ "vetoes": vetoes }),
                ),
            };
            Ok(serde_json::json!({
                "status": status,
                "execution_mode": "LOCAL_PAPER_SIMULATION_ONLY",
                "live_broker_touched": false,
                "account_id": account_id,
                "symbol": sym,
                "side": side,
                "detail": detail,
            }))
        }
        "brinson_attribution" => {
            let periods = arg_usize("periods").unwrap_or(4);
            let pw: Option<BTreeMap<String, f64>> = args
                .get("portfolio_weights")
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            let bw: Option<BTreeMap<String, f64>> = args
                .get("benchmark_weights")
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            let series = {
                let guard = lock_state(st);
                snapshot_multi_asset_returns(&guard)
            };
            let bundle = compute_brinson_attribution_bundle(&series, pw.as_ref(), bw.as_ref(), periods)
                .map_err(McpToolError::InvalidParams)?;
            serde_json::to_value(bundle)
                .map_err(|e| McpToolError::InvalidParams(format!("serialize error: {e}")))
        }
        "propose_portfolio_rebalance" => {
            let equity = arg_f64("total_equity_usd").unwrap_or(100_000.0);
            let slippage = arg_f64("slippage_bps").unwrap_or(5.0);
            let target: BTreeMap<String, f64> = args
                .get("target_weights")
                .ok_or_else(|| McpToolError::InvalidParams("target_weights is required".to_string()))
                .and_then(|v| {
                    serde_json::from_value::<BTreeMap<String, f64>>(v.clone())
                        .map_err(|e| McpToolError::InvalidParams(format!("invalid target_weights: {e}")))
                })?
                .into_iter()
                .map(|(k, v)| (k.trim().to_ascii_uppercase(), v))
                .collect();
            let current: BTreeMap<String, f64> = match args
                .get("current_weights")
                .and_then(|v| serde_json::from_value::<BTreeMap<String, f64>>(v.clone()).ok())
            {
                Some(m) if !m.is_empty() => m
                    .into_iter()
                    .map(|(k, v)| (k.trim().to_ascii_uppercase(), v))
                    .collect(),
                _ => {
                    let series = {
                        let guard = lock_state(st);
                        snapshot_multi_asset_returns(&guard)
                    };
                    series
                        .iter()
                        .map(|(sym, _)| (sym.clone(), default_desk_weight(sym)))
                        .collect()
                }
            };
            let report: RebalanceProposalReport =
                propose_portfolio_rebalance(equity, &current, &target, slippage)
                    .map_err(McpToolError::InvalidParams)?;
            serde_json::to_value(report)
                .map_err(|e| McpToolError::InvalidParams(format!("serialize error: {e}")))
        }
        "get_manipulation_zones" => crate::live_intel::mcp_get_manipulation_zones(
            st,
            arg_str("symbol").as_deref(),
            arg_str("tf").as_deref(),
        )
        .map_err(McpToolError::InvalidParams),
        "get_tony_apex_vfi" => crate::live_intel::mcp_get_tony_apex_vfi(
            st,
            arg_str("symbol").as_deref(),
            arg_str("tf").as_deref(),
        )
        .map_err(McpToolError::InvalidParams),
        "get_crystal_ball_prediction" => crate::live_intel::mcp_get_crystal_ball_prediction(
            st,
            arg_str("symbol").as_deref(),
            arg_str("tf").as_deref(),
        )
        .map_err(McpToolError::InvalidParams),
        "get_sin_session_plans" => crate::live_intel::mcp_get_sin_session_plans(
            st,
            arg_str("symbol").as_deref(),
            arg_str("tf").as_deref(),
            arg_str("mode").as_deref(),
        )
        .map_err(McpToolError::InvalidParams),
        "get_setup_radar" => {
            crate::live_intel::mcp_get_setup_radar(st).map_err(McpToolError::InvalidParams)
        }
        "get_live_drive_news" => {
            crate::live_intel::mcp_get_live_drive_news(st).map_err(McpToolError::InvalidParams)
        }
        unknown => Err(McpToolError::MethodNotFound(format!(
            "unknown MCP tool '{unknown}'"
        ))),
    }
}
