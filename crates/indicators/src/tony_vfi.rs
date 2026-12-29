//! Native strictly-causal Rust port of `Tony VFI [Apex Predator 3%]` (`TONY APEX`, Pine v6).
//!
//! Zero lookahead guarantee: only closed bars (`candle.is_closed && candle.close_time_ms <= as_of_ms`)
//! are read, and HTF (`1H` mid, `4H` macro) series align strictly via closed-bar `partition_point`
//! (`htf.close_time_ms <= ltf.close_time_ms`).

use crate::{
    candle_ohlcv, filter_causal_closed, sanitize_f64, IncrementalEma, IncrementalSma,
    IncrementalWilderAdx, IncrementalWilderRsi,
};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use traddy_domain::{Candle, Side, Timeframe};

const MAX_RECENT_SIGNALS: usize = 32;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TonyVfiConfig {
    pub rsi_len: usize,
    pub stoch_len: usize,
    pub smooth_k: usize,
    pub smooth_d: usize,
    pub will_len: usize,
    pub sync_thresh: f64,
    pub use_ema200: bool,
    pub use_adx20: bool,
    pub use_adaptive_diamonds: bool,
    pub use_sync: bool,
}

impl Default for TonyVfiConfig {
    fn default() -> Self {
        Self {
            rsi_len: 14,
            stoch_len: 14,
            smooth_k: 3,
            smooth_d: 3,
            will_len: 14,
            sync_thresh: 3.0,
            use_ema200: true,
            use_adx20: true,
            use_adaptive_diamonds: true,
            use_sync: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TonyVfiPoint {
    pub open_time_ms: i64,
    pub close_time_ms: i64,
    pub ltf_k: f64,
    pub ltf_d: f64,
    pub vfi_hist: f64,
    pub mid_k: f64,
    pub macro_k: f64,
    pub will_centered: f64,
    pub sync_diff: f64,
    pub is_synced: bool,
    pub ema200: Option<f64>,
    pub adx14: Option<f64>,
    pub macro_uptrend: bool,
    pub diamond_up: bool,
    pub diamond_down: bool,
    pub cross_up: bool,
    pub cross_dn: bool,
    pub waterfall_buy: bool,
    pub waterfall_sell: bool,
    pub tony_buy: bool,
    pub tony_sell: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TonyVfiSignal {
    pub bar_idx: usize,
    pub open_time_ms: i64,
    pub close_time_ms: i64,
    pub direction: Side,
    pub close_price: f64,
    pub ltf_k: f64,
    pub ltf_d: f64,
    pub mid_k: f64,
    pub macro_k: f64,
    pub sync_diff: f64,
    pub adx14: Option<f64>,
    pub had_recent_diamond: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TonyVfiReport {
    pub symbol: String,
    pub timeframe: Timeframe,
    pub latest: Option<TonyVfiPoint>,
    pub points: Vec<TonyVfiPoint>,
    pub recent_signals: Vec<TonyVfiSignal>,
}

/// Stateless strictly-causal evaluator for `Tony VFI [Apex Predator 3%]`.
#[derive(Debug, Clone, Copy, Default)]
pub struct TonyApexVfiEngine;

impl TonyApexVfiEngine {
    pub fn evaluate(
        ltf_bars: &[Candle],
        mid_h1_bars: &[Candle],
        macro_h4_bars: &[Candle],
        cfg: &TonyVfiConfig,
    ) -> TonyVfiReport {
        evaluate_tony_apex_vfi(ltf_bars, mid_h1_bars, macro_h4_bars, cfg)
    }

    pub fn evaluate_as_of(
        ltf_bars: &[Candle],
        mid_h1_bars: &[Candle],
        macro_h4_bars: &[Candle],
        as_of_ms: i64,
        cfg: &TonyVfiConfig,
    ) -> TonyVfiReport {
        evaluate_tony_apex_vfi_as_of(ltf_bars, mid_h1_bars, macro_h4_bars, as_of_ms, cfg)
    }
}

/// Incremental centered Stoch RSI (`[-50.0, +50.0]`) matching Pine `calc_centered_stoch(close)`.
#[derive(Debug, Clone)]
struct CenteredStochRsi {
    rsi: IncrementalWilderRsi,
    stoch_len: usize,
    rsi_window: VecDeque<f64>,
    sma_k: IncrementalSma,
    sma_d: IncrementalSma,
}

impl CenteredStochRsi {
    fn new(rsi_len: usize, stoch_len: usize, smooth_k: usize, smooth_d: usize) -> Self {
        let sl = stoch_len.max(1);
        Self {
            rsi: IncrementalWilderRsi::new(rsi_len),
            stoch_len: sl,
            rsi_window: VecDeque::with_capacity(sl + 1),
            sma_k: IncrementalSma::new(smooth_k),
            sma_d: IncrementalSma::new(smooth_d),
        }
    }

    fn update(&mut self, close: f64) -> (f64, f64) {
        let Some(rsi_v) = self.rsi.update(close) else {
            return (0.0, 0.0);
        };
        self.rsi_window.push_back(rsi_v);
        if self.rsi_window.len() > self.stoch_len {
            self.rsi_window.pop_front();
        }
        let mut min_r = f64::INFINITY;
        let mut max_r = f64::NEG_INFINITY;
        for &r in &self.rsi_window {
            min_r = min_r.min(r);
            max_r = max_r.max(r);
        }
        let span = max_r - min_r;
        let st = if !span.is_finite() || span <= 1e-12 {
            50.0
        } else {
            (100.0 * (rsi_v - min_r) / span).clamp(0.0, 100.0)
        };
        let _ = self.sma_k.update(st);
        let k = self.sma_k.latest_any_warmup().unwrap_or(50.0);
        let _ = self.sma_d.update(k);
        let d = self.sma_d.latest_any_warmup().unwrap_or(k);
        (
            sanitize_f64((k - 50.0).clamp(-50.0, 50.0)),
            sanitize_f64((d - 50.0).clamp(-50.0, 50.0)),
        )
    }
}

#[derive(Debug, Clone, Copy)]
struct HtfStochSnap {
    close_time_ms: i64,
    k: f64,
    uptrend: bool,
}

fn compute_htf_stoch_series(bars: &[&Candle], cfg: &TonyVfiConfig) -> Vec<HtfStochSnap> {
    let mut calc = CenteredStochRsi::new(cfg.rsi_len, cfg.stoch_len, cfg.smooth_k, cfg.smooth_d);
    let mut out = Vec::with_capacity(bars.len());
    let mut prev_k: Option<f64> = None;
    for b in bars {
        let (_, _, _, close, _) = candle_ohlcv(b);
        let (k, _) = calc.update(close);
        let uptrend = prev_k.is_some_and(|pk| k > pk);
        prev_k = Some(k);
        out.push(HtfStochSnap {
            close_time_ms: b.close_time_ms,
            k,
            uptrend,
        });
    }
    out
}

fn sample_stdev(window: &VecDeque<f64>) -> Option<f64> {
    let n = window.len();
    if n < 2 {
        return None;
    }
    let mean = window.iter().sum::<f64>() / (n as f64);
    let var = window
        .iter()
        .map(|&x| {
            let d = x - mean;
            d * d
        })
        .sum::<f64>()
        / ((n - 1) as f64);
    Some(sanitize_f64(var.max(0.0).sqrt()))
}

pub fn evaluate_tony_apex_vfi(
    ltf_bars: &[Candle],
    mid_h1_bars: &[Candle],
    macro_h4_bars: &[Candle],
    cfg: &TonyVfiConfig,
) -> TonyVfiReport {
    evaluate_tony_apex_vfi_as_of(ltf_bars, mid_h1_bars, macro_h4_bars, i64::MAX, cfg)
}

pub fn evaluate_tony_apex_vfi_as_of(
    ltf_bars: &[Candle],
    mid_h1_bars: &[Candle],
    macro_h4_bars: &[Candle],
    as_of_ms: i64,
    cfg: &TonyVfiConfig,
) -> TonyVfiReport {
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
        return TonyVfiReport {
            symbol,
            timeframe,
            latest: None,
            points: Vec::new(),
            recent_signals: Vec::new(),
        };
    }

    let cutoff_ms = causal_ltf
        .last()
        .map_or(as_of_ms, |b| b.close_time_ms.min(as_of_ms));
    let causal_mid = filter_causal_closed(mid_h1_bars, cutoff_ms);
    let causal_macro = filter_causal_closed(macro_h4_bars, cutoff_ms);

    let mid_series = compute_htf_stoch_series(&causal_mid, cfg);
    let macro_series = compute_htf_stoch_series(&causal_macro, cfg);

    let will_len = cfg.will_len.max(1);
    let sync_thresh = sanitize_f64(cfg.sync_thresh).max(0.0);

    let mut ltf_stoch =
        CenteredStochRsi::new(cfg.rsi_len, cfg.stoch_len, cfg.smooth_k, cfg.smooth_d);
    let mut will_hl: VecDeque<(f64, f64)> = VecDeque::with_capacity(will_len + 1);
    let mut ema200_calc = IncrementalEma::new(200);
    let mut adx14_calc = IncrementalWilderAdx::new(14);
    let mut mom_window: VecDeque<f64> = VecDeque::with_capacity(21);

    let mut prev_ltf_k: Option<f64> = None;
    let mut prev_ltf_d: Option<f64> = None;
    let mut prev_diamond_up = false;

    let mut points = Vec::with_capacity(causal_ltf.len());
    let mut recent_signals = Vec::new();

    for (bar_idx, bar) in causal_ltf.iter().enumerate() {
        let (_, high, low, close, _) = candle_ohlcv(bar);
        let (ltf_k, ltf_d) = ltf_stoch.update(close);
        let vfi_hist = sanitize_f64(ltf_k - ltf_d);

        // Causal closed-bar HTF binary-search lookups (`htf.close_time_ms <= bar.close_time_ms`)
        let mid_pos = mid_series.partition_point(|s| s.close_time_ms <= bar.close_time_ms);
        let mid_k = if mid_pos > 0 {
            mid_series[mid_pos - 1].k
        } else {
            0.0
        };

        let macro_pos = macro_series.partition_point(|s| s.close_time_ms <= bar.close_time_ms);
        let (macro_k, macro_uptrend) = if macro_pos > 0 {
            let snap = macro_series[macro_pos - 1];
            (snap.k, snap.uptrend)
        } else {
            (0.0, prev_ltf_k.is_some_and(|pk| ltf_k > pk))
        };

        // Centered Williams %R(14)
        will_hl.push_back((high, low));
        if will_hl.len() > will_len {
            will_hl.pop_front();
        }
        let mut max_h = f64::NEG_INFINITY;
        let mut min_l = f64::INFINITY;
        for &(wh, wl) in &will_hl {
            max_h = max_h.max(wh);
            min_l = min_l.min(wl);
        }
        let hl_span = max_h - min_l;
        let will_centered = if !hl_span.is_finite() || hl_span <= 1e-12 {
            0.0
        } else {
            sanitize_f64((100.0 * (close - max_h) / hl_span + 50.0).clamp(-50.0, 50.0))
        };

        let sync_diff = sanitize_f64((ltf_k - will_centered).abs());
        let is_synced = !cfg.use_sync || sync_diff <= sync_thresh;

        let ema200 = ema200_calc.update(close).map(sanitize_f64);
        let adx14 = adx14_calc.update(high, low, close);

        let ltf_mom = prev_ltf_k.map_or(0.0, |pk| sanitize_f64(ltf_k - pk));
        if prev_ltf_k.is_some() {
            mom_window.push_back(ltf_mom);
            if mom_window.len() > 20 {
                mom_window.pop_front();
            }
        }
        let mom_thresh = if cfg.use_adaptive_diamonds {
            sample_stdev(&mom_window).map_or(5.0, |sd| 1.5 * sd)
        } else {
            5.0
        };

        let diamond_up = ltf_mom > mom_thresh && ltf_k < -20.0;
        let diamond_down = ltf_mom < -mom_thresh && ltf_k > 20.0;

        let cross_up = match (prev_ltf_k, prev_ltf_d) {
            (Some(pk), Some(pd)) => ltf_k > ltf_d && pk <= pd,
            _ => false,
        };
        let cross_dn = match (prev_ltf_k, prev_ltf_d) {
            (Some(pk), Some(pd)) => ltf_k < ltf_d && pk >= pd,
            _ => false,
        };

        let macro_ok_buy = macro_k < 40.0;
        let macro_ok_sell = macro_k > -40.0;
        let mid_ok_buy = mid_k < 30.0;
        let mid_ok_sell = mid_k > -30.0;
        let trend_bull = ema200.is_some_and(|e| close > e);
        let trend_bear = ema200.is_some_and(|e| close < e);
        let pass_adx = !cfg.use_adx20 || adx14.is_some_and(|a| a > 20.0);

        let waterfall_buy =
            macro_ok_buy && mid_ok_buy && (!cfg.use_ema200 || trend_bull) && pass_adx && is_synced;
        let waterfall_sell = macro_ok_sell
            && mid_ok_sell
            && (!cfg.use_ema200 || trend_bear)
            && pass_adx
            && is_synced;

        let in_buy_zone = ltf_k < -20.0;
        let in_sell_zone = ltf_k > 20.0;
        let has_diamond_recent = diamond_up || prev_diamond_up;

        let tony_buy = cross_up && has_diamond_recent && in_buy_zone && waterfall_buy;
        let tony_sell = cross_dn && in_sell_zone && waterfall_sell;

        if tony_buy {
            recent_signals.push(TonyVfiSignal {
                bar_idx,
                open_time_ms: bar.open_time_ms,
                close_time_ms: bar.close_time_ms,
                direction: Side::Buy,
                close_price: close,
                ltf_k,
                ltf_d,
                mid_k,
                macro_k,
                sync_diff,
                adx14,
                had_recent_diamond: has_diamond_recent,
            });
        }
        if tony_sell {
            recent_signals.push(TonyVfiSignal {
                bar_idx,
                open_time_ms: bar.open_time_ms,
                close_time_ms: bar.close_time_ms,
                direction: Side::Sell,
                close_price: close,
                ltf_k,
                ltf_d,
                mid_k,
                macro_k,
                sync_diff,
                adx14,
                had_recent_diamond: diamond_down,
            });
        }
        if recent_signals.len() > MAX_RECENT_SIGNALS {
            let excess = recent_signals.len() - MAX_RECENT_SIGNALS;
            recent_signals.drain(0..excess);
        }

        points.push(TonyVfiPoint {
            open_time_ms: bar.open_time_ms,
            close_time_ms: bar.close_time_ms,
            ltf_k,
            ltf_d,
            vfi_hist,
            mid_k,
            macro_k,
            will_centered,
            sync_diff,
            is_synced,
            ema200,
            adx14,
            macro_uptrend,
            diamond_up,
            diamond_down,
            cross_up,
            cross_dn,
            waterfall_buy,
            waterfall_sell,
            tony_buy,
            tony_sell,
        });

        prev_ltf_k = Some(ltf_k);
        prev_ltf_d = Some(ltf_d);
        prev_diamond_up = diamond_up;
    }

    let latest = points.last().cloned();
    TonyVfiReport {
        symbol,
        timeframe,
        latest,
        points,
        recent_signals,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::Decimal;
    use rust_decimal_macros::dec;

    fn mk_bar(
        tf: Timeframe,
        idx: usize,
        base_ms: i64,
        ohlc: (f64, f64, f64, f64),
        vol: i64,
    ) -> Candle {
        let dur = tf.duration_ms();
        let open_time_ms = base_ms + (idx as i64) * dur;
        let to_dec = |v: f64| Decimal::from_f64_retain((v * 100.0).round() / 100.0).unwrap();
        Candle {
            symbol: "XAUUSD".to_string(),
            timeframe: tf,
            open_time_ms,
            close_time_ms: open_time_ms + dur,
            open: to_dec(ohlc.0),
            high: to_dec(ohlc.1),
            low: to_dec(ohlc.2),
            close: to_dec(ohlc.3),
            volume: Decimal::from(vol),
            spread_ticks: 8,
            is_closed: true,
            source: "TEST".to_string(),
            is_synthetic: true,
        }
    }

    #[test]
    fn tony_vfi_emits_diamond_and_waterfall_synced_buy_and_sell_signals() {
        let base_ms = 1_768_435_200_000i64; // 2026-01-15T00:00:00Z
        let cfg = TonyVfiConfig::default();

        // Build 245 M5 bars:
        // - Bars 0..216: steady strong uptrend (2500 -> 2716) establishing EMA(200) well below price and ADX(14) > 20
        // - Bars 216..220: initial pullback (-4.0/bar)
        // - Bars 220..234 (14 bars): compressed exhaustion grind (-1.0/bar) above EMA(200) driving StochRSI K & D to -50
        // - Bar 234: sharp +3.2 reversal candle lifting both 3-SMA StochRSI K (~ -31) and Will%R(14) (~ -30) into <= 3pt Surgical Sync
        //            with Adaptive Volatility Diamond + K/D Bull Cross inside Buy Zone (< -20)!
        let mut buy_ltf = Vec::with_capacity(245);
        let mut px = 2500.0;
        for i in 0..245 {
            let next_px = if i < 216 {
                px + 1.0 + ((i % 3) as f64 - 1.0) * 0.15
            } else if i < 220 {
                px - 4.0
            } else if i < 234 {
                px - 1.0
            } else if i == 234 {
                px + 3.2
            } else {
                px + 1.8
            };
            let hi = px.max(next_px) + 0.35;
            let lo = px.min(next_px) - 0.35;
            buy_ltf.push(mk_bar(
                Timeframe::M5,
                i,
                base_ms,
                (px, hi, lo, next_px),
                500,
            ));
            px = next_px;
        }

        // H1 mid bars: moderate uptrend with slight pullback so mid_k < 30.0
        let mut buy_h1 = Vec::new();
        for h in 0..25 {
            let c = if h < 20 {
                2520.0 + (h as f64) * 8.0
            } else {
                2680.0 - ((h - 20) as f64) * 5.0
            };
            buy_h1.push(mk_bar(
                Timeframe::H1,
                h,
                base_ms - 5 * 3_600_000,
                (c - 2.0, c + 3.0, c - 4.0, c),
                4000,
            ));
        }

        // H4 macro bars: steady upward flow without extreme exhaustion (macro_k < 40 and rising)
        let mut buy_h4 = Vec::new();
        for h in 0..16 {
            let c = match h {
                0..=8 => 2500.0 + (h as f64) * 12.0,
                9..=11 => 2608.0 - ((h - 8) as f64) * 10.0,
                _ => 2582.0 + ((h - 11) as f64) * 9.0,
            };
            buy_h4.push(mk_bar(
                Timeframe::H4,
                h,
                base_ms - 48 * 3_600_000,
                (c - 3.0, c + 5.0, c - 5.0, c),
                15_000,
            ));
        }

        let buy_report = evaluate_tony_apex_vfi(&buy_ltf, &buy_h1, &buy_h4, &cfg);
        assert_eq!(buy_report.points.len(), buy_ltf.len());
        assert!(
            buy_report.points.iter().any(|p| p.diamond_up),
            "expected adaptive volatility diamond_up during oversold momentum rebound"
        );
        assert!(
            buy_report
                .points
                .iter()
                .any(|p| p.tony_buy && p.waterfall_buy && p.is_synced && p.ltf_k < -20.0),
            "expected synced Waterfall Tony Buy signal in buy zone (< -20)"
        );
        assert!(
            buy_report
                .recent_signals
                .iter()
                .any(|s| s.direction == Side::Buy),
            "expected Side::Buy in recent_signals"
        );

        // Mirror scenario for Tony Sell:
        // - Bars 0..216: steady strong downtrend (2800 -> 2584) establishing EMA(200) above price and ADX(14) > 20
        // - Bars 216..220: initial bounce (+4.0/bar)
        // - Bars 220..234 (14 bars): compressed relief grind (+1.0/bar) below EMA(200) driving StochRSI K & D to +50
        // - Bar 234: sharp -3.2 rollover candle dropping both 3-SMA StochRSI K (~ +31) and Will%R(14) (~ +30) into <= 3pt Surgical Sync
        //            with Adaptive Volatility Diamond Down + K/D Bear Cross inside Sell Zone (> +20)!
        let mut sell_ltf = Vec::with_capacity(245);
        let mut spx = 2800.0;
        for i in 0..245 {
            let next_px = if i < 216 {
                spx - 1.0 - ((i % 3) as f64 - 1.0) * 0.15
            } else if i < 220 {
                spx + 4.0
            } else if i < 234 {
                spx + 1.0
            } else if i == 234 {
                spx - 3.2
            } else {
                spx - 1.8
            };
            let hi = spx.max(next_px) + 0.35;
            let lo = spx.min(next_px) - 0.35;
            sell_ltf.push(mk_bar(
                Timeframe::M5,
                i,
                base_ms,
                (spx, hi, lo, next_px),
                500,
            ));
            spx = next_px;
        }

        let mut sell_h1 = Vec::new();
        for h in 0..25 {
            let c = if h < 20 {
                2780.0 - (h as f64) * 8.0
            } else {
                2620.0 + ((h - 20) as f64) * 5.0
            };
            sell_h1.push(mk_bar(
                Timeframe::H1,
                h,
                base_ms - 5 * 3_600_000,
                (c + 2.0, c + 4.0, c - 3.0, c),
                4000,
            ));
        }

        let mut sell_h4 = Vec::new();
        for h in 0..16 {
            let c = match h {
                0..=8 => 2800.0 - (h as f64) * 12.0,
                9..=11 => 2692.0 + ((h - 8) as f64) * 10.0,
                _ => 2718.0 - ((h - 11) as f64) * 9.0,
            };
            sell_h4.push(mk_bar(
                Timeframe::H4,
                h,
                base_ms - 48 * 3_600_000,
                (c + 3.0, c + 5.0, c - 5.0, c),
                15_000,
            ));
        }

        let sell_report = evaluate_tony_apex_vfi(&sell_ltf, &sell_h1, &sell_h4, &cfg);
        assert!(
            sell_report.points.iter().any(|p| p.diamond_down),
            "expected adaptive volatility diamond_down during overbought momentum rollover"
        );
        assert!(
            sell_report
                .points
                .iter()
                .any(|p| p.tony_sell && p.waterfall_sell && p.is_synced && p.ltf_k > 20.0),
            "expected synced Waterfall Tony Sell signal in sell zone (> +20)"
        );
        assert!(
            sell_report
                .recent_signals
                .iter()
                .any(|s| s.direction == Side::Sell),
            "expected Side::Sell in recent_signals"
        );

        // Flat zero-range check sanity
        let flat = vec![
            Candle {
                symbol: "XAUUSD".into(),
                timeframe: Timeframe::M5,
                open_time_ms: base_ms,
                close_time_ms: base_ms + 300_000,
                open: dec!(2650.00),
                high: dec!(2650.00),
                low: dec!(2650.00),
                close: dec!(2650.00),
                volume: dec!(0),
                spread_ticks: 0,
                is_closed: true,
                source: "FLAT".into(),
                is_synthetic: true,
            };
            5
        ];
        let flat_rep = evaluate_tony_apex_vfi(&flat, &[], &[], &cfg);
        assert_eq!(flat_rep.points.len(), 5);
    }
}
