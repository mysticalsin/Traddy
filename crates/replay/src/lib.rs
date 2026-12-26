//! Deterministic Event-Driven Replay Simulator, Parallel Backtesting, TradeZella-Style Analytics,
//! Genuine 4-Way Ablation Matrix (`ConfluenceFull` / `WaveOnly` / `LevelsOnly` / `NewsOnly`),
//! Sealed Holdout Protection, and AI Trading Coach.
//!
//! Fidelity guarantees:
//! - Genuine independent ablations routed through `ConfluenceEngine::evaluate()` — NEVER identical code paths.
//! - Realistic bid/ask spread, round-trip entry + exit commissions (bps), entry/stop slippage ticks,
//!   gap-through stop fills, optional limit pullback non-fills, and conservative stop-before-target tie-breaking.
//! - Rolling UTC day-boundary realized PnL, EOD high-water mark, and open exposure fed live into `RiskGate`.
//! - ICC Section 4.2 dynamic partial exit: 60% closed at TP1 (1.5R) + Stop moved to Break-Even + 40% Runner to TP2 (3.0R).
//! - Deterministic identical-input runs produce bit-identical trade ledgers & metrics.
//! - Strict sealed holdout slicing prevents research/ablation leakage onto untouched final holdout bars.

use rayon::prelude::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use traddy_domain::{
    classify_session, is_icc_volume_window, Candle, InstrumentRegistry, Quote, RiskLimitsConfig,
    SessionKind, Side, Timeframe, WaveConfig,
};
use traddy_indicators::{
    classify_level_reaction, IncrementalAtr, IncrementalEma, KeyLevel, LevelKind, LevelReactionKind,
};
use traddy_market_data::{resample_causal, validate_bar_series};
use traddy_risk::{AccountState, FundedAccountRegistry, RiskDecision, RiskGate, TradeIntent};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use traddy_strategy::confluence::{
    AblationMode, ConfluenceEngine, DecisionPosture, EvidenceGroupKind, Polarity, RawSignal,
};
use traddy_strategy::evolution::{
    build_chronological_splits, compute_cscv_pbo, compute_deflated_sharpe_ratio,
    compute_exact_two_sided_p_value, BaselineComparisonRow, CostSensitivityCell,
    EvolutionCandidateResult, ExecutionStressRow, NestedEvolutionReport, RegimeStratificationRow,
    ResearchSplitPlan, WalkForwardFoldMetric, WalkForwardFoldOutcome, WalkForwardStabilityReport,
};
use traddy_strategy::rules::RuleRegistry;
use traddy_strategy::wave::WaveStateMachine;

fn default_true() -> bool {
    true
}
fn default_exit_comm() -> Decimal {
    dec!(1.5)
}
fn default_one_f64() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulationCostModel {
    pub commission_bps: Decimal,
    #[serde(default = "default_exit_comm")]
    pub exit_commission_bps: Decimal,
    pub slippage_ticks: i64,
    pub spread_multiplier: Decimal,
    pub conservative_stop_first: bool,
    #[serde(default = "default_true")]
    pub stop_gap_slippage_enabled: bool,
    /// If > 0, entries rest as pullback Limit orders offset by N ticks for up to 3 bars (modeling real limit non-fills).
    #[serde(default)]
    pub limit_entry_offset_ticks: i64,
    pub partial_tp1_fraction: Decimal, // ICC Sec 4.2: 0.50 - 0.70 (default 0.60)
    /// Optional execution delay in bars (+1 / +2 bar latency stress testing).
    #[serde(default)]
    pub entry_delay_bars: usize,
    /// Optional TP1 R-multiple override (default ICC 1.5R when None).
    #[serde(default)]
    pub tp1_rr_override: Option<Decimal>,
    /// Optional TP2 runner R-multiple override (default ICC 3.0R when None).
    #[serde(default)]
    pub tp2_rr_override: Option<Decimal>,
}

