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
    build_chronological_splits, compute_exact_two_sided_p_value, CostSensitivityCell,
    EvolutionCandidateResult, NestedEvolutionReport, RegimeStratificationRow, ResearchSplitPlan,
    WalkForwardFoldOutcome,
};
use traddy_strategy::rules::RuleRegistry;
use traddy_strategy::wave::WaveStateMachine;

fn default_true() -> bool {
    true
}
fn default_exit_comm() -> Decimal {
    dec!(1.5)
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

    let mut open_pos: Option<OpenPos> = None;
    let mut pending_limit: Option<PendingLimitEntry> = None;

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

        // 2. Manage open position on current closed bar (conservative SL-before-TP, gap-through slip & exit commission)
        let slip_px = Decimal::from(cost_model.slippage_ticks.max(0)) * inst.tick_size;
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

        if open_pos.is_none() && pending_limit.is_none() {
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
                        if cost_model.limit_entry_offset_ticks > 0 {
                            let offset = Decimal::from(cost_model.limit_entry_offset_ticks) * inst.tick_size;
                            let lim_px = match side {
                                Side::Buy => bar.close - offset,
                                Side::Sell => bar.close + offset,
                            };
                            pending_limit = Some(PendingLimitEntry {
                                side,
                                limit_price: lim_px,
                                stop_loss: sl,
                                tp1,
                                tp2,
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
                            let entry_comm = (notional * cost_model.commission_bps) / dec!(10000);
                            trade_seq += 1;
                            open_pos = Some(OpenPos {
                                id: format!("SIM-{symbol}-{trade_seq}"),
                                side,
                                entry_time_ms: bar.close_time_ms,
                                entry_price: fill_entry,
                                initial_sl: sl,
                                current_sl: sl,
                                tp1,
                                tp2,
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
        starting_equity_usd: starting_equity_usd.to_f64().unwrap_or(100000.0),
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
        enforce_sessions: bool,
        slippage_ticks: i64,
    }

    // Seed initial preregistered population including ICC canonical baseline
    let mut population = vec![
        Genome {
            id: "GEN0-ICC-CANONICAL".into(),
            generation: 0,
            partial_tp1: 0.60,
            enforce_sessions: true,
            slippage_ticks: 2,
        },
        Genome {
            id: "GEN0-PARTIAL-50".into(),
            generation: 0,
            partial_tp1: 0.50,
            enforce_sessions: true,
            slippage_ticks: 2,
        },
        Genome {
            id: "GEN0-PARTIAL-70".into(),
            generation: 0,
            partial_tp1: 0.70,
            enforce_sessions: true,
            slippage_ticks: 2,
        },
    ];
    while population.len() < pop {
        let idx = population.len();
        population.push(Genome {
            id: format!("GEN0-CAND-{idx}"),
            generation: 0,
            partial_tp1: (rng.gen_range(0.45f64..0.75f64) * 100.0).round() / 100.0,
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
                let elites: Vec<Genome> = ranked.iter().take(2).map(|(g, _)| g.clone()).collect();
                let mut next_pop = elites.clone();
                while next_pop.len() < pop {
                    let parent = &elites[next_pop.len() % elites.len()];
                    let delta: f64 = fold_rng.gen_range(-0.08..0.08);
                    let mutated_tp1 =
                        ((parent.partial_tp1 + delta).clamp(0.45, 0.75) * 100.0).round() / 100.0;
                    next_pop.push(Genome {
                        id: format!("GEN{}-MUT-{}", gen + 1, next_pop.len()),
                        generation: gen + 1,
                        partial_tp1: mutated_tp1,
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
    let full_best_rep = eval_genome_on_slice(&best_genome, research_bars);
    let mut atr_vals = vec![0.0f64; research_bars.len()];
    let mut eff_vals = vec![0.0f64; research_bars.len()];
    for i in 0..research_bars.len() {
        let win_start = i.saturating_sub(13);
        let mut tr_sum = 0.0f64;
        let mut path_sum = 0.0f64;
        for k in win_start..=i {
            let hi = research_bars[k].high.to_f64().unwrap_or(0.0);
            let lo = research_bars[k].low.to_f64().unwrap_or(0.0);
            let prev_c = if k > 0 {
                research_bars[k - 1].close.to_f64().unwrap_or(lo)
            } else {
                research_bars[k].open.to_f64().unwrap_or(lo)
            };
            let tr = (hi - lo).max((hi - prev_c).abs()).max((lo - prev_c).abs());
            tr_sum += tr;
            if k > win_start {
                let c_cur = research_bars[k].close.to_f64().unwrap_or(0.0);
                let c_prev = research_bars[k - 1].close.to_f64().unwrap_or(0.0);
                path_sum += (c_cur - c_prev).abs();
            }
        }
        let cnt = (i - win_start + 1) as f64;
        atr_vals[i] = tr_sum / cnt;
        let net_move = (research_bars[i].close.to_f64().unwrap_or(0.0)
            - research_bars[win_start].close.to_f64().unwrap_or(0.0))
        .abs();
        eff_vals[i] = if path_sum > 1e-9 {
            (net_move / path_sum).clamp(0.0, 1.0)
        } else {
            0.0
        };
    }
    let mut sorted_atr = atr_vals.clone();
    sorted_atr.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let atr_p75 = if sorted_atr.is_empty() {
        0.0
    } else {
        sorted_atr[((sorted_atr.len() - 1) * 75) / 100]
    };

    let mut bar_regime: Vec<&'static str> = Vec::with_capacity(research_bars.len());
    let mut regime_bar_counts: [usize; 3] = [0; 3]; // [TRENDING, CONSOLIDATION, HIGH_VOL]
    for i in 0..research_bars.len() {
        let lbl = if atr_vals[i] > atr_p75 && atr_p75 > 0.0 {
            regime_bar_counts[2] += 1;
            "HIGH_VOLATILITY_REGIME"
        } else if eff_vals[i] >= 0.32 {
            regime_bar_counts[0] += 1;
            "TRENDING_REGIME"
        } else {
            regime_bar_counts[1] += 1;
            "CONSOLIDATION_REGIME"
        };
        bar_regime.push(lbl);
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
            .filter(|t| {
                research_bars
                    .iter()
                    .position(|b| b.close_time_ms == t.entry_time_ms)
                    .and_then(|idx| bar_regime.get(idx).copied())
                    == Some(rname)
            })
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
    all_evaluated.truncate(10);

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
}
