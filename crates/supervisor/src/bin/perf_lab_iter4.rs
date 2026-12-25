//! Karpathy Iteration 4 Performance Lab (`EXP-011` & `EXP-012`).
//!
//! Empirically measures:
//! - `EXP-011`: Sequential vs Rayon multi-core parallel 5-instrument cross-asset backtest sweep
//!   (5 x 10,000 = 50,000 M5 bars, 80% research partition, 20% holdout sealed, exact p-values + BH-FDR).
//! - `EXP-012`: `TRDYCOL2` binary columnar Struct-of-Arrays encode/decode with 64-bit unrolled
//!   frame checksum (preserving header `dataset_sha256`) vs `serde_json` on 100,000 OHLCV bars.

use rust_decimal_macros::dec;
use std::collections::HashMap;
use std::time::Instant;
use traddy_domain::{Timeframe, WaveConfig};
use traddy_market_data::{generate_synthetic_icc_dataset, ColumnarBars, MarketDigitalTwin};
use traddy_supervisor::ralph::{run_cross_asset_sweep, run_cross_asset_sweep_sequential};

fn main() {
    // --- EXP-011: 5 x 10,000-bar cross-asset sweep (Sequential vs Rayon Parallel) ---
    let mut twins = HashMap::new();
    for (sym, px, seed) in [
        ("XAUUSD", dec!(2650.00), 42u64),
        ("XAGUSD", dec!(31.40), 77u64),
        ("MNQ", dec!(21150.00), 108u64),
        ("US30", dec!(43850.00), 204u64),
        ("USDJPY", dec!(153.40), 309u64),
    ] {
        let bars = generate_synthetic_icc_dataset(sym, px, 10_000, seed);
        twins.insert(sym.to_string(), MarketDigitalTwin::new(sym, bars, seed).unwrap());
    }
    let cfg = WaveConfig {
        require_approved_rules: true,
        require_closed_bars: true,
        allow_wick_only_break: false,
        indication_minutes: 15,
        confirmation_minutes: 5,
        enforce_session_windows: true,
    };

    // Warmup Rayon threadpool
    let _ = run_cross_asset_sweep(&twins, &cfg);

    let mut seq_ms_runs = Vec::new();
    let mut par_ms_runs = Vec::new();
    let mut seq_last = Vec::new();
    let mut par_last = Vec::new();
    for _ in 0..5 {
        let t0 = Instant::now();
        seq_last = run_cross_asset_sweep_sequential(&twins, &cfg);
        seq_ms_runs.push(t0.elapsed().as_secs_f64() * 1000.0);

        let t1 = Instant::now();
        par_last = run_cross_asset_sweep(&twins, &cfg);
        par_ms_runs.push(t1.elapsed().as_secs_f64() * 1000.0);
    }
    let bit_identical =
        serde_json::to_string(&seq_last).unwrap() == serde_json::to_string(&par_last).unwrap();
    seq_ms_runs.sort_by(|a, b| a.total_cmp(b));
    par_ms_runs.sort_by(|a, b| a.total_cmp(b));
    let seq_median_ms = seq_ms_runs[seq_ms_runs.len() / 2];
    let par_median_ms = par_ms_runs[par_ms_runs.len() / 2];
    let speedup_x = seq_median_ms / par_median_ms.max(1e-6);

    // --- EXP-012: 100,000-bar TRDYCOL2 binary columnar vs serde_json ---
    let bars_100k = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 100_000, 42);
    let col = ColumnarBars::from_candles("XAUUSD", Timeframe::M5, &bars_100k);

    let t_json_enc = Instant::now();
    let json_bytes = serde_json::to_vec(&col).unwrap();
    let json_enc_ms = t_json_enc.elapsed().as_secs_f64() * 1000.0;

    let t_json_dec = Instant::now();
    let _json_col: ColumnarBars = serde_json::from_slice(&json_bytes).unwrap();
    let json_dec_ms = t_json_dec.elapsed().as_secs_f64() * 1000.0;

    let t_bin_enc = Instant::now();
    let bin_bytes = col.to_binary_bytes();
    let bin_enc_ms = t_bin_enc.elapsed().as_secs_f64() * 1000.0;

    let t_bin_dec = Instant::now();
    let decoded = ColumnarBars::from_binary_bytes(&bin_bytes).unwrap();
    let bin_dec_ms = t_bin_dec.elapsed().as_secs_f64() * 1000.0;

    assert_eq!(decoded.dataset_sha256, col.dataset_sha256);
    assert_eq!(decoded.len(), 100_000);

    // --- EXP-017: 100,000-bar Standard Apache Arrow IPC (ARROW1) & Apache Parquet (Snappy PAR1) ---
    let t_arrow_enc = Instant::now();
    let arrow_bytes = col.to_arrow_ipc_bytes().unwrap();
    let arrow_enc_ms = t_arrow_enc.elapsed().as_secs_f64() * 1000.0;

    let t_arrow_dec = Instant::now();
    let dec_arrow = ColumnarBars::from_arrow_ipc_bytes(&arrow_bytes).unwrap();
    let arrow_dec_ms = t_arrow_dec.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(dec_arrow.dataset_sha256, col.dataset_sha256);
    assert_eq!(dec_arrow.len(), 100_000);

    let t_pq_enc = Instant::now();
    let pq_bytes = col.to_parquet_bytes().unwrap();
    let pq_enc_ms = t_pq_enc.elapsed().as_secs_f64() * 1000.0;

    let t_pq_dec = Instant::now();
    let dec_pq = ColumnarBars::from_parquet_bytes(&pq_bytes).unwrap();
    let pq_dec_ms = t_pq_dec.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(dec_pq.dataset_sha256, col.dataset_sha256);
    assert_eq!(dec_pq.len(), 100_000);

    let report = serde_json::json!({
        "exp_011_parallel_cross_asset": {
            "total_bars_evaluated": 40_000,
            "instruments": 5,
            "bit_identical": bit_identical,
            "sequential_median_ms": (seq_median_ms * 100.0).round() / 100.0,
            "rayon_parallel_median_ms": (par_median_ms * 100.0).round() / 100.0,
            "speedup_x": (speedup_x * 100.0).round() / 100.0,
            "parallel_bars_per_sec": (40_000.0 / (par_median_ms / 1000.0)).round()
        },
        "exp_012_binary_columnar_100k": {
            "bars": 100_000,
            "json_bytes": json_bytes.len(),
            "binary_trdycol2_bytes": bin_bytes.len(),
            "size_reduction_pct": (((1.0 - (bin_bytes.len() as f64 / json_bytes.len() as f64)) * 10000.0).round() / 100.0),
            "json_encode_ms": (json_enc_ms * 100.0).round() / 100.0,
            "binary_encode_ms": (bin_enc_ms * 100.0).round() / 100.0,
            "encode_speedup_x": ((json_enc_ms / bin_enc_ms.max(1e-6)) * 100.0).round() / 100.0,
            "json_decode_ms": (json_dec_ms * 100.0).round() / 100.0,
            "binary_decode_with_checksum_ms": (bin_dec_ms * 100.0).round() / 100.0,
            "decode_speedup_x": ((json_dec_ms / bin_dec_ms.max(1e-6)) * 100.0).round() / 100.0,
            "binary_decode_throughput_mb_s": (((bin_bytes.len() as f64 / (1024.0 * 1024.0)) / (bin_dec_ms / 1000.0)) * 100.0).round() / 100.0
        },
        "exp_017_arrow_parquet_100k": {
            "bars": 100_000,
            "json_bytes": json_bytes.len(),
            "arrow_ipc_bytes": arrow_bytes.len(),
            "parquet_snappy_bytes": pq_bytes.len(),
            "arrow_vs_json_reduction_pct": (((1.0 - (arrow_bytes.len() as f64 / json_bytes.len() as f64)) * 10000.0).round() / 100.0),
            "parquet_vs_json_reduction_pct": (((1.0 - (pq_bytes.len() as f64 / json_bytes.len() as f64)) * 10000.0).round() / 100.0),
            "arrow_encode_ms": (arrow_enc_ms * 100.0).round() / 100.0,
            "arrow_decode_ms": (arrow_dec_ms * 100.0).round() / 100.0,
            "parquet_encode_ms": (pq_enc_ms * 100.0).round() / 100.0,
            "parquet_decode_ms": (pq_dec_ms * 100.0).round() / 100.0,
            "parquet_decode_throughput_mb_s": (((pq_bytes.len() as f64 / (1024.0 * 1024.0)) / (pq_dec_ms / 1000.0)) * 100.0).round() / 100.0
        }
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}

