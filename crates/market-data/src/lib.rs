//! Immutable Market Data Infrastructure & Market Digital Twin.
//!
//! Provides:
//! - Arrow-compatible Struct-of-Arrays (`ColumnarBars`) for zero-copy high-FPS slicing and analytics
//! - Immutable SHA-256 dataset hashing and data-quality validation (gaps, duplicates, staleness,
//!   cross-source disagreement, contract rollover alerts)
//! - `MarketDigitalTwin`: virtual clock with pause, seek, step, checkpoint/restore, multi-TF sync,
//!   and guaranteed hidden-future enforcement (no future bar or economic revision leakage!)
//! - Deterministic seeded synthetic multi-regime dataset generator explicitly flagged `is_synthetic: true`.

use arrow_array::{Array, Float64Array, Int64Array, RecordBatch};
use arrow_ipc::reader::FileReader as ArrowFileReader;
use arrow_ipc::writer::FileWriter as ArrowFileWriter;
use arrow_schema::{DataType, Field, Schema};
use bytes::Bytes;
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;
use parquet::arrow::ArrowWriter;
use parquet::basic::Compression;
use parquet::file::properties::WriterProperties;
use rand::Rng;
use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;
use rust_decimal::prelude::ToPrimitive;
use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Cursor;
use std::sync::Arc;
use thiserror::Error;
use traddy_domain::{Candle, InstrumentRegistry, InstrumentSpec, Quote, Timeframe};

pub mod live_feeds;
pub use live_feeds::*;

#[derive(Debug, Error)]
pub enum MarketDataError {
    #[error("dataset integrity error: {0}")]
    Integrity(String),
    #[error("no data available for symbol {0} timeframe {1:?}")]
    NotFound(String, Timeframe),
}

/// Zero-copy friendly columnar OHLCV arrays with native Apache Arrow IPC (`ARROW1`),
/// Snappy-compressed Apache Parquet (`PAR1`), and fast internal binary (`TRDYCOL2`) codecs.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnarBars {
    pub symbol: String,
    pub timeframe: Timeframe,
    pub open_times_ms: Vec<i64>,
    pub close_times_ms: Vec<i64>,
    pub opens: Vec<f64>,
    pub highs: Vec<f64>,
    pub lows: Vec<f64>,
    pub closes: Vec<f64>,
    pub volumes: Vec<f64>,
    pub dataset_sha256: String,
    pub is_synthetic: bool,
}

impl ColumnarBars {
    pub fn from_candles(symbol: &str, timeframe: Timeframe, candles: &[Candle]) -> Self {
        let n = candles.len();
        let mut open_times_ms = Vec::with_capacity(n);
        let mut close_times_ms = Vec::with_capacity(n);
        let mut opens = Vec::with_capacity(n);
        let mut highs = Vec::with_capacity(n);
        let mut lows = Vec::with_capacity(n);
        let mut closes = Vec::with_capacity(n);
        let mut volumes = Vec::with_capacity(n);
        let mut hasher = Sha256::new();
        let mut is_synthetic = false;

        for c in candles {
            open_times_ms.push(c.open_time_ms);
            close_times_ms.push(c.close_time_ms);
            opens.push(c.open.to_f64().unwrap_or(0.0));
            highs.push(c.high.to_f64().unwrap_or(0.0));
            lows.push(c.low.to_f64().unwrap_or(0.0));
            closes.push(c.close.to_f64().unwrap_or(0.0));
            volumes.push(c.volume.to_f64().unwrap_or(0.0));
            is_synthetic |= c.is_synthetic;

            hasher.update(c.open_time_ms.to_le_bytes());
            hasher.update(c.close_time_ms.to_le_bytes());
            hasher.update(c.open.to_string().as_bytes());
            hasher.update(c.high.to_string().as_bytes());
            hasher.update(c.low.to_string().as_bytes());
            hasher.update(c.close.to_string().as_bytes());
        }

        Self {
            symbol: symbol.to_string(),
            timeframe,
            open_times_ms,
            close_times_ms,
            opens,
            highs,
            lows,
            closes,
            volumes,
            dataset_sha256: hex::encode(hasher.finalize()),
            is_synthetic,
        }
    }

    pub fn len(&self) -> usize {
        self.open_times_ms.len()
    }

    pub fn is_empty(&self) -> bool {
        self.open_times_ms.is_empty()
    }

    fn timeframe_from_ms(tf_ms: i64) -> Result<Timeframe, MarketDataError> {
        match tf_ms {
            60_000 => Ok(Timeframe::M1),
            300_000 => Ok(Timeframe::M5),
            900_000 => Ok(Timeframe::M15),
            1_800_000 => Ok(Timeframe::M30),
            3_600_000 => Ok(Timeframe::H1),
            14_400_000 => Ok(Timeframe::H4),
            86_400_000 => Ok(Timeframe::D1),
            other => Err(MarketDataError::Integrity(format!(
                "unknown timeframe duration_ms {other}"
            ))),
        }
    }

    /// Converts OHLCV columns into a standard Apache Arrow `RecordBatch` with provenance metadata.
    pub fn to_record_batch(&self) -> Result<RecordBatch, MarketDataError> {
        let mut meta = HashMap::new();
        meta.insert("traddy.symbol".into(), self.symbol.clone());
        meta.insert(
            "traddy.timeframe_ms".into(),
            self.timeframe.duration_ms().to_string(),
        );
        meta.insert("traddy.dataset_sha256".into(), self.dataset_sha256.clone());
        meta.insert("traddy.is_synthetic".into(), self.is_synthetic.to_string());

        let schema = Arc::new(Schema::new_with_metadata(
            vec![
                Field::new("open_time_ms", DataType::Int64, false),
                Field::new("close_time_ms", DataType::Int64, false),
                Field::new("open", DataType::Float64, false),
                Field::new("high", DataType::Float64, false),
                Field::new("low", DataType::Float64, false),
                Field::new("close", DataType::Float64, false),
                Field::new("volume", DataType::Float64, false),
            ],
            meta,
        ));

        RecordBatch::try_new(
            schema,
            vec![
                Arc::new(Int64Array::from(self.open_times_ms.clone())),
                Arc::new(Int64Array::from(self.close_times_ms.clone())),
                Arc::new(Float64Array::from(self.opens.clone())),
                Arc::new(Float64Array::from(self.highs.clone())),
                Arc::new(Float64Array::from(self.lows.clone())),
                Arc::new(Float64Array::from(self.closes.clone())),
                Arc::new(Float64Array::from(self.volumes.clone())),
            ],
        )
        .map_err(|e| MarketDataError::Integrity(format!("Arrow RecordBatch build error: {e}")))
    }

    fn from_record_batches(
        schema: &Schema,
        batches: &[RecordBatch],
    ) -> Result<Self, MarketDataError> {
        let meta = schema.metadata();
        let symbol = meta
            .get("traddy.symbol")
            .cloned()
            .unwrap_or_else(|| "UNKNOWN".into());
        let tf_ms: i64 = meta
            .get("traddy.timeframe_ms")
            .and_then(|v| v.parse().ok())
            .unwrap_or(300_000);
        let timeframe = Self::timeframe_from_ms(tf_ms)?;
        let dataset_sha256 = meta.get("traddy.dataset_sha256").cloned().unwrap_or_default();
        let is_synthetic = meta
            .get("traddy.is_synthetic")
            .map(|v| v == "true")
            .unwrap_or(false);

        let total_rows: usize = batches.iter().map(RecordBatch::num_rows).sum();
        let mut open_times_ms = Vec::with_capacity(total_rows);
        let mut close_times_ms = Vec::with_capacity(total_rows);
        let mut opens = Vec::with_capacity(total_rows);
        let mut highs = Vec::with_capacity(total_rows);
        let mut lows = Vec::with_capacity(total_rows);
        let mut closes = Vec::with_capacity(total_rows);
        let mut volumes = Vec::with_capacity(total_rows);

        for batch in batches {
            if batch.num_columns() < 7 {
                return Err(MarketDataError::Integrity(
                    "Arrow/Parquet batch has fewer than 7 OHLCV columns".into(),
                ));
            }
            let c_open_t = batch
                .column(0)
                .as_any()
                .downcast_ref::<Int64Array>()
                .ok_or_else(|| MarketDataError::Integrity("open_time_ms is not Int64".into()))?;
            let c_close_t = batch
                .column(1)
                .as_any()
                .downcast_ref::<Int64Array>()
                .ok_or_else(|| MarketDataError::Integrity("close_time_ms is not Int64".into()))?;
            let c_o = batch
                .column(2)
                .as_any()
                .downcast_ref::<Float64Array>()
                .ok_or_else(|| MarketDataError::Integrity("open is not Float64".into()))?;
            let c_h = batch
                .column(3)
                .as_any()
                .downcast_ref::<Float64Array>()
                .ok_or_else(|| MarketDataError::Integrity("high is not Float64".into()))?;
            let c_l = batch
                .column(4)
                .as_any()
                .downcast_ref::<Float64Array>()
                .ok_or_else(|| MarketDataError::Integrity("low is not Float64".into()))?;
            let c_c = batch
                .column(5)
                .as_any()
                .downcast_ref::<Float64Array>()
                .ok_or_else(|| MarketDataError::Integrity("close is not Float64".into()))?;
            let c_v = batch
                .column(6)
                .as_any()
                .downcast_ref::<Float64Array>()
                .ok_or_else(|| MarketDataError::Integrity("volume is not Float64".into()))?;

            if c_open_t.null_count() > 0 || c_c.null_count() > 0 {
                return Err(MarketDataError::Integrity(
                    "null values encountered in non-nullable OHLCV Arrow columns".into(),
                ));
            }
            open_times_ms.extend_from_slice(c_open_t.values());
            close_times_ms.extend_from_slice(c_close_t.values());
            opens.extend_from_slice(c_o.values());
            highs.extend_from_slice(c_h.values());
            lows.extend_from_slice(c_l.values());
            closes.extend_from_slice(c_c.values());
            volumes.extend_from_slice(c_v.values());
        }

        Ok(Self {
            symbol,
            timeframe,
            open_times_ms,
            close_times_ms,
            opens,
            highs,
            lows,
            closes,
            volumes,
            dataset_sha256,
            is_synthetic,
        })
    }

    /// Serializes to standard Apache Arrow IPC File Format (`ARROW1` header/footer, zero-copy compatible with DuckDB/Polars/PyArrow).
    pub fn to_arrow_ipc_bytes(&self) -> Result<Vec<u8>, MarketDataError> {
        let batch = self.to_record_batch()?;
        let mut out = Vec::new();
        {
            let mut writer = ArrowFileWriter::try_new(&mut out, &batch.schema())
                .map_err(|e| MarketDataError::Integrity(format!("Arrow IPC writer init: {e}")))?;
            writer
                .write(&batch)
                .map_err(|e| MarketDataError::Integrity(format!("Arrow IPC write: {e}")))?;
            writer
                .finish()
                .map_err(|e| MarketDataError::Integrity(format!("Arrow IPC finish: {e}")))?;
        }
        Ok(out)
    }

    /// Decodes a standard Apache Arrow IPC File (`ARROW1`), failing closed on corruption or schema mismatch.
    pub fn from_arrow_ipc_bytes(bytes: &[u8]) -> Result<Self, MarketDataError> {
        if bytes.len() < 12 || &bytes[0..6] != b"ARROW1" {
            return Err(MarketDataError::Integrity(
                "invalid Apache Arrow IPC magic header (expected ARROW1)".into(),
            ));
        }
        let cursor = Cursor::new(bytes);
        let reader = ArrowFileReader::try_new(cursor, None)
            .map_err(|e| MarketDataError::Integrity(format!("Arrow IPC reader error: {e}")))?;
        let schema = reader.schema();
        let mut batches = Vec::new();
        for batch_res in reader {
            let batch = batch_res
                .map_err(|e| MarketDataError::Integrity(format!("Arrow IPC batch decode: {e}")))?;
            batches.push(batch);
        }
        Self::from_record_batches(&schema, &batches)
    }