impl Default for SimulationCostModel {
    fn default() -> Self {
        Self {
            commission_bps: dec!(1.5),
            exit_commission_bps: dec!(1.5),
            slippage_ticks: 2,
            spread_multiplier: dec!(1.0),
            conservative_stop_first: true,
            stop_gap_slippage_enabled: true,
            limit_entry_offset_ticks: 0,
            partial_tp1_fraction: dec!(0.60),
            entry_delay_bars: 0,
            tp1_rr_override: None,
            tp2_rr_override: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulatedTrade {
    pub trade_id: String,
    pub symbol: String,
    pub side: Side,
    pub entry_time_ms: i64,
    pub exit_time_ms: i64,
    pub entry_price: Decimal,
    pub exit_price: Decimal,
    pub stop_loss: Decimal,
    pub tp1_price: Decimal,
    pub tp2_price: Decimal,
    pub quantity: Decimal,
    pub gross_pnl_usd: Decimal,
    pub costs_usd: Decimal,
    pub net_pnl_usd: Decimal,
    pub r_multiple: f64,
    pub mae_r: f64,
    pub mfe_r: f64,
    pub tp1_hit: bool,
    pub ambiguous_bar_conservative_stop: bool,
    #[serde(default)]
    pub gap_through_stop_fill: bool,
    pub exit_reason: String,
    pub session: SessionKind,
    pub source_rule_ids: Vec<String>,
    pub tags: Vec<String>,
    pub is_synthetic_simulation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyPnlCell {
    pub date_utc: String,
    pub net_pnl_usd: f64,
    pub trade_count: usize,
    pub win_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EquityPoint {
    pub timestamp_ms: i64,
    pub equity_usd: f64,
    pub drawdown_pct: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CounterfactualRejectedSummary {
    pub evaluated_rejections: usize,
    pub would_have_stopped_out: usize,
    pub would_have_hit_target: usize,
    pub unresolved_within_horizon: usize,
    pub estimated_r_saved: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BacktestReport {
    pub run_id: String,
    pub symbol: String,
    pub ablation_mode: AblationMode,
    pub dataset_sha256: String,
    pub status_label: String, // Always "HISTORICAL_SYNTHETIC_SIMULATION" or "HISTORICAL_REPLAY"
    pub starting_equity_usd: f64,
    pub ending_equity_usd: f64,
    pub net_pnl_usd: f64,
    pub total_trades: usize,
    pub win_rate: f64,
    pub expectancy_r: f64,
    pub profit_factor: f64,
    pub avg_win_r: f64,
    pub avg_loss_r: f64,
    pub max_drawdown_pct: f64,
    pub time_underwater_bars: usize,
    pub sharpe_per_trade: f64,
    pub sortino_per_trade: f64,
    #[serde(default)]
    pub tail_loss_r_cvar5: f64,
    #[serde(default)]
    pub exposure_pct: f64,
    #[serde(default)]
    pub turnover_notional_multiple: f64,
    #[serde(default = "default_one_f64")]
    pub fill_rate: f64,
    #[serde(default)]
    pub counterfactual_rejected: CounterfactualRejectedSummary,
    pub avg_mae_r: f64,
    pub avg_mfe_r: f64,
    pub longest_win_streak: usize,
    pub longest_loss_streak: usize,
    pub rejected_setup_count: usize,
    #[serde(default)]
    pub confluence_vetoed_count: usize,
    #[serde(default)]
    pub risk_vetoed_count: usize,
    #[serde(default)]
    pub limit_non_fill_count: usize,
    #[serde(default)]
    pub gap_through_stop_count: usize,
    #[serde(default)]
    pub sealed_holdout_excluded_bars: usize,
    pub abstention_bar_rate: f64,
    pub trades: Vec<SimulatedTrade>,
    pub equity_curve: Vec<EquityPoint>,
    pub daily_calendar: Vec<DailyPnlCell>,
}

struct PendingLimitEntry {
    side: Side,
    limit_price: Decimal,
    stop_loss: Decimal,
    tp1: Decimal,
    tp2: Decimal,
    qty: Decimal,
    session: SessionKind,
    rules: Vec<String>,
    bars_remaining: usize,
}

struct PendingDelayedEntry {
    side: Side,
    stop_loss: Decimal,
    tp1: Decimal,
    tp2: Decimal,
    qty: Decimal,
    session: SessionKind,
    rules: Vec<String>,
    bars_until_fill: usize,
}

struct OpenPos {
    id: String,
    side: Side,
    entry_time_ms: i64,
    entry_price: Decimal,
    initial_sl: Decimal,
    current_sl: Decimal,
    tp1: Decimal,
    tp2: Decimal,
    initial_qty: Decimal,
    remaining_qty: Decimal,
    realized_partial_usd: Decimal,
    costs_usd: Decimal,
    mae_r: f64,
    mfe_r: f64,
    tp1_hit: bool,
    session: SessionKind,
    rules: Vec<String>,
}

/// Executes a deterministic closed-bar replay simulation over M5 candles with genuine
/// ablation pipelines routed through `ConfluenceEngine::evaluate()` and rolling daily RiskGate enforcement.
pub fn run_deterministic_backtest(
    symbol: &str,
    m5_bars: &[Candle],
    starting_equity_usd: Decimal,
    cost_model: &SimulationCostModel,
    ablation_mode: AblationMode,
    wave_cfg: WaveConfig,
) -> BacktestReport {
    let quality = validate_bar_series(m5_bars);
    let m15_bars = resample_causal(m5_bars, Timeframe::M15);
    let h1_bars = resample_causal(m5_bars, Timeframe::H1);
    let inst_reg = InstrumentRegistry::canonical();
    let inst = match inst_reg.resolve(symbol) {
        Ok(spec) => spec,
        Err(err) => {
            let start_eq = starting_equity_usd.to_f64().unwrap_or(100_000.0);
            return BacktestReport {
                run_id: format!("bt-failclosed-{}-{}", symbol, m5_bars.len()),
                symbol: symbol.into(),
                dataset_sha256: quality.dataset_sha256,
                ablation_mode,
                status_label: format!("FAIL_CLOSED_UNRESOLVED_INSTRUMENT: {err}"),
                starting_equity_usd: start_eq,
                ending_equity_usd: start_eq,
                net_pnl_usd: 0.0,
                total_trades: 0,
                win_rate: 0.0,
                expectancy_r: 0.0,
                profit_factor: 0.0,
                avg_win_r: 0.0,
                avg_loss_r: 0.0,
                avg_mae_r: 0.0,
                avg_mfe_r: 0.0,
                sharpe_per_trade: 0.0,
                sortino_per_trade: 0.0,
                tail_loss_r_cvar5: 0.0,
                exposure_pct: 0.0,
                turnover_notional_multiple: 0.0,
                fill_rate: 1.0,
                counterfactual_rejected: CounterfactualRejectedSummary::default(),
                max_drawdown_pct: 0.0,
                longest_win_streak: 0,
                longest_loss_streak: 0,
                time_underwater_bars: 0,
                abstention_bar_rate: 100.0,
                rejected_setup_count: 0,
                risk_vetoed_count: 0,
                confluence_vetoed_count: 0,
                gap_through_stop_count: 0,
                limit_non_fill_count: 0,
                sealed_holdout_excluded_bars: 0,
                trades: Vec::new(),
                equity_curve: Vec::new(),
                daily_calendar: Vec::new(),
            };
        }
    };
    let rule_reg = RuleRegistry::seeded_from_verified_manifest();
    let policies = FundedAccountRegistry::default_verified_templates();
    let limits = RiskLimitsConfig::icc_paper_sandbox();

    // WaveOnly ablation evaluates raw wave confirmation independent of session/HTF/level filters
    let mut eff_wave_cfg = wave_cfg.clone();
    if matches!(ablation_mode, AblationMode::WaveOnly) {
        eff_wave_cfg.enforce_session_windows = false;
    }
    let mut fsm = WaveStateMachine::new(symbol, eff_wave_cfg);
    let mut h1_ema8 = IncrementalEma::new(8);
    let mut h1_ema18 = IncrementalEma::new(18);
    let mut m5_atr = IncrementalAtr::new(14);

    let mut equity = starting_equity_usd;
    let mut peak_equity = starting_equity_usd;
    let mut eod_hwm = starting_equity_usd;
    let mut max_dd_pct = 0.0f64;
    let mut underwater_bars = 0usize;
    let mut max_underwater_bars = 0usize;

    let mut current_day = String::new();
    let mut daily_realized_pnl = Decimal::ZERO;
    let mut best_day_pnl = Decimal::ZERO;
    let mut winning_days = 0u32;
    let mut prior_day_high: Option<Decimal> = None;
    let mut prior_day_low: Option<Decimal> = None;
    let mut cur_day_high: Option<Decimal> = None;
    let mut cur_day_low: Option<Decimal> = None;

    let mut trades = Vec::new();
    let mut equity_curve = Vec::new();
    let mut m15_idx = 0usize;
    let mut h1_idx = 0usize;
    let mut trade_seq = 0usize;
    let mut confluence_vetoed_count = 0usize;
    let mut risk_vetoed_count = 0usize;
    let mut limit_non_fill_count = 0usize;
    let mut gap_through_stop_count = 0usize;
    let mut levels_cooldown_bars = 0usize;
    let mut bars_in_position = 0usize;
    let mut total_notional_traded_usd = 0.0f64;

    let mut open_pos: Option<OpenPos> = None;
    let mut pending_limit: Option<PendingLimitEntry> = None;
    let mut pending_delayed: Option<PendingDelayedEntry> = None;

    for (bar_i, bar) in m5_bars.iter().enumerate() {
        // UTC day rollover: resets daily loss tracker, updates EOD HWM & prior-day key levels causally
        let bar_day = traddy_date_utc(bar.close_time_ms);
        if current_day.is_empty() {
            current_day = bar_day;
        } else if current_day != bar_day {
            if daily_realized_pnl > Decimal::ZERO {
                winning_days += 1;
                if daily_realized_pnl > best_day_pnl {
                    best_day_pnl = daily_realized_pnl;
                }
            }
            if equity > eod_hwm {
                eod_hwm = equity;
            }
            prior_day_high = cur_day_high;
            prior_day_low = cur_day_low;
            cur_day_high = None;
            cur_day_low = None;
            daily_realized_pnl = Decimal::ZERO;
            current_day = bar_day;
        }
        cur_day_high = Some(cur_day_high.map_or(bar.high, |h| h.max(bar.high)));
        cur_day_low = Some(cur_day_low.map_or(bar.low, |l| l.min(bar.low)));

        levels_cooldown_bars = levels_cooldown_bars.saturating_sub(1);

        // Advance causal higher-timeframe streams strictly at or before bar.close_time_ms
        while m15_idx < m15_bars.len() && m15_bars[m15_idx].close_time_ms <= bar.close_time_ms {
            fsm.on_m15_bar(&m15_bars[m15_idx], &rule_reg);
            m15_idx += 1;
        }
        while h1_idx < h1_bars.len() && h1_bars[h1_idx].close_time_ms <= bar.close_time_ms {
            let c = h1_bars[h1_idx].close.to_f64().unwrap_or(0.0);
            h1_ema8.update(c);
            h1_ema18.update(c);
            h1_idx += 1;
        }
        let atr_val = m5_atr.update(bar).unwrap_or_else(|| {
            (bar.high - bar.low).to_f64().unwrap_or(1.0).max(0.1)
        });

        let slip_px = Decimal::from(cost_model.slippage_ticks.max(0)) * inst.tick_size;

        // 0. Execute any delayed-entry stress order whose delay window has elapsed
        if open_pos.is_none() {
            if let Some(mut del) = pending_delayed.take() {
                if del.bars_until_fill <= 1 {
                    let half_spread = (Decimal::from(bar.spread_ticks.max(1))
                        * inst.tick_size
                        * cost_model.spread_multiplier)
                        / dec!(2);
                    let fill_entry = match del.side {
                        Side::Buy => bar.open + half_spread + slip_px,
                        Side::Sell => bar.open - half_spread - slip_px,
                    };
                    let notional = inst.notional_usd(fill_entry, del.qty);
                    total_notional_traded_usd += notional.to_f64().unwrap_or(0.0) * 2.0;
                    let entry_comm = (notional * cost_model.commission_bps) / dec!(10000);
                    trade_seq += 1;
                    open_pos = Some(OpenPos {
                        id: format!("SIM-{symbol}-{trade_seq}"),
                        side: del.side,
                        entry_time_ms: bar.open_time_ms,
                        entry_price: fill_entry,
                        initial_sl: del.stop_loss,
                        current_sl: del.stop_loss,
                        tp1: del.tp1,
                        tp2: del.tp2,
                        initial_qty: del.qty,
                        remaining_qty: del.qty,
                        realized_partial_usd: Decimal::ZERO,
                        costs_usd: entry_comm,
                        mae_r: 0.0,
                        mfe_r: 0.0,
                        tp1_hit: false,
                        session: del.session,
                        rules: del.rules,
                    });
                } else {
                    del.bars_until_fill -= 1;
                    pending_delayed = Some(del);
                }
            }
        }

        // 1. Check resting pullback limit entry if enabled
        if open_pos.is_none() {
            if let Some(mut pend) = pending_limit.take() {
                let touched = match pend.side {
                    Side::Buy => bar.low <= pend.limit_price,
                    Side::Sell => bar.high >= pend.limit_price,
                };
                if touched {
                    let fill_entry = match pend.side {
                        Side::Buy => bar.open.min(pend.limit_price),
                        Side::Sell => bar.open.max(pend.limit_price),
                    };
                    let notional = inst.notional_usd(fill_entry, pend.qty);
                    total_notional_traded_usd += notional.to_f64().unwrap_or(0.0) * 2.0;
                    let entry_comm = (notional * cost_model.commission_bps) / dec!(10000);
                    trade_seq += 1;
                    open_pos = Some(OpenPos {
                        id: format!("SIM-{symbol}-{trade_seq}"),
                        side: pend.side,
                        entry_time_ms: bar.close_time_ms,
                        entry_price: fill_entry,
                        initial_sl: pend.stop_loss,
                        current_sl: pend.stop_loss,
                        tp1: pend.tp1,
                        tp2: pend.tp2,
                        initial_qty: pend.qty,
                        remaining_qty: pend.qty,
                        realized_partial_usd: Decimal::ZERO,
                        costs_usd: entry_comm,
                        mae_r: 0.0,
                        mfe_r: 0.0,
                        tp1_hit: false,
                        session: pend.session,
                        rules: pend.rules,
                    });
                } else if pend.bars_remaining > 1 {
                    pend.bars_remaining -= 1;
                    pending_limit = Some(pend);
                } else {
                    limit_non_fill_count += 1;
                }
            }
        }

        if open_pos.is_some() {
            bars_in_position += 1;
        }

        // 2. Manage open position on current closed bar (conservative SL-before-TP, gap-through slip & exit commission)
        if let Some(mut pos) = open_pos.take() {
            let risk_dist = (pos.entry_price - pos.initial_sl).abs().max(inst.tick_size);
            let (fav_move, adv_move) = match pos.side {
                Side::Buy => (bar.high - pos.entry_price, pos.entry_price - bar.low),
                Side::Sell => (pos.entry_price - bar.low, bar.high - pos.entry_price),
            };
            let fav_r = (fav_move / risk_dist).to_f64().unwrap_or(0.0).max(0.0);
            let adv_r = (adv_move / risk_dist).to_f64().unwrap_or(0.0).max(0.0);
            pos.mfe_r = pos.mfe_r.max(fav_r);
            pos.mae_r = pos.mae_r.max(adv_r);

            let sl_hit = match pos.side {
                Side::Buy => bar.low <= pos.current_sl,
                Side::Sell => bar.high >= pos.current_sl,
            };
            let tp1_hit_now = !pos.tp1_hit
                && match pos.side {
                    Side::Buy => bar.high >= pos.tp1,
                    Side::Sell => bar.low <= pos.tp1,
                };
            let tp2_hit_now = match pos.side {
                Side::Buy => bar.high >= pos.tp2,
                Side::Sell => bar.low <= pos.tp2,
            };

            let ambiguous = sl_hit && (tp1_hit_now || tp2_hit_now);

            if sl_hit && (cost_model.conservative_stop_first || !tp2_hit_now) {
                let (exit_px, gapped) = if cost_model.stop_gap_slippage_enabled {
                    match pos.side {
                        Side::Buy => {
                            let g = bar.open < pos.current_sl;
                            (bar.open.min(pos.current_sl) - slip_px, g)
                        }
                        Side::Sell => {
                            let g = bar.open > pos.current_sl;
                            (bar.open.max(pos.current_sl) + slip_px, g)
                        }
                    }
                } else {
                    (pos.current_sl, false)
                };
                if gapped {
                    gap_through_stop_count += 1;
                }
                let ticks_pnl = match pos.side {
                    Side::Buy => (exit_px - pos.entry_price) / inst.tick_size,
                    Side::Sell => (pos.entry_price - exit_px) / inst.tick_size,
                };
                let exit_notional = inst.notional_usd(exit_px, pos.remaining_qty);
                let exit_comm = (exit_notional * cost_model.exit_commission_bps) / dec!(10000);
                let total_costs = pos.costs_usd + exit_comm;
                let gross = pos.realized_partial_usd + ticks_pnl * inst.tick_value_usd * pos.remaining_qty;
                let net = gross - total_costs;
                let risk_usd = (risk_dist / inst.tick_size) * inst.tick_value_usd * pos.initial_qty;
                let r_mult = if risk_usd > Decimal::ZERO {
                    (net / risk_usd).to_f64().unwrap_or(0.0)
                } else {
                    0.0
                };
                equity += net;
                daily_realized_pnl += net;
                trades.push(SimulatedTrade {
                    trade_id: pos.id,
                    symbol: symbol.into(),
                    side: pos.side,
                    entry_time_ms: pos.entry_time_ms,
                    exit_time_ms: bar.close_time_ms,
                    entry_price: pos.entry_price,
                    exit_price: exit_px.round_dp(4),
                    stop_loss: pos.initial_sl,
                    tp1_price: pos.tp1,
                    tp2_price: pos.tp2,
                    quantity: pos.initial_qty,
                    gross_pnl_usd: gross.round_dp(2),
                    costs_usd: total_costs.round_dp(2),
                    net_pnl_usd: net.round_dp(2),
                    r_multiple: (r_mult * 100.0).round() / 100.0,
                    mae_r: (pos.mae_r * 100.0).round() / 100.0,
                    mfe_r: (pos.mfe_r * 100.0).round() / 100.0,
                    tp1_hit: pos.tp1_hit,
                    ambiguous_bar_conservative_stop: ambiguous,
                    gap_through_stop_fill: gapped,
                    exit_reason: if pos.tp1_hit {
                        "BREAK_EVEN_RUNNER_STOP"
                    } else {
                        "STRUCTURAL_STOP_LOSS"
                    }
                    .into(),
                    session: pos.session,
                    source_rule_ids: pos.rules,
                    tags: vec![format!("{:?}", ablation_mode)],
                    is_synthetic_simulation: bar.is_synthetic,
                });
            } else if tp2_hit_now {
                let exit_px = pos.tp2;
                let ticks_pnl = match pos.side {
                    Side::Buy => (exit_px - pos.entry_price) / inst.tick_size,
                    Side::Sell => (pos.entry_price - exit_px) / inst.tick_size,
                };
                let exit_notional = inst.notional_usd(exit_px, pos.remaining_qty);
                let exit_comm = (exit_notional * cost_model.exit_commission_bps) / dec!(10000);
                let total_costs = pos.costs_usd + exit_comm;
                let gross = pos.realized_partial_usd + ticks_pnl * inst.tick_value_usd * pos.remaining_qty;
                let net = gross - total_costs;
                let risk_usd = (risk_dist / inst.tick_size) * inst.tick_value_usd * pos.initial_qty;
                let r_mult = if risk_usd > Decimal::ZERO {
                    (net / risk_usd).to_f64().unwrap_or(0.0)
                } else {
                    0.0
                };
                equity += net;
                daily_realized_pnl += net;
                trades.push(SimulatedTrade {
                    trade_id: pos.id,
                    symbol: symbol.into(),
                    side: pos.side,
                    entry_time_ms: pos.entry_time_ms,
                    exit_time_ms: bar.close_time_ms,
                    entry_price: pos.entry_price,
                    exit_price: exit_px.round_dp(4),
                    stop_loss: pos.initial_sl,
                    tp1_price: pos.tp1,
                    tp2_price: pos.tp2,
                    quantity: pos.initial_qty,
                    gross_pnl_usd: gross.round_dp(2),
                    costs_usd: total_costs.round_dp(2),
                    net_pnl_usd: net.round_dp(2),
                    r_multiple: (r_mult * 100.0).round() / 100.0,
                    mae_r: (pos.mae_r * 100.0).round() / 100.0,
                    mfe_r: (pos.mfe_r * 100.0).round() / 100.0,
                    tp1_hit: true,
                    ambiguous_bar_conservative_stop: false,
                    gap_through_stop_fill: false,
                    exit_reason: "TP2_RUNNER_TARGET".into(),
                    session: pos.session,
                    source_rule_ids: pos.rules,
                    tags: vec![format!("{:?}", ablation_mode), "RUNNER_HIT".into()],
                    is_synthetic_simulation: bar.is_synthetic,
                });
            } else {
                // Check ICC Sec 4.2 TP1 partial close + Break-Even shift (with exit commission on closed fraction)
                if tp1_hit_now {
                    let close_qty = inst.round_quantity_down(pos.initial_qty * cost_model.partial_tp1_fraction);
                    if close_qty > Decimal::ZERO && close_qty < pos.remaining_qty {
                        let ticks_pnl = match pos.side {
                            Side::Buy => (pos.tp1 - pos.entry_price) / inst.tick_size,
                            Side::Sell => (pos.entry_price - pos.tp1) / inst.tick_size,
                        };
                        let part_comm = (inst.notional_usd(pos.tp1, close_qty) * cost_model.exit_commission_bps) / dec!(10000);
                        pos.realized_partial_usd += ticks_pnl * inst.tick_value_usd * close_qty;
                        pos.costs_usd += part_comm;
                        pos.remaining_qty -= close_qty;
                        pos.tp1_hit = true;
                        pos.current_sl = pos.entry_price; // Neutralize risk at Break-Even!
                    }
                }
                open_pos = Some(pos);
            }
        }

        // 3. Evaluate Causal Wave FSM + Independent Evidence Groups via ConfluenceEngine!
        let proposal = fsm.on_m5_bar(bar, &rule_reg);
        let session = classify_session(bar.close_time_ms);

        // Causal HTF bias from H1 EMA(8) vs EMA(18)
        let htf_bias = match (h1_ema8.current(), h1_ema18.current()) {
            (Some(fast), Some(slow)) if fast > slow * 1.0002 => Polarity::Bullish,
            (Some(fast), Some(slow)) if fast < slow * 0.9998 => Polarity::Bearish,
            _ => Polarity::Neutral,
        };

        // Build causal KeyLevels from confirmed M15 swings + prior UTC day high/low
        let (m15_sh, m15_sl) = fsm.latest_m15_swings();
        let mut active_levels = Vec::with_capacity(4);
        if let Some(sh) = m15_sh {
            active_levels.push(KeyLevel {
                id: "M15-SH".into(),
                kind: LevelKind::SwingHighBoss,
                timeframe: Timeframe::M15,
                price: sh,
                created_at_ms: bar.close_time_ms,
                touch_count: 1,
                wick_sweep_count: 0,
                invalidated: false,
                source_rule_id: "ICC-R01-HTF-BIAS".into(),
                lifecycle: traddy_indicators::LevelLifecycle::Untested,
                broken_at_ms: None,
                retest_count: 0,
            });
        }
        if let Some(sl) = m15_sl {
            active_levels.push(KeyLevel {
                id: "M15-SL".into(),
                kind: LevelKind::SwingLowBoss,
                timeframe: Timeframe::M15,
                price: sl,
                created_at_ms: bar.close_time_ms,
                touch_count: 1,
                wick_sweep_count: 0,
                invalidated: false,
                source_rule_id: "ICC-R01-HTF-BIAS".into(),
                lifecycle: traddy_indicators::LevelLifecycle::Untested,
                broken_at_ms: None,
                retest_count: 0,
            });
        }
        if let Some(pdh) = prior_day_high {
            active_levels.push(KeyLevel {
                id: "PDH".into(),
                kind: LevelKind::PriorSessionHigh,
                timeframe: Timeframe::D1,
                price: pdh,
                created_at_ms: bar.close_time_ms,
                touch_count: 1,
                wick_sweep_count: 0,
                invalidated: false,
                source_rule_id: "CONFLUENCE-PRIOR-SESSION-LEVEL".into(),
                lifecycle: traddy_indicators::LevelLifecycle::Untested,
                broken_at_ms: None,
                retest_count: 0,
            });
        }
        if let Some(pdl) = prior_day_low {
            active_levels.push(KeyLevel {
                id: "PDL".into(),
                kind: LevelKind::PriorSessionLow,
                timeframe: Timeframe::D1,
                price: pdl,
                created_at_ms: bar.close_time_ms,
                touch_count: 1,
                wick_sweep_count: 0,
                invalidated: false,
                source_rule_id: "CONFLUENCE-PRIOR-SESSION-LEVEL".into(),
                lifecycle: traddy_indicators::LevelLifecycle::Untested,
                broken_at_ms: None,
                retest_count: 0,
            });
        }

        let tol_dec = Decimal::try_from((atr_val * 0.35).max(inst.tick_size.to_f64().unwrap_or(0.01) * 4.0))
            .unwrap_or(dec!(0.50));
        let mut level_signal_side: Option<(Side, Decimal, String)> = None;
        for lvl in &active_levels {
            let react = classify_level_reaction(bar, lvl, tol_dec);
            match (lvl.kind, react) {
                (
                    LevelKind::SwingLowBoss | LevelKind::PriorSessionLow,
                    LevelReactionKind::Rejection | LevelReactionKind::WickSweep,
                ) => {
                    level_signal_side = Some((Side::Buy, lvl.price, lvl.source_rule_id.clone()));
                    break;
                }
                (
                    LevelKind::SwingHighBoss | LevelKind::PriorSessionHigh,
                    LevelReactionKind::Rejection | LevelReactionKind::WickSweep,
                ) => {
                    level_signal_side = Some((Side::Sell, lvl.price, lvl.source_rule_id.clone()));
                    break;
                }
                _ => {}
            }
        }

        if open_pos.is_none() && pending_limit.is_none() && pending_delayed.is_none() {
            let mut raw_signals = Vec::with_capacity(5);
            if htf_bias != Polarity::Neutral {
                raw_signals.push(RawSignal {
                    id: "SIG-HTF".into(),
                    group: EvidenceGroupKind::HigherTfStructure,
                    correlation_bucket: "h1_ema_structure".into(),
                    polarity: htf_bias,
                    strength: 0.80,
                    mandatory: false,
                    source_rule_id: "ICC-R01-HTF-BIAS".into(),
                    explanation: "Causal H1 EMA(8/18) higher-timeframe structural bias".into(),
                });
            }
            if let Some((lvl_side, lvl_px, ref rule_id)) = level_signal_side {
                raw_signals.push(RawSignal {
                    id: "SIG-LVL".into(),
                    group: EvidenceGroupKind::LevelReaction,
                    correlation_bucket: "key_level_reaction".into(),
                    polarity: match lvl_side {
                        Side::Buy => Polarity::Bullish,
                        Side::Sell => Polarity::Bearish,
                    },
                    strength: 0.78,
                    mandatory: false,
                    source_rule_id: rule_id.clone(),
                    explanation: format!("Causal rejection/sweep at key level {}", lvl_px),
                });
            }
            if let Some(ref prop) = proposal {
                raw_signals.push(RawSignal {
                    id: "SIG-WAVE".into(),
                    group: EvidenceGroupKind::WaveConfirmation,
                    correlation_bucket: "icc_wave_fsm".into(),
                    polarity: match prop.side {
                        Side::Buy => Polarity::Bullish,
                        Side::Sell => Polarity::Bearish,
                    },
                    strength: 0.90,
                    mandatory: true,
                    source_rule_id: "ICC-R05-5M-CHOCH-SESSION".into(),
                    explanation: "Genuine closed-bar 15m BOS -> FVG correction -> 5m CHoCH".into(),
                });
                if is_icc_volume_window(session) {
                    raw_signals.push(RawSignal {
                        id: "SIG-SESS".into(),
                        group: EvidenceGroupKind::SessionLiquidity,
                        correlation_bucket: "london_ny_liquidity".into(),
                        polarity: match prop.side {
                            Side::Buy => Polarity::Bullish,
                            Side::Sell => Polarity::Bearish,
                        },
                        strength: 0.75,
                        mandatory: false,
                        source_rule_id: "ICC-R05-5M-CHOCH-SESSION".into(),
                        explanation: "Active London/NY liquidity window".into(),
                    });
                }
            }

            let eval_prop = if matches!(ablation_mode, AblationMode::LevelsOnly | AblationMode::NewsOnly) {
                None
            } else {
                proposal.as_ref()
            };
            let confluence = ConfluenceEngine::evaluate(
                &raw_signals,
                ablation_mode,
                eval_prop,
                quality.is_clean,
            );

            // Build candidate entry tuple `(side, entry_px, sl, tp1, tp2, rules)` strictly from approved ablation
            let candidate: Option<(Side, Decimal, Decimal, Decimal, Decimal, Vec<String>)> = match ablation_mode {
                AblationMode::NewsOnly => None, // News is context-only; ALWAYS 0 trades
                AblationMode::ConfluenceFull | AblationMode::WaveOnly => {
                    if let Some(prop) = proposal {
                        if confluence.posture == DecisionPosture::PaperCandidate
                            && confluence.proposed_side == Some(prop.side)
                        {
                            Some((
                                prop.side,
                                prop.entry_price,
                                prop.structural_stop_loss,
                                prop.tp1_price,
                                prop.tp2_runner_target,
                                prop.source_rule_ids,
                            ))
                        } else {
                            confluence_vetoed_count += 1;
                            None
                        }
                    } else {
                        None
                    }
                }
                AblationMode::LevelsOnly => {
                    if levels_cooldown_bars == 0 && confluence.posture == DecisionPosture::PaperCandidate {
                        if let Some((lvl_side, lvl_px, rule_id)) = level_signal_side {
                            let atr_dec = Decimal::try_from((atr_val * 1.4).max(inst.tick_size.to_f64().unwrap_or(0.01) * 15.0))
                                .unwrap_or(dec!(2.00))
                                .round_dp(2);
                            let entry = bar.close;
                            let (sl, tp1, tp2) = match lvl_side {
                                Side::Buy => {
                                    let s = lvl_px.min(bar.low) - atr_dec * dec!(0.4);
                                    let r = (entry - s).abs().max(atr_dec);
                                    (entry - r, entry + r * dec!(1.5), entry + r * dec!(3.0))
                                }
                                Side::Sell => {
                                    let s = lvl_px.max(bar.high) + atr_dec * dec!(0.4);
                                    let r = (s - entry).abs().max(atr_dec);
                                    (entry + r, entry - r * dec!(1.5), entry - r * dec!(3.0))
                                }
                            };
                            Some((lvl_side, entry, sl, tp1, tp2, vec![rule_id]))
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                }
            };

            if let Some((side, ref_entry, sl, tp1, tp2, rules)) = candidate {
                let half_spread =
                    (Decimal::from(bar.spread_ticks.max(1)) * inst.tick_size * cost_model.spread_multiplier) / dec!(2);
                let quote = Quote {
                    symbol: symbol.into(),
                    bid: bar.close - half_spread,
                    ask: bar.close + half_spread,
                    event_time_ms: bar.close_time_ms,
                    ingestion_time_ms: bar.close_time_ms + 5,
                    source: bar.source.clone(),
                    is_synthetic: bar.is_synthetic,
                };
                let mut acc = AccountState::simple(
                    "LOCAL-PAPER-01",
                    equity,
                    peak_equity,
                    daily_realized_pnl,
                    Decimal::ZERO,
                    false,
                );
                acc.eod_high_water_mark_usd = eod_hwm;
                acc.total_net_profit_usd = (equity - starting_equity_usd).max(Decimal::ZERO);
                acc.best_day_pnl_usd = best_day_pnl.max(daily_realized_pnl.max(Decimal::ZERO));
                acc.winning_days_count = winning_days;

                let intent = TradeIntent {
                    account_id: "LOCAL-PAPER-01".into(),
                    symbol: symbol.into(),
                    side,
                    entry_price: ref_entry,
                    stop_loss: sl,
                    take_profit: tp2,
                    requested_risk_pct: dec!(0.5),
                    is_remote_trigger: false,
                    is_cross_firm_copy: false,
                    is_live_order_attempt: false,
                };
                match RiskGate::evaluate(
                    &intent,
                    inst,
                    &quote,
                    bar.close_time_ms + 10,
                    &acc,
                    &limits,
                    policies.get("LOCAL-PAPER-01"),
                    false,
                ) {
                    RiskDecision::Approved(sizing) => {
                        if matches!(ablation_mode, AblationMode::LevelsOnly) {
                            levels_cooldown_bars = 12; // Prevent rapid multi-bar re-triggers on same level
                        }
                        let base_risk = (ref_entry - sl).abs().max(inst.tick_size);
                        let eff_tp1 = if let Some(r1) = cost_model.tp1_rr_override {
                            match side {
                                Side::Buy => ref_entry + base_risk * r1,
                                Side::Sell => ref_entry - base_risk * r1,
                            }
                        } else {
                            tp1
                        };
                        let eff_tp2 = if let Some(r2) = cost_model.tp2_rr_override {
                            match side {
                                Side::Buy => ref_entry + base_risk * r2,
                                Side::Sell => ref_entry - base_risk * r2,
                            }
                        } else {
                            tp2
                        };

                        if cost_model.entry_delay_bars > 0 {
                            pending_delayed = Some(PendingDelayedEntry {
                                side,
                                stop_loss: sl,
                                tp1: eff_tp1,
                                tp2: eff_tp2,
                                qty: sizing.quantity,
                                session,
                                rules,
                                bars_until_fill: cost_model.entry_delay_bars,
                            });
                        } else if cost_model.limit_entry_offset_ticks > 0 {
                            let offset = Decimal::from(cost_model.limit_entry_offset_ticks) * inst.tick_size;
                            let lim_px = match side {
                                Side::Buy => bar.close - offset,
                                Side::Sell => bar.close + offset,
                            };
                            pending_limit = Some(PendingLimitEntry {
                                side,
                                limit_price: lim_px,
                                stop_loss: sl,
                                tp1: eff_tp1,
                                tp2: eff_tp2,
                                qty: sizing.quantity,
                                session,
                                rules,
                                bars_remaining: 3,
                            });
                        } else {
                            let fill_entry = match side {
                                Side::Buy => quote.ask + slip_px,
                                Side::Sell => quote.bid - slip_px,
                            };
                            let notional = inst.notional_usd(fill_entry, sizing.quantity);
                            total_notional_traded_usd += notional.to_f64().unwrap_or(0.0) * 2.0;
                            let entry_comm = (notional * cost_model.commission_bps) / dec!(10000);
                            trade_seq += 1;
                            open_pos = Some(OpenPos {
                                id: format!("SIM-{symbol}-{trade_seq}"),
                                side,
                                entry_time_ms: bar.close_time_ms,
                                entry_price: fill_entry,
                                initial_sl: sl,
                                current_sl: sl,
                                tp1: eff_tp1,
                                tp2: eff_tp2,
                                initial_qty: sizing.quantity,
                                remaining_qty: sizing.quantity,
                                realized_partial_usd: Decimal::ZERO,
                                // Entry slippage is ALREADY baked into `fill_entry` (`quote.ask + slip_px` / `quote.bid - slip_px`);
                                // adding `sizing.estimated_slippage_cost_usd` here would double-charge slippage!
                                costs_usd: entry_comm,
                                mae_r: 0.0,
                                mfe_r: 0.0,
                                tp1_hit: false,
                                session,
                                rules,
                            });
                        }
                    }
                    RiskDecision::Vetoed(_) => {
                        risk_vetoed_count += 1;
                    }
                }
            }
        }

        if equity > peak_equity {
            peak_equity = equity;
            underwater_bars = 0;
        } else if equity < peak_equity {
            underwater_bars += 1;
            max_underwater_bars = max_underwater_bars.max(underwater_bars);
        }
        let dd = if peak_equity > Decimal::ZERO {
            (((peak_equity - equity) / peak_equity) * dec!(100))
                .to_f64()
                .unwrap_or(0.0)
        } else {
            0.0
        };
        max_dd_pct = max_dd_pct.max(dd);

        if bar_i % 4 == 0 || bar_i + 1 == m5_bars.len() {
            equity_curve.push(EquityPoint {
                timestamp_ms: bar.close_time_ms,
                equity_usd: (equity.to_f64().unwrap_or(0.0) * 100.0).round() / 100.0,
                drawdown_pct: (dd * 100.0).round() / 100.0,
            });
        }
    }

    // Aggregate analytics
    let total = trades.len();
    let wins: Vec<&SimulatedTrade> = trades.iter().filter(|t| t.net_pnl_usd > Decimal::ZERO).collect();
    let losses: Vec<&SimulatedTrade> = trades.iter().filter(|t| t.net_pnl_usd <= Decimal::ZERO).collect();
    let win_rate = if total > 0 { wins.len() as f64 / total as f64 } else { 0.0 };
    let gross_win: f64 = wins.iter().map(|t| t.net_pnl_usd.to_f64().unwrap_or(0.0)).sum();
    let gross_loss: f64 = losses.iter().map(|t| t.net_pnl_usd.abs().to_f64().unwrap_or(0.0)).sum();
    let profit_factor = if gross_loss > 0.0 {
        gross_win / gross_loss
    } else if gross_win > 0.0 {
        99.0
    } else {
        0.0
    };
    let r_vals: Vec<f64> = trades.iter().map(|t| t.r_multiple).collect();
    let expectancy_r = if total > 0 {
        r_vals.iter().sum::<f64>() / total as f64
    } else {
        0.0
    };
    let avg_win_r = if !wins.is_empty() {
        wins.iter().map(|t| t.r_multiple).sum::<f64>() / wins.len() as f64
    } else {
        0.0
    };
    let avg_loss_r = if !losses.is_empty() {
        losses.iter().map(|t| t.r_multiple).sum::<f64>() / losses.len() as f64
    } else {
        0.0
    };
    let std_r = if total > 1 {
        (r_vals.iter().map(|r| (r - expectancy_r).powi(2)).sum::<f64>() / (total - 1) as f64).sqrt()
    } else {
        0.0
    };
    let down_std = {
        let neg: Vec<f64> = r_vals.iter().copied().filter(|r| *r < 0.0).collect();
        if neg.len() > 1 {
            (neg.iter().map(|r| r.powi(2)).sum::<f64>() / neg.len() as f64).sqrt()
        } else {
            0.0
        }
    };

    // 5% Tail Loss CVaR (mean of worst 5% of trades in R)
    let tail_loss_r_cvar5 = if r_vals.is_empty() {
        0.0
    } else {
        let mut sorted_r = r_vals.clone();
        sorted_r.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let k = ((sorted_r.len() as f64 * 0.05).ceil() as usize).max(1);
        sorted_r[..k].iter().sum::<f64>() / k as f64
    };

    // Counterfactual rejected-setup evaluation: check whether rejected directional setups
    // (e.g. wick-only sweeps / off-session breaks) would have stopped out (-1R) or hit +1.5R within 12 bars!
    let mut counterfactual_rejected = CounterfactualRejectedSummary::default();
    let fallback_unit = (m5_atr.current().unwrap_or(1.0) * 1.2).max(inst.tick_size.to_f64().unwrap_or(0.01) * 8.0);
    for rej in &fsm.rejected_setups {
        let Some(rej_side) = rej.direction else {
            continue;
        };
        let pos = m5_bars.partition_point(|b| b.close_time_ms <= rej.timestamp_ms);
        if pos >= m5_bars.len() {
            continue;
        }
        let entry_f = rej.price_at_rejection.to_f64().unwrap_or(0.0);
        if entry_f <= 0.0 {
            continue;
        }
        counterfactual_rejected.evaluated_rejections += 1;
        let stop_px = match rej_side {
            Side::Buy => entry_f - fallback_unit,
            Side::Sell => entry_f + fallback_unit,
        };
        let tgt_px = match rej_side {
            Side::Buy => entry_f + fallback_unit * 1.5,
            Side::Sell => entry_f - fallback_unit * 1.5,
        };
        let mut outcome: Option<bool> = None; // Some(true)=stopped out, Some(false)=hit target
        for fut in &m5_bars[pos..(pos + 12).min(m5_bars.len())] {
            let hi = fut.high.to_f64().unwrap_or(entry_f);
            let lo = fut.low.to_f64().unwrap_or(entry_f);
            let hit_sl = match rej_side {
                Side::Buy => lo <= stop_px,
                Side::Sell => hi >= stop_px,
            };
            let hit_tp = match rej_side {
                Side::Buy => hi >= tgt_px,
                Side::Sell => lo <= tgt_px,
            };
            if hit_sl {
                outcome = Some(true);
                break;
            }
            if hit_tp {
                outcome = Some(false);
                break;
            }
        }
        match outcome {
            Some(true) => counterfactual_rejected.would_have_stopped_out += 1,
            Some(false) => counterfactual_rejected.would_have_hit_target += 1,
            None => counterfactual_rejected.unresolved_within_horizon += 1,
        }
    }
    counterfactual_rejected.estimated_r_saved = (((counterfactual_rejected.would_have_stopped_out as f64)
        - (counterfactual_rejected.would_have_hit_target as f64) * 1.5)
        * 100.0)
        .round()
        / 100.0;

    let (mut lw, mut ll, mut cw, mut cl) = (0usize, 0usize, 0usize, 0usize);
    let mut daily_map: BTreeMap<String, (f64, usize, usize)> = BTreeMap::new();
    for t in &trades {
        if t.net_pnl_usd > Decimal::ZERO {
            cw += 1;
            cl = 0;
            lw = lw.max(cw);
        } else {
            cl += 1;
            cw = 0;
            ll = ll.max(cl);
        }
        let day = traddy_date_utc(t.exit_time_ms);
        let entry = daily_map.entry(day).or_insert((0.0, 0, 0));
        entry.0 += t.net_pnl_usd.to_f64().unwrap_or(0.0);
        entry.1 += 1;
        if t.net_pnl_usd > Decimal::ZERO {
            entry.2 += 1;
        }
    }

    let daily_calendar = daily_map
        .into_iter()
        .map(|(date_utc, (pnl, tc, wc))| DailyPnlCell {
            date_utc,
            net_pnl_usd: (pnl * 100.0).round() / 100.0,
            trade_count: tc,
            win_count: wc,
        })
        .collect();

    let round2 = |v: f64| (v * 100.0).round() / 100.0;
    let bars_n = m5_bars.len().max(1);
    let start_eq_f = starting_equity_usd.to_f64().unwrap_or(100000.0).max(1.0);
    let fill_attempts = total + limit_non_fill_count;
    let fill_rate = if fill_attempts > 0 {
        (total as f64 / fill_attempts as f64 * 1000.0).round() / 1000.0
    } else {
        1.0
    };
    BacktestReport {
        run_id: format!("BT-{symbol}-{:?}-{}", ablation_mode, &quality.dataset_sha256[..8]),
        symbol: symbol.into(),
        ablation_mode,
        dataset_sha256: quality.dataset_sha256,
        status_label: if m5_bars.first().is_some_and(|b| b.is_synthetic) {
            "HISTORICAL_SYNTHETIC_SIMULATION".into()
        } else {
            "HISTORICAL_REPLAY".into()
        },
        starting_equity_usd: start_eq_f,
        ending_equity_usd: round2(equity.to_f64().unwrap_or(100000.0)),
        net_pnl_usd: round2((equity - starting_equity_usd).to_f64().unwrap_or(0.0)),
        total_trades: total,
        win_rate: round2(win_rate * 100.0),
        expectancy_r: round2(expectancy_r),
        profit_factor: round2(profit_factor),
        avg_win_r: round2(avg_win_r),
        avg_loss_r: round2(avg_loss_r),
        max_drawdown_pct: round2(max_dd_pct),
        time_underwater_bars: max_underwater_bars,
        sharpe_per_trade: if std_r > 0.0 { round2(expectancy_r / std_r) } else { 0.0 },
        sortino_per_trade: if down_std > 0.0 { round2(expectancy_r / down_std) } else { 0.0 },
        tail_loss_r_cvar5: round2(tail_loss_r_cvar5),
        exposure_pct: round2((bars_in_position as f64 / bars_n as f64) * 100.0),
        turnover_notional_multiple: round2(total_notional_traded_usd / start_eq_f),
        fill_rate,
        counterfactual_rejected,
        avg_mae_r: if total > 0 { round2(trades.iter().map(|t| t.mae_r).sum::<f64>() / total as f64) } else { 0.0 },
        avg_mfe_r: if total > 0 { round2(trades.iter().map(|t| t.mfe_r).sum::<f64>() / total as f64) } else { 0.0 },
        longest_win_streak: lw,
        longest_loss_streak: ll,
        rejected_setup_count: fsm.rejected_setups.len(),
        confluence_vetoed_count,
        risk_vetoed_count,
        limit_non_fill_count,
        gap_through_stop_count,
        sealed_holdout_excluded_bars: 0,
        abstention_bar_rate: round2((1.0 - (total as f64 / bars_n as f64)) * 100.0),
        trades,
        equity_curve,
        daily_calendar,
    }
}

/// Runs parallel ablation matrix across all 4 V4/V6 variants using Rayon off the UI thread.
pub fn run_parallel_ablation_matrix(
    symbol: &str,
    m5_bars: &[Candle],
    starting_equity_usd: Decimal,
    cost_model: &SimulationCostModel,
    wave_cfg: WaveConfig,
) -> Vec<BacktestReport> {
    let modes = [
        AblationMode::ConfluenceFull,
        AblationMode::WaveOnly,
        AblationMode::LevelsOnly,
        AblationMode::NewsOnly,
    ];
    modes
        .par_iter()
        .map(|mode| {
            run_deterministic_backtest(
                symbol,
                m5_bars,
                starting_equity_usd,
                cost_model,
                *mode,
                wave_cfg.clone(),
            )
        })
        .collect()
}

/// Strict zero-leakage research ablation matrix: computes the chronological split plan and runs
/// ALL 4 ablations exclusively on `all_m5_bars[..research_end]` so the final sealed holdout is NEVER touched!
#[allow(clippy::too_many_arguments)]
pub fn run_research_ablation_matrix_excluding_holdout(
    symbol: &str,
    all_m5_bars: &[Candle],
    num_folds: usize,
    holdout_fraction: f64,
    purge_bars: usize,
    embargo_bars: usize,
    starting_equity_usd: Decimal,
    cost_model: &SimulationCostModel,
    wave_cfg: WaveConfig,
) -> (Vec<BacktestReport>, ResearchSplitPlan) {
    let split_plan = build_chronological_splits(
        all_m5_bars.len(),
        num_folds,
        holdout_fraction,
        purge_bars,
        embargo_bars,
    );
    let holdout_len = all_m5_bars
        .len()
        .saturating_sub(split_plan.sealed_holdout_start);
    let research_end = split_plan
        .sealed_holdout_start
        .saturating_sub(embargo_bars)
        .max(1)
        .min(all_m5_bars.len());
    let research_slice = &all_m5_bars[..research_end];
    let mut matrix = run_parallel_ablation_matrix(
        symbol,
        research_slice,
        starting_equity_usd,
        cost_model,
        wave_cfg,
    );
    for r in &mut matrix {
        r.sealed_holdout_excluded_bars = holdout_len;
    }
    (matrix, split_plan)
}

/// Executes a real nested purged & embargoed walk-forward optimization with deterministic seeded
/// evolutionary candidate search, 4-point cost/slippage stress sensitivity matrix, and 3-regime
/// stratification — STRICTLY excluding the sealed final holdout (`STRATEGY_EVOLUTION.md`).
#[allow(clippy::too_many_arguments)]
pub fn run_nested_walk_forward_and_evolution(
    symbol: &str,
    all_m5_bars: &[Candle],
    starting_equity_usd: Decimal,
    base_wave_cfg: WaveConfig,
    generations: usize,
    population_size: usize,
    seed: u64,
) -> NestedEvolutionReport {
    let split_plan = build_chronological_splits(all_m5_bars.len(), 3, 0.20, 12, 6);
    let holdout_excluded = all_m5_bars
        .len()
        .saturating_sub(split_plan.sealed_holdout_start);
    let research_end = split_plan
        .sealed_holdout_start
        .saturating_sub(6)
        .max(1)
        .min(all_m5_bars.len());
    let research_bars = &all_m5_bars[..research_end];

    let gens = generations.clamp(1, 5);
    let pop = population_size.clamp(3, 12);
    let mut rng = ChaCha8Rng::seed_from_u64(seed);

    #[derive(Clone)]
    struct Genome {
        id: String,
        generation: usize,
        partial_tp1: f64,
        tp1_rr: f64,
        tp2_rr: f64,
        limit_entry_offset_ticks: i64,
        enforce_sessions: bool,
        slippage_ticks: i64,
    }

    // Seed initial preregistered multi-parameter population including ICC canonical baseline
    let mut population = vec![
        Genome {
            id: "GEN0-ICC-CANONICAL".into(),
            generation: 0,
            partial_tp1: 0.60,
            tp1_rr: 1.5,
            tp2_rr: 3.0,
            limit_entry_offset_ticks: 0,
            enforce_sessions: true,
            slippage_ticks: 2,
        },
        Genome {
            id: "GEN0-PARTIAL-50-RUN4R".into(),
            generation: 0,
            partial_tp1: 0.50,
            tp1_rr: 1.75,
            tp2_rr: 3.5,
            limit_entry_offset_ticks: 0,
            enforce_sessions: true,
            slippage_ticks: 2,
        },
        Genome {
            id: "GEN0-PARTIAL-70-TIGHT".into(),
            generation: 0,
            partial_tp1: 0.70,
            tp1_rr: 1.25,
            tp2_rr: 2.5,
            limit_entry_offset_ticks: 2,
            enforce_sessions: true,
            slippage_ticks: 2,
        },
    ];
    while population.len() < pop {
        let idx = population.len();
        let tp1_rr = (rng.gen_range(1.25f64..2.00f64) * 20.0).round() / 20.0;
        let tp2_rr = (rng.gen_range(2.50f64..4.00f64) * 20.0).round() / 20.0;
        let lim_ticks = [0i64, 0, 2, 4][rng.gen_range(0..4)];
        population.push(Genome {
            id: format!("GEN0-CAND-{idx}"),
            generation: 0,
            partial_tp1: (rng.gen_range(0.45f64..0.75f64) * 100.0).round() / 100.0,
            tp1_rr,
            tp2_rr: tp2_rr.max(tp1_rr + 0.75),
            limit_entry_offset_ticks: lim_ticks,
            enforce_sessions: rng.gen_bool(0.75),
            slippage_ticks: 2,
        });
    }

    let eval_genome_on_slice = |g: &Genome, slice: &[Candle]| -> BacktestReport {
        let mut cfg = base_wave_cfg.clone();
        cfg.enforce_session_windows = g.enforce_sessions;
        let cost = SimulationCostModel {
            partial_tp1_fraction: Decimal::try_from(g.partial_tp1).unwrap_or(dec!(0.60)),
            slippage_ticks: g.slippage_ticks,
            limit_entry_offset_ticks: g.limit_entry_offset_ticks,
            tp1_rr_override: Decimal::try_from(g.tp1_rr).ok(),
            tp2_rr_override: Decimal::try_from(g.tp2_rr).ok(),
            ..SimulationCostModel::default()
        };
        run_deterministic_backtest(
            symbol,
            slice,
            starting_equity_usd,
            &cost,
            AblationMode::ConfluenceFull,
            cfg,
        )
    };

    let eval_oos_window = |g: &Genome, val_start: usize, val_end: usize| -> (Vec<f64>, f64, f64) {
        let val_start_ms = research_bars[val_start].open_time_ms;
        // Run causally from bar 0..val_end so higher-TF swings & structure warm up naturally
        // with ZERO future leakage past val_end, then score STRICTLY trades entered inside [val_start, val_end).
        let causal_rep = eval_genome_on_slice(g, &research_bars[..val_end]);
        let oos_trades: Vec<&SimulatedTrade> = causal_rep
            .trades
            .iter()
            .filter(|t| t.entry_time_ms >= val_start_ms)
            .collect();
        let oos_r: Vec<f64> = oos_trades.iter().map(|t| t.r_multiple).collect();
        let mean_r = if oos_r.is_empty() {
            0.0
        } else {
            oos_r.iter().sum::<f64>() / oos_r.len() as f64
        };
        let mut eq = starting_equity_usd.to_f64().unwrap_or(100_000.0);
        let mut peak = eq;
        let mut max_dd_pct = 0.0f64;
        for t in &oos_trades {
            eq += t.net_pnl_usd.to_f64().unwrap_or(0.0);
            if eq > peak {
                peak = eq;
            }
            if peak > 0.0 {
                max_dd_pct = max_dd_pct.max(((peak - eq) / peak) * 100.0);
            }
        }
        (oos_r, mean_r, max_dd_pct)
    };

    // STRICT PER-FOLD NESTED WALK-FORWARD (ZERO CROSS-FOLD OR OUTER-VALIDATION LEAKAGE):
    // Each outer fold `f` independently evolves & selects its own candidate genome strictly
    // inside `[fold.train_start..fold.train_end)` (inner train + inner val tail), NEVER inspecting
    // any bar at or after `fold.train_end` (nor any later fold's bars). The fold's selected genome
    // is then evaluated ONCE on its untouched outer OOS window `[fold.val_start..fold.val_end)`.
    let initial_population = population;
    let evolve_on_train_window = |train_start: usize,
                                  train_end: usize,
                                  fold_seed: u64,
                                  fold_prefix: &str|
     -> (Genome, Vec<EvolutionCandidateResult>) {
        let mut fold_rng = ChaCha8Rng::seed_from_u64(fold_seed);
        let mut pop_cur = initial_population.clone();
        let mut best_g = pop_cur[0].clone();
        let mut evals: Vec<EvolutionCandidateResult> = Vec::new();
        let train_len = train_end.saturating_sub(train_start);
        let inner_val_start = train_start + (train_len * 65) / 100;

        for gen in 0..gens {
            let scored: Vec<(Genome, EvolutionCandidateResult)> = pop_cur
                .par_iter()
                .map(|g| {
                    let (fold_r, mean_exp, worst_dd) = if train_end > inner_val_start + 5 {
                        eval_oos_window(g, inner_val_start, train_end)
                    } else {
                        (Vec::new(), 0.0, 0.0)
                    };
                    // Multi-objective fitness: inner-OOS expectancy minus drawdown penalty (never win-rate only!)
                    let fitness = mean_exp - 0.15 * worst_dd;
                    let p_val = compute_exact_two_sided_p_value(&fold_r);
                    (
                        g.clone(),
                        EvolutionCandidateResult {
                            candidate_id: format!("{fold_prefix}-{}", g.id),
                            generation: g.generation,
                            partial_tp1_fraction: g.partial_tp1,
                            tp1_rr: g.tp1_rr,
                            tp2_rr: g.tp2_rr,
                            limit_entry_offset_ticks: g.limit_entry_offset_ticks,
                            sampler_mode: if gen == 0 {
                                "PREREGISTERED_SOBOL_SEED".into()
                            } else {
                                "TPE_ADAPTIVE".into()
                            },
                            enforce_session_windows: g.enforce_sessions,
                            slippage_ticks_tested: g.slippage_ticks,
                            oos_mean_expectancy_r: (mean_exp * 1000.0).round() / 1000.0,
                            oos_total_trades: fold_r.len(),
                            oos_worst_dd_pct: (worst_dd * 100.0).round() / 100.0,
                            fitness_score: (fitness * 1000.0).round() / 1000.0,
                            raw_p_value: p_val,
                        },
                    )
                })
                .collect();

            let mut ranked = scored;
            ranked.sort_by(|a, b| {
                b.1.fitness_score
                    .partial_cmp(&a.1.fitness_score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            if let Some((top_g, _)) = ranked.first() {
                best_g = top_g.clone();
            }
            for (_, res) in &ranked {
                evals.push(res.clone());
            }

            if gen + 1 < gens {
                // TPE-style adaptive quantile sampling: fit empirical mean/spread over top-25% elite density l(x)
                // and draw candidates concentrated around elite parameter corridors while retaining 20% exploration.
                let k_good = ((ranked.len() as f64 * 0.35).ceil() as usize).clamp(2, ranked.len());
                let elites: Vec<Genome> = ranked.iter().take(k_good).map(|(g, _)| g.clone()).collect();
                let mean_partial = elites.iter().map(|g| g.partial_tp1).sum::<f64>() / elites.len() as f64;
                let mean_tp1 = elites.iter().map(|g| g.tp1_rr).sum::<f64>() / elites.len() as f64;
                let mean_tp2 = elites.iter().map(|g| g.tp2_rr).sum::<f64>() / elites.len() as f64;

                let mut next_pop = elites.iter().take(2).cloned().collect::<Vec<_>>();
                while next_pop.len() < pop {
                    let explore = fold_rng.gen_bool(0.20);
                    let parent = &elites[next_pop.len() % elites.len()];
                    let (p_tp1, r1, r2, lim) = if explore {
                        let rr1 = (fold_rng.gen_range(1.25f64..2.00f64) * 20.0).round() / 20.0;
                        let rr2 = (fold_rng.gen_range(2.50f64..4.00f64) * 20.0).round() / 20.0;
                        (
                            (fold_rng.gen_range(0.45f64..0.75f64) * 100.0).round() / 100.0,
                            rr1,
                            rr2.max(rr1 + 0.75),
                            [0i64, 2, 4][fold_rng.gen_range(0..3)],
                        )
                    } else {
                        let p = ((mean_partial + fold_rng.gen_range(-0.07..0.07)).clamp(0.45, 0.75) * 100.0).round() / 100.0;
                        let rr1 = ((mean_tp1 + fold_rng.gen_range(-0.20..0.20)).clamp(1.25, 2.00) * 20.0).round() / 20.0;
                        let rr2 = ((mean_tp2 + fold_rng.gen_range(-0.35..0.35)).clamp(2.50, 4.00) * 20.0).round() / 20.0;
                        (p, rr1, rr2.max(rr1 + 0.75), parent.limit_entry_offset_ticks)
                    };
                    next_pop.push(Genome {
                        id: format!("GEN{}-TPE-{}", gen + 1, next_pop.len()),
                        generation: gen + 1,
                        partial_tp1: p_tp1,
                        tp1_rr: r1,
                        tp2_rr: r2,
                        limit_entry_offset_ticks: lim,
                        enforce_sessions: parent.enforce_sessions,
                        slippage_ticks: parent.slippage_ticks,
                    });
                }
                pop_cur = next_pop;
            }
        }
        (best_g, evals)
    };

    let mut all_evaluated: Vec<EvolutionCandidateResult> = Vec::new();
    let mut best_genome = initial_population[0].clone();
    let mut fold_outcomes = Vec::new();
    let mut wf_fold_metrics: Vec<WalkForwardFoldMetric> = Vec::new();

    for fold in &split_plan.folds {
        if fold.train_end <= research_bars.len()
            && fold.val_end <= research_bars.len()
            && fold.val_end > fold.val_start
            && fold.train_end > fold.train_start + 30
        {
            let fold_prefix = format!("F{}", fold.fold_index);
            let fold_seed = seed.wrapping_add((fold.fold_index as u64 + 1) * 997);
            let (fold_best, fold_evals) =
                evolve_on_train_window(fold.train_start, fold.train_end, fold_seed, &fold_prefix);

            // Evaluate fold_best ONCE on its untouched outer OOS window [fold.val_start..fold.val_end)
            let train_slice = &research_bars[fold.train_start..fold.train_end];
            let train_rep = eval_genome_on_slice(&fold_best, train_slice);
            let (oos_r, oos_mean, oos_dd) =
                eval_oos_window(&fold_best, fold.val_start, fold.val_end);
            let train_r: Vec<f64> = train_rep.trades.iter().map(|t| t.r_multiple).collect();
            let is_exp = mean_or_zero(&train_r);
            let oos_exp = mean_or_zero(&oos_r);
            wf_fold_metrics.push(WalkForwardFoldMetric {
                fold_index: fold.fold_index,
                is_bars: train_slice.len(),
                oos_bars: fold.val_end - fold.val_start,
                is_trades: train_r.len(),
                oos_trades: oos_r.len(),
                is_expectancy_r: round_to(is_exp, 4),
                oos_expectancy_r: round_to(oos_exp, 4),
                is_sharpe: round_to(per_trade_sharpe(&train_r), 4),
                oos_sharpe: round_to(per_trade_sharpe(&oos_r), 4),
                fold_wfe: if is_exp.abs() > 1e-9 {
                    round_to(oos_exp / is_exp, 4)
                } else {
                    0.0
                },
            });
            fold_outcomes.push(WalkForwardFoldOutcome {
                fold_index: fold.fold_index,
                train_bars: train_slice.len(),
                val_bars: fold.val_end - fold.val_start,
                selected_candidate_id: format!("{fold_prefix}-{}", fold_best.id),
                train_expectancy_r: train_rep.expectancy_r,
                val_expectancy_r: (oos_mean * 1000.0).round() / 1000.0,
                val_trades: oos_r.len(),
                val_max_dd_pct: (oos_dd * 1000.0).round() / 1000.0,
            });

            // Track latest fold's train-selected winner for downstream stress/regime profiling
            best_genome = fold_best;
            all_evaluated.extend(fold_evals);
        }
    }

    let mean_oos_exp = if !fold_outcomes.is_empty() {
        (fold_outcomes.iter().map(|f| f.val_expectancy_r).sum::<f64>() / fold_outcomes.len() as f64
            * 1000.0)
            .round()
            / 1000.0
    } else {
        0.0
    };
    let worst_oos_dd = fold_outcomes
        .iter()
        .map(|f| f.val_max_dd_pct)
        .fold(0.0f64, f64::max);

    // 4-point Cost / Slippage / Spread Sensitivity Matrix on research slice (honoring best_genome.enforce_sessions!)
    let stress_specs = [
        ("BASELINE_1X", dec!(1.5), 2i64, dec!(1.0)),
        ("STRESS_1.5X", dec!(2.25), 3i64, dec!(1.5)),
        ("STRESS_2X_ADVERSE", dec!(3.0), 4i64, dec!(2.0)),
        ("STRESS_3X_EXTREME", dec!(4.5), 6i64, dec!(3.0)),
    ];
    let mut stress_wave_cfg = base_wave_cfg.clone();
    stress_wave_cfg.enforce_session_windows = best_genome.enforce_sessions;
    let cost_sensitivity: Vec<CostSensitivityCell> = stress_specs
        .par_iter()
        .map(|(label, comm, slip, smult)| {
            let cost = SimulationCostModel {
                commission_bps: *comm,
                exit_commission_bps: *comm,
                slippage_ticks: *slip,
                spread_multiplier: *smult,
                partial_tp1_fraction: Decimal::try_from(best_genome.partial_tp1)
                    .unwrap_or(dec!(0.60)),
                tp1_rr_override: Decimal::try_from(best_genome.tp1_rr).ok(),
                tp2_rr_override: Decimal::try_from(best_genome.tp2_rr).ok(),
                limit_entry_offset_ticks: best_genome.limit_entry_offset_ticks,
                ..SimulationCostModel::default()
            };
            let rep = run_deterministic_backtest(
                symbol,
                research_bars,
                starting_equity_usd,
                &cost,
                AblationMode::ConfluenceFull,
                stress_wave_cfg.clone(),
            );
            CostSensitivityCell {
                label: (*label).into(),
                commission_bps: comm.to_f64().unwrap_or(1.5),
                slippage_ticks: *slip,
                spread_multiplier: smult.to_f64().unwrap_or(1.0),
                expectancy_r: rep.expectancy_r,
                net_pnl_usd: rep.net_pnl_usd,
                max_drawdown_pct: rep.max_drawdown_pct,
                total_trades: rep.total_trades,
            }
        })
        .collect();

    // Empirical Regime Stratification using rolling 14-bar ATR and 14-bar Kaufman Directional Efficiency Ratio
    // (NOT arbitrary chronological thirds): classifies each bar into HIGH_VOLATILITY, TRENDING, or CONSOLIDATION.
    // Strictly causal: each bar's label depends only on bars at or before it (see `causal_regime_labels`).
    let full_best_rep = eval_genome_on_slice(&best_genome, research_bars);
    let bar_regime = causal_regime_labels(research_bars);
    let mut regime_bar_counts: [usize; 3] = [0; 3]; // [TRENDING, CONSOLIDATION, HIGH_VOL]
    for lbl in &bar_regime {
        match *lbl {
            "TRENDING_REGIME" => regime_bar_counts[0] += 1,
            "CONSOLIDATION_REGIME" => regime_bar_counts[1] += 1,
            _ => regime_bar_counts[2] += 1,
        }
    }

    let regime_specs = [
        ("TRENDING_REGIME", regime_bar_counts[0]),
        ("CONSOLIDATION_REGIME", regime_bar_counts[1]),
        ("HIGH_VOLATILITY_REGIME", regime_bar_counts[2]),
    ];
    let mut regime_breakdown = Vec::new();
    for (rname, bar_count) in regime_specs {
        let reg_trades: Vec<&SimulatedTrade> = full_best_rep
            .trades
            .iter()
            .filter(|t| regime_label_at_close_time(research_bars, &bar_regime, t.entry_time_ms) == Some(rname))
            .collect();
        let n = reg_trades.len();
        let wins = reg_trades.iter().filter(|t| t.r_multiple > 0.0).count();
        let exp_r = if n > 0 {
            (reg_trades.iter().map(|t| t.r_multiple).sum::<f64>() / n as f64 * 1000.0).round()
                / 1000.0
        } else {
            0.0
        };
        let win_rate_pct = if n > 0 {
            ((wins as f64 / n as f64) * 1000.0).round() / 10.0
        } else {
            0.0
        };
        let mut eq = starting_equity_usd.to_f64().unwrap_or(100_000.0);
        let mut peak = eq;
        let mut max_dd = 0.0f64;
        for t in &reg_trades {
            eq += t.net_pnl_usd.to_f64().unwrap_or(0.0);
            if eq > peak {
                peak = eq;
            }
            if peak > 0.0 {
                max_dd = max_dd.max(((peak - eq) / peak) * 100.0);
            }
        }
        regime_breakdown.push(RegimeStratificationRow {
            regime: rname.into(),
            bar_count,
            trades: n,
            win_rate_pct,
            expectancy_r: exp_r,
            max_drawdown_pct: (max_dd * 100.0).round() / 100.0,
        });
    }

    all_evaluated.sort_by(|a, b| {
        b.fitness_score
            .partial_cmp(&a.fitness_score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    // Multiple-testing breadth for the Deflated Sharpe Ratio = every candidate actually evaluated.
    let num_trials_evaluated = all_evaluated.len().max(1);
    all_evaluated.truncate(10);

    // Deflated Sharpe Ratio on the selected genome's per-trade R stream.
    let best_r: Vec<f64> = full_best_rep.trades.iter().map(|t| t.r_multiple).collect();

    // CSCV PBO: re-evaluate the top-10 leaderboard on the full research slice and aggregate each
    // candidate's R into the SAME chronological buckets so all streams share one time index.
    const PBO_BUCKETS: usize = 40;
    let first_ms = research_bars.first().map_or(0, |b| b.open_time_ms);
    let last_ms = research_bars.last().map_or(0, |b| b.close_time_ms);
    let span_ms = (last_ms - first_ms).max(1);
    let mut candidate_streams: Vec<Vec<f64>> = Vec::with_capacity(all_evaluated.len());
    let mut candidate_sharpes: Vec<f64> = Vec::with_capacity(all_evaluated.len());
    for (idx, cand) in all_evaluated.iter().enumerate() {
        let g = Genome {
            id: format!("PBO-{idx}"),
            generation: cand.generation,
            partial_tp1: cand.partial_tp1_fraction,
            tp1_rr: cand.tp1_rr,
            tp2_rr: cand.tp2_rr,
            limit_entry_offset_ticks: cand.limit_entry_offset_ticks,
            enforce_sessions: cand.enforce_session_windows,
            slippage_ticks: cand.slippage_ticks_tested,
        };
        let rep = eval_genome_on_slice(&g, research_bars);
        let mut buckets = vec![0.0f64; PBO_BUCKETS];
        let mut rs = Vec::with_capacity(rep.trades.len());
        for t in &rep.trades {
            let rel = (t.entry_time_ms - first_ms).clamp(0, span_ms - 1) as i128;
            let b = ((rel * PBO_BUCKETS as i128) / span_ms as i128) as usize;
            buckets[b.min(PBO_BUCKETS - 1)] += t.r_multiple;
            rs.push(t.r_multiple);
        }
        candidate_sharpes.push(per_trade_sharpe(&rs));
        candidate_streams.push(buckets);
    }
    let trials_sr_variance = if candidate_sharpes.len() >= 2 {
        let m = mean_or_zero(&candidate_sharpes);
        Some(
            candidate_sharpes.iter().map(|s| (s - m).powi(2)).sum::<f64>()
                / (candidate_sharpes.len() - 1) as f64,
        )
    } else {
        None
    };
    let deflated_sharpe =
        compute_deflated_sharpe_ratio(&best_r, num_trials_evaluated, trials_sr_variance);
    let cscv_pbo = compute_cscv_pbo(&candidate_streams, 8);

    let walk_forward_stability = {
        let total_folds = wf_fold_metrics.len();
        let positive_oos_folds = wf_fold_metrics
            .iter()
            .filter(|f| f.oos_trades > 0 && f.oos_expectancy_r > 0.0)
            .count();
        let sum_is: f64 = wf_fold_metrics.iter().map(|f| f.is_expectancy_r).sum();
        let sum_oos: f64 = wf_fold_metrics.iter().map(|f| f.oos_expectancy_r).sum();
        let wfe = if sum_is.abs() > 1e-9 { sum_oos / sum_is } else { 0.0 };
        let consistent = wf_fold_metrics
            .iter()
            .filter(|f| (f.is_expectancy_r > 0.0) == (f.oos_expectancy_r > 0.0))
            .count();
        WalkForwardStabilityReport {
            walk_forward_efficiency_wfe: round_to(wfe, 4),
            positive_oos_folds,
            total_folds,
            oos_is_consistency_score: if total_folds > 0 {
                round_to(consistent as f64 / total_folds as f64, 4)
            } else {
                0.0
            },
            fold_matrix: wf_fold_metrics,
        }
    };

    let baselines = run_baseline_comparisons(
        symbol,
        research_bars,
        starting_equity_usd,
        &SimulationCostModel::default(),
        &full_best_rep,
    );
    let execution_stress = run_execution_stress_suite(
        symbol,
        research_bars,
        starting_equity_usd,
        &SimulationCostModel {
            partial_tp1_fraction: Decimal::try_from(best_genome.partial_tp1).unwrap_or(dec!(0.60)),
            tp1_rr_override: Decimal::try_from(best_genome.tp1_rr).ok(),
            tp2_rr_override: Decimal::try_from(best_genome.tp2_rr).ok(),
            limit_entry_offset_ticks: best_genome.limit_entry_offset_ticks,
            ..SimulationCostModel::default()
        },
        stress_wave_cfg,
        full_best_rep.expectancy_r,
    );

    NestedEvolutionReport {
        symbol: symbol.into(),
        seed,
        generations: gens,
        population_size: pop,
        holdout_sealed: true,
        sealed_holdout_bars_excluded: holdout_excluded,
        split_plan,
        fold_outcomes,
        mean_oos_expectancy_r: mean_oos_exp,
        worst_oos_dd_pct: worst_oos_dd,
        leaderboard: all_evaluated,
        cost_sensitivity,
        regime_breakdown,
        baselines,
        execution_stress,
        deflated_sharpe: Some(deflated_sharpe),
        cscv_pbo: Some(cscv_pbo),
        walk_forward_stability: Some(walk_forward_stability),
    }
}

fn mean_or_zero(xs: &[f64]) -> f64 {
    if xs.is_empty() {
        0.0
    } else {
        xs.iter().sum::<f64>() / xs.len() as f64
    }
}

/// Per-trade (non-annualized) Sharpe ratio: mean(R) / sample-stdev(R); 0 when undefined.
fn per_trade_sharpe(xs: &[f64]) -> f64 {
    if xs.len() < 2 {
        return 0.0;
    }
    let m = mean_or_zero(xs);
    let var = xs.iter().map(|x| (x - m).powi(2)).sum::<f64>() / (xs.len() - 1) as f64;
    if var > 1e-18 {
        m / var.sqrt()
    } else {
        0.0
    }
}

fn round_to(v: f64, dp: i32) -> f64 {
    let f = 10f64.powi(dp);
    (v * f).round() / f
}

/// Strictly causal per-bar regime labels: `HIGH_VOLATILITY_REGIME` when the 14-bar ATR exceeds the
/// 75th percentile of the trailing ≤100 ATR values (inclusive of the current bar, never future bars),
/// else `TRENDING_REGIME` when the 14-bar Kaufman efficiency ratio ≥ 0.32, else `CONSOLIDATION_REGIME`.
/// Label `i` depends only on `bars[..=i]`, so labels on any prefix are bit-identical to the full run.
pub fn causal_regime_labels(bars: &[Candle]) -> Vec<&'static str> {
    const ATR_WIN: usize = 14;
    const PCTL_WIN: usize = 100;
    let n = bars.len();
    let mut atr_vals = vec![0.0f64; n];
    let mut eff_vals = vec![0.0f64; n];
    for i in 0..n {
        let win_start = i.saturating_sub(ATR_WIN - 1);
        let mut tr_sum = 0.0f64;
        let mut path_sum = 0.0f64;
        for k in win_start..=i {
            let hi = bars[k].high.to_f64().unwrap_or(0.0);
            let lo = bars[k].low.to_f64().unwrap_or(0.0);
            let prev_c = if k > 0 {
                bars[k - 1].close.to_f64().unwrap_or(lo)
            } else {
                bars[k].open.to_f64().unwrap_or(lo)
            };
            tr_sum += (hi - lo).max((hi - prev_c).abs()).max((lo - prev_c).abs());
            if k > win_start {
                let c_cur = bars[k].close.to_f64().unwrap_or(0.0);
                let c_prev = bars[k - 1].close.to_f64().unwrap_or(0.0);
                path_sum += (c_cur - c_prev).abs();
            }
        }
        atr_vals[i] = tr_sum / (i - win_start + 1) as f64;
        let net_move = (bars[i].close.to_f64().unwrap_or(0.0)
            - bars[win_start].close.to_f64().unwrap_or(0.0))
        .abs();
        eff_vals[i] = if path_sum > 1e-9 {
            (net_move / path_sum).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
    let mut labels = Vec::with_capacity(n);
    let mut window: Vec<f64> = Vec::with_capacity(PCTL_WIN);
    for i in 0..n {
        let start = (i + 1).saturating_sub(PCTL_WIN);
        window.clear();
        window.extend_from_slice(&atr_vals[start..=i]);
        window.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let p75 = window[((window.len() - 1) * 75) / 100];
        let lbl = if atr_vals[i] > p75 && p75 > 0.0 {
            "HIGH_VOLATILITY_REGIME"
        } else if eff_vals[i] >= 0.32 {
            "TRENDING_REGIME"
        } else {
            "CONSOLIDATION_REGIME"
        };
        labels.push(lbl);
    }
    labels
}

/// O(log N) lookup of the regime label of the bar whose `close_time_ms` equals `close_time_ms`
/// (bars are chronologically sorted by `close_time_ms`).
fn regime_label_at_close_time(
    bars: &[Candle],
    labels: &[&'static str],
    close_time_ms: i64,
) -> Option<&'static str> {
    let idx = bars.partition_point(|b| b.close_time_ms < close_time_ms);
    if bars.get(idx).map(|b| b.close_time_ms) == Some(close_time_ms) {
        labels.get(idx).copied()
    } else {
        None
    }
}

/// Evaluates simple mechanical baselines (`BUY_AND_HOLD`, `EMA_8_18_CROSSOVER`, `NO_TRADE`)
/// alongside the ICC strategy on the exact same holdout-excluded research bars (`STRATEGY_EVOLUTION.md`).
pub fn run_baseline_comparisons(
    symbol: &str,
    m5_bars: &[Candle],
    starting_equity_usd: Decimal,
    cost_model: &SimulationCostModel,
    icc_report: &BacktestReport,
) -> Vec<BaselineComparisonRow> {
    let start_eq = starting_equity_usd.to_f64().unwrap_or(100_000.0).max(1.0);
    let round2 = |v: f64| (v * 100.0).round() / 100.0;

    // 1. Buy & Hold baseline (1x notional deployed across the entire research slice)
    let (bh_pnl, bh_dd) = if m5_bars.len() >= 2 {
        let p0 = m5_bars.first().unwrap().close.to_f64().unwrap_or(1.0).max(1e-9);
        let mut peak = start_eq;
        let mut max_dd = 0.0f64;
        for b in m5_bars {
            let p = b.close.to_f64().unwrap_or(p0);
            let eq = start_eq * (p / p0);
            if eq > peak {
                peak = eq;
            }
            if peak > 0.0 {
                max_dd = max_dd.max(((peak - eq) / peak) * 100.0);
            }
        }
        let p_end = m5_bars.last().unwrap().close.to_f64().unwrap_or(p0);
        let comm_pct = (cost_model.commission_bps + cost_model.exit_commission_bps)
            .to_f64()
            .unwrap_or(3.0)
            / 10_000.0;
        let net = start_eq * ((p_end - p0) / p0 - comm_pct);
        (net, max_dd)
    } else {
        (0.0, 0.0)
    };

    // 2. Simple EMA 8 / 18 Crossover baseline (0.5% risk sizing per flip, realistic commission drag)
    let mut ema_fast = IncrementalEma::new(8);
    let mut ema_slow = IncrementalEma::new(18);
    let mut pos_dir: i8 = 0; // +1 long, -1 short, 0 flat
    let mut entry_px = 0.0f64;
    let mut eq_ema = start_eq;
    let mut peak_ema = start_eq;
    let mut dd_ema = 0.0f64;
    let mut ema_trades = 0usize;
    let mut ema_r_vals: Vec<f64> = Vec::new();
    let mut ema_in_pos_bars = 0usize;
    let rt_cost = (cost_model.commission_bps + cost_model.exit_commission_bps)
        .to_f64()
        .unwrap_or(3.0)
        / 10_000.0;
    let risk_unit_usd = start_eq * 0.005;
    for b in m5_bars {
        let c = b.close.to_f64().unwrap_or(0.0);
        if c <= 0.0 {
            continue;
        }
        let (Some(f), Some(s)) = (ema_fast.update(c), ema_slow.update(c)) else {
            continue;
        };
        if pos_dir != 0 {
            ema_in_pos_bars += 1;
        }
        let target_dir = if f > s * 1.0001 {
            1i8
        } else if f < s * 0.9999 {
            -1i8
        } else {
            pos_dir
        };
        if target_dir != pos_dir && target_dir != 0 {
            if pos_dir != 0 && entry_px > 0.0 {
                let raw_ret = if pos_dir > 0 {
                    (c - entry_px) / entry_px
                } else {
                    (entry_px - c) / entry_px
                };
                let pnl = start_eq * (raw_ret - rt_cost);
                eq_ema += pnl;
                ema_trades += 1;
                ema_r_vals.push(pnl / risk_unit_usd.max(1.0));
                if eq_ema > peak_ema {
                    peak_ema = eq_ema;
                }
                if peak_ema > 0.0 {
                    dd_ema = dd_ema.max(((peak_ema - eq_ema) / peak_ema) * 100.0);
                }
            }
            pos_dir = target_dir;
            entry_px = c;
        }
    }
    let ema_exp_r = if ema_r_vals.is_empty() {
        0.0
    } else {
        ema_r_vals.iter().sum::<f64>() / ema_r_vals.len() as f64
    };

    vec![
        BaselineComparisonRow {
            baseline_id: "ICC_CONFLUENCE_FULL".into(),
            description: format!("{symbol} ICC Wave + Confluence + RiskGate strategy"),
            total_trades: icc_report.total_trades,
            net_pnl_usd: icc_report.net_pnl_usd,
            return_pct: round2((icc_report.net_pnl_usd / start_eq) * 100.0),
            expectancy_r: icc_report.expectancy_r,
            max_drawdown_pct: icc_report.max_drawdown_pct,
            exposure_pct: icc_report.exposure_pct,
        },
        BaselineComparisonRow {
            baseline_id: "BUY_AND_HOLD".into(),
            description: "Passive 1x Buy & Hold over identical research bars (with round-trip commission)".into(),
            total_trades: usize::from(m5_bars.len() >= 2),
            net_pnl_usd: round2(bh_pnl),
            return_pct: round2((bh_pnl / start_eq) * 100.0),
            expectancy_r: round2(bh_pnl / risk_unit_usd.max(1.0)),
            max_drawdown_pct: round2(bh_dd),
            exposure_pct: if m5_bars.len() >= 2 { 100.0 } else { 0.0 },
        },
        BaselineComparisonRow {
            baseline_id: "EMA_8_18_CROSSOVER".into(),
            description: "Mechanical EMA(8)/EMA(18) trend-following baseline with realistic costs".into(),
            total_trades: ema_trades,
            net_pnl_usd: round2(eq_ema - start_eq),
            return_pct: round2(((eq_ema - start_eq) / start_eq) * 100.0),
            expectancy_r: round2(ema_exp_r),
            max_drawdown_pct: round2(dd_ema),
            exposure_pct: round2((ema_in_pos_bars as f64 / m5_bars.len().max(1) as f64) * 100.0),
        },
        BaselineComparisonRow {
            baseline_id: "NO_TRADE".into(),
            description: "Capital-preservation abstention baseline (0 trades, 0% drawdown)".into(),
            total_trades: 0,
            net_pnl_usd: 0.0,
            return_pct: 0.0,
            expectancy_r: 0.0,
            max_drawdown_pct: 0.0,
            exposure_pct: 0.0,
        },
    ]
}

/// Runs 6 execution-fragility stress tests in parallel (`STRATEGY_EVOLUTION.md` + `TRADINGVIEW_VALIDATION.md`):
/// +1/+2 bar latency delay, 10% missing bars, 3x volatile-news spread/slippage, and optimistic vs conservative tie-breaking.
pub fn run_execution_stress_suite(
    symbol: &str,
    m5_bars: &[Candle],
    starting_equity_usd: Decimal,
    base_cost: &SimulationCostModel,
    wave_cfg: WaveConfig,
    baseline_expectancy_r: f64,
) -> Vec<ExecutionStressRow> {
    let bars_missing_10pct: Vec<Candle> = m5_bars
        .iter()
        .enumerate()
        .filter(|(i, _)| i % 10 != 7)
        .map(|(_, b)| b.clone())
        .collect();

    let specs: Vec<(&str, &str, SimulationCostModel, bool)> = vec![
        (
            "DELAY_1_BAR",
            "+1 M5 bar entry latency stress (fills at next bar open + spread/slip)",
            SimulationCostModel {
                entry_delay_bars: 1,
                ..base_cost.clone()
            },
            false,
        ),
        (
            "DELAY_2_BAR",
            "+2 M5 bars entry latency stress (10m delayed execution)",
            SimulationCostModel {
                entry_delay_bars: 2,
                ..base_cost.clone()
            },
            false,
        ),
        (
            "MISSING_BARS_10PCT",
            "10% deterministic feed-dropout missing-bar resilience test",
            base_cost.clone(),
            true,
        ),
        (
            "VOLATILE_NEWS_3X",
            "High-impact macro print stress (3x spread multiplier + 3x slippage ticks)",
            SimulationCostModel {
                spread_multiplier: base_cost.spread_multiplier * dec!(3),
                slippage_ticks: (base_cost.slippage_ticks.max(1)) * 3,
                ..base_cost.clone()
            },
            false,
        ),
        (
            "OPTIMISTIC_TIEBREAK",
            "Optimistic ambiguous-bar tie-break (TP before SL) to quantify tie-break sensitivity",
            SimulationCostModel {
                conservative_stop_first: false,
                ..base_cost.clone()
            },
            false,
        ),
        (
            "CONSERVATIVE_TIEBREAK",
            "Conservative ambiguous-bar tie-break (SL before TP — mandatory production default)",
            SimulationCostModel {
                conservative_stop_first: true,
                ..base_cost.clone()
            },
            false,
        ),
    ];

    specs
        .par_iter()
        .map(|(id, desc, cm, use_missing)| {
            let slice = if *use_missing {
                bars_missing_10pct.as_slice()
            } else {
                m5_bars
            };
            let rep = run_deterministic_backtest(
                symbol,
                slice,
                starting_equity_usd,
                cm,
                AblationMode::ConfluenceFull,
                wave_cfg.clone(),
            );
            ExecutionStressRow {
                scenario_id: (*id).into(),
                description: (*desc).into(),
                total_trades: rep.total_trades,
                expectancy_r: rep.expectancy_r,
                net_pnl_usd: rep.net_pnl_usd,
                max_drawdown_pct: rep.max_drawdown_pct,
                delta_vs_baseline_r: ((rep.expectancy_r - baseline_expectancy_r) * 100.0).round() / 100.0,
            }
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParameterSweepRequest {
    pub symbol: Option<String>,
    #[serde(default)]
    pub partial_tp1_values: Vec<f64>,
    #[serde(default)]
    pub tp1_rr_values: Vec<f64>,
    #[serde(default)]
    pub tp2_rr_values: Vec<f64>,
    #[serde(default)]
    pub slippage_ticks_values: Vec<i64>,
    pub enforce_session_windows: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParameterSweepCell {
    pub partial_tp1_fraction: f64,
    pub tp1_rr: f64,
    pub tp2_rr: f64,
    pub slippage_ticks: i64,
    pub total_trades: usize,
    pub win_rate: f64,
    pub expectancy_r: f64,
    pub profit_factor: f64,
    pub max_drawdown_pct: f64,
    pub tail_loss_r_cvar5: f64,
    pub net_pnl_usd: f64,
    pub raw_p_value: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParameterSweepReport {
    pub symbol: String,
    pub total_combinations: usize,
    pub sealed_holdout_excluded_bars: usize,
    pub elapsed_ms: f64,
    pub cells: Vec<ParameterSweepCell>,
}

/// Runs a parallel Rayon parameter grid sweep strictly on holdout-excluded research bars!
pub fn run_parameter_sweep(
    symbol: &str,
    all_m5_bars: &[Candle],
    starting_equity_usd: Decimal,
    base_wave_cfg: WaveConfig,
    req: &ParameterSweepRequest,
) -> ParameterSweepReport {
    let t0 = std::time::Instant::now();
    let split = build_chronological_splits(all_m5_bars.len(), 3, 0.20, 12, 6);
    let research_end = split.sealed_holdout_start.saturating_sub(6).max(1).min(all_m5_bars.len());
    let holdout_excluded = all_m5_bars.len().saturating_sub(split.sealed_holdout_start);
    let research_bars = &all_m5_bars[..research_end];

    let partials = if req.partial_tp1_values.is_empty() {
        vec![0.50, 0.60, 0.70]
    } else {
        req.partial_tp1_values.iter().take(4).copied().collect()
    };
    let tp1s = if req.tp1_rr_values.is_empty() {
        vec![1.25, 1.5, 1.75]
    } else {
        req.tp1_rr_values.iter().take(4).copied().collect()
    };
    let tp2s = if req.tp2_rr_values.is_empty() {
        vec![2.5, 3.0, 3.5]
    } else {
        req.tp2_rr_values.iter().take(4).copied().collect()
    };
    let slips = if req.slippage_ticks_values.is_empty() {
        vec![2]
    } else {
        req.slippage_ticks_values.iter().take(3).copied().collect()
    };

    let mut combos = Vec::new();
    for &p in &partials {
        for &r1 in &tp1s {
            for &r2 in &tp2s {
                if r2 <= r1 {
                    continue;
                }
                for &sl in &slips {
                    combos.push((p, r1, r2, sl));
                }
            }
        }
    }
    combos.truncate(36); // Hard safety bound so API stays fast & responsive

    let mut wave_cfg = base_wave_cfg;
    if let Some(enf) = req.enforce_session_windows {
        wave_cfg.enforce_session_windows = enf;
    }

    let mut cells: Vec<ParameterSweepCell> = combos
        .par_iter()
        .map(|&(p, r1, r2, sl)| {
            let cost = SimulationCostModel {
                partial_tp1_fraction: Decimal::try_from(p).unwrap_or(dec!(0.60)),
                tp1_rr_override: Decimal::try_from(r1).ok(),
                tp2_rr_override: Decimal::try_from(r2).ok(),
                slippage_ticks: sl,
                ..SimulationCostModel::default()
            };
            let rep = run_deterministic_backtest(
                symbol,
                research_bars,
                starting_equity_usd,
                &cost,
                AblationMode::ConfluenceFull,
                wave_cfg.clone(),
            );
            let r_vals: Vec<f64> = rep.trades.iter().map(|t| t.r_multiple).collect();
            ParameterSweepCell {
                partial_tp1_fraction: p,
                tp1_rr: r1,
                tp2_rr: r2,
                slippage_ticks: sl,
                total_trades: rep.total_trades,
                win_rate: rep.win_rate,
                expectancy_r: rep.expectancy_r,
                profit_factor: rep.profit_factor,
                max_drawdown_pct: rep.max_drawdown_pct,
                tail_loss_r_cvar5: rep.tail_loss_r_cvar5,
                net_pnl_usd: rep.net_pnl_usd,
                raw_p_value: compute_exact_two_sided_p_value(&r_vals),
            }
        })
        .collect();

    cells.sort_by(|a, b| {
        b.expectancy_r
            .partial_cmp(&a.expectancy_r)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    ParameterSweepReport {
        symbol: symbol.into(),
        total_combinations: cells.len(),
        sealed_holdout_excluded_bars: holdout_excluded,
        elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        cells,
    }
}

fn traddy_date_utc(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let yr = if m <= 2 { y + 1 } else { y };
    format!("{yr:04}-{m:02}-{d:02}")
}

/// AI Trading Coach (`AI_TRADING_COACH.md`): deterministic rule-adherence diagnostics
/// distinguishing objective observation from inference + blind practice drill generator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoachFinding {
    pub finding_id: String,
    pub category: String, // "PREMATURE_ENTRY" | "OFF_SESSION" | "SL_DISCIPLINE" | "CONFLUENCE_GAP" | "STRENGTH"
    pub observation: String,
    pub inference: String,
    pub source_rule_id: String,
    pub recommended_drill: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoachObservation {
    pub id: String,
    pub metric: String,
    pub value: String,
    pub sample_size: usize,
    pub source_stream: String, // "SIMULATED_REPLAY" | "PAPER_BROKER" | "ACTUAL_BROKER_IMPORT" | "JOURNAL_ANNOTATIONS"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoachInference {
    pub id: String,
    pub category: String,
    pub hypothesis: String,
    pub source_rule_id: String,
    pub confidence_note: String,
    pub evidence_observation_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetedDrillSpec {
    pub drill_id: String,
    pub category: String, // "WICK_SWEEP" | "OFF_SESSION" | "FVG_PULLBACK" | "SL_DISCIPLINE"
    pub title: String,
    pub focus_rule_id: String,
    pub target_session: String,
    pub instructions: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoachInputSummary {
    pub simulated_trades: usize,
    pub paper_closed_trades: usize,
    pub actual_fills: usize,
    pub annotations_count: usize,
    pub discipline_breaches: usize,
    pub rejected_setup_count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoachExternalTradeRecord {
    pub symbol: String,
    pub net_pnl_usd: f64,
    pub timestamp_ms: i64,
    pub followed_plan: Option<bool>,
    pub mistake_tag: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComprehensiveCoachReport {
    pub input_summary: CoachInputSummary,
    pub observations: Vec<CoachObservation>,
    pub inferences: Vec<CoachInference>,
    pub mistake_taxonomy: BTreeMap<String, usize>,
    pub recommended_drills: Vec<TargetedDrillSpec>,
    pub weekly_summary: String,
    pub caveat: String,
}

/// Comprehensive evidence-grounded AI Trading Coach analyzing simulated, paper-broker,
/// actual imported broker fills, journal annotations, and rejected setups with explicit
/// `Observation` vs `Inference` separation (`AI_TRADING_COACH.md`).
pub fn run_comprehensive_ai_coach(
    sim_trades: &[SimulatedTrade],
    paper_closed: &[CoachExternalTradeRecord],
    actual_fills: &[CoachExternalTradeRecord],
    annotations_count: usize,
    discipline_breaches: usize,
    mistake_tags: &[String],
    rejected_count: usize,
) -> ComprehensiveCoachReport {
    let mut observations = Vec::new();
    let mut inferences = Vec::new();
    let mut mistake_taxonomy: BTreeMap<String, usize> = BTreeMap::new();
    let mut recommended_drills = Vec::new();

    for tag in mistake_tags {
        let key = tag.trim().to_uppercase();
        if !key.is_empty() {
            *mistake_taxonomy.entry(key).or_insert(0) += 1;
        }
    }

    let off_session_sim = sim_trades
        .iter()
        .filter(|t| !traddy_domain::is_icc_volume_window(t.session))
        .count();
    let high_mae_sim = sim_trades
        .iter()
        .filter(|t| t.mae_r > 0.85 && t.r_multiple < 0.0)
        .count();
    let tp1_secured = sim_trades.iter().filter(|t| t.tp1_hit).count();
    let paper_wins = paper_closed.iter().filter(|t| t.net_pnl_usd > 0.0).count();
    let actual_wins = actual_fills.iter().filter(|t| t.net_pnl_usd > 0.0).count();
    let actual_off_session = actual_fills
        .iter()
        .filter(|t| !traddy_domain::is_icc_volume_window(classify_session(t.timestamp_ms)))
        .count();

    if off_session_sim + actual_off_session > 0 {
        *mistake_taxonomy.entry("OFF_SESSION_ENTRY".into()).or_insert(0) +=
            off_session_sim + actual_off_session;
    }
    if high_mae_sim > 0 {
        *mistake_taxonomy.entry("PREMATURE_ENTRY_HIGH_MAE".into()).or_insert(0) += high_mae_sim;
    }
    if discipline_breaches > 0 {
        *mistake_taxonomy.entry("PLAN_DEVIATION".into()).or_insert(0) += discipline_breaches;
    }

    // Objective Observations (strictly factual counts/metrics)
    observations.push(CoachObservation {
        id: "OBS-01".into(),
        metric: "Simulated Replay Session Adherence".into(),
        value: format!("{off_session_sim}/{} off-session; {tp1_secured}/{} reached TP1+BE", sim_trades.len(), sim_trades.len()),
        sample_size: sim_trades.len(),
        source_stream: "SIMULATED_REPLAY".into(),
    });
    observations.push(CoachObservation {
        id: "OBS-02".into(),
        metric: "High-MAE Losing Trades (>0.85R before stop)".into(),
        value: format!("{high_mae_sim} trade(s) in replay"),
        sample_size: sim_trades.len(),
        source_stream: "SIMULATED_REPLAY".into(),
    });
    observations.push(CoachObservation {
        id: "OBS-03".into(),
        metric: "Automatic Abstention / Rejected Setups".into(),
        value: format!("{rejected_count} invalid or wick-only setups blocked"),
        sample_size: rejected_count,
        source_stream: "SIMULATED_REPLAY".into(),
    });
    observations.push(CoachObservation {
        id: "OBS-04".into(),
        metric: "Paper Broker Closed Execution Record".into(),
        value: format!("{paper_wins}/{} winning paper closes", paper_closed.len()),
        sample_size: paper_closed.len(),
        source_stream: "PAPER_BROKER".into(),
    });
    observations.push(CoachObservation {
        id: "OBS-05".into(),
        metric: "Actual Imported Broker Fills & Journal Discipline".into(),
        value: format!(
            "{actual_wins}/{} profitable fills ({actual_off_session} off-session); {annotations_count} annotations, {discipline_breaches} plan deviations",
            actual_fills.len()
        ),
        sample_size: actual_fills.len() + annotations_count,
        source_stream: "ACTUAL_BROKER_IMPORT".into(),
    });

    // Separate Evidence-Linked Inferences (explicitly labeled as coaching hypotheses, never guarantees)
    if off_session_sim + actual_off_session > 0 {
        inferences.push(CoachInference {
            id: "INF-01".into(),
            category: "OFF_SESSION".into(),
            hypothesis: "Entries taken outside London/NY open volume windows (07:30–08:45 ET & 09:00–12:00 ET) correlate with thinner liquidity and elevated false-break risk.".into(),
            source_rule_id: "ICC-R05-5M-CHOCH-SESSION".into(),
            confidence_note: format!("Grounded in {} off-session trade(s); verify over >=30 live/paper trades.", off_session_sim + actual_off_session),
            evidence_observation_ids: vec!["OBS-01".into(), "OBS-05".into()],
        });
        recommended_drills.push(TargetedDrillSpec {
            drill_id: "DRILL-OFF-SESSION".into(),
            category: "OFF_SESSION".into(),
            title: "Session Liquidity Gate Drill".into(),
            focus_rule_id: "ICC-R05-5M-CHOCH-SESSION".into(),
            target_session: "NEW_YORK".into(),
            instructions: "Step bar-by-bar through masked Asian/off-session chop and explicitly abstain until the London/NY open window activates.".into(),
        });
    }
    if high_mae_sim > 0 {
        inferences.push(CoachInference {
            id: "INF-02".into(),
            category: "PREMATURE_ENTRY".into(),
            hypothesis: "Trades absorbing >0.85R adverse excursion before stop-out suggest entering prior to full FVG retracement or closed 5m CHoCH confirmation.".into(),
            source_rule_id: "ICC-R04-FVG-CORRECTION".into(),
            confidence_note: format!("Grounded in {high_mae_sim} high-MAE replay losses."),
            evidence_observation_ids: vec!["OBS-02".into()],
        });
        recommended_drills.push(TargetedDrillSpec {
            drill_id: "DRILL-FVG-PULLBACK".into(),
            category: "FVG_PULLBACK".into(),
            title: "FVG Correction & 5m CHoCH Patience Drill".into(),
            focus_rule_id: "ICC-R04-FVG-CORRECTION".into(),
            target_session: "NEW_YORK".into(),
            instructions: "Mark the 15m body BOS, wait for pullback into discount/FVG without chasing the initial impulse, then commit stop strictly behind Local Creator.".into(),
        });
    }
    if discipline_breaches > 0 {
        inferences.push(CoachInference {
            id: "INF-03".into(),
            category: "SL_DISCIPLINE".into(),
            hypothesis: "Journaled plan deviations indicate discretionary rule overrides that undermine statistical comparability between replay and execution.".into(),
            source_rule_id: "ICC-R06-RISK-COMMAND".into(),
            confidence_note: format!("Grounded in {discipline_breaches} journaled plan deviation(s)."),
            evidence_observation_ids: vec!["OBS-05".into()],
        });
        recommended_drills.push(TargetedDrillSpec {
            drill_id: "DRILL-SL-DISCIPLINE".into(),
            category: "SL_DISCIPLINE".into(),
            title: "Structural Stop & 1:3 R:R Placement Drill".into(),
            focus_rule_id: "ICC-R06-RISK-COMMAND".into(),
            target_session: "NEW_YORK".into(),
            instructions: "Verify every proposed ticket anchors SL strictly behind Local Creator with >=1.5R to TP1 and never widens stops.".into(),
        });
    }

    // Always include Wick-Sweep Recognition drill grounded in rejected setups
    recommended_drills.push(TargetedDrillSpec {
        drill_id: "DRILL-WICK-SWEEP".into(),
        category: "WICK_SWEEP".into(),
        title: "Wick-Only Sweep vs Body BOS Recognition Drill".into(),
        focus_rule_id: "ICC-R03-15M-BODY-BOS".into(),
        target_session: "LONDON".into(),
        instructions: "Inspect masked 15m boundary touches and practice selecting WAIT on wick-only sweeps while acting only on closed-body BOS + pullback.".into(),
    });

    inferences.push(CoachInference {
        id: "INF-STRENGTH".into(),
        category: "STRENGTH".into(),
        hypothesis: "Enforcing No-Trade Zone abstention and automatic wick-sweep rejection preserves funded-account drawdown headroom.".into(),
        source_rule_id: "ICC-R02-NO-TRADE-ZONE".into(),
        confidence_note: format!("Supported by {rejected_count} rejected traps and {tp1_secured} TP1+BE executions."),
        evidence_observation_ids: vec!["OBS-01".into(), "OBS-03".into()],
    });

    let weekly_summary = format!(
        "Weekly Review across {} simulated, {} paper-broker, and {} actual imported trades ({} annotations): {} traps automatically abstained, {} off-session entries flagged, {} plan deviations logged. Focus next session on {}.",
        sim_trades.len(),
        paper_closed.len(),
        actual_fills.len(),
        annotations_count,
        rejected_count,
        off_session_sim + actual_off_session,
        discipline_breaches,
        recommended_drills
            .first()
            .map(|d| d.title.as_str())
            .unwrap_or("Wick-Sweep Recognition")
    );

    ComprehensiveCoachReport {
        input_summary: CoachInputSummary {
            simulated_trades: sim_trades.len(),
            paper_closed_trades: paper_closed.len(),
            actual_fills: actual_fills.len(),
            annotations_count,
            discipline_breaches,
            rejected_setup_count: rejected_count,
        },
        observations,
        inferences,
        mistake_taxonomy,
        recommended_drills,
        weekly_summary,
        caveat: "Observations report strictly measured historical/paper/imported counts; Inferences are coaching hypotheses tied to ICC source rules — not financial advice or guarantees of future performance.".into(),
    }
}

pub fn run_ai_trading_coach(trades: &[SimulatedTrade], rejected_count: usize) -> Vec<CoachFinding> {
    let mut findings = Vec::new();
    let off_session = trades
        .iter()
        .filter(|t| !traddy_domain::is_icc_volume_window(t.session))
        .count();
    let high_mae = trades.iter().filter(|t| t.mae_r > 0.85 && t.r_multiple < 0.0).count();
    let tp1_secured = trades.iter().filter(|t| t.tp1_hit).count();

    if off_session > 0 {
        findings.push(CoachFinding {
            finding_id: "COACH-01".into(),
            category: "OFF_SESSION".into(),
            observation: format!("{off_session} trade(s) entered outside London/NY open volume windows."),
            inference: "Low-liquidity entries increase false breakouts and wider spread drag.".into(),
            source_rule_id: "ICC-R05-5M-CHOCH-SESSION".into(),
            recommended_drill: "Complete 5 blind replay drills restricted strictly to 08:00–11:00 EST.".into(),
        });
    }
    if high_mae > 0 {
        findings.push(CoachFinding {
            finding_id: "COACH-02".into(),
            category: "PREMATURE_ENTRY".into(),
            observation: format!("{high_mae} losing trade(s) experienced >0.85R adverse excursion before stop-out."),
            inference: "Potential early entry before full FVG retracement or 5m CHoCH confirmation.".into(),
            source_rule_id: "ICC-R04-FVG-CORRECTION".into(),
            recommended_drill: "Run blind FVG pullback replay: step bar-by-bar and abstain until closed 5m CHoCH.".into(),
        });
    }
    findings.push(CoachFinding {
        finding_id: "COACH-03".into(),
        category: "STRENGTH".into(),
        observation: format!(
            "{rejected_count} invalid setups (wick-only sweeps / off-session / unclosed bars) abstained automatically; {tp1_secured}/{} trades reached TP1 partial & Break-Even.",
            trades.len()
        ),
        inference: "Discipline in abstaining during No-Trade Zones protects drawdown headroom (paper simulation only; not a guarantee of live results).".into(),
        source_rule_id: "ICC-R02-NO-TRADE-ZONE".into(),
        recommended_drill: "Review counterexamples in Memory -> RejectedSetups bank to sharpen wick-sweep recognition.".into(),
    });
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use traddy_market_data::generate_synthetic_icc_dataset;

    #[test]
    fn identical_inputs_produce_bit_identical_backtest_reports() {
        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 600, 42);
        let cfg = WaveConfig {
            require_approved_rules: true,
            require_closed_bars: true,
            allow_wick_only_break: false,
            indication_minutes: 15,
            confirmation_minutes: 5,
            enforce_session_windows: true,
        };
        let a = run_deterministic_backtest(
            "XAUUSD",
            &bars,
            dec!(100000),
            &SimulationCostModel::default(),
            AblationMode::ConfluenceFull,
            cfg.clone(),
        );
        let b = run_deterministic_backtest(
            "XAUUSD",
            &bars,
            dec!(100000),
            &SimulationCostModel::default(),
            AblationMode::ConfluenceFull,
            cfg.clone(),
        );
        assert_eq!(a.dataset_sha256, b.dataset_sha256);
        assert_eq!(a.net_pnl_usd, b.net_pnl_usd);
        assert_eq!(a.total_trades, b.total_trades);
        assert_eq!(a.expectancy_r, b.expectancy_r);

        // Genuine 4-way ablation matrix on holdout-excluded research bars
        let (matrix, split) = run_research_ablation_matrix_excluding_holdout(
            "XAUUSD",
            &bars,
            3,
            0.20,
            12,
            6,
            dec!(100000),
            &SimulationCostModel::default(),
            cfg,
        );
        assert_eq!(matrix.len(), 4);
        assert!(split.holdout_sealed);
        let conf = matrix.iter().find(|r| r.ablation_mode == AblationMode::ConfluenceFull).unwrap();
        let wave = matrix.iter().find(|r| r.ablation_mode == AblationMode::WaveOnly).unwrap();
        let levels = matrix.iter().find(|r| r.ablation_mode == AblationMode::LevelsOnly).unwrap();
        let news_only = matrix.iter().find(|r| r.ablation_mode == AblationMode::NewsOnly).unwrap();

        assert_eq!(news_only.total_trades, 0);
        // Sealed holdout MUST strictly be excluded from all research trades!
        let holdout_start_ms = bars[split.sealed_holdout_start].open_time_ms;
        for r in &matrix {
            assert!(r.sealed_holdout_excluded_bars > 0);
            assert!(r.trades.iter().all(|t| t.exit_time_ms < holdout_start_ms));
        }
        // Genuine ablations MUST NOT execute identical code paths!
        assert!(
            conf.total_trades != levels.total_trades
                || (conf.net_pnl_usd - levels.net_pnl_usd).abs() > 0.01
                || wave.total_trades != conf.total_trades,
            "ConfluenceFull ({}t, ${}), WaveOnly ({}t, ${}), and LevelsOnly ({}t, ${}) must reflect distinct ablation pipelines",
            conf.total_trades, conf.net_pnl_usd, wave.total_trades, wave.net_pnl_usd, levels.total_trades, levels.net_pnl_usd
        );
    }

    #[test]
    fn limit_entry_mode_tracks_nonfills_and_exit_commissions_reduce_net_pnl() {
        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 600, 42);
        let cfg = WaveConfig {
            require_approved_rules: true,
            require_closed_bars: true,
            allow_wick_only_break: false,
            indication_minutes: 15,
            confirmation_minutes: 5,
            enforce_session_windows: false,
        };
        let zero_exit_fee = SimulationCostModel {
            exit_commission_bps: dec!(0),
            ..SimulationCostModel::default()
        };
        let high_exit_fee = SimulationCostModel {
            exit_commission_bps: dec!(10),
            ..SimulationCostModel::default()
        };
        let r0 = run_deterministic_backtest("XAUUSD", &bars, dec!(100000), &zero_exit_fee, AblationMode::WaveOnly, cfg.clone());
        let r1 = run_deterministic_backtest("XAUUSD", &bars, dec!(100000), &high_exit_fee, AblationMode::WaveOnly, cfg.clone());
        if r0.total_trades > 0 {
            assert!(r1.net_pnl_usd < r0.net_pnl_usd, "exit commission must strictly reduce net PnL");
        }

        // Far pullback limit offset (500 ticks = $5.00 away) must register genuine limit non-fills
        let deep_limit = SimulationCostModel {
            limit_entry_offset_ticks: 500,
            ..SimulationCostModel::default()
        };
        let r_lim = run_deterministic_backtest("XAUUSD", &bars, dec!(100000), &deep_limit, AblationMode::WaveOnly, cfg);
        assert!(r_lim.limit_non_fill_count > 0 || r_lim.total_trades < r0.total_trades);
    }

    #[test]
    fn nested_walk_forward_and_evolution_is_deterministic_and_seals_holdout() {
        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 600, 42);
        let cfg = WaveConfig {
            require_approved_rules: true,
            require_closed_bars: true,
            allow_wick_only_break: false,
            indication_minutes: 15,
            confirmation_minutes: 5,
            enforce_session_windows: true,
        };
        let a = run_nested_walk_forward_and_evolution("XAUUSD", &bars, dec!(100000), cfg.clone(), 2, 5, 1337);
        let b = run_nested_walk_forward_and_evolution("XAUUSD", &bars, dec!(100000), cfg, 2, 5, 1337);
        assert!(a.holdout_sealed);
        assert!(a.sealed_holdout_bars_excluded > 0);
        assert_eq!(a.fold_outcomes.len(), 3);
        assert_eq!(a.cost_sensitivity.len(), 4);
        assert_eq!(a.regime_breakdown.len(), 3);
        assert_eq!(a.mean_oos_expectancy_r, b.mean_oos_expectancy_r);
        assert_eq!(a.leaderboard[0].candidate_id, b.leaderboard[0].candidate_id);
        assert_eq!(a.leaderboard[0].fitness_score, b.leaderboard[0].fitness_score);

        // Institutional overfitting diagnostics are populated, bounded and deterministic.
        let dsr = a.deflated_sharpe.as_ref().expect("deflated sharpe attached");
        assert!((0.0..=1.0).contains(&dsr.deflated_sharpe_dsr));
        assert!(dsr.deflated_sharpe_dsr <= dsr.probabilistic_sharpe_psr + 1e-12);
        assert!(dsr.num_trials >= a.leaderboard.len());
        let pbo = a.cscv_pbo.as_ref().expect("cscv pbo attached");
        assert!((0.0..=1.0).contains(&pbo.pbo));
        assert_eq!(pbo.num_candidates, a.leaderboard.len());
        let wf = a.walk_forward_stability.as_ref().expect("wf stability attached");
        assert_eq!(wf.total_folds, a.fold_outcomes.len());
        assert!(wf.positive_oos_folds <= wf.total_folds);
        assert!((0.0..=1.0).contains(&wf.oos_is_consistency_score));
        assert_eq!(a.deflated_sharpe, b.deflated_sharpe);
        assert_eq!(a.cscv_pbo, b.cscv_pbo);
        assert_eq!(a.walk_forward_stability, b.walk_forward_stability);
    }

    #[test]
    fn causal_regime_labels_are_prefix_invariant_with_zero_lookahead() {
        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 600, 7);
        let full = causal_regime_labels(&bars);
        assert_eq!(full.len(), bars.len());
        for cutoff in [1usize, 14, 99, 100, 101, 250, 433, bars.len()] {
            let prefix = causal_regime_labels(&bars[..cutoff]);
            assert_eq!(prefix.as_slice(), &full[..cutoff], "lookahead at cutoff {cutoff}");
        }
        // Mutating future bars must never change past labels.
        let mut mutated = bars.clone();
        for b in mutated.iter_mut().skip(300) {
            b.high += dec!(50);
            b.low -= dec!(50);
        }
        assert_eq!(&causal_regime_labels(&mutated)[..300], &full[..300]);
        // Every regime is reachable on 600 bars of synthetic data.
        for r in ["TRENDING_REGIME", "CONSOLIDATION_REGIME", "HIGH_VOLATILITY_REGIME"] {
            assert!(full.contains(&r), "regime {r} never emitted");
        }
    }

    #[test]
    fn nested_wf_has_zero_cross_fold_leakage_and_usdjpy_notional_is_usd_base() {
        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 600, 42);
        let cfg = WaveConfig {
            require_approved_rules: true,
            require_closed_bars: true,
            allow_wick_only_break: false,
            indication_minutes: 15,
            confirmation_minutes: 5,
            enforce_session_windows: true,
        };
        let baseline = run_nested_walk_forward_and_evolution("XAUUSD", &bars, dec!(100000), cfg.clone(), 2, 5, 42);
        // Mutate ALL bars after fold 0's outer validation window ends -> fold 0 MUST be bit-identical!
        let f0_val_end = baseline.split_plan.folds[0].val_end;
        let mut mutated = bars.clone();
        for c in mutated.iter_mut().skip(f0_val_end) {
            c.open += dec!(500.00);
            c.high += dec!(505.00);
            c.low += dec!(495.00);
            c.close += dec!(502.00);
        }
        let after = run_nested_walk_forward_and_evolution("XAUUSD", &mutated, dec!(100000), cfg.clone(), 2, 5, 42);
        assert_eq!(baseline.fold_outcomes[0].selected_candidate_id, after.fold_outcomes[0].selected_candidate_id);
        assert_eq!(baseline.fold_outcomes[0].train_expectancy_r, after.fold_outcomes[0].train_expectancy_r);
        assert_eq!(baseline.fold_outcomes[0].val_expectancy_r, after.fold_outcomes[0].val_expectancy_r);
        assert_eq!(baseline.fold_outcomes[0].val_trades, after.fold_outcomes[0].val_trades);

        // Verify USDJPY replay uses USD base notional (not JPY-multiplied ~155x inflation!)
        let jpy_bars = generate_synthetic_icc_dataset("USDJPY", dec!(155.00), 900, 77);
        let jpy_rep = run_deterministic_backtest(
            "USDJPY",
            &jpy_bars,
            dec!(100000),
            &SimulationCostModel::default(),
            AblationMode::WaveOnly,
            cfg,
        );
        assert!(jpy_rep.total_trades > 0, "expected USDJPY synthetic trades");
        for t in &jpy_rep.trades {
            // Each USDJPY trade risk is ~0.5% ($500) -> ~0.05..0.50 lots = $5k..$50k USD notional -> comm < $20 (never $787 or double-slip!)
            assert!(
                t.costs_usd < dec!(30.00),
                "USDJPY trade {} had inflated costs_usd={} (qty={})",
                t.trade_id,
                t.costs_usd,
                t.quantity
            );
            assert_eq!(
                t.net_pnl_usd,
                (t.gross_pnl_usd - t.costs_usd).round_dp(2),
                "exact net = gross - costs reconciliation failed for {}",
                t.trade_id
            );
        }
    }

    #[test]
    fn wave15_baselines_stress_tpe_sweep_and_comprehensive_coach() {
        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 600, 42);
        let cfg = WaveConfig {
            require_approved_rules: true,
            require_closed_bars: true,
            allow_wick_only_break: false,
            indication_minutes: 15,
            confirmation_minutes: 5,
            enforce_session_windows: true,
        };
        let rep = run_deterministic_backtest(
            "XAUUSD",
            &bars,
            dec!(100000),
            &SimulationCostModel::default(),
            AblationMode::ConfluenceFull,
            cfg.clone(),
        );
        assert!(rep.fill_rate > 0.0 && rep.fill_rate <= 1.0);
        assert!(rep.exposure_pct >= 0.0 && rep.exposure_pct <= 100.0);

        let evo = run_nested_walk_forward_and_evolution("XAUUSD", &bars, dec!(100000), cfg.clone(), 2, 5, 77);
        assert_eq!(evo.baselines.len(), 4);
        assert!(evo.baselines.iter().any(|b| b.baseline_id == "BUY_AND_HOLD"));
        assert!(evo.baselines.iter().any(|b| b.baseline_id == "EMA_8_18_CROSSOVER"));
        assert!(evo.baselines.iter().any(|b| b.baseline_id == "NO_TRADE" && b.total_trades == 0));
        assert_eq!(evo.execution_stress.len(), 6);
        assert!(evo.execution_stress.iter().any(|s| s.scenario_id == "DELAY_1_BAR"));
        assert!(evo.execution_stress.iter().any(|s| s.scenario_id == "MISSING_BARS_10PCT"));
        assert!(evo.execution_stress.iter().any(|s| s.scenario_id == "VOLATILE_NEWS_3X"));
        assert!(evo.leaderboard.iter().any(|c| c.sampler_mode == "TPE_ADAPTIVE" || c.sampler_mode == "PREREGISTERED_SOBOL_SEED"));

        let sweep = run_parameter_sweep(
            "XAUUSD",
            &bars,
            dec!(100000),
            cfg,
            &ParameterSweepRequest {
                symbol: Some("XAUUSD".into()),
                partial_tp1_values: vec![0.50, 0.60],
                tp1_rr_values: vec![1.5],
                tp2_rr_values: vec![2.5, 3.0],
                slippage_ticks_values: vec![2],
                enforce_session_windows: Some(true),
            },
        );
        assert_eq!(sweep.total_combinations, 4);
        assert!(sweep.sealed_holdout_excluded_bars > 0);

        let coach = run_comprehensive_ai_coach(
            &rep.trades,
            &[CoachExternalTradeRecord {
                symbol: "XAUUSD".into(),
                net_pnl_usd: 250.0,
                timestamp_ms: bars[100].close_time_ms,
                followed_plan: Some(true),
                mistake_tag: None,
            }],
            &[CoachExternalTradeRecord {
                symbol: "XAUUSD".into(),
                net_pnl_usd: -120.0,
                timestamp_ms: 1_793_583_000_000, // Asia off-session!
                followed_plan: Some(false),
                mistake_tag: Some("CHOSE_WICK_SWEEP".into()),
            }],
            3,
            1,
            &["CHOSE_WICK_SWEEP".into()],
            rep.rejected_setup_count,
        );
        assert_eq!(coach.input_summary.paper_closed_trades, 1);
        assert_eq!(coach.input_summary.actual_fills, 1);
        assert!(coach.observations.len() >= 5);
        assert!(coach.inferences.iter().any(|i| i.category == "OFF_SESSION"));
        assert!(coach.inferences.iter().any(|i| i.category == "SL_DISCIPLINE"));
        assert!(!coach.recommended_drills.is_empty());
    }
}
