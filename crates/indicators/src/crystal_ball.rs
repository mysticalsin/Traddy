//! Native strictly-causal Rust `Sin Market Structure Crystal Ball [V2.0 DYNAMIC]`,
//! `Sin NY Trading Plan [Gold Standard]` (`08:00–08:15 ET` Open Box, `1H EMA50` + `17:00 ET Daily VWAP`,
//! 1-trade/session chop lock, `1:3.0 R:R`), and `Sin ICC Sniper Concepts` (`Sniper / Balanced / Aggressive`).

use crate::{
    candle_ohlcv, filter_causal_closed, sanitize_f64, CausalSwingDetector, IncrementalAtr,
    IncrementalEma, IncrementalSma, IncrementalVwap, IncrementalWilderAdx, IncrementalWilderRsi,
    SwingKind,
};
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use traddy_domain::{
    classify_sin_sessions_et, instrument_pip_size, Candle, Side, SniperKillZone, Timeframe,
};

const VISIBLE_ZIGZAG_SWINGS: usize = 20;
const SIMILARITY_LOOKBACK_BARS: usize = 500;
const SIMILARITY_THRESHOLD: f64 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum SwingLabel {
    Hh,
    Hl,
    Ll,
    Lh,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrystalBallReport {
    pub trail: Vec<SwingLabel>,
    pub market_phase: String,
    pub hl_prob_pct: f64,
    pub hh_prob_pct: f64,
    pub ll_prob_pct: f64,
    pub lh_prob_pct: f64,
    pub matched_windows: usize,
    pub top_similarity_score: f64,
    pub ha_streak: i32,
    pub target_zone: Option<(f64, f64)>,
}

impl Default for CrystalBallReport {
    fn default() -> Self {
        Self {
            trail: Vec::new(),
            market_phase: "WARMING_UP".to_string(),
            hl_prob_pct: 0.0,
            hh_prob_pct: 0.0,
            ll_prob_pct: 0.0,
            lh_prob_pct: 0.0,
            matched_windows: 0,
            top_similarity_score: 0.0,
            ha_streak: 0,
            target_zone: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SinNyBoxStatus {
    BuildingBox,
    Armed,
    TriggeredLong,
    TriggeredShort,
    BlockedTrendVwapLong,
    BlockedTrendVwapShort,
    SessionClosed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SinNyBoxPlan {
    pub trading_day_key: i32,
    pub box_high: Option<f64>,
    pub box_low: Option<f64>,
    pub box_mid: Option<f64>,
    pub ema50_1h: Option<f64>,
    pub daily_vwap: Option<f64>,
    pub status: SinNyBoxStatus,
    pub entry: Option<f64>,
    pub stop_loss: Option<f64>,
    pub take_profit_3r: Option<f64>,
}

impl Default for SinNyBoxPlan {
    fn default() -> Self {
        Self {
            trading_day_key: 0,
            box_high: None,
            box_low: None,
            box_mid: None,
            ema50_1h: None,
            daily_vwap: None,
            status: SinNyBoxStatus::SessionClosed,
            entry: None,
            stop_loss: None,
            take_profit_3r: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SinIccSniperMode {
    Sniper,
    #[default]
    Balanced,
    Aggressive,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SniperSignalPlan {
    pub bar_idx: usize,
    pub close_time_ms: i64,
    pub direction: Side,
    pub mode: SinIccSniperMode,
    pub killzone: Option<SniperKillZone>,
    pub entry: f64,
    pub stop_loss: f64,
    pub take_profit_2r: f64,
    pub auto_ote_zone: Option<(f64, f64)>,
    pub rejection_ob_zone: (f64, f64),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SinIccSniperReport {
    pub mode: SinIccSniperMode,
    pub active_killzone: Option<SniperKillZone>,
    pub mtf_ema200_bull: [bool; 4],
    pub zlma15: Option<f64>,
    pub ppo_slope: f64,
    pub rvol20: f64,
    pub adx14: Option<f64>,
    pub latest_signal: Option<SniperSignalPlan>,
}

impl Default for SinIccSniperReport {
    fn default() -> Self {
        Self {
            mode: SinIccSniperMode::Balanced,
            active_killzone: None,
            mtf_ema200_bull: [false; 4],
            zlma15: None,
            ppo_slope: 0.0,
            rvol20: 0.0,
            adx14: None,
            latest_signal: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrystalBallSinReport {
    pub symbol: String,
    pub timeframe: Timeframe,
    pub latest_close_time_ms: Option<i64>,
    pub crystal_ball: CrystalBallReport,
    pub ny_box_plan: SinNyBoxPlan,
    pub icc_sniper: SinIccSniperReport,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CrystalBallEngine;

#[derive(Debug, Clone, Copy, Default)]
pub struct SinSessionStrategies;

impl CrystalBallEngine {
    pub fn evaluate(
        ltf_bars: &[Candle],
        m15_bars: &[Candle],
        h1_bars: &[Candle],
        h4_bars: &[Candle],
        mode: SinIccSniperMode,
    ) -> CrystalBallSinReport {
        evaluate_crystal_ball_and_sin_plans(ltf_bars, m15_bars, h1_bars, h4_bars, mode)
    }

    pub fn evaluate_as_of(
        ltf_bars: &[Candle],
        m15_bars: &[Candle],
        h1_bars: &[Candle],
        h4_bars: &[Candle],
        as_of_ms: i64,
        mode: SinIccSniperMode,
    ) -> CrystalBallSinReport {
        evaluate_crystal_ball_and_sin_plans_as_of(
            ltf_bars, m15_bars, h1_bars, h4_bars, as_of_ms, mode,
        )
    }
}

#[derive(Debug, Clone, Copy)]
struct ZigZagNode {
    price: f64,
    bar_idx: usize,
    is_high: bool,
    label: SwingLabel,
    velocity: f64,
    retracement_pct: f64,
    broke_structure: bool,
}

#[derive(Debug, Clone, Copy)]
struct TrackedFvg {
    bot: f64,
    top: f64,
    fill_pct: f64,
}

fn precompute_ema_series(bars: &[&Candle], period: usize) -> Vec<(i64, f64, i8)> {
    let mut ema = IncrementalEma::new(period);
    let mut out = Vec::with_capacity(bars.len());
    for b in bars {
        let (_, _, _, c, _) = candle_ohlcv(b);
        let _ = ema.update(c);
        if let Some(ev) = ema.latest_any_warmup() {
            let dir = if c > ev + 1e-12 {
                1
            } else if c < ev - 1e-12 {
                -1
            } else {
                0
            };
            out.push((b.close_time_ms, ev, dir));
        }
    }
    out
}

fn is_series_above_ema200(bars: &[&Candle]) -> bool {
    let Some(last) = bars.last() else {
        return false;
    };
    let mut ema = IncrementalEma::new(200);
    for b in bars {
        let (_, _, _, c, _) = candle_ohlcv(b);
        let _ = ema.update(c);
    }
    let (_, _, _, last_c, _) = candle_ohlcv(last);
    ema.latest_any_warmup()
        .is_some_and(|e| last_c > e + 1e-12)
}

pub fn evaluate_crystal_ball_and_sin_plans(
    ltf_bars: &[Candle],
    m15_bars: &[Candle],
    h1_bars: &[Candle],
    h4_bars: &[Candle],
    mode: SinIccSniperMode,
) -> CrystalBallSinReport {
    evaluate_crystal_ball_and_sin_plans_as_of(
        ltf_bars,
        m15_bars,
        h1_bars,
        h4_bars,
        i64::MAX,
        mode,
    )
}

pub fn evaluate_crystal_ball_and_sin_plans_as_of(
    ltf_bars: &[Candle],
    m15_bars: &[Candle],
    h1_bars: &[Candle],
    h4_bars: &[Candle],
    as_of_ms: i64,
    mode: SinIccSniperMode,
) -> CrystalBallSinReport {
    let causal_ltf = filter_causal_closed(ltf_bars, as_of_ms);
    let symbol = causal_ltf
        .first()
        .map(|b| b.symbol.clone())
        .or_else(|| ltf_bars.first().map(|b| b.symbol.clone()))
        .unwrap_or_default();
    let timeframe = causal_ltf
        .first()
        .map(|b| b.timeframe)
        .or_else(|| ltf_bars.first().map(|b| b.timeframe))
        .unwrap_or(Timeframe::M5);

    if causal_ltf.is_empty() {
        return CrystalBallSinReport {
            symbol,
            timeframe,
            latest_close_time_ms: None,
            crystal_ball: CrystalBallReport::default(),
            ny_box_plan: SinNyBoxPlan::default(),
            icc_sniper: SinIccSniperReport {
                mode,
                ..SinIccSniperReport::default()
            },
        };
    }

    let latest_close_ms = causal_ltf
        .last()
        .map_or(as_of_ms, |b| b.close_time_ms.min(as_of_ms));
    let causal_m15 = filter_causal_closed(m15_bars, latest_close_ms);
    let causal_h1 = filter_causal_closed(h1_bars, latest_close_ms);
    let causal_h4 = filter_causal_closed(h4_bars, latest_close_ms);

    let pip_size = instrument_pip_size(&symbol)
        .to_f64()
        .unwrap_or(0.01)
        .max(1e-6);

    let h1_ema50_series = precompute_ema_series(&causal_h1, 50);
    let h1_ema200_series = precompute_ema_series(&causal_h1, 200);

    let n = causal_ltf.len();

    // Crystal Ball state
    let mut zz_det = CausalSwingDetector::new(5, 5);
    let mut zz_nodes: Vec<ZigZagNode> = Vec::new();
    let mut prev_ha: Option<(f64, f64)> = None;
    let mut ha_streak: i32 = 0;
    let mut latest_bull_fvg: Option<TrackedFvg> = None;
    let mut latest_bear_fvg: Option<TrackedFvg> = None;

    // Sin NY Trading Plan [Gold Standard] state
    let first_snap = classify_sin_sessions_et(causal_ltf[0].open_time_ms);
    let mut ny_day_key = first_snap.ny_trading_day_key;
    let mut daily_vwap_calc = IncrementalVwap::default();
    let mut box_high: Option<f64> = None;
    let mut box_low: Option<f64> = None;
    let mut box_mid: Option<f64> = None;
    let mut ny_status = SinNyBoxStatus::SessionClosed;
    let mut session_trade_taken = false;
    let mut ny_entry: Option<f64> = None;
    let mut ny_sl: Option<f64> = None;
    let mut ny_tp: Option<f64> = None;
    let mut latest_ema50_1h: Option<f64> = None;
    let mut latest_daily_vwap: Option<f64> = None;

    // Sin ICC Sniper Concepts state
    let mut ema50_calc = IncrementalEma::new(50);
    let mut ema100_calc = IncrementalEma::new(100);
    let mut ema200_calc = IncrementalEma::new(200);
    let mut zlma_in = IncrementalEma::new(15);
    let mut zlma_out = IncrementalEma::new(15);
    let mut ema60_calc = IncrementalEma::new(60);
    let mut ema130_calc = IncrementalEma::new(130);
    let mut prev_ppo: Option<f64> = None;
    let mut latest_ppo_slope: f64 = 0.0;

    let mut rsi14_calc = IncrementalWilderRsi::new(14);
    let mut stoch_rsi_win: VecDeque<f64> = VecDeque::with_capacity(15);
    let mut stoch_k_sma = IncrementalSma::new(3);
    let mut will_hl_win: VecDeque<(f64, f64)> = VecDeque::with_capacity(15);
    let mut prior5_hl: VecDeque<(f64, f64)> = VecDeque::with_capacity(6);
    let mut vol_sma20 = IncrementalSma::new(20);
    let mut latest_rvol20: f64 = 0.0;
    let mut adx14_calc = IncrementalWilderAdx::new(14);
    let mut latest_adx14: Option<f64> = None;
    let mut atr14_calc = IncrementalAtr::new(14);

    let mut sniper_swing_h: Option<f64> = None;
    let mut sniper_swing_l: Option<f64> = None;
    let mut prev_raw_long = false;
    let mut prev_raw_short = false;
    let mut latest_sniper_signal: Option<SniperSignalPlan> = None;

    let mut ohlc_hist: Vec<(f64, f64, f64, f64)> = Vec::with_capacity(n);

    for (i, bar) in causal_ltf.iter().enumerate() {
        let (open, high, low, close, vol) = candle_ohlcv(bar);
        ohlc_hist.push((open, high, low, close));
        let snap = classify_sin_sessions_et(bar.open_time_ms);

        // --- A. Causal Heikin-Ashi streak ---
        let ha_close = 0.25 * (open + high + low + close);
        let ha_open = match prev_ha {
            None => 0.5 * (open + close),
            Some((po, pc)) => 0.5 * (po + pc),
        };
        prev_ha = Some((ha_open, ha_close));
        if (ha_close - ha_open).abs() <= 1e-12 {
            ha_streak = 0;
        } else if ha_close > ha_open {
            ha_streak = if ha_streak >= 0 { ha_streak + 1 } else { 1 };
        } else {
            ha_streak = if ha_streak <= 0 { ha_streak - 1 } else { -1 };
        }

        // --- B. Tracked FVG proximity & fill-% for Crystal Ball ---
        if let Some(ref mut bf) = latest_bull_fvg {
            if bf.top > bf.bot && low <= bf.top {
                let d = (((bf.top - low) / (bf.top - bf.bot)) * 100.0).clamp(0.0, 100.0);
                bf.fill_pct = bf.fill_pct.max(sanitize_f64(d));
            }
        }
        if let Some(ref mut sf) = latest_bear_fvg {
            if sf.top > sf.bot && high >= sf.bot {
                let d = (((high - sf.bot) / (sf.top - sf.bot)) * 100.0).clamp(0.0, 100.0);
                sf.fill_pct = sf.fill_pct.max(sanitize_f64(d));
            }
        }
        if i >= 2 {
            let (_, h2, l2, _) = ohlc_hist[i - 2];
            if low > h2 {
                latest_bull_fvg = Some(TrackedFvg {
                    bot: h2,
                    top: low,
                    fill_pct: 0.0,
                });
            }
            if high < l2 {
                latest_bear_fvg = Some(TrackedFvg {
                    bot: high,
                    top: l2,
                    fill_pct: 0.0,
                });
            }
        }

        // --- C. Alternating 5/5 ZigZag with velocity, retracement-%, and BOS flag ---
        for sw in zz_det.push_closed(bar) {
            let p_bar = sw.pivot_index;
            let p_px = sanitize_f64(sw.price.to_f64().unwrap_or(0.0));
            match sw.kind {
                SwingKind::High => {
                    sniper_swing_h = Some(p_px);
                    let cnt = zz_nodes.len();
                    if cnt == 0 {
                        zz_nodes.push(ZigZagNode {
                            price: p_px,
                            bar_idx: p_bar,
                            is_high: true,
                            label: SwingLabel::Hh,
                            velocity: 1.0,
                            retracement_pct: 100.0,
                            broke_structure: false,
                        });
                    } else if zz_nodes[cnt - 1].is_high && p_px > zz_nodes[cnt - 1].price {
                        let prev_high_px = if cnt >= 3 {
                            zz_nodes[cnt - 3].price
                        } else {
                            p_px
                        };
                        let prev_low_px = if cnt >= 2 {
                            zz_nodes[cnt - 2].price
                        } else {
                            p_px
                        };
                        let prev_low_bar = if cnt >= 2 {
                            zz_nodes[cnt - 2].bar_idx
                        } else {
                            p_bar.saturating_sub(1)
                        };
                        let cur_leg = (p_px - prev_low_px).abs();
                        let prior_leg = if cnt >= 3 {
                            (prev_high_px - prev_low_px).abs()
                        } else {
                            cur_leg
                        };
                        let label = if p_px >= prev_high_px {
                            SwingLabel::Hh
                        } else {
                            SwingLabel::Lh
                        };
                        let bar_span = p_bar.saturating_sub(prev_low_bar).max(1) as f64;
                        zz_nodes[cnt - 1] = ZigZagNode {
                            price: p_px,
                            bar_idx: p_bar,
                            is_high: true,
                            label,
                            velocity: sanitize_f64((cur_leg / pip_size) / bar_span),
                            retracement_pct: sanitize_f64(
                                (cur_leg / prior_leg.max(pip_size)) * 100.0,
                            ),
                            broke_structure: cnt >= 3 && p_px > prev_high_px,
                        };
                    } else if !zz_nodes[cnt - 1].is_high {
                        let prev_low_px = zz_nodes[cnt - 1].price;
                        let prev_low_bar = zz_nodes[cnt - 1].bar_idx;
                        let prev_high_px = if cnt >= 2 {
                            zz_nodes[cnt - 2].price
                        } else {
                            p_px
                        };
                        let cur_leg = (p_px - prev_low_px).abs();
                        let prior_leg = if cnt >= 2 {
                            (prev_high_px - prev_low_px).abs()
                        } else {
                            cur_leg
                        };
                        let label = if cnt >= 2 && p_px < prev_high_px {
                            SwingLabel::Lh
                        } else {
                            SwingLabel::Hh
                        };
                        let bar_span = p_bar.saturating_sub(prev_low_bar).max(1) as f64;
                        zz_nodes.push(ZigZagNode {
                            price: p_px,
                            bar_idx: p_bar,
                            is_high: true,
                            label,
                            velocity: sanitize_f64((cur_leg / pip_size) / bar_span),
                            retracement_pct: sanitize_f64(
                                (cur_leg / prior_leg.max(pip_size)) * 100.0,
                            ),
                            broke_structure: cnt >= 2 && p_px > prev_high_px,
                        });
                    }
                }
                SwingKind::Low => {
                    sniper_swing_l = Some(p_px);
                    let cnt = zz_nodes.len();
                    if cnt == 0 {
                        zz_nodes.push(ZigZagNode {
                            price: p_px,
                            bar_idx: p_bar,
                            is_high: false,
                            label: SwingLabel::Ll,
                            velocity: 1.0,
                            retracement_pct: 100.0,
                            broke_structure: false,
                        });
                    } else if !zz_nodes[cnt - 1].is_high && p_px < zz_nodes[cnt - 1].price {
                        let prev_low_px = if cnt >= 3 {
                            zz_nodes[cnt - 3].price
                        } else {
                            p_px
                        };
                        let prev_high_px = if cnt >= 2 {
                            zz_nodes[cnt - 2].price
                        } else {
                            p_px
                        };
                        let prev_high_bar = if cnt >= 2 {
                            zz_nodes[cnt - 2].bar_idx
                        } else {
                            p_bar.saturating_sub(1)
                        };
                        let cur_leg = (prev_high_px - p_px).abs();
                        let prior_leg = if cnt >= 3 {
                            (prev_high_px - prev_low_px).abs()
                        } else {
                            cur_leg
                        };
                        let label = if p_px >= prev_low_px {
                            SwingLabel::Hl
                        } else {
                            SwingLabel::Ll
                        };
                        let bar_span = p_bar.saturating_sub(prev_high_bar).max(1) as f64;
                        zz_nodes[cnt - 1] = ZigZagNode {
                            price: p_px,
                            bar_idx: p_bar,
                            is_high: false,
                            label,
                            velocity: sanitize_f64((cur_leg / pip_size) / bar_span),
                            retracement_pct: sanitize_f64(
                                (cur_leg / prior_leg.max(pip_size)) * 100.0,
                            ),
                            broke_structure: cnt >= 3 && p_px < prev_low_px,
                        };
                    } else if zz_nodes[cnt - 1].is_high {
                        let prev_high_px = zz_nodes[cnt - 1].price;
                        let prev_high_bar = zz_nodes[cnt - 1].bar_idx;
                        let prev_low_px = if cnt >= 2 {
                            zz_nodes[cnt - 2].price
                        } else {
                            p_px
                        };
                        let cur_leg = (prev_high_px - p_px).abs();
                        let prior_leg = if cnt >= 2 {
                            (prev_high_px - prev_low_px).abs()
                        } else {
                            cur_leg
                        };
                        let label = if cnt >= 2 && p_px >= prev_low_px {
                            SwingLabel::Hl
                        } else {
                            SwingLabel::Ll
                        };
                        let bar_span = p_bar.saturating_sub(prev_high_bar).max(1) as f64;
                        zz_nodes.push(ZigZagNode {
                            price: p_px,
                            bar_idx: p_bar,
                            is_high: false,
                            label,
                            velocity: sanitize_f64((cur_leg / pip_size) / bar_span),
                            retracement_pct: sanitize_f64(
                                (cur_leg / prior_leg.max(pip_size)) * 100.0,
                            ),
                            broke_structure: cnt >= 2 && p_px < prev_low_px,
                        });
                    }
                }
            }
        }
        while zz_nodes.len() > 30
            && zz_nodes[0].bar_idx < i.saturating_sub(SIMILARITY_LOOKBACK_BARS)
        {
            zz_nodes.remove(0);
        }

        // --- D. Sin NY Trading Plan [Gold Standard] (08:00-08:15 ET Open Box, 1H EMA50 + 17:00 ET Daily VWAP, 1-trade chop lock, 1:3R) ---
        if snap.ny_trading_day_key != ny_day_key {
            ny_day_key = snap.ny_trading_day_key;
            daily_vwap_calc.reset();
            box_high = None;
            box_low = None;
            box_mid = None;
            ny_status = SinNyBoxStatus::SessionClosed;
            session_trade_taken = false;
            ny_entry = None;
            ny_sl = None;
            ny_tp = None;
        }

        latest_daily_vwap = daily_vwap_calc.update(bar).map(sanitize_f64);
        let h1_pos = h1_ema50_series.partition_point(|s| s.0 <= bar.close_time_ms);
        latest_ema50_1h = if h1_pos > 0 {
            Some(h1_ema50_series[h1_pos - 1].1)
        } else {
            None
        };

        if snap.is_ny_open_box_window {
            let bh = box_high.map_or(high, |h| h.max(high));
            let bl = box_low.map_or(low, |l| l.min(low));
            box_high = Some(bh);
            box_low = Some(bl);
            box_mid = Some(sanitize_f64(0.5 * (bh + bl)));
            ny_status = SinNyBoxStatus::BuildingBox;
            session_trade_taken = false;
            ny_entry = None;
            ny_sl = None;
            ny_tp = None;
        } else if snap.is_ny_box_active_session {
            if let (Some(bh), Some(bl)) = (box_high, box_low) {
                if bh > bl {
                    if ny_status == SinNyBoxStatus::BuildingBox {
                        ny_status = SinNyBoxStatus::Armed;
                    }
                    if !session_trade_taken {
                        let prev_c = if i > 0 { ohlc_hist[i - 1].3 } else { close };
                        let bull_break = close > bh && prev_c <= bh;
                        let bear_break = close < bl && prev_c >= bl;
                        let bull_trend_ok = latest_ema50_1h.is_none_or(|e| close > e)
                            && latest_daily_vwap.is_some_and(|v| close > v);
                        let bear_trend_ok = latest_ema50_1h.is_none_or(|e| close < e)
                            && latest_daily_vwap.is_some_and(|v| close < v);

                        if bull_break {
                            if bull_trend_ok {
                                session_trade_taken = true;
                                ny_status = SinNyBoxStatus::TriggeredLong;
                                ny_entry = Some(close);
                                ny_sl = Some(bl);
                                ny_tp = Some(sanitize_f64(close + 3.0 * (close - bl)));
                            } else {
                                ny_status = SinNyBoxStatus::BlockedTrendVwapLong;
                            }
                        } else if bear_break {
                            if bear_trend_ok {
                                session_trade_taken = true;
                                ny_status = SinNyBoxStatus::TriggeredShort;
                                ny_entry = Some(close);
                                ny_sl = Some(bh);
                                ny_tp = Some(sanitize_f64(close - 3.0 * (bh - close)));
                            } else {
                                ny_status = SinNyBoxStatus::BlockedTrendVwapShort;
                            }
                        }
                    }
                }
            }
        } else if !session_trade_taken && box_high.is_none() {
            ny_status = SinNyBoxStatus::SessionClosed;
        }

        // --- E. Sin ICC Sniper Concepts (ZLMA15, EMA 50/100/200, StochRSI, Will%R, PPO(60,130), RVOL(20), ADX(14), 1:2R) ---
        let _ = ema50_calc.update(close);
        let _ = ema100_calc.update(close);
        let _ = ema200_calc.update(close);
        let e50 = ema50_calc.latest_any_warmup().unwrap_or(close);
        let e100 = ema100_calc.latest_any_warmup().unwrap_or(close);
        let e200 = ema200_calc.latest_any_warmup().unwrap_or(close);

        let _ = zlma_in.update(close);
        let inner15 = zlma_in.latest_any_warmup().unwrap_or(close);
        let _ = zlma_out.update(sanitize_f64(2.0 * close - inner15));
        let zlma15 = zlma_out.latest_any_warmup().unwrap_or(close);

        let _ = ema60_calc.update(close);
        let _ = ema130_calc.update(close);
        let e60 = ema60_calc.latest_any_warmup().unwrap_or(close);
        let e130 = ema130_calc.latest_any_warmup().unwrap_or(close);
        let ppo = sanitize_f64(100.0 * (e60 - e130) / e130.abs().max(pip_size));
        latest_ppo_slope = prev_ppo.map_or(0.0, |pp| sanitize_f64(ppo - pp));
        let ppo_slope_up = latest_ppo_slope > 0.0;
        let ppo_slope_dn = latest_ppo_slope < 0.0;
        prev_ppo = Some(ppo);

        let stoch_rsi_k = if let Some(rv) = rsi14_calc.update(close) {
            stoch_rsi_win.push_back(rv);
            if stoch_rsi_win.len() > 14 {
                stoch_rsi_win.pop_front();
            }
            let min_r = stoch_rsi_win.iter().copied().fold(f64::INFINITY, f64::min);
            let max_r = stoch_rsi_win
                .iter()
                .copied()
                .fold(f64::NEG_INFINITY, f64::max);
            let span = max_r - min_r;
            let st = if !span.is_finite() || span <= 1e-12 {
                50.0
            } else {
                (100.0 * (rv - min_r) / span).clamp(0.0, 100.0)
            };
            let _ = stoch_k_sma.update(st);
            stoch_k_sma.latest_any_warmup().unwrap_or(50.0)
        } else {
            50.0
        };

        will_hl_win.push_back((high, low));
        if will_hl_win.len() > 14 {
            will_hl_win.pop_front();
        }
        let max14_h = will_hl_win
            .iter()
            .map(|x| x.0)
            .fold(f64::NEG_INFINITY, f64::max);
        let min14_l = will_hl_win
            .iter()
            .map(|x| x.1)
            .fold(f64::INFINITY, f64::min);
        let hl14_span = max14_h - min14_l;
        let will_r14 = if !hl14_span.is_finite() || hl14_span <= 1e-12 {
            -50.0
        } else {
            sanitize_f64((100.0 * (close - max14_h) / hl14_span).clamp(-100.0, 0.0))
        };

        let _ = vol_sma20.update(vol);
        let v_mean = vol_sma20.latest_any_warmup().unwrap_or(0.0);
        latest_rvol20 = if v_mean > 1e-12 {
            sanitize_f64(vol / v_mean)
        } else {
            0.0
        };
        let rvol_ok = latest_rvol20 > 0.8;

        latest_adx14 = adx14_calc.update(high, low, close);
        let adx_ok = latest_adx14.is_some_and(|a| a > 15.0);
        let _ = atr14_calc.update(bar);
        let atr14 = atr14_calc.latest_or_warmup().unwrap_or(10.0 * pip_size);

        // Sweep / 2x-wick / engulfing rejection against prior 5 bars (strictly prior bars only!)
        let prior_low5 = if prior5_hl.is_empty() {
            None
        } else {
            Some(prior5_hl.iter().map(|x| x.1).fold(f64::INFINITY, f64::min))
        };
        let prior_high5 = if prior5_hl.is_empty() {
            None
        } else {
            Some(
                prior5_hl
                    .iter()
                    .map(|x| x.0)
                    .fold(f64::NEG_INFINITY, f64::max),
            )
        };
        let body_size = (close - open).abs().max(pip_size);
        let lower_wick = (open.min(close) - low).max(0.0);
        let upper_wick = (high - open.max(close)).max(0.0);

        let bull_sweep = prior_low5.is_some_and(|pl5| low < pl5 && close > open);
        let bear_sweep = prior_high5.is_some_and(|ph5| high > ph5 && close < open);
        let bull_pin = lower_wick >= 2.0 * body_size && close >= open;
        let bear_pin = upper_wick >= 2.0 * body_size && close <= open;
        let (bull_engulf, bear_engulf) = if i > 0 {
            let (po, _, _, pc) = ohlc_hist[i - 1];
            (
                close > open && pc < po && open <= pc && close >= po,
                close < open && pc > po && open >= pc && close <= po,
            )
        } else {
            (false, false)
        };
        let bull_reject = bull_sweep || bull_pin || bull_engulf;
        let bear_reject = bear_sweep || bear_pin || bear_engulf;

        prior5_hl.push_back((high, low));
        if prior5_hl.len() > 5 {
            prior5_hl.pop_front();
        }

        let h1_e200_pos = h1_ema200_series.partition_point(|s| s.0 <= bar.close_time_ms);
        let htf_trend = if h1_e200_pos > 0 {
            h1_ema200_series[h1_e200_pos - 1].2
        } else {
            0
        };
        let htf_bull_ok = htf_trend >= 0;
        let htf_bear_ok = htf_trend <= 0;
        let in_kz = snap.sniper_killzone.is_some();

        let (raw_long, raw_short) = match mode {
            SinIccSniperMode::Sniper => (
                in_kz
                    && htf_bull_ok
                    && close > e200
                    && close > zlma15
                    && e50 >= e100
                    && bull_reject
                    && stoch_rsi_k < 30.0
                    && will_r14 < -70.0
                    && ppo_slope_up
                    && rvol_ok
                    && adx_ok,
                in_kz
                    && htf_bear_ok
                    && close < e200
                    && close < zlma15
                    && e50 <= e100
                    && bear_reject
                    && stoch_rsi_k > 70.0
                    && will_r14 > -30.0
                    && ppo_slope_dn
                    && rvol_ok
                    && adx_ok,
            ),
            SinIccSniperMode::Balanced => (
                in_kz
                    && htf_bull_ok
                    && close > e200
                    && bull_reject
                    && (stoch_rsi_k < 30.0 || will_r14 < -70.0)
                    && rvol_ok
                    && adx_ok,
                in_kz
                    && htf_bear_ok
                    && close < e200
                    && bear_reject
                    && (stoch_rsi_k > 70.0 || will_r14 > -30.0)
                    && rvol_ok
                    && adx_ok,
            ),
            SinIccSniperMode::Aggressive => (
                htf_bull_ok && close > e200 && bull_reject && (close > zlma15 || ppo_slope_up),
                htf_bear_ok && close < e200 && bear_reject && (close < zlma15 || ppo_slope_dn),
            ),
        };

        let long_fire = raw_long && !prev_raw_long;
        let short_fire = raw_short && !prev_raw_short;
        prev_raw_long = raw_long;
        prev_raw_short = raw_short;

        let ote_zone = match (sniper_swing_h, sniper_swing_l) {
            (Some(sh), Some(sl)) if sh > sl => {
                let rng = sh - sl;
                if close >= e200 {
                    let a = sanitize_f64(sh - 0.79 * rng);
                    let b = sanitize_f64(sh - 0.62 * rng);
                    Some((a.min(b), a.max(b)))
                } else {
                    let a = sanitize_f64(sl + 0.62 * rng);
                    let b = sanitize_f64(sl + 0.79 * rng);
                    Some((a.min(b), a.max(b)))
                }
            }
            _ => None,
        };

        if long_fire {
            let prev_l = if i > 0 { ohlc_hist[i - 1].2 } else { low };
            let sl = sanitize_f64(low.min(prev_l) - 0.15 * atr14.max(pip_size));
            let risk = (close - sl).max(pip_size);
            let tp = sanitize_f64(close + 2.0 * risk);
            latest_sniper_signal = Some(SniperSignalPlan {
                bar_idx: i,
                close_time_ms: bar.close_time_ms,
                direction: Side::Buy,
                mode,
                killzone: snap.sniper_killzone,
                entry: close,
                stop_loss: sl,
                take_profit_2r: tp,
                auto_ote_zone: ote_zone,
                rejection_ob_zone: (low, open.max(close)),
            });
        } else if short_fire {
            let prev_h = if i > 0 { ohlc_hist[i - 1].1 } else { high };
            let sl = sanitize_f64(high.max(prev_h) + 0.15 * atr14.max(pip_size));
            let risk = (sl - close).max(pip_size);
            let tp = sanitize_f64(close - 2.0 * risk);
            latest_sniper_signal = Some(SniperSignalPlan {
                bar_idx: i,
                close_time_ms: bar.close_time_ms,
                direction: Side::Sell,
                mode,
                killzone: snap.sniper_killzone,
                entry: close,
                stop_loss: sl,
                take_profit_2r: tp,
                auto_ote_zone: ote_zone,
                rejection_ob_zone: (open.min(close), high),
            });
        }
    }

    // --- Assemble CrystalBallReport at latest causal bar ---
    let latest_close = ohlc_hist.last().map_or(0.0, |x| x.3);
    let latest_atr14 = atr14_calc.latest_or_warmup().unwrap_or(0.0);
    let n_swings = zz_nodes.len();
    let trail: Vec<SwingLabel> = zz_nodes[n_swings.saturating_sub(VISIBLE_ZIGZAG_SWINGS)..]
        .iter()
        .map(|nd| nd.label)
        .collect();

    let crystal_ball = if n_swings < 5 {
        CrystalBallReport {
            trail,
            market_phase: "WARMING_UP".to_string(),
            hl_prob_pct: 0.0,
            hh_prob_pct: 0.0,
            ll_prob_pct: 0.0,
            lh_prob_pct: 0.0,
            matched_windows: 0,
            top_similarity_score: 0.0,
            ha_streak,
            target_zone: None,
        }
    } else {
        let mut w_hh = 1.0f64;
        let mut w_hl = 1.0f64;
        let mut w_ll = 1.0f64;
        let mut w_lh = 1.0f64;
        let mut matched_windows = 0usize;
        let mut top_similarity_score = 0.0f64;
        let mut leg_moves: Vec<f64> = Vec::new();

        if n_swings >= 6 {
            let base_idx = n_swings - 5;
            for j in 4..(n_swings - 1) {
                let mut seq_hits = 0.0;
                let mut vel_acc = 0.0;
                let mut sz_acc = 0.0;
                let mut bos_hits = 0.0;
                for k in 0..5 {
                    let h_nd = &zz_nodes[j - 4 + k];
                    let c_nd = &zz_nodes[base_idx + k];
                    if h_nd.label == c_nd.label {
                        seq_hits += 1.0;
                    }
                    let v_denom = h_nd.velocity.max(c_nd.velocity).max(1e-6);
                    vel_acc += 1.0 - ((h_nd.velocity - c_nd.velocity).abs() / v_denom).min(1.0);
                    sz_acc +=
                        1.0 - ((h_nd.retracement_pct - c_nd.retracement_pct).abs() / 100.0).min(1.0);
                    if h_nd.broke_structure == c_nd.broke_structure {
                        bos_hits += 1.0;
                    }
                }
                let sim_score = sanitize_f64(
                    40.0 * (seq_hits / 5.0)
                        + 25.0 * (vel_acc / 5.0)
                        + 20.0 * (sz_acc / 5.0)
                        + 15.0 * (bos_hits / 5.0),
                );
                if sim_score > top_similarity_score {
                    top_similarity_score = sim_score;
                }
                if sim_score > SIMILARITY_THRESHOLD {
                    matched_windows += 1;
                    let rel_age = (j as f64) / ((n_swings - 1).max(1) as f64);
                    let rec_w = if rel_age >= 0.67 {
                        1.0
                    } else if rel_age >= 0.34 {
                        0.85
                    } else {
                        0.70
                    };
                    let w = (sim_score / 100.0) * rec_w * 10.0;
                    match zz_nodes[j + 1].label {
                        SwingLabel::Hh => w_hh += w,
                        SwingLabel::Hl => w_hl += w,
                        SwingLabel::Ll => w_ll += w,
                        SwingLabel::Lh => w_lh += w,
                    }
                    leg_moves.push(zz_nodes[j + 1].price - zz_nodes[j].price);
                }
            }
        }

        // Live causal adjustments: structure breach, <= 20-pip fresh/partial FVG proximity, Heikin-Ashi >= 3 streak
        let last_nd = zz_nodes[n_swings - 1];
        let prev_nd = zz_nodes[n_swings - 2];
        if !last_nd.is_high && latest_close > prev_nd.price {
            w_hh += 6.0;
        }
        if last_nd.is_high && latest_close < prev_nd.price {
            w_ll += 6.0;
        }

        let near_bull_fvg = latest_bull_fvg.is_some_and(|bf| {
            bf.top > bf.bot
                && bf.fill_pct < 90.0
                && (latest_close - bf.top).abs() <= 20.0 * pip_size
        });
        let near_bear_fvg = latest_bear_fvg.is_some_and(|sf| {
            sf.top > sf.bot
                && sf.fill_pct < 90.0
                && (latest_close - sf.bot).abs() <= 20.0 * pip_size
        });
        if near_bull_fvg {
            w_hl += 4.5;
            w_hh += 3.0;
        }
        if near_bear_fvg {
            w_lh += 4.5;
            w_ll += 3.0;
        }

        if ha_streak >= 3 {
            w_hh += 3.5;
            w_hl += 2.0;
        } else if ha_streak <= -3 {
            w_ll += 3.5;
            w_lh += 2.0;
        }

        let w_sum = (w_hh + w_hl + w_ll + w_lh).max(1e-6);
        let hl_prob_pct = sanitize_f64(((w_hl / w_sum) * 100.0).clamp(0.0, 100.0));
        let hh_prob_pct = sanitize_f64(((w_hh / w_sum) * 100.0).clamp(0.0, 100.0));
        let ll_prob_pct = sanitize_f64(((w_ll / w_sum) * 100.0).clamp(0.0, 100.0));
        let lh_prob_pct =
            sanitize_f64((100.0 - (hl_prob_pct + hh_prob_pct + ll_prob_pct)).clamp(0.0, 100.0));

        let bull_prob = hl_prob_pct + hh_prob_pct;
        let market_phase = if bull_prob >= 62.0 {
            if ha_streak >= 2 {
                "BULL EXPANSION".to_string()
            } else {
                "BULL PULLBACK".to_string()
            }
        } else if bull_prob <= 38.0 {
            if ha_streak <= -2 {
                "BEAR EXPANSION".to_string()
            } else {
                "BEAR PULLBACK".to_string()
            }
        } else {
            "TRANSITION".to_string()
        };

        let target_zone = if leg_moves.len() >= 4 {
            leg_moves.sort_by(f64::total_cmp);
            let m_cnt = leg_moves.len();
            let p25 = leg_moves[((m_cnt - 1) as f64 * 0.25).floor() as usize];
            let p75 = leg_moves[((m_cnt - 1) as f64 * 0.75).floor() as usize];
            let z_a = sanitize_f64(last_nd.price + p25);
            let z_b = sanitize_f64(last_nd.price + p75);
            Some((z_a.min(z_b), z_a.max(z_b)))
        } else if latest_atr14 > 1e-12 {
            let sign = if bull_prob >= 50.0 { 1.0 } else { -1.0 };
            let z_a = sanitize_f64(latest_close + sign * 0.75 * latest_atr14);
            let z_b = sanitize_f64(latest_close + sign * 1.65 * latest_atr14);
            Some((z_a.min(z_b), z_a.max(z_b)))
        } else {
            None
        };

        CrystalBallReport {
            trail,
            market_phase,
            hl_prob_pct,
            hh_prob_pct,
            ll_prob_pct,
            lh_prob_pct,
            matched_windows,
            top_similarity_score,
            ha_streak,
            target_zone,
        }
    };

    let ny_box_plan = SinNyBoxPlan {
        trading_day_key: ny_day_key,
        box_high,
        box_low,
        box_mid,
        ema50_1h: latest_ema50_1h,
        daily_vwap: latest_daily_vwap,
        status: ny_status,
        entry: ny_entry,
        stop_loss: ny_sl,
        take_profit_3r: ny_tp,
    };

    let latest_snap = classify_sin_sessions_et(causal_ltf[n - 1].open_time_ms);
    let mtf_ema200_bull = [
        is_series_above_ema200(&causal_ltf),
        is_series_above_ema200(&causal_m15),
        is_series_above_ema200(&causal_h1),
        is_series_above_ema200(&causal_h4),
    ];

    let icc_sniper = SinIccSniperReport {
        mode,
        active_killzone: latest_snap.sniper_killzone,
        mtf_ema200_bull,
        zlma15: zlma_out.latest_any_warmup(),
        ppo_slope: latest_ppo_slope,
        rvol20: latest_rvol20,
        adx14: latest_adx14,
        latest_signal: latest_sniper_signal,
    };

    CrystalBallSinReport {
        symbol,
        timeframe,
        latest_close_time_ms: Some(latest_close_ms),
        crystal_ball,
        ny_box_plan,
        icc_sniper,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manipulation::{
        evaluate_manipulation_and_toolkit, evaluate_manipulation_and_toolkit_as_of,
    };
    use crate::tony_vfi::{
        evaluate_tony_apex_vfi, evaluate_tony_apex_vfi_as_of, TonyVfiConfig,
    };
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    fn mk_bar(tf: Timeframe, open_ms: i64, o: f64, h: f64, l: f64, c: f64, vol: i64) -> Candle {
        let d = |v: f64| Decimal::from_f64_retain((v * 100.0).round() / 100.0).unwrap();
        Candle {
            symbol: "XAUUSD".to_string(),
            timeframe: tf,
            open_time_ms: open_ms,
            close_time_ms: open_ms + tf.duration_ms(),
            open: d(o),
            high: d(h),
            low: d(l),
            close: d(c),
            volume: Decimal::from(vol),
            spread_ticks: 8,
            is_closed: true,
            source: "TEST".to_string(),
            is_synthetic: true,
        }
    }

    #[test]
    fn sin_ny_box_triggers_3r_breakout_and_blocks_counter_vwap_chop() {
        // 2026-01-15T12:30:00Z == 07:30 EST (1_768_480_200_000 ms); +30m = 08:00 EST
        let ny_0730_utc = 1_768_480_200_000i64;
        assert_eq!(
            traddy_domain::classify_sin_sessions_et(ny_0730_utc).ny_minutes_from_midnight,
            450
        );

        // Scenario A: Bullish 1H EMA50 (~2642) & Daily VWAP (~2649) aligned with 08:00-08:15 Box [2650..2654] breakout at 2655 -> 1:3R TP = 2670, plus 1-trade/session chop lock!
        let mut h1_bull = Vec::new();
        for k in 0..16 {
            let t = ny_0730_utc - ((16 - k) as i64) * 3_600_000;
            let px = 2635.0 + (k as f64) * 0.9;
            h1_bull.push(mk_bar(
                Timeframe::H1,
                t,
                px - 0.5,
                px + 1.0,
                px - 1.0,
                px,
                2500,
            ));
        }

        let mut m5_bull = Vec::new();
        // 07:30..08:00 EST (6 pre-box M5 bars around 2647..2649 keeping Daily VWAP < 2651)
        for i in 0..6 {
            let t = ny_0730_utc + (i as i64) * 300_000;
            m5_bull.push(mk_bar(
                Timeframe::M5,
                t,
                2648.0,
                2649.0,
                2647.0,
                2648.5,
                1000,
            ));
        }
        // 08:00, 08:05, 08:10 EST (3 M5 bars inside 08:00-08:15 NY Open Box -> low = 2650.00, high = 2654.00)
        let t_0800 = ny_0730_utc + 6 * 300_000;
        m5_bull.push(mk_bar(
            Timeframe::M5,
            t_0800,
            2650.5,
            2653.0,
            2650.0,
            2652.5,
            400,
        ));
        m5_bull.push(mk_bar(
            Timeframe::M5,
            t_0800 + 300_000,
            2652.5,
            2654.0,
            2651.2,
            2653.2,
            400,
        ));
        m5_bull.push(mk_bar(
            Timeframe::M5,
            t_0800 + 600_000,
            2653.2,
            2653.8,
            2651.0,
            2652.8,
            400,
        ));

        // Check BuildingBox status mid-window (after 08:05 bar closes)
        let mid_box = evaluate_crystal_ball_and_sin_plans_as_of(
            &m5_bull,
            &[],
            &h1_bull,
            &[],
            t_0800 + 600_000,
            SinIccSniperMode::Balanced,
        );
        assert_eq!(mid_box.ny_box_plan.status, SinNyBoxStatus::BuildingBox);

        // 08:15 EST bar closes inside box at 2653.5 -> Armed
        m5_bull.push(mk_bar(
            Timeframe::M5,
            t_0800 + 900_000,
            2652.8,
            2653.9,
            2652.0,
            2653.5,
            350,
        ));
        let armed = evaluate_crystal_ball_and_sin_plans(
            &m5_bull,
            &[],
            &h1_bull,
            &[],
            SinIccSniperMode::Balanced,
        );
        assert_eq!(armed.ny_box_plan.status, SinNyBoxStatus::Armed);
        assert_eq!(armed.ny_box_plan.box_low, Some(2650.0));
        assert_eq!(armed.ny_box_plan.box_high, Some(2654.0));
        assert_eq!(armed.ny_box_plan.box_mid, Some(2652.0));

        // 08:20 EST bar closes above box_high (2654.0) at 2655.0 (> 1H EMA50 & > Daily VWAP) -> TriggeredLong 1:3R!
        m5_bull.push(mk_bar(
            Timeframe::M5,
            t_0800 + 1_200_000,
            2653.5,
            2655.6,
            2653.2,
            2655.0,
            600,
        ));
        // 08:25 EST chop bar dumps below box_low (2650.0) to 2648.0 -> 1-trade/session chop lock MUST keep TriggeredLong intact!
        m5_bull.push(mk_bar(
            Timeframe::M5,
            t_0800 + 1_500_000,
            2655.0,
            2655.2,
            2647.5,
            2648.0,
            500,
        ));

        let fired = evaluate_crystal_ball_and_sin_plans(
            &m5_bull,
            &[],
            &h1_bull,
            &[],
            SinIccSniperMode::Balanced,
        );
        assert_eq!(fired.ny_box_plan.status, SinNyBoxStatus::TriggeredLong);
        assert_eq!(fired.ny_box_plan.entry, Some(2655.0));
        assert_eq!(fired.ny_box_plan.stop_loss, Some(2650.0));
        assert_eq!(fired.ny_box_plan.take_profit_3r, Some(2670.0));

        // Scenario B: Heavy morning volume at 2670 puts Daily VWAP & 1H EMA50 (~2670) ABOVE the 08:00-08:15 box [2650..2654];
        // bull close at 2655.0 (< VWAP & < 1H EMA50) MUST be blocked with BlockedTrendVwapLong!
        let mut h1_bear = Vec::new();
        for k in 0..16 {
            let t = ny_0730_utc - ((16 - k) as i64) * 3_600_000;
            h1_bear.push(mk_bar(
                Timeframe::H1,
                t,
                2672.0,
                2674.0,
                2669.0,
                2670.0,
                3000,
            ));
        }
        let mut m5_blocked = Vec::new();
        for i in 0..6 {
            let t = ny_0730_utc + (i as i64) * 300_000;
            m5_blocked.push(mk_bar(
                Timeframe::M5,
                t,
                2668.0,
                2670.0,
                2667.0,
                2669.0,
                4000,
            ));
        }
        m5_blocked.push(mk_bar(
            Timeframe::M5,
            t_0800,
            2651.0,
            2653.5,
            2650.0,
            2652.0,
            300,
        ));
        m5_blocked.push(mk_bar(
            Timeframe::M5,
            t_0800 + 300_000,
            2652.0,
            2654.0,
            2651.0,
            2653.0,
            300,
        ));
        m5_blocked.push(mk_bar(
            Timeframe::M5,
            t_0800 + 600_000,
            2653.0,
            2653.8,
            2651.5,
            2653.2,
            300,
        ));
        // 08:15 EST breaks above box_high (2654.0) to 2655.0, AGAINST higher Daily VWAP & 1H EMA50!
        m5_blocked.push(mk_bar(
            Timeframe::M5,
            t_0800 + 900_000,
            2653.2,
            2655.4,
            2653.0,
            2655.0,
            350,
        ));

        let blocked = evaluate_crystal_ball_and_sin_plans(
            &m5_blocked,
            &[],
            &h1_bear,
            &[],
            SinIccSniperMode::Balanced,
        );
        assert_eq!(
            blocked.ny_box_plan.status,
            SinNyBoxStatus::BlockedTrendVwapLong
        );
        assert_eq!(blocked.ny_box_plan.entry, None);
    }

    #[test]
    fn crystal_ball_probabilities_normalize_to_100_and_project_target_zone() {
        // Generate 220 M5 bars with clear repeating 20-bar bullish HH/HL staircase cycles so >= 12 alternating 5/5 ZigZag swings form
        // and historical 5-swing windows match with high similarity (> 40)!
        let base_ms = 1_768_435_200_000i64;
        let mut bars = Vec::with_capacity(220);
        for i in 0..220 {
            let cycle = (i / 20) as f64;
            let phase = i % 20;
            let offset = if phase <= 10 {
                (phase as f64) * 1.2
            } else {
                12.0 - ((phase - 10) as f64) * 0.65
            };
            let c = 2600.0 + cycle * 5.5 + offset;
            let o = if phase <= 10 { c - 0.5 } else { c + 0.4 };
            let h = o.max(c) + 0.35;
            let l = o.min(c) - 0.35;
            bars.push(mk_bar(
                Timeframe::M5,
                base_ms + (i as i64) * 300_000,
                o,
                h,
                l,
                c,
                500,
            ));
        }

        let rep = evaluate_crystal_ball_and_sin_plans(
            &bars,
            &[],
            &[],
            &[],
            SinIccSniperMode::Balanced,
        );
        let cb = &rep.crystal_ball;
        assert!(
            cb.trail.len() >= 5,
            "expected >= 5 confirmed ZigZag swings, got {}",
            cb.trail.len()
        );
        let sum = cb.hl_prob_pct + cb.hh_prob_pct + cb.ll_prob_pct + cb.lh_prob_pct;
        assert!(
            (sum - 100.0).abs() < 1e-6,
            "Crystal Ball probabilities must sum to 100.0 when >= 5 swings exist, got {sum}"
        );
        for p in [
            cb.hl_prob_pct,
            cb.hh_prob_pct,
            cb.ll_prob_pct,
            cb.lh_prob_pct,
        ] {
            assert!(p.is_finite() && (0.0..=100.0).contains(&p));
        }
        assert!(
            cb.matched_windows >= 1,
            "repeating staircase must match >= 1 historical 5-swing window"
        );
        assert!(cb.top_similarity_score > 40.0);
        let (z_lo, z_hi) = cb
            .target_zone
            .expect("target_zone must be projected when >= 5 swings exist");
        assert!(z_lo.is_finite() && z_hi.is_finite() && z_lo <= z_hi && z_hi > 2500.0);
    }

    #[test]
    fn flat_zero_range_and_zero_volume_bars_never_produce_nan_or_panic() {
        let cfg = TonyVfiConfig::default();

        // 1. Empty slices
        let empty_vfi = evaluate_tony_apex_vfi(&[], &[], &[], &cfg);
        assert!(empty_vfi.points.is_empty());
        assert!(empty_vfi.latest.is_none());
        let empty_manip = evaluate_manipulation_and_toolkit(&[], &[], &[], &[]);
        assert!(empty_manip.overlays.ema50.is_empty());
        let empty_cb =
            evaluate_crystal_ball_and_sin_plans(&[], &[], &[], &[], SinIccSniperMode::Sniper);
        assert_eq!(empty_cb.crystal_ball.hl_prob_pct, 0.0);

        // 2. 60 degenerate flat-price, zero-range, zero-volume closed bars (high == low, rsi_max == rsi_min, volume == 0)
        let base_ms = 1_768_480_800_000i64;
        let flat_bars: Vec<Candle> = (0..60)
            .map(|i| Candle {
                symbol: "EURUSD".to_string(),
                timeframe: Timeframe::M5,
                open_time_ms: base_ms + i * 300_000,
                close_time_ms: base_ms + (i + 1) * 300_000,
                open: dec!(1.08500),
                high: dec!(1.08500),
                low: dec!(1.08500),
                close: dec!(1.08500),
                volume: dec!(0),
                spread_ticks: 0,
                is_closed: true,
                source: "FLAT_ZERO".to_string(),
                is_synthetic: true,
            })
            .collect();

        let vfi = evaluate_tony_apex_vfi(&flat_bars, &flat_bars, &flat_bars, &cfg);
        assert_eq!(vfi.points.len(), 60);
        for pt in &vfi.points {
            for val in [
                pt.ltf_k,
                pt.ltf_d,
                pt.vfi_hist,
                pt.mid_k,
                pt.macro_k,
                pt.will_centered,
                pt.sync_diff,
            ] {
                assert!(
                    val.is_finite(),
                    "non-finite VFI float on flat zero-range bar: {val}"
                );
                assert_eq!(
                    val, 0.0,
                    "flat zero-range bar must yield deterministic neutral 0.0"
                );
            }
            if let Some(e) = pt.ema200 {
                assert!(e.is_finite());
            }
            if let Some(a) = pt.adx14 {
                assert!(a.is_finite() && a == 0.0);
            }
            assert!(!pt.tony_buy && !pt.tony_sell);
        }

        let manip =
            evaluate_manipulation_and_toolkit(&flat_bars, &flat_bars, &flat_bars, &flat_bars);
        assert_eq!(manip.overlays.ema50.len(), 60);
        assert!(manip.overlays.daily_vwap.iter().all(|v| v.is_none()));
        assert!(!manip.golden_fib.valid);
        for v in manip
            .overlays
            .ema50
            .iter()
            .chain(manip.overlays.ema100.iter())
            .chain(manip.overlays.ema200.iter())
            .chain(manip.overlays.zlma15.iter())
            .flatten()
        {
            assert!(v.is_finite());
        }

        let cb = evaluate_crystal_ball_and_sin_plans(
            &flat_bars,
            &flat_bars,
            &flat_bars,
            &flat_bars,
            SinIccSniperMode::Sniper,
        );
        assert_eq!(cb.crystal_ball.ha_streak, 0);
        assert_eq!(cb.crystal_ball.hl_prob_pct, 0.0);
        assert_eq!(cb.crystal_ball.hh_prob_pct, 0.0);
        assert_eq!(cb.crystal_ball.ll_prob_pct, 0.0);
        assert_eq!(cb.crystal_ball.lh_prob_pct, 0.0);
        assert!(cb.crystal_ball.target_zone.is_none());
        assert!(cb.icc_sniper.ppo_slope.is_finite() && cb.icc_sniper.ppo_slope == 0.0);
        assert!(cb.icc_sniper.rvol20.is_finite() && cb.icc_sniper.rvol20 == 0.0);
        assert!(cb.icc_sniper.latest_signal.is_none());
        assert!(cb.ny_box_plan.daily_vwap.is_none());
    }

    proptest::proptest! {
        #[test]
        fn tony_and_manipulation_engines_are_point_in_time_causal(
            deltas in proptest::collection::vec(-350i64..=350i64, 40..90),
            ranges in proptest::collection::vec(10i64..=450i64, 40..90),
            vols in proptest::collection::vec(0i64..=4000i64, 40..90),
            cutoff_frac in 0usize..100usize,
        ) {
            let n = deltas.len().min(ranges.len()).min(vols.len());
            proptest::prop_assume!(n >= 40);
            let k = 25 + (cutoff_frac % (n - 25));

            // Anchor across NY trading hours (starting 01:00 EST == 06:00 UTC) so Asia/London Ghost, Kill Zones, and NY 08:00-08:15 Box are exercised!
            let base_ms = 1_768_456_800_000i64;
            let mut ltf_bars = Vec::with_capacity(n);
            let mut cur_px = 265_000i64;
            for i in 0..n {
                let open_px = cur_px;
                let close_px = (cur_px + deltas[i]).max(5_000);
                let hi_px = open_px.max(close_px) + ranges[i] / 2;
                let lo_px = (open_px.min(close_px) - ranges[i] / 2).max(1_000);
                cur_px = close_px;
                let open_ms = base_ms + (i as i64) * 300_000;
                ltf_bars.push(Candle {
                    symbol: "XAUUSD".to_string(),
                    timeframe: Timeframe::M5,
                    open_time_ms: open_ms,
                    close_time_ms: open_ms + 300_000,
                    open: Decimal::new(open_px, 2),
                    high: Decimal::new(hi_px, 2),
                    low: Decimal::new(lo_px, 2),
                    close: Decimal::new(close_px, 2),
                    volume: Decimal::from(vols[i]),
                    spread_ticks: 8,
                    is_closed: true,
                    source: "PROP".to_string(),
                    is_synthetic: true,
                });
            }

            // Build causal closed M15, H1, H4, D1 series covering the full [0..n] range (including future HTF bars > bars[k-1].close_time_ms!)
            let rollup = |tf: Timeframe, group: usize| -> Vec<Candle> {
                ltf_bars
                    .chunks(group)
                    .filter(|ch| ch.len() == group)
                    .map(|ch| {
                        let first = &ch[0];
                        let last = &ch[ch.len() - 1];
                        let hi = ch.iter().map(|b| b.high).max().unwrap_or(first.high);
                        let lo = ch.iter().map(|b| b.low).min().unwrap_or(first.low);
                        let vol: Decimal = ch.iter().map(|b| b.volume).sum();
                        Candle {
                            symbol: first.symbol.clone(),
                            timeframe: tf,
                            open_time_ms: first.open_time_ms,
                            close_time_ms: last.close_time_ms,
                            open: first.open,
                            high: hi,
                            low: lo,
                            close: last.close,
                            volume: vol,
                            spread_ticks: 8,
                            is_closed: true,
                            source: "PROP_HTF".to_string(),
                            is_synthetic: true,
                        }
                    })
                    .collect()
            };
            let m15_bars = rollup(Timeframe::M15, 3);
            let h1_bars = rollup(Timeframe::H1, 12);
            let h4_bars = rollup(Timeframe::H4, 24);
            let d1_bars = rollup(Timeframe::D1, 36);

            let cutoff_ms = ltf_bars[k - 1].close_time_ms;
            let cfg = TonyVfiConfig {
                use_ema200: false,
                ..TonyVfiConfig::default()
            };

            // Also test unclosed intrabar leak immunity by appending a wild unclosed bar at cutoff_ms!
            let mut ltf_with_unclosed = ltf_bars.clone();
            ltf_with_unclosed.push(Candle {
                symbol: "XAUUSD".to_string(),
                timeframe: Timeframe::M5,
                open_time_ms: cutoff_ms - 300_000,
                close_time_ms: cutoff_ms,
                open: dec!(2650.00),
                high: dec!(99999.00),
                low: dec!(1.00),
                close: dec!(99999.00),
                volume: dec!(9999999),
                spread_ticks: 99,
                is_closed: false,
                source: "UNCLOSED_LEAK".to_string(),
                is_synthetic: true,
            });

            // 1. TonyApexVfiEngine strict point-in-time causality + prefix invariance
            let vfi_prefix = evaluate_tony_apex_vfi(&ltf_bars[..k], &h1_bars, &h4_bars, &cfg);
            let vfi_as_of = evaluate_tony_apex_vfi_as_of(&ltf_with_unclosed, &h1_bars, &h4_bars, cutoff_ms, &cfg);
            let vfi_full = evaluate_tony_apex_vfi(&ltf_bars, &h1_bars, &h4_bars, &cfg);
            proptest::prop_assert_eq!(vfi_prefix.points.len(), k);
            proptest::prop_assert_eq!(&vfi_prefix, &vfi_as_of);
            proptest::prop_assert_eq!(vfi_prefix.points.as_slice(), &vfi_full.points[..k]);

            // 2. ManipulationAndStructureEngine strict point-in-time causality + immutable-birth invariance
            let manip_prefix = evaluate_manipulation_and_toolkit(&ltf_bars[..k], &h1_bars, &h4_bars, &d1_bars);
            let manip_as_of = evaluate_manipulation_and_toolkit_as_of(&ltf_with_unclosed, &h1_bars, &h4_bars, &d1_bars, cutoff_ms);
            let manip_full = evaluate_manipulation_and_toolkit(&ltf_bars, &h1_bars, &h4_bars, &d1_bars);
            proptest::prop_assert_eq!(manip_prefix.overlays.ema50.len(), k);
            proptest::prop_assert_eq!(&manip_prefix, &manip_as_of);
            proptest::prop_assert_eq!(manip_prefix.overlays.zlma15.as_slice(), &manip_full.overlays.zlma15[..k]);
            for z_pre in &manip_prefix.manipulation_zones {
                if let Some(z_full) = manip_full.manipulation_zones.iter().find(|z| z.id == z_pre.id) {
                    proptest::prop_assert_eq!(z_pre.formed_bar_idx, z_full.formed_bar_idx);
                    proptest::prop_assert_eq!(z_pre.formed_at_ms, z_full.formed_at_ms);
                    proptest::prop_assert_eq!(z_pre.initial_score, z_full.initial_score);
                }
            }

            // 3. CrystalBallEngine & SinSessionStrategies strict point-in-time causality across all 3 Sniper modes
            for mode in [
                SinIccSniperMode::Sniper,
                SinIccSniperMode::Balanced,
                SinIccSniperMode::Aggressive,
            ] {
                let cb_prefix = evaluate_crystal_ball_and_sin_plans(
                    &ltf_bars[..k],
                    &m15_bars,
                    &h1_bars,
                    &h4_bars,
                    mode,
                );
                let cb_as_of = evaluate_crystal_ball_and_sin_plans_as_of(
                    &ltf_with_unclosed,
                    &m15_bars,
                    &h1_bars,
                    &h4_bars,
                    cutoff_ms,
                    mode,
                );
                proptest::prop_assert_eq!(cb_prefix.latest_close_time_ms, Some(cutoff_ms));
                proptest::prop_assert_eq!(&cb_prefix, &cb_as_of);
            }
        }
    }

    #[test]
    fn sin_icc_sniper_emits_2r_signal_in_killzone() {
        // Start so bar 45 lands inside NY Kill Zone (07:00-10:00 EST == 12:00-15:00 UTC)
        let start_ms = 1_768_470_000_000i64; // 04:40 EST -> bar 40 is 08:00 EST (NY Kill Zone)
        let mut bars = Vec::with_capacity(48);
        for i in 0..48 {
            let t = start_ms + (i as i64) * 300_000;
            let (o, h, l, c, v) = if i < 34 {
                // Strong steady uptrend building EMA200 < price and ADX(14) > 15
                let base = 2600.0 + (i as f64) * 1.6;
                (base, base + 2.0, base - 0.3, base + 1.5, 400)
            } else if i < 42 {
                // Pullback above EMA200 driving StochRSI < 30 & Will%R < -70
                let base = 2654.0 - ((i - 34) as f64) * 1.8;
                (base, base + 0.3, base - 2.0, base - 1.6, 400)
            } else if i == 42 {
                // Sweeps prior 5-bar low on heavy RVOL > 0.8 inside NY Kill Zone and closes bullish!
                (2639.5, 2642.5, 2635.0, 2642.0, 950)
            } else {
                (2642.0, 2644.0, 2641.5, 2643.2, 500)
            };
            bars.push(mk_bar(Timeframe::M5, t, o, h, l, c, v));
        }

        let rep = evaluate_crystal_ball_and_sin_plans(
            &bars,
            &[],
            &[],
            &[],
            SinIccSniperMode::Balanced,
        );
        assert_eq!(rep.icc_sniper.active_killzone, Some(SniperKillZone::NewYork));
        let sig = rep
            .icc_sniper
            .latest_signal
            .expect("Balanced mode must emit 1:2R bullish SniperSignalPlan on Kill-Zone sweep");
        assert_eq!(sig.direction, Side::Buy);
        let risk = sig.entry - sig.stop_loss;
        assert!(risk > 0.0);
        assert!(((sig.take_profit_2r - sig.entry) - 2.0 * risk).abs() < 1e-6);
    }
}