    /// Serializes to standard Snappy-compressed Apache Parquet (`PAR1` header/footer, DuckDB & Polars native).
    pub fn to_parquet_bytes(&self) -> Result<Vec<u8>, MarketDataError> {
        let batch = self.to_record_batch()?;
        let props = WriterProperties::builder()
            .set_compression(Compression::SNAPPY)
            .build();
        let mut out = Vec::new();
        {
            let mut writer = ArrowWriter::try_new(&mut out, batch.schema(), Some(props))
                .map_err(|e| MarketDataError::Integrity(format!("Parquet writer init: {e}")))?;
            writer
                .write(&batch)
                .map_err(|e| MarketDataError::Integrity(format!("Parquet write: {e}")))?;
            writer
                .close()
                .map_err(|e| MarketDataError::Integrity(format!("Parquet close: {e}")))?;
        }
        Ok(out)
    }

    /// Decodes a standard Apache Parquet file (`PAR1`), failing closed on corrupt footers or pages.
    pub fn from_parquet_bytes(bytes: &[u8]) -> Result<Self, MarketDataError> {
        if bytes.len() < 12 || &bytes[0..4] != b"PAR1" || &bytes[bytes.len() - 4..] != b"PAR1" {
            return Err(MarketDataError::Integrity(
                "invalid Apache Parquet magic header/footer (expected PAR1)".into(),
            ));
        }
        let builder = ParquetRecordBatchReaderBuilder::try_new(Bytes::from(bytes.to_vec()))
            .map_err(|e| MarketDataError::Integrity(format!("Parquet reader init: {e}")))?;
        let schema = builder.schema().clone();
        let reader = builder
            .build()
            .map_err(|e| MarketDataError::Integrity(format!("Parquet reader build: {e}")))?;
        let mut batches = Vec::new();
        for batch_res in reader {
            let batch = batch_res
                .map_err(|e| MarketDataError::Integrity(format!("Parquet batch decode: {e}")))?;
            batches.push(batch);
        }
        Self::from_record_batches(&schema, &batches)
    }

    /// Fast 4-way unrolled 64-bit frame integrity hash (detects single-bit corruption & truncation
    /// at >1 GB/s without paying ~31 ms pure-software SHA-256 per 5.6 MB buffer; cryptographic
    /// dataset provenance remains embedded in `dataset_sha256`).
    fn frame_checksum64(data: &[u8]) -> u64 {
        const P1: u64 = 0x9E37_79B1_85EB_CA87;
        const P2: u64 = 0xC2B2_AE3D_27D4_EB4F;
        const P3: u64 = 0x1656_67B1_9E37_79F9;
        let mut h0 = 0x6A09_E667_F3BC_C908u64;
        let mut h1 = 0xBB67_AE85_84CA_A73Bu64;
        let mut h2 = 0x3C6E_F372_FE94_F82Bu64;
        let mut h3 = 0xA54F_F53A_5F1D_36F1u64;

        let (chunks, rem) = data.as_chunks::<32>();
        for c in chunks {
            let w0 = u64::from_le_bytes(c[0..8].try_into().unwrap());
            let w1 = u64::from_le_bytes(c[8..16].try_into().unwrap());
            let w2 = u64::from_le_bytes(c[16..24].try_into().unwrap());
            let w3 = u64::from_le_bytes(c[24..32].try_into().unwrap());
            h0 = h0.wrapping_add(w0.wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1);
            h1 = h1.wrapping_add(w1.wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1);
            h2 = h2.wrapping_add(w2.wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1);
            h3 = h3.wrapping_add(w3.wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1);
        }
        let mut h = h0
            .rotate_left(1)
            .wrapping_add(h1.rotate_left(7))
            .wrapping_add(h2.rotate_left(12))
            .wrapping_add(h3.rotate_left(18))
            ^ (data.len() as u64);
        for &b in rem {
            h ^= (b as u64).wrapping_mul(P3);
            h = h.rotate_left(11).wrapping_mul(P1);
        }
        h ^= h >> 33;
        h = h.wrapping_mul(P2);
        h ^= h >> 29;
        h = h.wrapping_mul(P3);
        h ^ (h >> 32)
    }

