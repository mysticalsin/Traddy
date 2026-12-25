//! Deterministic Event-Driven Replay Simulator, Parallel Backtesting, TradeZella-Style Analytics,
//! Ablation Matrix, and AI Trading Coach.
//!
//! Fidelity guarantees:
//! - Realistic bid/ask spread, commissions (bps), slippage ticks, and conservative stop-before-target
//!   resolution when both SL and TP lie inside the same bar (flags ambiguous fills explicitly).
//! - ICC Section 4.2 dynamic partial exit: 60% closed at TP1 (1.5R) + Stop moved to Break-Even + 40% Runner to TP2 (3.0R).
//! - Deterministic identical-input runs produce bit-identical trade ledgers & metrics.
//! - AI Trading Coach audits rule adherence & generates blind practice exercises with hidden future bars.

use rayon::prelude::*;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use traddy_domain::{
    classify_session, Candle, InstrumentRegistry, Quote, RiskLimitsConfig, SessionKind, Side,
    Timeframe, WaveConfig,
};
use traddy_market_data::{resample_causal, validate_bar_series};
use traddy_risk::{AccountState, FundedAccountRegistry, RiskDecision, RiskGate, TradeIntent};
use traddy_strategy::confluence::AblationMode;
use traddy_strategy::rules::RuleRegistry;
use traddy_strategy::wave::WaveStateMachine;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimulationCostModel {
    pub commission_bps: Decimal,
    pub slippage_ticks: i64,
    pub spread_multiplier: Decimal,
    pub conservative_stop_first: bool,
    pub partial_tp1_fraction: Decimal, // ICC Sec 4.2: 0.50 - 0.70 (default 0.60)
}