    /// Serializes columnar Struct-of-Arrays OHLCV buffers into Traddy's compact internal little-endian
    /// binary snapshot format (`TRDYCOL2`). For standard cross-tool interchange with DuckDB, Polars,
    /// or PyArrow, use `to_arrow_ipc_bytes()` (`ARROW1`) or `to_parquet_bytes()` (`PAR1`).
    pub fn to_binary_bytes(&self) -> Vec<u8> {
        let n = self.len();
        let sym_bytes = self.symbol.as_bytes();
        let sha_bytes = self.dataset_sha256.as_bytes();
        let mut out = Vec::with_capacity(48 + sym_bytes.len() + sha_bytes.len() + n * 56);
        out.extend_from_slice(b"TRDYCOL2");
        out.extend_from_slice(&(sym_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(sym_bytes);
        out.extend_from_slice(&(self.timeframe.duration_ms()).to_le_bytes());
        out.push(u8::from(self.is_synthetic));
        out.extend_from_slice(&(sha_bytes.len() as u32).to_le_bytes());
        out.extend_from_slice(sha_bytes);
        out.extend_from_slice(&(n as u64).to_le_bytes());
        for &v in &self.open_times_ms {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.close_times_ms {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.opens {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.highs {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.lows {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.closes {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for &v in &self.volumes {
            out.extend_from_slice(&v.to_le_bytes());
        }
        let checksum = Self::frame_checksum64(&out);
        out.extend_from_slice(&checksum.to_le_bytes());
        out
    }

    /// Decodes a `TRDYCOL2` binary columnar snapshot, verifying the trailing 64-bit frame checksum
    /// before reading any column array (fails closed on truncation or bit-flip corruption).
    pub fn from_binary_bytes(bytes: &[u8]) -> Result<Self, MarketDataError> {
        if bytes.len() < 32 || &bytes[0..8] != b"TRDYCOL2" {
            return Err(MarketDataError::Integrity("invalid TRDYCOL2 magic header".into()));
        }
        let payload_len = bytes.len() - 8;
        let payload = &bytes[..payload_len];
        let expected = u64::from_le_bytes(bytes[payload_len..].try_into().unwrap());
        if Self::frame_checksum64(payload) != expected {
            return Err(MarketDataError::Integrity(
                "TRDYCOL2 frame checksum mismatch (corrupt columnar buffer)".into(),
            ));
        }

        let mut pos = 8usize;
        let take = |p: &mut usize, len: usize| -> Result<&[u8], MarketDataError> {
            let end = p
                .checked_add(len)
                .ok_or_else(|| MarketDataError::Integrity("TRDYCOL2 length overflow".into()))?;
            if end > payload.len() {
                return Err(MarketDataError::Integrity("truncated TRDYCOL2 payload".into()));
            }
            let slice = &payload[*p..end];
            *p = end;
            Ok(slice)
        };

        let sym_len = u32::from_le_bytes(take(&mut pos, 4)?.try_into().unwrap()) as usize;
        let symbol = String::from_utf8(take(&mut pos, sym_len)?.to_vec())
            .map_err(|_| MarketDataError::Integrity("invalid UTF-8 symbol".into()))?;
        let tf_ms = i64::from_le_bytes(take(&mut pos, 8)?.try_into().unwrap());
        let timeframe = Self::timeframe_from_ms(tf_ms)?;
        let is_synthetic = take(&mut pos, 1)?[0] != 0;
        let sha_len = u32::from_le_bytes(take(&mut pos, 4)?.try_into().unwrap()) as usize;
        let dataset_sha256 = String::from_utf8(take(&mut pos, sha_len)?.to_vec())
            .map_err(|_| MarketDataError::Integrity("invalid UTF-8 dataset_sha256".into()))?;
        let n_u64 = u64::from_le_bytes(take(&mut pos, 8)?.try_into().unwrap());
        let n = usize::try_from(n_u64)
            .map_err(|_| MarketDataError::Integrity("TRDYCOL2 row count overflow".into()))?;
        let col_bytes = n
            .checked_mul(8)
            .ok_or_else(|| MarketDataError::Integrity("TRDYCOL2 column byte-size overflow".into()))?;

        let read_i64_col = |p: &mut usize| -> Result<Vec<i64>, MarketDataError> {
            let raw = take(p, col_bytes)?;
            Ok(raw
                .as_chunks::<8>()
                .0
                .iter()
                .map(|&c| i64::from_le_bytes(c))
                .collect())
        };
        let read_f64_col = |p: &mut usize| -> Result<Vec<f64>, MarketDataError> {
            let raw = take(p, col_bytes)?;
            Ok(raw
                .as_chunks::<8>()
                .0
                .iter()
                .map(|&c| f64::from_le_bytes(c))
                .collect())
        };

        let open_times_ms = read_i64_col(&mut pos)?;
        let close_times_ms = read_i64_col(&mut pos)?;
        let opens = read_f64_col(&mut pos)?;
        let highs = read_f64_col(&mut pos)?;
        let lows = read_f64_col(&mut pos)?;
        let closes = read_f64_col(&mut pos)?;
        let volumes = read_f64_col(&mut pos)?;

        if pos != payload.len() {
            return Err(MarketDataError::Integrity(format!(
                "unexpected {} trailing bytes in TRDYCOL2 payload",
                payload.len() - pos
            )));
        }

        Ok(Self {
            symbol,
            timeframe,
            open_times_ms,
            close_times_ms,
            opens,
            highs,
            lows,
            closes,
            volumes,
            dataset_sha256,
            is_synthetic,
        })
    }
}

/// Immutable raw-ingest provenance manifest per `DATA_INFRASTRUCTURE.md`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawIngestManifest {
    pub dataset_id: String,
    pub symbol: String,
    pub timeframe: Timeframe,
    pub source: String,
    pub license_metadata: String,
    pub utc_offset_minutes: i32,
    pub exchange_tz: String,
    pub ingested_at_ms: i64,
    pub bar_count: usize,
    pub dataset_sha256: String,
    pub is_synthetic: bool,
    pub is_clean: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DataQualityReport {
    pub symbol: String,
    pub timeframe: Timeframe,
    pub bar_count: usize,
    pub duplicate_count: usize,
    pub gap_count: usize,
    pub unclosed_count: usize,
    pub non_monotonic_count: usize,
    pub invalid_ohlc_count: usize,
    pub rollover_jump_count: usize,
    pub rollover_jump_indices: Vec<usize>,
    pub staleness_ms: Option<i64>,
    pub is_stale: bool,
    pub cross_source_disagreement_bps: Option<f64>,
    pub cross_source_exceeded: bool,
    pub dataset_sha256: String,
    pub is_clean: bool,
}

pub fn validate_bar_series(candles: &[Candle]) -> DataQualityReport {
    validate_bar_series_with_options(candles, None, 0, 3.0, None, 25.0)
}

/// Full data-quality gate (`DATA_INFRASTRUCTURE.md`): detects OHLC corruption, unclosed bars,
/// duplicates, non-monotonic timestamps, intraday gaps, futures contract rollover price-jump gaps,
/// feed staleness, and cross-source price disagreement (fails closed when breached).
pub fn validate_bar_series_with_options(
    candles: &[Candle],
    now_ms: Option<i64>,
    max_age_ms: i64,
    rollover_jump_threshold_pct: f64,
    cross_source_quotes: Option<(&Quote, &Quote)>,
    max_disagreement_bps: f64,
) -> DataQualityReport {
    let symbol = candles.first().map(|c| c.symbol.clone()).unwrap_or_default();
    let timeframe = candles.first().map(|c| c.timeframe).unwrap_or(Timeframe::M5);
    let tf_ms = timeframe.duration_ms();
    let mut seen = HashSet::new();
    let mut duplicate_count = 0;
    let mut gap_count = 0;
    let mut unclosed_count = 0;
    let mut non_monotonic_count = 0;
    let mut invalid_ohlc_count = 0;
    let mut rollover_jump_indices = Vec::new();
    let mut prev_open: Option<i64> = None;
    let mut prev_close: Option<f64> = None;

    for (idx, c) in candles.iter().enumerate() {
        if c.validate().is_err() {
            invalid_ohlc_count += 1;
        }
        if !c.is_closed {
            unclosed_count += 1;
        }
        if !seen.insert(c.open_time_ms) {
            duplicate_count += 1;
        }
        if let Some(prev) = prev_open {
            if c.open_time_ms < prev {
                non_monotonic_count += 1;
            } else if c.open_time_ms - prev > tf_ms && c.open_time_ms - prev < 86_400_000 {
                // Ignore weekend closures (>24h), flag intraday bar gaps
                gap_count += 1;
            }
        }
        if let Some(pc) = prev_close {
            let cur_o = c.open.to_f64().unwrap_or(0.0);
            if pc > 0.0 && cur_o > 0.0 {
                let jump_pct = ((cur_o - pc).abs() / pc) * 100.0;
                if jump_pct >= rollover_jump_threshold_pct {
                    rollover_jump_indices.push(idx);
                }
            }
        }
        prev_open = Some(c.open_time_ms);
        prev_close = c.close.to_f64();
    }

    let staleness_ms = now_ms.and_then(|now| {
        candles
            .last()
            .map(|last| (now - last.close_time_ms).max(0))
    });
    let is_stale = staleness_ms.is_some_and(|age| max_age_ms > 0 && age > max_age_ms);

    let cross_source_disagreement_bps =
        cross_source_quotes.map(|(p, s)| cross_source_disagreement_bps(p, s));
    let cross_source_exceeded =
        cross_source_disagreement_bps.is_some_and(|bps| bps > max_disagreement_bps);

    let col = ColumnarBars::from_candles(&symbol, timeframe, candles);
    let is_clean = duplicate_count == 0
        && non_monotonic_count == 0
        && invalid_ohlc_count == 0
        && unclosed_count == 0
        && rollover_jump_indices.is_empty()
        && !is_stale
        && !cross_source_exceeded;

    DataQualityReport {
        symbol,
        timeframe,
        bar_count: candles.len(),
        duplicate_count,
        gap_count,
        unclosed_count,
        non_monotonic_count,
        invalid_ohlc_count,
        rollover_jump_count: rollover_jump_indices.len(),
        rollover_jump_indices,
        staleness_ms,
        is_stale,
        cross_source_disagreement_bps,
        cross_source_exceeded,
        dataset_sha256: col.dataset_sha256,
        is_clean,
    }
}

/// Checks cross-source price disagreement in basis points; fails closed if above threshold.
pub fn cross_source_disagreement_bps(primary: &Quote, secondary: &Quote) -> f64 {
    let p = primary.mid().to_f64().unwrap_or(0.0);
    let s = secondary.mid().to_f64().unwrap_or(0.0);
    if p <= 0.0 {
        return f64::INFINITY;
    }
    ((p - s).abs() / p) * 10_000.0
}

/// Resamples closed lower-timeframe candles strictly causally into a higher timeframe.
/// Only emits a higher-timeframe bar once its entire window has closed (`last_bar.close_time_ms >= bucket_end`).
pub fn resample_causal(bars: &[Candle], target_tf: Timeframe) -> Vec<Candle> {
    let dur = target_tf.duration_ms();
    let mut buckets: BTreeMap<i64, Vec<&Candle>> = BTreeMap::new();
    for b in bars.iter().filter(|b| b.is_closed) {
        let bucket_start = b.open_time_ms.div_euclid(dur) * dur;
        buckets.entry(bucket_start).or_default().push(b);
    }

    let mut out = Vec::new();
    for (bucket_start, group) in buckets {
        let bucket_end = bucket_start + dur;
        let last = match group.last() {
            Some(c) => c,
            None => continue,
        };
        let is_closed = last.close_time_ms >= bucket_end;
        let first = group[0];
        let mut high = first.high;
        let mut low = first.low;
        let mut volume = Decimal::ZERO;
        let mut max_spread = 0i64;
        for c in &group {
            if c.high > high {
                high = c.high;
            }
            if c.low < low {
                low = c.low;
            }
            volume += c.volume;
            max_spread = max_spread.max(c.spread_ticks);
        }
        out.push(Candle {
            symbol: first.symbol.clone(),
            timeframe: target_tf,
            open_time_ms: bucket_start,
            close_time_ms: bucket_end,
            open: first.open,
            high,
            low,
            close: last.close,
            volume,
            spread_ticks: max_spread,
            is_closed,
            source: first.source.clone(),
            is_synthetic: first.is_synthetic,
        });
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TwinCheckpoint {
    pub symbol: String,
    pub virtual_clock_ms: i64,
    pub cursor_index: usize,
    pub paused: bool,
    pub speed_multiplier: u32,
    pub seed: u64,
    pub dataset_sha256: String,
}

/// Market Digital Twin: virtual clock with hidden-future enforcement, pause/seek/step/checkpoint,
/// full causal multi-timeframe resampling (`M5/M15/M30/H1/H4/D1`), and instrument-aware spread quotes.
#[derive(Debug, Clone)]
pub struct MarketDigitalTwin {
    pub symbol: String,
    pub seed: u64,
    tick_size: Decimal,
    m5_bars: Vec<Candle>,
    m15_bars: Vec<Candle>,
    m30_bars: Vec<Candle>,
    h1_bars: Vec<Candle>,
    h4_bars: Vec<Candle>,
    d1_bars: Vec<Candle>,
    pub virtual_clock_ms: i64,
    pub cursor_index: usize,
    pub paused: bool,
    pub speed_multiplier: u32,
    pub dataset_sha256: String,
    m1_bars: Option<Vec<Candle>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarketTick {
    pub symbol: String,
    pub timestamp_ms: i64,
    pub bid: Decimal,
    pub ask: Decimal,
    pub last: Decimal,
    pub volume: Decimal,
    pub is_synthetic_subbar: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionWindowSpec {
    pub session: traddy_domain::SessionKind,
    pub timezone: String,
    pub start_local_hhmm: String,
    pub end_local_hhmm: String,
    pub dst_aware: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionCalendar {
    pub exchange_tz: String,
    pub dst_rule: String,
    pub windows: Vec<SessionWindowSpec>,
    pub weekend_close_et: String,
    pub weekend_reopen_et: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RolloverSchedule {
    pub symbol: String,
    pub daily_settlement_window_et: String,
    pub next_contract_expiry: Option<String>,
    pub continuous_only: bool,
    pub rollover_warning_note: String,
}

impl MarketDigitalTwin {
    pub fn new(symbol: &str, m5_bars: Vec<Candle>, seed: u64) -> Result<Self, MarketDataError> {
        if m5_bars.is_empty() {
            return Err(MarketDataError::NotFound(symbol.into(), Timeframe::M5));
        }
        let col = ColumnarBars::from_candles(symbol, Timeframe::M5, &m5_bars);
        let m15_bars = resample_causal(&m5_bars, Timeframe::M15);
        let m30_bars = resample_causal(&m5_bars, Timeframe::M30);
        let h1_bars = resample_causal(&m5_bars, Timeframe::H1);
        let h4_bars = resample_causal(&m5_bars, Timeframe::H4);
        let d1_bars = resample_causal(&m5_bars, Timeframe::D1);
        let tick_size = InstrumentRegistry::canonical()
            .resolve(symbol)
            .map(|spec| spec.tick_size)
            .unwrap_or(dec!(0.01));
        let initial_clock = m5_bars[0].close_time_ms;
        Ok(Self {
            symbol: symbol.into(),
            seed,
            tick_size,
            m5_bars,
            m15_bars,
            m30_bars,
            h1_bars,
            h4_bars,
            d1_bars,
            virtual_clock_ms: initial_clock,
            cursor_index: 0,
            paused: true,
            speed_multiplier: 1,
            dataset_sha256: col.dataset_sha256,
            m1_bars: None,
        })
    }

    /// Constructs a `MarketDigitalTwin` backed by genuine closed 1-minute bars, causally resampling
    /// M5/M15/M30/H1/H4/D1 so real 1-minute event studies (`ret_1m_bps: Some(...)`) work with zero fabrication!
    pub fn new_with_m1(symbol: &str, m1_bars: Vec<Candle>, seed: u64) -> Result<Self, MarketDataError> {
        if m1_bars.is_empty() {
            return Err(MarketDataError::NotFound(symbol.into(), Timeframe::M1));
        }
        let m5_bars = resample_causal(&m1_bars, Timeframe::M5);
        if m5_bars.is_empty() {
            return Err(MarketDataError::NotFound(symbol.into(), Timeframe::M5));
        }
        let mut twin = Self::new(symbol, m5_bars, seed)?;
        twin.m1_bars = Some(m1_bars);
        Ok(twin)
    }

    /// Constructs a live `MarketDigitalTwin` positioned at the latest closed M5 bar while preserving
    /// native extended-history `H1`/`H4` (`60d`) and `D1` (`1y`) bars from a `LiveSymbolMtfBundle`.
    pub fn from_live_mtf_bundle(
        bundle: &live_feeds::LiveSymbolMtfBundle,
        seed: u64,
    ) -> Result<Self, MarketDataError> {
        if bundle.m5_bars.is_empty() {
            return Err(MarketDataError::NotFound(
                bundle.symbol.clone(),
                Timeframe::M5,
            ));
        }
        let col = ColumnarBars::from_candles(&bundle.symbol, Timeframe::M5, &bundle.m5_bars);
        let m15_bars = if bundle.m15_bars.is_empty() {
            resample_causal(&bundle.m5_bars, Timeframe::M15)
                .into_iter()
                .filter(|b| b.is_closed)
                .collect()
        } else {
            bundle.m15_bars.clone()
        };
        let m30_bars = if bundle.m30_bars.is_empty() {
            resample_causal(&bundle.m5_bars, Timeframe::M30)
                .into_iter()
                .filter(|b| b.is_closed)
                .collect()
        } else {
            bundle.m30_bars.clone()
        };
        let h1_bars = if bundle.h1_bars.is_empty() {
            resample_causal(&bundle.m5_bars, Timeframe::H1)
                .into_iter()
                .filter(|b| b.is_closed)
                .collect()
        } else {
            bundle.h1_bars.clone()
        };
        let h4_bars = if bundle.h4_bars.is_empty() {
            resample_causal(&h1_bars, Timeframe::H4)
                .into_iter()
                .filter(|b| b.is_closed)
                .collect()
        } else {
            bundle.h4_bars.clone()
        };
        let d1_bars = if bundle.d1_bars.is_empty() {
            resample_causal(&h1_bars, Timeframe::D1)
                .into_iter()
                .filter(|b| b.is_closed)
                .collect()
        } else {
            bundle.d1_bars.clone()
        };
        let tick_size = InstrumentRegistry::canonical()
            .resolve(&bundle.symbol)
            .map(|spec| spec.tick_size)
            .unwrap_or(dec!(0.01));
        let last_idx = bundle.m5_bars.len() - 1;
        let live_clock = bundle.m5_bars[last_idx].close_time_ms;
        Ok(Self {
            symbol: bundle.symbol.clone(),
            seed,
            tick_size,
            m5_bars: bundle.m5_bars.clone(),
            m15_bars,
            m30_bars,
            h1_bars,
            h4_bars,
            d1_bars,
            virtual_clock_ms: live_clock,
            cursor_index: last_idx,
            paused: true,
            speed_multiplier: 1,
            dataset_sha256: col.dataset_sha256,
            m1_bars: None,
        })
    }

    pub fn has_m1_bars(&self) -> bool {
        self.m1_bars.as_ref().is_some_and(|v| !v.is_empty())
    }

    /// Returns genuine closed 1-minute bars up to `virtual_clock_ms` ONLY when M1 bars are loaded.
    pub fn visible_m1_bars(&self) -> Option<Vec<Candle>> {
        self.m1_bars.as_ref().map(|bars| {
            bars.iter()
                .filter(|b| b.is_closed && b.close_time_ms <= self.virtual_clock_ms)
                .cloned()
                .collect()
        })
    }

    /// Returns a deterministic 4-tick sub-bar OHLC path (O -> L/H -> H/L -> C) for the current closed bar,
    /// explicitly flagged `is_synthetic_subbar: true`.
    pub fn current_bar_ticks(&self) -> Vec<MarketTick> {
        let bar = &self.m5_bars[self.cursor_index];
        let half_spread = (Decimal::from(bar.spread_ticks.max(1)) * self.tick_size) / dec!(2);
        let dur = (bar.close_time_ms - bar.open_time_ms).max(4);
        let step = dur / 4;
        let path = if bar.close >= bar.open {
            [bar.open, bar.low, bar.high, bar.close]
        } else {
            [bar.open, bar.high, bar.low, bar.close]
        };
        let q_vol = (bar.volume / dec!(4)).round_dp(2);
        path.iter()
            .enumerate()
            .map(|(i, &px)| MarketTick {
                symbol: self.symbol.clone(),
                timestamp_ms: bar.open_time_ms + step * ((i + 1) as i64),
                bid: px - half_spread,
                ask: px + half_spread,
                last: px,
                volume: q_vol,
                is_synthetic_subbar: true,
            })
            .collect()
    }

    pub fn session_calendar() -> SessionCalendar {
        SessionCalendar {
            exchange_tz: "America/New_York".into(),
            dst_rule: "US DST (2nd Sunday March 02:00 -> 1st Sunday November 02:00)".into(),
            windows: vec![
                SessionWindowSpec {
                    session: traddy_domain::SessionKind::Asia,
                    timezone: "America/New_York".into(),
                    start_local_hhmm: "19:00".into(),
                    end_local_hhmm: "03:00".into(),
                    dst_aware: true,
                },
                SessionWindowSpec {
                    session: traddy_domain::SessionKind::LondonOpen,
                    timezone: "America/New_York".into(),
                    start_local_hhmm: "03:00".into(),
                    end_local_hhmm: "08:45".into(),
                    dst_aware: true,
                },
                SessionWindowSpec {
                    session: traddy_domain::SessionKind::NewYorkOpen,
                    timezone: "America/New_York".into(),
                    start_local_hhmm: "09:00".into(),
                    end_local_hhmm: "11:00".into(),
                    dst_aware: true,
                },
                SessionWindowSpec {
                    session: traddy_domain::SessionKind::LondonNyOverlap,
                    timezone: "America/New_York".into(),
                    start_local_hhmm: "11:00".into(),
                    end_local_hhmm: "12:00".into(),
                    dst_aware: true,
                },
            ],
            weekend_close_et: "Fri 17:00 America/New_York".into(),
            weekend_reopen_et: "Sun 18:00 America/New_York".into(),
        }
    }

    pub fn rollover_schedule(&self) -> RolloverSchedule {
        let reg = InstrumentRegistry::canonical();
        let spec = reg.resolve(&self.symbol).ok();
        RolloverSchedule {
            symbol: self.symbol.clone(),
            daily_settlement_window_et: "16:45-18:00 America/New_York (15:45-17:00 America/Chicago)".into(),
            next_contract_expiry: spec.and_then(|s| s.contract_expiry.clone()),
            continuous_only: spec.map(|s| s.continuous_only).unwrap_or(false),
            rollover_warning_note: "Prop firms (e.g., Topstep) require flat positions prior to 15:10 CT / 16:10 ET settlement.".into(),
        }
    }

    /// Seeks forward to the next bar belonging to `target_session` (DST-aware via `classify_session`).
    pub fn seek_session(&mut self, target_session: traddy_domain::SessionKind) -> Option<usize> {
        let start = (self.cursor_index + 1).min(self.m5_bars.len());
        let found = (start..self.m5_bars.len())
            .find(|&i| traddy_domain::classify_session(self.m5_bars[i].close_time_ms) == target_session)
            .or_else(|| {
                (0..self.m5_bars.len())
                    .find(|&i| traddy_domain::classify_session(self.m5_bars[i].close_time_ms) == target_session)
            });
        if let Some(idx) = found {
            self.seek_index(idx);
        }
        found
    }

    /// Seeks forward to the closed bar immediately preceding the next macro release timestamp > `virtual_clock_ms`.
    pub fn seek_next_news(&mut self, release_times_ms: &[i64]) -> Option<usize> {
        let next_ts = release_times_ms
            .iter()
            .copied()
            .filter(|&t| t > self.virtual_clock_ms)
            .min()?;
        let idx = self
            .m5_bars
            .partition_point(|b| b.close_time_ms < next_ts)
            .min(self.m5_bars.len().saturating_sub(1));
        self.seek_index(idx);
        Some(idx)
    }

    pub fn total_bars(&self) -> usize {
        self.m5_bars.len()
    }

    pub fn current_bar(&self) -> &Candle {
        &self.m5_bars[self.cursor_index]
    }

    pub fn pause(&mut self) {
        self.paused = true;
    }

    pub fn resume(&mut self) {
        self.paused = false;
    }

    pub fn set_speed(&mut self, speed: u32) {
        self.speed_multiplier = speed.clamp(1, 100);
    }

    /// Advances the virtual clock by `steps` 5m closed bars, returning the newly revealed bar.
    pub fn step(&mut self, steps: usize) -> Option<&Candle> {
        if self.cursor_index + steps < self.m5_bars.len() {
            self.cursor_index += steps;
            self.virtual_clock_ms = self.m5_bars[self.cursor_index].close_time_ms;
            Some(&self.m5_bars[self.cursor_index])
        } else {
            None
        }
    }

    /// Advances the virtual clock by up to `steps` 5m closed bars and returns every newly
    /// revealed closed bar in strict chronological order (used for replay order-book matching).
    pub fn step_collecting(&mut self, steps: usize) -> Vec<Candle> {
        if steps == 0 {
            return Vec::new();
        }
        let max_idx = self.m5_bars.len().saturating_sub(1);
        let target = (self.cursor_index + steps).min(max_idx);
        if target <= self.cursor_index {
            return Vec::new();
        }
        let revealed = self.m5_bars[(self.cursor_index + 1)..=target].to_vec();
        self.cursor_index = target;
        self.virtual_clock_ms = self.m5_bars[target].close_time_ms;
        revealed
    }

    /// Seeks to an exact bar index; hidden future bars strictly remain invisible.
    pub fn seek_index(&mut self, idx: usize) {
        let clamped = idx.min(self.m5_bars.len().saturating_sub(1));
        self.cursor_index = clamped;
        self.virtual_clock_ms = self.m5_bars[clamped].close_time_ms;
    }

    /// Seeks to the latest bar whose close_time_ms <= target_ms (used for multi-symbol clock sync).
    pub fn seek_timestamp(&mut self, target_ms: i64) {
        let idx = self
            .m5_bars
            .partition_point(|b| b.close_time_ms <= target_ms)
            .saturating_sub(1);
        self.seek_index(idx);
    }

    /// Synchronizes this twin's virtual clock to a shared multi-symbol timestamp without leaking future bars.
    pub fn synchronize_clock(&mut self, target_ms: i64) {
        self.seek_timestamp(target_ms);
    }

    pub fn checkpoint(&self) -> TwinCheckpoint {
        TwinCheckpoint {
            symbol: self.symbol.clone(),
            virtual_clock_ms: self.virtual_clock_ms,
            cursor_index: self.cursor_index,
            paused: self.paused,
            speed_multiplier: self.speed_multiplier,
            seed: self.seed,
            dataset_sha256: self.dataset_sha256.clone(),
        }
    }

    pub fn restore(&mut self, cp: &TwinCheckpoint) -> Result<(), MarketDataError> {
        if cp.dataset_sha256 != self.dataset_sha256 {
            return Err(MarketDataError::Integrity(
                "checkpoint dataset SHA-256 mismatch".into(),
            ));
        }
        self.seek_index(cp.cursor_index);
        self.paused = cp.paused;
        self.speed_multiplier = cp.speed_multiplier;
        Ok(())
    }

    /// STRICT HIDDEN-FUTURE VIEW: returns ONLY closed bars with `close_time_ms <= virtual_clock_ms`.
    /// Never misrepresents M5 bars as M1 when `m1_bars` is absent (ONT-04).
    /// Uses O(log N) `partition_point` over monotonically ordered bars.
    pub fn visible_bars(&self, tf: Timeframe) -> Vec<Candle> {
        let source: &[Candle] = match tf {
            Timeframe::M1 => match self.m1_bars.as_deref() {
                Some(m1) => m1,
                None => return Vec::new(),
            },
            Timeframe::M5 => &self.m5_bars,
            Timeframe::M15 => &self.m15_bars,
            Timeframe::M30 => &self.m30_bars,
            Timeframe::H1 => &self.h1_bars,
            Timeframe::H4 => &self.h4_bars,
            Timeframe::D1 => &self.d1_bars,
        };
        let end = source.partition_point(|b| b.close_time_ms <= self.virtual_clock_ms);
        source[..end]
            .iter()
            .filter(|b| b.is_closed)
            .cloned()
            .collect()
    }

    /// O(log N) zero-allocation accessor for the latest closed visible bar (replaces `.visible_bars().last()` clones in WS hot loops).
    pub fn latest_visible_bar(&self, tf: Timeframe) -> Option<&Candle> {
        let source: &[Candle] = match tf {
            Timeframe::M1 => self.m1_bars.as_deref()?,
            Timeframe::M5 => &self.m5_bars,
            Timeframe::M15 => &self.m15_bars,
            Timeframe::M30 => &self.m30_bars,
            Timeframe::H1 => &self.h1_bars,
            Timeframe::H4 => &self.h4_bars,
            Timeframe::D1 => &self.d1_bars,
        };
        let end = source.partition_point(|b| b.close_time_ms <= self.virtual_clock_ms);
        source[..end].iter().rev().find(|b| b.is_closed)
    }

    /// Computes an instrument-aware bid/ask quote directly from `bar.spread_ticks * tick_size / 2`.
    pub fn current_quote_with_spec(&self, inst: &InstrumentSpec) -> Quote {
        let bar = &self.m5_bars[self.cursor_index];
        let half_spread = (Decimal::from(bar.spread_ticks.max(1)) * inst.tick_size) / dec!(2);
        Quote {
            symbol: self.symbol.clone(),
            bid: bar.close - half_spread,
            ask: bar.close + half_spread,
            event_time_ms: bar.close_time_ms,
            ingestion_time_ms: bar.close_time_ms + 8,
            source: bar.source.clone(),
            is_synthetic: bar.is_synthetic,
        }
    }

    /// Instrument-aware quote derived from canonical tick size and bar spread ticks (never hardcoded 0.05).
    pub fn current_quote(&self) -> Quote {
        let bar = &self.m5_bars[self.cursor_index];
        let half_spread = (Decimal::from(bar.spread_ticks.max(1)) * self.tick_size) / dec!(2);
        Quote {
            symbol: self.symbol.clone(),
            bid: bar.close - half_spread,
            ask: bar.close + half_spread,
            event_time_ms: bar.close_time_ms,
            ingestion_time_ms: bar.close_time_ms + 8,
            source: bar.source.clone(),
            is_synthetic: bar.is_synthetic,
        }
    }

    /// Strictly slices off the final sealed holdout partition so research/backtest runs NEVER
    /// touch held-out bars (`TRADINGVIEW_VALIDATION.md` & `STRATEGY_EVOLUTION.md`).
    pub fn research_bars_excluding_holdout(&self, holdout_fraction: f64) -> &[Candle] {
        let frac = holdout_fraction.clamp(0.10, 0.35);
        let holdout_len = ((self.m5_bars.len() as f64) * frac) as usize;
        let research_end = self.m5_bars.len().saturating_sub(holdout_len).max(1);
        &self.m5_bars[..research_end]
    }

    pub fn all_m5_bars_for_sealed_audit(&self) -> &[Candle] {
        &self.m5_bars
    }
}

/// Deterministic seeded synthetic market generator for offline validation and replay.
/// Explicitly embeds realistic market regimes:
/// 1. Range / No-Trade Zone chop
/// 2. Wick-only liquidity sweeps (must be REJECTED by wave engine)
/// 3. Genuine ICC cycles: 15m body-close BOS Indication -> pullback to FVG -> 5m CHoCH Continuation during NY Open
///
/// Every bar is explicitly stamped `is_synthetic: true` and `source: "SYNTHETIC_TWIN_SEED_<seed>"`.
pub fn generate_synthetic_icc_dataset(
    symbol: &str,
    base_price: Decimal,
    num_m5_bars: usize,
    seed: u64,
) -> Vec<Candle> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    let source = format!("SYNTHETIC_TWIN_SEED_{seed}");
    // Start at 2026-11-02 12:00:00 UTC (07:00 EST -> immediately entering London/NY liquidity windows!)
    let start_ms: i64 = 1_793_620_800_000;
    let step_ms = Timeframe::M5.duration_ms();
    let mut bars = Vec::with_capacity(num_m5_bars);
    let mut price = base_price.to_f64().unwrap_or(2650.0);

    for i in 0..num_m5_bars {
        let open_time = start_ms + (i as i64) * step_ms;
        let close_time = open_time + step_ms;
        let cycle = i % 96;

        // Deterministic multi-regime drift:
        // 0..24: Range chop (No-Trade Zone)
        // 24..28: Wick-only sweep above range high then snap back (false break fixture)
        // 28..42: Genuine bullish impulse (creates 15m body-close BOS + bullish FVG!)
        // 42..54: Controlled correction into FVG discount zone
        // 54..72: Bullish continuation expansion (5m CHoCH + trend follow-through)
        // 72..96: Bearish distribution / pullback cycle
        let noise: f64 = rng.gen_range(-0.65..0.65);
        let (delta, extra_high_wick, extra_low_wick) = if cycle < 24 {
            ((cycle as f64 * 0.6).sin() * 0.4 + noise * 0.5, 0.4, 0.4)
        } else if cycle == 25 {
            // Classic wick-only liquidity sweep: big upper wick, bearish/flat close!
            (-0.3, 6.5, 0.3)
        } else if (28..42).contains(&cycle) {
            (2.1 + noise * 0.4, 0.6, 0.3)
        } else if (42..54).contains(&cycle) {
            (-1.25 + noise * 0.35, 0.4, 0.7)
        } else if (54..72).contains(&cycle) {
            (1.95 + noise * 0.45, 0.7, 0.35)
        } else {
            (-1.1 + noise * 0.5, 0.5, 0.6)
        };

        let open = price;
        let close = (open + delta).max(1.0);
        let high = open.max(close) + extra_high_wick + rng.gen_range(0.1..0.8);
        let low = (open.min(close) - extra_low_wick - rng.gen_range(0.1..0.8)).max(0.5);
        let volume = 120.0 + (delta.abs() * 65.0) + rng.gen_range(10.0..80.0);

        let to_dec = |v: f64| Decimal::new((v * 100.0).round() as i64, 2);
        bars.push(Candle {
            symbol: symbol.to_string(),
            timeframe: Timeframe::M5,
            open_time_ms: open_time,
            close_time_ms: close_time,
            open: to_dec(open),
            high: to_dec(high),
            low: to_dec(low),
            close: to_dec(close),
            volume: to_dec(volume),
            spread_ticks: 12,
            is_closed: true,
            source: source.clone(),
            is_synthetic: true,
        });
        price = close;
    }

    bars
}

/// Parses an external TradingView / MT4 / MT5 OHLCV CSV (`time,open,high,low,close[,volume]`).
/// Supports RFC3339 / ISO-8601 timestamps, `YYYY-MM-DD HH:MM:SS` UTC, Unix epoch seconds, and Unix milliseconds.
/// Stamps real exports `is_synthetic: false` (while keeping `FORMAT_TEST`/`SAMPLE_FIXTURE` labels `is_synthetic: true`)
/// and runs `validate_bar_series` for gap/duplicate/OHLC integrity.
pub fn parse_ohlcv_csv(
    symbol: &str,
    timeframe: Timeframe,
    csv_text: &str,
    source_label: &str,
) -> Result<(Vec<Candle>, DataQualityReport), MarketDataError> {
    use std::str::FromStr;

    let sym = symbol.trim().to_uppercase();
    if sym.is_empty() {
        return Err(MarketDataError::Integrity("symbol cannot be empty".into()));
    }
    let src = if source_label.trim().is_empty() {
        "USER_OHLCV_CSV".to_string()
    } else {
        source_label.trim().to_string()
    };
    let tf_ms = timeframe.duration_ms();
    let src_upper = src.to_uppercase();
    let is_sample_fixture =
        src_upper.contains("SAMPLE_FIXTURE") || src_upper.contains("FORMAT_TEST");
    let mut candles = Vec::new();
    let mut first_non_empty = true;

    for (line_idx, raw_line) in csv_text.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_lowercase();
        if first_non_empty {
            first_non_empty = false;
            if lower.starts_with("time")
                || lower.starts_with("date")
                || lower.contains("open,high,low,close")
            {
                continue;
            }
        }
        let cols: Vec<&str> = line
            .split(',')
            .map(|s| s.trim().trim_matches('"'))
            .collect();
        if cols.len() < 5 {
            return Err(MarketDataError::Integrity(format!(
                "CSV line {}: expected at least 5 columns (time,open,high,low,close), found {}",
                line_idx + 1,
                cols.len()
            )));
        }
        let open_time_ms = parse_timestamp_ms(cols[0]).ok_or_else(|| {
            MarketDataError::Integrity(format!(
                "CSV line {}: unparseable timestamp '{}'",
                line_idx + 1,
                cols[0]
            ))
        })?;
        let parse_dec = |col_idx: usize, field: &str| -> Result<Decimal, MarketDataError> {
            Decimal::from_str(cols[col_idx]).map_err(|_| {
                MarketDataError::Integrity(format!(
                    "CSV line {}: invalid {} '{}'",
                    line_idx + 1,
                    field,
                    cols[col_idx]
                ))
            })
        };
        let open = parse_dec(1, "open")?;
        let high = parse_dec(2, "high")?;
        let low = parse_dec(3, "low")?;
        let close = parse_dec(4, "close")?;
        let volume = if cols.len() >= 6 && !cols[5].is_empty() {
            parse_dec(5, "volume")?
        } else {
            Decimal::ZERO
        };

        let c = Candle {
            symbol: sym.clone(),
            timeframe,
            open_time_ms,
            close_time_ms: open_time_ms + tf_ms,
            open,
            high,
            low,
            close,
            volume,
            spread_ticks: 10,
            is_closed: true,
            source: src.clone(),
            is_synthetic: is_sample_fixture,
        };
        candles.push(c);
    }

    if candles.is_empty() {
        return Err(MarketDataError::Integrity(
            "OHLCV CSV contained zero valid bar rows".into(),
        ));
    }

    let report = validate_bar_series(&candles);
    Ok((candles, report))
}

fn parse_timestamp_ms(raw: &str) -> Option<i64> {
    if let Ok(num) = raw.parse::<i64>() {
        // Distinguish Unix seconds (~1e9..1e11) from Unix milliseconds (>= 1e12)
        return Some(if num.abs() < 100_000_000_000 {
            num * 1000
        } else {
            num
        });
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) {
        return Some(dt.timestamp_millis());
    }
    if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(raw, "%Y-%m-%d %H:%M:%S") {
        return Some(naive.and_utc().timestamp_millis());
    }
    if let Ok(naive) = chrono::NaiveDateTime::parse_from_str(raw, "%Y.%m.%d %H:%M") {
        return Some(naive.and_utc().timestamp_millis());
    }
    None
}

impl ColumnarBars {
    /// Converts Arrow/Parquet-decoded `ColumnarBars` back into canonical validated `Vec<Candle>`.
    pub fn to_candles(&self, source_label: &str) -> Result<Vec<Candle>, MarketDataError> {
        let mut out = Vec::with_capacity(self.len());
        for i in 0..self.len() {
            let to_dec = |v: f64, col: &str| -> Result<Decimal, MarketDataError> {
                Decimal::from_f64_retain(v)
                    .map(|d| d.round_dp(6))
                    .ok_or_else(|| MarketDataError::Integrity(format!("non-finite {col} at row {i}")))
            };
            let c = Candle {
                symbol: self.symbol.clone(),
                timeframe: self.timeframe,
                open_time_ms: self.open_times_ms[i],
                close_time_ms: self.close_times_ms[i],
                open: to_dec(self.opens[i], "open")?,
                high: to_dec(self.highs[i], "high")?,
                low: to_dec(self.lows[i], "low")?,
                close: to_dec(self.closes[i], "close")?,
                volume: to_dec(self.volumes[i].max(0.0), "volume")?,
                spread_ticks: 0,
                is_closed: true,
                source: source_label.to_string(),
                is_synthetic: self.is_synthetic,
            };
            c.validate()
                .map_err(|e| MarketDataError::Integrity(format!("row {i} invalid OHLCV: {e}")))?;
            out.push(c);
        }
        Ok(out)
    }

    /// Exports an analytical Snappy Parquet file including DST-aware `session` labels for DuckDB parity.
    fn to_duckdb_sql_parquet_bytes(&self) -> Result<Vec<u8>, MarketDataError> {
        let sessions: Vec<String> = self
            .close_times_ms
            .iter()
            .map(|&ts| format!("{:?}", traddy_domain::classify_session(ts)))
            .collect();
        let schema = Arc::new(Schema::new(vec![
            Field::new("open_time_ms", DataType::Int64, false),
            Field::new("close_time_ms", DataType::Int64, false),
            Field::new("open", DataType::Float64, false),
            Field::new("high", DataType::Float64, false),
            Field::new("low", DataType::Float64, false),
            Field::new("close", DataType::Float64, false),
            Field::new("volume", DataType::Float64, false),
            Field::new("session", DataType::Utf8, false),
        ]));
        let batch = RecordBatch::try_new(
            schema.clone(),
            vec![
                Arc::new(Int64Array::from(self.open_times_ms.clone())),
                Arc::new(Int64Array::from(self.close_times_ms.clone())),
                Arc::new(Float64Array::from(self.opens.clone())),
                Arc::new(Float64Array::from(self.highs.clone())),
                Arc::new(Float64Array::from(self.lows.clone())),
                Arc::new(Float64Array::from(self.closes.clone())),
                Arc::new(Float64Array::from(self.volumes.clone())),
                Arc::new(arrow_array::StringArray::from(sessions)),
            ],
        )
        .map_err(|e| MarketDataError::Integrity(format!("DuckDB Parquet batch error: {e}")))?;

        let mut buf = Vec::new();
        let props = WriterProperties::builder()
            .set_compression(Compression::SNAPPY)
            .build();
        let mut writer = ArrowWriter::try_new(&mut buf, schema, Some(props))
            .map_err(|e| MarketDataError::Integrity(format!("DuckDB Parquet writer init: {e}")))?;
        writer
            .write(&batch)
            .map_err(|e| MarketDataError::Integrity(format!("DuckDB Parquet write: {e}")))?;
        writer
            .close()
            .map_err(|e| MarketDataError::Integrity(format!("DuckDB Parquet close: {e}")))?;
        Ok(buf)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BarRevisionDetail {
    pub open_time_ms: i64,
    pub previous_close: String,
    pub revised_close: String,
    pub previous_volume: String,
    pub revised_volume: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BarRevisionReport {
    pub compared_bars: usize,
    pub revised_bar_count: usize,
    pub revision_clean: bool,
    pub revisions: Vec<BarRevisionDetail>,
}

/// Detects retroactive OHLCV bar revisions across two snapshots of closed bars (`DATA_INFRASTRUCTURE.md`).
pub fn detect_bar_revisions(previous: &[Candle], revised: &[Candle]) -> BarRevisionReport {
    let mut prev_map = HashMap::with_capacity(previous.len());
    for b in previous {
        if b.is_closed {
            prev_map.insert(b.open_time_ms, b);
        }
    }
    let mut compared_bars = 0usize;
    let mut revisions = Vec::new();
    for b in revised {
        if let Some(old) = prev_map.get(&b.open_time_ms) {
            compared_bars += 1;
            if old.open != b.open
                || old.high != b.high
                || old.low != b.low
                || old.close != b.close
                || old.volume != b.volume
            {
                revisions.push(BarRevisionDetail {
                    open_time_ms: b.open_time_ms,
                    previous_close: old.close.to_string(),
                    revised_close: b.close.to_string(),
                    previous_volume: old.volume.to_string(),
                    revised_volume: b.volume.to_string(),
                });
            }
        }
    }
    BarRevisionReport {
        compared_bars,
        revised_bar_count: revisions.len(),
        revision_clean: revisions.is_empty(),
        revisions,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuspectedSplitEvent {
    pub bar_index: usize,
    pub open_time_ms: i64,
    pub prev_close: f64,
    pub next_open: f64,
    pub implied_ratio: f64,
    pub suspected_action: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorporateActionSplitReport {
    pub checked_bars: usize,
    pub is_equity_or_etf: bool,
    pub suspected_split_count: usize,
    pub split_clean: bool,
    pub events: Vec<SuspectedSplitEvent>,
}

/// Detects unadjusted corporate-action stock/ETF splits (e.g., 2:1, 3:1, 4:1, 5:1, 10:1 or reverse splits)
/// where consecutive bar prices jump close to an integer split ratio (`DATA_INFRASTRUCTURE.md`).
pub fn detect_corporate_action_splits(
    candles: &[Candle],
    is_equity_or_etf: bool,
) -> CorporateActionSplitReport {
    if !is_equity_or_etf || candles.len() < 2 {
        return CorporateActionSplitReport {
            checked_bars: candles.len(),
            is_equity_or_etf,
            suspected_split_count: 0,
            split_clean: true,
            events: Vec::new(),
        };
    }
    const COMMON_RATIOS: [f64; 6] = [2.0, 3.0, 4.0, 5.0, 10.0, 20.0];
    let mut events = Vec::new();
    for i in 1..candles.len() {
        let prev_c = candles[i - 1].close.to_f64().unwrap_or(0.0);
        let next_o = candles[i].open.to_f64().unwrap_or(0.0);
        if prev_c <= 0.0 || next_o <= 0.0 {
            continue;
        }
        let ratio = (prev_c / next_o).max(next_o / prev_c);
        for &target in &COMMON_RATIOS {
            if (ratio - target).abs() / target <= 0.04 {
                let direction = if prev_c > next_o {
                    format!("{target:.0}:1 forward split (unadjusted)")
                } else {
                    format!("1:{target:.0} reverse split (unadjusted)")
                };
                events.push(SuspectedSplitEvent {
                    bar_index: i,
                    open_time_ms: candles[i].open_time_ms,
                    prev_close: prev_c,
                    next_open: next_o,
                    implied_ratio: (ratio * 1000.0).round() / 1000.0,
                    suspected_action: direction,
                });
                break;
            }
        }
    }
    CorporateActionSplitReport {
        checked_bars: candles.len(),
        is_equity_or_etf,
        suspected_split_count: events.len(),
        split_clean: events.is_empty(),
        events,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoricalSqlQueryResult {
    pub engine_used: String,
    pub duckdb_cli_detected: bool,
    pub query: String,
    pub columns: Vec<String>,
    pub row_count: usize,
    pub elapsed_ms: f64,
    pub rows: Vec<serde_json::Value>,
}

fn validate_readonly_select_sql(sql: &str) -> Result<String, MarketDataError> {
    let trimmed = sql.trim().trim_end_matches(';').trim();
    if trimmed.is_empty() {
        return Err(MarketDataError::Integrity("SQL query cannot be empty".into()));
    }
    if trimmed.contains(';') {
        return Err(MarketDataError::Integrity(
            "multiple SQL statements separated by ';' are forbidden".into(),
        ));
    }
    if trimmed.contains("--") || trimmed.contains("/*") || trimmed.contains("*/") {
        return Err(MarketDataError::Integrity(
            "SQL comments ('--', '/*', '*/') are forbidden in sandboxed read-only analytics".into(),
        ));
    }
    let normalized = trimmed.split_whitespace().collect::<Vec<_>>().join(" ");
    let upper = normalized.to_uppercase();
    if !(upper.starts_with("SELECT ") || upper.starts_with("WITH ")) {
        return Err(MarketDataError::Integrity(
            "only read-only SELECT / WITH queries are permitted".into(),
        ));
    }
    // Reject DuckDB replacement-scan filesystem/URL literals directly following FROM/JOIN
    if upper.contains("FROM '")
        || upper.contains("FROM \"/")
        || upper.contains("JOIN '")
        || upper.contains("JOIN \"/")
    {
        return Err(MarketDataError::Integrity(
            "direct filesystem/URL table literals are forbidden; query the in-memory `bars` table only".into(),
        ));
    }
    let lower = normalized.to_lowercase();
    for tok in lower.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')) {
        if tok.is_empty() {
            continue;
        }
        if tok.starts_with("pragma_")
            || matches!(
                tok,
                "drop"
                    | "delete"
                    | "insert"
                    | "update"
                    | "alter"
                    | "create"
                    | "attach"
                    | "detach"
                    | "pragma"
                    | "replace"
                    | "copy"
                    | "install"
                    | "load"
                    | "call"
                    | "set"
                    | "reset"
                    | "export"
                    | "import"
                    | "vacuum"
                    | "checkpoint"
                    | "execute"
                    | "prepare"
                    | "deallocate"
                    | "grant"
                    | "revoke"
                    | "merge"
                    | "truncate"
                    | "read_text"
                    | "read_blob"
                    | "read_csv"
                    | "read_csv_auto"
                    | "read_json"
                    | "read_json_auto"
                    | "read_ndjson"
                    | "read_ndjson_auto"
                    | "read_parquet"
                    | "read_xlsx"
                    | "glob"
                    | "sniff_csv"
                    | "parquet_scan"
                    | "parquet_metadata"
                    | "parquet_schema"
                    | "parquet_file_metadata"
                    | "parquet_kv_metadata"
                    | "sqlite_scan"
                    | "sqlite_attach"
                    | "postgres_scan"
                    | "mysql_scan"
                    | "iceberg_scan"
                    | "delta_scan"
                    | "httpfs"
                    | "getenv"
                    | "current_setting"
                    | "duckdb_settings"
                    | "duckdb_secrets"
                    | "duckdb_extensions"
                    | "duckdb_databases"
                    | "load_extension"
                    | "recursive"
                    | "zeroblob"
                    | "randomblob"
                    | "sqlite_master"
                    | "sqlite_schema"
                    | "sqlite_temp_master"
                    | "sqlite_temp_schema"
                    | "likely"
            )
        {
            return Err(MarketDataError::Integrity(format!(
                "forbidden SQL keyword or external table function detected: {tok}"
            )));
        }
    }
    Ok(normalized)
}

static DUCKDB_TMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static DUCKDB_AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

fn is_duckdb_cli_available() -> bool {
    *DUCKDB_AVAILABLE.get_or_init(|| {
        std::process::Command::new("duckdb")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    })
}

/// RAII private `0700` temp directory guaranteeing automatic cleanup of tenant Parquet query artifacts even on error/panic.
struct PrivateTempDir {
    path: std::path::PathBuf,
}

impl PrivateTempDir {
    fn create(prefix: &str) -> Result<Self, MarketDataError> {
        let seq = DUCKDB_TMP_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "{prefix}_{}_{}_{}",
            std::process::id(),
            seq,
            nanos
        ));
        std::fs::create_dir_all(&path)
            .map_err(|e| MarketDataError::Integrity(format!("private temp dir create failed: {e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700));
        }
        Ok(Self { path })
    }
}

impl Drop for PrivateTempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Executes read-only analytical SQL over a Parquet/Arrow-backed `ColumnarBars` dataset.
/// Uses native `duckdb` CLI in a private `0700` RAII temp dir with bounded memory/threads/timeout
/// (`enable_external_access = false`, `memory_limit = '256MB'`, `threads = 1`),
/// otherwise uses an embedded in-memory SQLite engine with single-transaction bulk load,
/// post-insert indexing, and a hard 2-second `progress_handler` abort guard.
pub fn run_historical_sql_query(
    bars: &ColumnarBars,
    sql: &str,
    max_rows: usize,
) -> Result<HistoricalSqlQueryResult, MarketDataError> {
    let clean_sql = validate_readonly_select_sql(sql)?;
    let max_rows = max_rows.clamp(1, 500);
    let t0 = std::time::Instant::now();

    if is_duckdb_cli_available() {
        let duckdb_pq_bytes = bars.to_duckdb_sql_parquet_bytes()?;
        let tmp_dir = PrivateTempDir::create("traddy_duckdb")?;
        let tmp_pq = tmp_dir.path.join("bars.parquet");
        if std::fs::write(&tmp_pq, &duckdb_pq_bytes).is_ok() {
            let escaped_path = tmp_pq.to_string_lossy().replace('\'', "''");
            let setup_sql = format!(
                "SET memory_limit = '256MB'; SET threads = 1; CREATE TEMP TABLE bars AS SELECT '{}' AS symbol, '{:?}' AS timeframe, open_time_ms, close_time_ms, open, high, low, close, volume, session, (high - low) AS bar_range, ABS(close - open) AS body_abs, (close >= open) AS is_bullish FROM read_parquet('{}'); SET enable_external_access = false; SET lock_configuration = true; SELECT * FROM ({}) AS _q LIMIT {};",
                bars.symbol.replace('\'', "''"),
                bars.timeframe,
                escaped_path,
                clean_sql,
                max_rows
            );
            let mut child = std::process::Command::new("duckdb")
                .args(["-json", "-c", &setup_sql])
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped())
                .spawn()
                .map_err(|e| MarketDataError::Integrity(format!("DuckDB spawn failed: {e}")))?;

            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let timed_out = loop {
                match child.try_wait() {
                    Ok(Some(_)) => break false,
                    Ok(None) => {
                        if std::time::Instant::now() >= deadline {
                            let _ = child.kill();
                            break true;
                        }
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                    Err(_) => break true,
                }
            };
            if timed_out {
                let _ = child.wait();
                return Err(MarketDataError::Integrity(
                    "DuckDB analytical query exceeded 5000ms sandbox timeout".into(),
                ));
            }
            if let Ok(o) = child.wait_with_output() {
                if o.status.success() {
                    if let Ok(rows) = serde_json::from_slice::<Vec<serde_json::Value>>(&o.stdout) {
                        let columns: Vec<String> = rows
                            .first()
                            .and_then(|r| r.as_object())
                            .map(|m| m.keys().cloned().collect())
                            .unwrap_or_default();
                        return Ok(HistoricalSqlQueryResult {
                            engine_used: "duckdb_native_parquet".into(),
                            duckdb_cli_detected: true,
                            query: clean_sql,
                            columns,
                            row_count: rows.len(),
                            elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
                            rows,
                        });
                    }
                } else {
                    let stderr = String::from_utf8_lossy(&o.stderr).trim().to_string();
                    return Err(MarketDataError::Integrity(format!(
                        "DuckDB read-only sandbox rejected query: {stderr}"
                    )));
                }
            }
        }
    }

    // Embedded in-memory SQL engine hydrated directly from Arrow-backed `ColumnarBars` inside a single transaction
    // (eliminating redundant Parquet encode/decode and per-row autocommit N+1 stalls).
    let conn = rusqlite::Connection::open_in_memory()
        .map_err(|e| MarketDataError::Integrity(format!("SQL engine init: {e}")))?;
    conn.execute_batch(
        "PRAGMA temp_store = MEMORY;
         CREATE TABLE bars (
            symbol TEXT NOT NULL,
            timeframe TEXT NOT NULL,
            open_time_ms INTEGER NOT NULL,
            close_time_ms INTEGER NOT NULL,
            open REAL NOT NULL,
            high REAL NOT NULL,
            low REAL NOT NULL,
            close REAL NOT NULL,
            volume REAL NOT NULL,
            session TEXT NOT NULL,
            bar_range REAL NOT NULL,
            body_abs REAL NOT NULL,
            is_bullish INTEGER NOT NULL
        );",
    )
    .map_err(|e| MarketDataError::Integrity(format!("SQL schema init: {e}")))?;

    conn.execute_batch("BEGIN IMMEDIATE;")
        .map_err(|e| MarketDataError::Integrity(format!("SQL tx begin: {e}")))?;
    {
        let mut ins = conn
            .prepare_cached(
                "INSERT INTO bars (symbol, timeframe, open_time_ms, close_time_ms, open, high, low, close, volume, session, bar_range, body_abs, is_bullish)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            )
            .map_err(|e| MarketDataError::Integrity(format!("SQL insert prep: {e}")))?;
        let tf_str = format!("{:?}", bars.timeframe);
        for i in 0..bars.len() {
            let sess = format!("{:?}", traddy_domain::classify_session(bars.close_times_ms[i]));
            let range = bars.highs[i] - bars.lows[i];
            let body = (bars.closes[i] - bars.opens[i]).abs();
            let bull = i64::from(bars.closes[i] >= bars.opens[i]);
            ins.execute(rusqlite::params![
                bars.symbol,
                tf_str,
                bars.open_times_ms[i],
                bars.close_times_ms[i],
                bars.opens[i],
                bars.highs[i],
                bars.lows[i],
                bars.closes[i],
                bars.volumes[i],
                sess,
                range,
                body,
                bull,
            ])
            .map_err(|e| MarketDataError::Integrity(format!("SQL insert row {i}: {e}")))?;
        }
    }
    conn.execute_batch(
        "COMMIT;
         CREATE INDEX idx_bars_time ON bars(open_time_ms);
         CREATE INDEX idx_bars_session ON bars(session);",
    )
    .map_err(|e| MarketDataError::Integrity(format!("SQL tx commit/index: {e}")))?;

    // Hard 2-second execution ceiling via SQLite progress_handler preventing DoS on malicious SQL expressions
    let query_deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    conn.progress_handler(10_000, Some(move || std::time::Instant::now() >= query_deadline));

    let wrapped_sql = format!("SELECT * FROM ({clean_sql}) LIMIT {max_rows}");
    let mut stmt = conn
        .prepare(&wrapped_sql)
        .map_err(|e| MarketDataError::Integrity(format!("SQL syntax error: {e}")))?;
    let columns: Vec<String> = stmt.column_names().into_iter().map(str::to_string).collect();
    let col_count = columns.len();
    let mut rows_out = Vec::new();
    let mut qrows = stmt
        .query([])
        .map_err(|e| MarketDataError::Integrity(format!("SQL execution error: {e}")))?;
    while let Some(r) = qrows
        .next()
        .map_err(|e| MarketDataError::Integrity(format!("SQL row fetch: {e}")))?
    {
        let mut obj = serde_json::Map::new();
        for (idx, col_name) in columns.iter().enumerate().take(col_count) {
            let val = match r.get_ref(idx) {
                Ok(rusqlite::types::ValueRef::Null) => serde_json::Value::Null,
                Ok(rusqlite::types::ValueRef::Integer(i)) => serde_json::json!(i),
                Ok(rusqlite::types::ValueRef::Real(f)) => serde_json::json!(f),
                Ok(rusqlite::types::ValueRef::Text(t)) => {
                    serde_json::json!(String::from_utf8_lossy(t).to_string())
                }
                Ok(rusqlite::types::ValueRef::Blob(b)) => serde_json::json!(hex::encode(b)),
                Err(_) => serde_json::Value::Null,
            };
            obj.insert(col_name.clone(), val);
        }
        rows_out.push(serde_json::Value::Object(obj));
    }

    Ok(HistoricalSqlQueryResult {
        engine_used: "embedded_sql_over_parquet_batches".into(),
        duckdb_cli_detected: is_duckdb_cli_available(),
        query: clean_sql,
        columns,
        row_count: rows_out.len(),
        elapsed_ms: (t0.elapsed().as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        rows: rows_out,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ColumnarFormatBenchmark {
    pub symbol: String,
    pub row_count: usize,
    pub parquet_bytes: usize,
    pub parquet_encode_ms: f64,
    pub parquet_decode_ms: f64,
    pub arrow_ipc_bytes: usize,
    pub arrow_ipc_encode_ms: f64,
    pub arrow_ipc_decode_ms: f64,
    pub trdycol2_bytes: usize,
    pub trdycol2_encode_ms: f64,
    pub trdycol2_decode_ms: f64,
}

/// Benchmarks real encode/decode throughput & byte footprints across Parquet (Snappy), Arrow IPC, and TRDYCOL2.
pub fn benchmark_columnar_formats(bars: &ColumnarBars) -> Result<ColumnarFormatBenchmark, MarketDataError> {
    let t0 = std::time::Instant::now();
    let pq = bars.to_parquet_bytes()?;
    let pq_enc = t0.elapsed().as_secs_f64() * 1000.0;
    let t1 = std::time::Instant::now();
    let _ = ColumnarBars::from_parquet_bytes(&pq)?;
    let pq_dec = t1.elapsed().as_secs_f64() * 1000.0;

    let t2 = std::time::Instant::now();
    let ipc = bars.to_arrow_ipc_bytes()?;
    let ipc_enc = t2.elapsed().as_secs_f64() * 1000.0;
    let t3 = std::time::Instant::now();
    let _ = ColumnarBars::from_arrow_ipc_bytes(&ipc)?;
    let ipc_dec = t3.elapsed().as_secs_f64() * 1000.0;

    let t4 = std::time::Instant::now();
    let col2 = bars.to_binary_bytes();
    let col2_enc = t4.elapsed().as_secs_f64() * 1000.0;
    let t5 = std::time::Instant::now();
    let _ = ColumnarBars::from_binary_bytes(&col2)?;
    let col2_dec = t5.elapsed().as_secs_f64() * 1000.0;

    let r3 = |v: f64| (v * 1000.0).round() / 1000.0;
    Ok(ColumnarFormatBenchmark {
        symbol: bars.symbol.clone(),
        row_count: bars.len(),
        parquet_bytes: pq.len(),
        parquet_encode_ms: r3(pq_enc),
        parquet_decode_ms: r3(pq_dec),
        arrow_ipc_bytes: ipc.len(),
        arrow_ipc_encode_ms: r3(ipc_enc),
        arrow_ipc_decode_ms: r3(ipc_dec),
        trdycol2_bytes: col2.len(),
        trdycol2_encode_ms: r3(col2_enc),
        trdycol2_decode_ms: r3(col2_dec),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digital_twin_never_leaks_future_bars_and_checkpoints_identically() {
        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 200, 42);
        let report = validate_bar_series(&bars);
        assert!(report.is_clean);
        assert_eq!(report.duplicate_count, 0);

        let mut twin = MarketDigitalTwin::new("XAUUSD", bars.clone(), 42).unwrap();
        twin.seek_index(50);
        let clock = twin.virtual_clock_ms;

        // Every visible M5, M15, H1 bar MUST have close_time_ms <= virtual_clock_ms
        for tf in [Timeframe::M5, Timeframe::M15, Timeframe::H1] {
            let vis = twin.visible_bars(tf);
            assert!(vis.iter().all(|b| b.is_closed && b.close_time_ms <= clock));
        }

        // Checkpoint -> advance -> restore yields bit-identical state
        let cp = twin.checkpoint();
        let vis_before = twin.visible_bars(Timeframe::M15);
        twin.step(25);
        assert_ne!(twin.cursor_index, cp.cursor_index);
        twin.restore(&cp).unwrap();
        assert_eq!(twin.cursor_index, cp.cursor_index);
        assert_eq!(twin.visible_bars(Timeframe::M15), vis_before);
    }

    #[test]
    fn identical_seed_produces_identical_dataset_hash() {
        let a = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 120, 7);
        let b = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 120, 7);
        assert_eq!(
            validate_bar_series(&a).dataset_sha256,
            validate_bar_series(&b).dataset_sha256
        );
    }

    #[test]
    fn ohlcv_csv_parser_ingests_real_tradingview_format_and_flags_corrupt_ohlc() {
        // Include a leading blank line before the header to verify Audit LOW-4 fix
        let clean_csv = "\n\
time,open,high,low,close,volume
2026-12-20T13:00:00Z,2650.00,2654.20,2649.10,2653.50,412
2026-12-20T13:05:00Z,2653.50,2657.00,2652.80,2656.40,518
1797772200,2656.40,2659.10,2655.90,2658.20,390
";
        let (bars, rep) =
            parse_ohlcv_csv("XAUUSD", Timeframe::M5, clean_csv, "TRADINGVIEW_EXPORT").unwrap();
        assert_eq!(bars.len(), 3);
        assert!(rep.is_clean);
        assert!(bars.iter().all(|b| !b.is_synthetic));
        assert_eq!(bars[0].source, "TRADINGVIEW_EXPORT");
        assert_eq!(bars[2].open_time_ms, 1_797_772_200_000);

        // Audit LOW-1 fix: sample format-test fixtures remain explicitly flagged synthetic
        let (sample_bars, _) =
            parse_ohlcv_csv("XAUUSD", Timeframe::M5, clean_csv, "FORMAT_TEST_SAMPLE").unwrap();
        assert!(sample_bars.iter().all(|b| b.is_synthetic));

        let dirty_csv = "time,open,high,low,close,volume\n2026-12-20T13:00:00Z,2650.00,2640.00,2649.00,2651.00,10\n";
        let (_, bad_rep) =
            parse_ohlcv_csv("XAUUSD", Timeframe::M5, dirty_csv, "DIRTY_TEST").unwrap();
        assert!(!bad_rep.is_clean);
        assert_eq!(bad_rep.invalid_ohlc_count, 1);
    }

    #[test]
    fn binary_columnar_codec_round_trips_and_detects_bit_flip_corruption() {
        let bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 256, 42);
        let col = ColumnarBars::from_candles("XAUUSD", Timeframe::M5, &bars);
        let encoded = col.to_binary_bytes();
        assert!(encoded.starts_with(b"TRDYCOL2"));

        let decoded = ColumnarBars::from_binary_bytes(&encoded).unwrap();
        assert_eq!(decoded.symbol, col.symbol);
        assert_eq!(decoded.timeframe, col.timeframe);
        assert_eq!(decoded.dataset_sha256, col.dataset_sha256);
        assert_eq!(decoded.open_times_ms, col.open_times_ms);
        assert_eq!(decoded.closes, col.closes);

        // Flip 1 bit inside payload -> 64-bit frame checksum MUST fail closed
        let mut corrupted = encoded.clone();
        corrupted[20] ^= 0x01;
        assert!(ColumnarBars::from_binary_bytes(&corrupted).is_err());

        // Crafted payload with unknown timeframe duration & valid recomputed checksum -> MUST fail closed
        let mut bad_tf = Vec::new();
        bad_tf.extend_from_slice(b"TRDYCOL2");
        bad_tf.extend_from_slice(&3u32.to_le_bytes());
        bad_tf.extend_from_slice(b"MNQ");
        bad_tf.extend_from_slice(&12_345i64.to_le_bytes()); // unknown timeframe
        bad_tf.push(1u8);
        bad_tf.extend_from_slice(&0u32.to_le_bytes());
        bad_tf.extend_from_slice(&0u64.to_le_bytes());
        let csum = ColumnarBars::frame_checksum64(&bad_tf);
        bad_tf.extend_from_slice(&csum.to_le_bytes());
        assert!(ColumnarBars::from_binary_bytes(&bad_tf).is_err());

        // Crafted overflow row count (u64::MAX) with valid recomputed checksum -> MUST fail closed without panic
        let mut bad_overflow = Vec::new();
        bad_overflow.extend_from_slice(b"TRDYCOL2");
        bad_overflow.extend_from_slice(&3u32.to_le_bytes());
        bad_overflow.extend_from_slice(b"MNQ");
        bad_overflow.extend_from_slice(&300_000i64.to_le_bytes());
        bad_overflow.push(1u8);
        bad_overflow.extend_from_slice(&0u32.to_le_bytes());
        bad_overflow.extend_from_slice(&u64::MAX.to_le_bytes());
        let csum2 = ColumnarBars::frame_checksum64(&bad_overflow);
        bad_overflow.extend_from_slice(&csum2.to_le_bytes());
        assert!(ColumnarBars::from_binary_bytes(&bad_overflow).is_err());
    }

    #[test]
    fn twin_uses_instrument_aware_spreads_all_timeframes_and_sealed_holdout_slicing() {
        let xag_bars = generate_synthetic_icc_dataset("XAGUSD", dec!(31.50), 400, 11);
        let mnq_bars = generate_synthetic_icc_dataset("MNQ", dec!(21000.00), 400, 11);
        let mut xag_twin = MarketDigitalTwin::new("XAGUSD", xag_bars, 11).unwrap();
        let mut mnq_twin = MarketDigitalTwin::new("MNQ", mnq_bars, 11).unwrap();

        xag_twin.seek_index(300);
        mnq_twin.synchronize_clock(xag_twin.virtual_clock_ms);
        assert_eq!(mnq_twin.virtual_clock_ms, xag_twin.virtual_clock_ms);

        // XAGUSD tick_size=0.001, spread_ticks=12 -> exact 0.012 spread (NOT hardcoded 0.10!)
        let xag_q = xag_twin.current_quote();
        assert_eq!(xag_q.spread(), dec!(0.012));

        // MNQ tick_size=0.25, spread_ticks=12 -> exact 3.00 spread
        let mnq_q = mnq_twin.current_quote();
        assert_eq!(mnq_q.spread(), dec!(3.00));

        // All timeframes strictly respect hidden-future barrier
        for tf in [
            Timeframe::M5,
            Timeframe::M15,
            Timeframe::M30,
            Timeframe::H1,
            Timeframe::H4,
            Timeframe::D1,
        ] {
            let vis = xag_twin.visible_bars(tf);
            assert!(vis.iter().all(|b| b.is_closed && b.close_time_ms <= xag_twin.virtual_clock_ms));
        }
        assert!(!xag_twin.visible_bars(Timeframe::M30).is_empty());
        assert!(!xag_twin.visible_bars(Timeframe::H4).is_empty());

        // step_collecting returns exact revealed sequence
        let revealed = xag_twin.step_collecting(4);
        assert_eq!(revealed.len(), 4);
        assert_eq!(revealed.last().unwrap().close_time_ms, xag_twin.virtual_clock_ms);

        // Research slice strictly excludes final 20% holdout
        let research = xag_twin.research_bars_excluding_holdout(0.20);
        assert_eq!(research.len(), 320);
    }

    #[test]
    fn arrow_ipc_and_parquet_round_trip_and_rollover_staleness_checks() {
        let mut bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 320, 42);
        let col = ColumnarBars::from_candles("XAUUSD", Timeframe::M5, &bars);

        // 1. Standard Apache Arrow IPC (`ARROW1`) round-trip & corruption rejection
        let arrow_bytes = col.to_arrow_ipc_bytes().expect("serialize Arrow IPC");
        assert!(arrow_bytes.starts_with(b"ARROW1"));
        let dec_arrow = ColumnarBars::from_arrow_ipc_bytes(&arrow_bytes).expect("decode Arrow IPC");
        assert_eq!(dec_arrow.symbol, col.symbol);
        assert_eq!(dec_arrow.timeframe, col.timeframe);
        assert_eq!(dec_arrow.dataset_sha256, col.dataset_sha256);
        assert_eq!(dec_arrow.open_times_ms, col.open_times_ms);
        assert_eq!(dec_arrow.closes, col.closes);
        assert!(ColumnarBars::from_arrow_ipc_bytes(b"NOT_ARROW_DATA").is_err());

        // 2. Standard Snappy Apache Parquet (`PAR1`) round-trip & corruption rejection
        let pq_bytes = col.to_parquet_bytes().expect("serialize Parquet");
        assert!(pq_bytes.starts_with(b"PAR1"));
        assert!(pq_bytes.ends_with(b"PAR1"));
        let dec_pq = ColumnarBars::from_parquet_bytes(&pq_bytes).expect("decode Parquet");
        assert_eq!(dec_pq.symbol, col.symbol);
        assert_eq!(dec_pq.timeframe, col.timeframe);
        assert_eq!(dec_pq.dataset_sha256, col.dataset_sha256);
        assert_eq!(dec_pq.open_times_ms, col.open_times_ms);
        assert_eq!(dec_pq.closes, col.closes);
        let mut bad_pq = pq_bytes.clone();
        bad_pq[0] = b'X';
        assert!(ColumnarBars::from_parquet_bytes(&bad_pq).is_err());

        // 3. Rollover price-jump gap detection (+5% jump on bar 20)
        let prev_c = bars[19].close;
        bars[20].open = (prev_c * dec!(1.05)).round_dp(2);
        bars[20].high = bars[20].open + dec!(2.00);
        bars[20].low = bars[20].open - dec!(1.00);
        bars[20].close = bars[20].open + dec!(0.50);
        let rollover_rep = validate_bar_series(&bars);
        assert!(!rollover_rep.is_clean);
        assert!(rollover_rep.rollover_jump_count >= 1);
        assert!(rollover_rep.rollover_jump_indices.contains(&20));

        // 4. Staleness & cross-source disagreement fail closed
        let clean_bars = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 64, 9);
        let last_close_ms = clean_bars.last().unwrap().close_time_ms;
        let q1 = Quote {
            symbol: "XAUUSD".into(),
            bid: dec!(2650.00),
            ask: dec!(2650.20),
            event_time_ms: last_close_ms,
            ingestion_time_ms: last_close_ms + 5,
            source: "FEED_A".into(),
            is_synthetic: true,
        };
        let q2 = Quote {
            symbol: "XAUUSD".into(),
            bid: dec!(2665.00), // > 56 bps divergence!
            ask: dec!(2665.20),
            event_time_ms: last_close_ms,
            ingestion_time_ms: last_close_ms + 5,
            source: "FEED_B".into(),
            is_synthetic: true,
        };
        let dq = validate_bar_series_with_options(
            &clean_bars,
            Some(last_close_ms + 60_000),
            10_000,
            3.0,
            Some((&q1, &q2)),
            25.0,
        );
        assert!(!dq.is_clean);
        assert!(dq.is_stale);
        assert!(dq.cross_source_exceeded);
        assert!(dq.cross_source_disagreement_bps.unwrap() > 50.0);
    }

    #[test]
    fn wave14_twin_m1_ticks_session_seek_next_news_and_replay_equivalence() {
        let m5 = generate_synthetic_icc_dataset("XAUUSD", dec!(2650.00), 384, 42);
        let mut twin_step = MarketDigitalTwin::new("XAUUSD", m5.clone(), 42).unwrap();
        let mut twin_seek = MarketDigitalTwin::new("XAUUSD", m5.clone(), 42).unwrap();

        // 1. Replay equivalence: stepping 1 bar x 90 times MUST equal direct seek_index(90) across all TFs!
        assert!(!twin_step.has_m1_bars());
        for _ in 0..90 {
            let _ = twin_step.step_collecting(1);
        }
        twin_seek.seek_index(90);
        assert_eq!(twin_step.virtual_clock_ms, twin_seek.virtual_clock_ms);
        assert_eq!(twin_step.visible_bars(Timeframe::M5), twin_seek.visible_bars(Timeframe::M5));
        assert_eq!(twin_step.visible_bars(Timeframe::M15), twin_seek.visible_bars(Timeframe::M15));
        assert_eq!(twin_step.visible_bars(Timeframe::H1), twin_seek.visible_bars(Timeframe::H1));

        // 2. Sub-bar deterministic ticks are explicitly flagged synthetic
        let ticks = twin_step.current_bar_ticks();
        assert_eq!(ticks.len(), 4);
        assert!(ticks.iter().all(|t| t.is_synthetic_subbar));

        // 3. seek_session & seek_next_news land on exact DST session / macro release bars!
        let ny_idx = twin_step.seek_session(traddy_domain::SessionKind::NewYorkOpen);
        assert!(ny_idx.is_some());
        assert_eq!(
            traddy_domain::classify_session(twin_step.virtual_clock_ms),
            traddy_domain::SessionKind::NewYorkOpen
        );

        let future_news = twin_step.virtual_clock_ms + 3_600_000;
        let news_idx = twin_step.seek_next_news(&[future_news]).unwrap();
        assert!(twin_step.all_m5_bars_for_sealed_audit()[news_idx].close_time_ms >= future_news);

        // 4. Genuine M1 twin preserves real 1-minute bars cleanly
        let m1_start = 1_793_620_800_000i64;
        let m1_bars: Vec<Candle> = (0..60i64)
            .map(|i| Candle {
                symbol: "XAUUSD".into(),
                timeframe: Timeframe::M1,
                open_time_ms: m1_start + i * 60_000,
                close_time_ms: m1_start + (i + 1) * 60_000,
                open: dec!(2650.00) + Decimal::from(i) * dec!(0.10),
                high: dec!(2650.50) + Decimal::from(i) * dec!(0.10),
                low: dec!(2649.80) + Decimal::from(i) * dec!(0.10),
                close: dec!(2650.20) + Decimal::from(i) * dec!(0.10),
                volume: dec!(50),
                spread_ticks: 8,
                is_closed: true,
                source: "REAL_M1_TEST".into(),
                is_synthetic: false,
            })
            .collect();
        let mut m1_twin = MarketDigitalTwin::new_with_m1("XAUUSD", m1_bars, 1).unwrap();
        assert!(m1_twin.has_m1_bars());
        m1_twin.seek_index(5);
        let vis_m1 = m1_twin.visible_m1_bars().unwrap();
        assert!(!vis_m1.is_empty());
        assert!(vis_m1.iter().all(|b| b.close_time_ms <= m1_twin.virtual_clock_ms));
    }

    #[test]
    fn wave16_parquet_arrow_to_candles_sql_analytics_splits_and_revisions() {
        let bars = generate_synthetic_icc_dataset("QQQ", dec!(500.00), 120, 7);
        let col = ColumnarBars::from_candles("QQQ", Timeframe::M5, &bars);

        // 1. Round-trip Parquet & Arrow IPC back into validated Candles (preserving is_synthetic provenance!)
        let pq = col.to_parquet_bytes().unwrap();
        let ipc = col.to_arrow_ipc_bytes().unwrap();
        let from_pq = ColumnarBars::from_parquet_bytes(&pq).unwrap().to_candles("PARQUET_IMPORT").unwrap();
        let from_ipc = ColumnarBars::from_arrow_ipc_bytes(&ipc).unwrap().to_candles("ARROW_IMPORT").unwrap();
        assert_eq!(from_pq.len(), 120);
        assert_eq!(from_ipc.len(), 120);
        assert!(from_pq.iter().all(|c| c.is_synthetic), "synthetic Parquet round-trip must preserve is_synthetic=true");
        assert!(from_ipc.iter().all(|c| c.is_synthetic), "synthetic Arrow IPC round-trip must preserve is_synthetic=true");

        let mut real_bars = bars.clone();
        for b in &mut real_bars {
            b.is_synthetic = false;
        }
        let real_col = ColumnarBars::from_candles("QQQ", Timeframe::M5, &real_bars);
        let real_pq = ColumnarBars::from_parquet_bytes(&real_col.to_parquet_bytes().unwrap())
            .unwrap()
            .to_candles("REAL_PARQUET")
            .unwrap();
        let real_ipc = ColumnarBars::from_arrow_ipc_bytes(&real_col.to_arrow_ipc_bytes().unwrap())
            .unwrap()
            .to_candles("REAL_ARROW")
            .unwrap();
        assert!(real_pq.iter().all(|c| !c.is_synthetic), "real Parquet round-trip must preserve is_synthetic=false");
        assert!(real_ipc.iter().all(|c| !c.is_synthetic), "real Arrow IPC round-trip must preserve is_synthetic=false");

        // 2. Bar-revision detector catches retroactive closed-bar mutation fail-closed
        let mut revised = bars.clone();
        revised[10].close += dec!(1.25);
        let rev_rep = detect_bar_revisions(&bars, &revised);
        assert_eq!(rev_rep.revised_bar_count, 1);
        assert!(!rev_rep.revision_clean);

        // 3. Unadjusted 2:1 equity/ETF split detector catches 50% overnight drop
        let mut split_bars = bars.clone();
        for b in &mut split_bars[60..] {
            b.open *= dec!(0.5);
            b.high *= dec!(0.5);
            b.low *= dec!(0.5);
            b.close *= dec!(0.5);
        }
        let split_rep = detect_corporate_action_splits(&split_bars, true);
        assert_eq!(split_rep.suspected_split_count, 1);
        assert!(!split_rep.split_clean);

        // 4. Read-only SQL analytics over Parquet-decoded dataset (including multiline + session column + strict sandbox!)
        let sql_res = run_historical_sql_query(
            &col,
            "SELECT\n  symbol, COUNT(*) AS n, ROUND(AVG(close), 2) AS avg_close, ROUND(MAX(high) - MIN(low), 2) AS span\nFROM bars\nGROUP BY symbol",
            50,
        )
        .unwrap();
        assert_eq!(sql_res.row_count, 1);
        assert_eq!(sql_res.rows[0]["n"], serde_json::json!(120));
        let sess_res = run_historical_sql_query(
            &col,
            "SELECT session, COUNT(*) AS n FROM bars GROUP BY session",
            20,
        )
        .unwrap();
        assert!(sess_res.row_count >= 1);
        assert!(run_historical_sql_query(&col, "DROP TABLE bars", 10).is_err());
        assert!(run_historical_sql_query(&col, "SELECT * FROM bars; DELETE FROM bars", 10).is_err());
        assert!(run_historical_sql_query(&col, "SELECT * FROM read_text('/etc/passwd')", 10).is_err());
        assert!(run_historical_sql_query(&col, "SELECT\n*\nFROM\nread_parquet('/etc/hosts')", 10).is_err());
        assert!(run_historical_sql_query(&col, "SELECT * FROM glob('/etc/*')", 10).is_err());
        assert!(run_historical_sql_query(&col, "SELECT * FROM duckdb_settings()", 10).is_err());
        assert!(run_historical_sql_query(&col, "SELECT * FROM pragma_version()", 10).is_err());
        assert!(run_historical_sql_query(&col, "SELECT * FROM bars -- comment", 10).is_err());
        assert!(run_historical_sql_query(&col, "SELECT /* bypass */ * FROM bars", 10).is_err());
        assert!(run_historical_sql_query(&col, "WITH a AS (SELECT * FROM bars) SELECT * FROM '/etc/passwd'", 10).is_err());

        // 5. Real 3-way columnar format benchmark (Parquet vs Arrow IPC vs TRDYCOL2)
        let bench = benchmark_columnar_formats(&col).unwrap();
        assert!(bench.parquet_bytes > 0);
        assert!(bench.arrow_ipc_bytes > 0);
        assert!(bench.trdycol2_bytes > 0);
        assert_eq!(bench.row_count, 120);
    }
}