impl Default for SimulationCostModel {
    fn default() -> Self {
        Self {
            commission_bps: dec!(1.5),
            slippage_ticks: 2,
            spread_multiplier: dec!(1.0),
            conservative_stop_first: true,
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
    pub abstention_bar_rate: f64,
    pub trades: Vec<SimulatedTrade>,
    pub equity_curve: Vec<EquityPoint>,
    pub daily_calendar: Vec<DailyPnlCell>,
}

/// Executes a deterministic closed-bar replay simulation over M5 candles.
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
    let inst_reg = InstrumentRegistry::canonical();
    let inst = inst_reg
        .resolve(symbol)
        .unwrap_or_else(|_| inst_reg.resolve("XAUUSD").unwrap());
    let rule_reg = RuleRegistry::seeded_from_verified_manifest();
    let policies = FundedAccountRegistry::default_verified_templates();
    let limits = RiskLimitsConfig::icc_paper_sandbox();
    let mut fsm = WaveStateMachine::new(symbol, wave_cfg);

    let mut equity = starting_equity_usd;
    let mut peak_equity = starting_equity_usd;
    let mut max_dd_pct = 0.0f64;
    let mut underwater_bars = 0usize;
    let mut max_underwater_bars = 0usize;

    let mut trades = Vec::new();
    let mut equity_curve = Vec::new();
    let mut m15_idx = 0usize;
    let mut trade_seq = 0usize;

    // Active position tracker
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

    let mut open_pos: Option<OpenPos> = None;

    for (bar_i, bar) in m5_bars.iter().enumerate() {
        while m15_idx < m15_bars.len() && m15_bars[m15_idx].close_time_ms <= bar.close_time_ms {
            fsm.on_m15_bar(&m15_bars[m15_idx], &rule_reg);
            m15_idx += 1;
        }

        // Manage open position on current closed bar (conservative SL-before-TP if ambiguous)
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
                let exit_px = pos.current_sl;
                let ticks_pnl = match pos.side {
                    Side::Buy => (exit_px - pos.entry_price) / inst.tick_size,
                    Side::Sell => (pos.entry_price - exit_px) / inst.tick_size,
                };
                let gross = pos.realized_partial_usd + ticks_pnl * inst.tick_value_usd * pos.remaining_qty;
                let net = gross - pos.costs_usd;
                let risk_usd = (risk_dist / inst.tick_size) * inst.tick_value_usd * pos.initial_qty;
                let r_mult = if risk_usd > Decimal::ZERO {
                    (net / risk_usd).to_f64().unwrap_or(0.0)
                } else {
                    0.0
                };
                equity += net;
                trades.push(SimulatedTrade {
                    trade_id: pos.id,
                    symbol: symbol.into(),
                    side: pos.side,
                    entry_time_ms: pos.entry_time_ms,
                    exit_time_ms: bar.close_time_ms,
                    entry_price: pos.entry_price,
                    exit_price: exit_px,
                    stop_loss: pos.initial_sl,
                    tp1_price: pos.tp1,
                    tp2_price: pos.tp2,
                    quantity: pos.initial_qty,
                    gross_pnl_usd: gross.round_dp(2),
                    costs_usd: pos.costs_usd.round_dp(2),
                    net_pnl_usd: net.round_dp(2),
                    r_multiple: (r_mult * 100.0).round() / 100.0,
                    mae_r: (pos.mae_r * 100.0).round() / 100.0,
                    mfe_r: (pos.mfe_r * 100.0).round() / 100.0,
                    tp1_hit: pos.tp1_hit,
                    ambiguous_bar_conservative_stop: ambiguous,
                    exit_reason: if pos.tp1_hit { "BREAK_EVEN_RUNNER_STOP" } else { "STRUCTURAL_STOP_LOSS" }.into(),
                    session: pos.session,
                    source_rule_ids: pos.rules,
                    tags: vec!["ICC_WAVE".into(), format!("{:?}", ablation_mode)],
                    is_synthetic_simulation: bar.is_synthetic,
                });
            } else if tp2_hit_now {
                let exit_px = pos.tp2;
                let ticks_pnl = match pos.side {
                    Side::Buy => (exit_px - pos.entry_price) / inst.tick_size,
                    Side::Sell => (pos.entry_price - exit_px) / inst.tick_size,
                };
                let gross = pos.realized_partial_usd + ticks_pnl * inst.tick_value_usd * pos.remaining_qty;
                let net = gross - pos.costs_usd;
                let risk_usd = (risk_dist / inst.tick_size) * inst.tick_value_usd * pos.initial_qty;
                let r_mult = if risk_usd > Decimal::ZERO {
                    (net / risk_usd).to_f64().unwrap_or(0.0)
                } else {
                    0.0
                };
                equity += net;
                trades.push(SimulatedTrade {
                    trade_id: pos.id,
                    symbol: symbol.into(),
                    side: pos.side,
                    entry_time_ms: pos.entry_time_ms,
                    exit_time_ms: bar.close_time_ms,
                    entry_price: pos.entry_price,
                    exit_price: exit_px,
                    stop_loss: pos.initial_sl,
                    tp1_price: pos.tp1,
                    tp2_price: pos.tp2,
                    quantity: pos.initial_qty,
                    gross_pnl_usd: gross.round_dp(2),
                    costs_usd: pos.costs_usd.round_dp(2),
                    net_pnl_usd: net.round_dp(2),
                    r_multiple: (r_mult * 100.0).round() / 100.0,
                    mae_r: (pos.mae_r * 100.0).round() / 100.0,
                    mfe_r: (pos.mfe_r * 100.0).round() / 100.0,
                    tp1_hit: true,
                    ambiguous_bar_conservative_stop: false,
                    exit_reason: "TP2_RUNNER_TARGET".into(),
                    session: pos.session,
                    source_rule_ids: pos.rules,
                    tags: vec!["ICC_WAVE".into(), "RUNNER_HIT".into()],
                    is_synthetic_simulation: bar.is_synthetic,
                });
            } else {
                // Check ICC Sec 4.2 TP1 partial close + Break-Even shift
                if tp1_hit_now {
                    let close_qty = inst.round_quantity_down(pos.initial_qty * cost_model.partial_tp1_fraction);
                    if close_qty > Decimal::ZERO && close_qty < pos.remaining_qty {
                        let ticks_pnl = match pos.side {
                            Side::Buy => (pos.tp1 - pos.entry_price) / inst.tick_size,
                            Side::Sell => (pos.entry_price - pos.tp1) / inst.tick_size,
                        };
                        pos.realized_partial_usd += ticks_pnl * inst.tick_value_usd * close_qty;
                        pos.remaining_qty -= close_qty;
                        pos.tp1_hit = true;
                        pos.current_sl = pos.entry_price; // Neutralize risk at Break-Even!
                    }
                }
                open_pos = Some(pos);
            }
        }

        // Evaluate Wave FSM on closed 5m bar
        let proposal = fsm.on_m5_bar(bar, &rule_reg);
        if open_pos.is_none() && !matches!(ablation_mode, AblationMode::NewsOnly) {
            if let Some(prop) = proposal {
                let half_spread = (Decimal::from(bar.spread_ticks) * inst.tick_size * cost_model.spread_multiplier) / dec!(2);
                let quote = Quote {
                    symbol: symbol.into(),
                    bid: bar.close - half_spread,
                    ask: bar.close + half_spread,
                    event_time_ms: bar.close_time_ms,
                    ingestion_time_ms: bar.close_time_ms + 5,
                    source: bar.source.clone(),
                    is_synthetic: bar.is_synthetic,
                };
                let acc = AccountState {
                    account_id: "LOCAL-PAPER-01".into(),
                    equity_usd: equity,
                    peak_equity_usd: peak_equity,
                    daily_realized_pnl_usd: Decimal::ZERO,
                    open_exposure_usd: Decimal::ZERO,
                    has_unknown_order: false,
                };
                let intent = TradeIntent {
                    account_id: "LOCAL-PAPER-01".into(),
                    symbol: symbol.into(),
                    side: prop.side,
                    entry_price: prop.entry_price,
                    stop_loss: prop.structural_stop_loss,
                    take_profit: prop.tp2_runner_target,
                    requested_risk_pct: dec!(0.5),
                    is_remote_trigger: false,
                    is_cross_firm_copy: false,
                    is_live_order_attempt: false,
                };
                if let RiskDecision::Approved(sizing) = RiskGate::evaluate(
                    &intent,
                    inst,
                    &quote,
                    bar.close_time_ms + 10,
                    &acc,
                    &limits,
                    policies.get("LOCAL-PAPER-01"),
                    false,
                ) {
                    let slip_px = Decimal::from(cost_model.slippage_ticks) * inst.tick_size;
                    let fill_entry = match prop.side {
                        Side::Buy => quote.ask + slip_px,
                        Side::Sell => quote.bid - slip_px,
                    };
                    let notional = fill_entry * sizing.quantity * inst.contract_multiplier;
                    let comm = (notional * cost_model.commission_bps) / dec!(10000);
                    trade_seq += 1;
                    open_pos = Some(OpenPos {
                        id: format!("SIM-{symbol}-{trade_seq}"),
                        side: prop.side,
                        entry_time_ms: bar.close_time_ms,
                        entry_price: fill_entry,
                        initial_sl: prop.structural_stop_loss,
                        current_sl: prop.structural_stop_loss,
                        tp1: prop.tp1_price,
                        tp2: prop.tp2_runner_target,
                        initial_qty: sizing.quantity,
                        remaining_qty: sizing.quantity,
                        realized_partial_usd: Decimal::ZERO,
                        costs_usd: comm + sizing.estimated_slippage_cost_usd,
                        mae_r: 0.0,
                        mfe_r: 0.0,
                        tp1_hit: false,
                        session: classify_session(bar.close_time_ms),
                        rules: prop.source_rule_ids,
                    });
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

fn traddy_date_utc(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    // Simple deterministic YYYY-MM-DD formatter via civil_from_days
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
        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 288, 42);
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

        // Parallel ablation matrix runs cleanly and NewsOnly abstains (0 trades)
        let matrix = run_parallel_ablation_matrix(
            "XAUUSD",
            &bars,
            dec!(100000),
            &SimulationCostModel::default(),
            cfg,
        );
        assert_eq!(matrix.len(), 4);
        let news_only = matrix.iter().find(|r| r.ablation_mode == AblationMode::NewsOnly).unwrap();
        assert_eq!(news_only.total_trades, 0);
    }
}
