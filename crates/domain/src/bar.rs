use crate::{Ms, Tf, Zone};

/// One closed bar. Prices are integer ticks of the instrument. `t` is the OPEN time; the bar is only known
/// at `t + tf.ms()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Bar {
    pub t: Ms,
    pub o: i64,
    pub h: i64,
    pub l: i64,
    pub c: i64,
    /// Volume or tick volume. 0 when the source has none.
    pub v: i64,
    /// Spread in ticks. 0 when the source has none.
    pub s: i32,
}

impl Bar {
    pub fn is_valid(&self) -> bool {
        self.h >= self.o.max(self.c) && self.l <= self.o.min(self.c) && self.l > 0
    }
    pub fn range(&self) -> i64 {
        self.h - self.l
    }
}

dto_enum! {
    /// Where a number came from. Shown next to it everywhere.
    #[serde(rename_all = "snake_case")]
    pub enum Provenance { Synthetic, Imported, LiveFile, Paper, Reported }

    #[serde(rename_all = "snake_case")]
    pub enum GapKind { Weekend, DailyBreak, Unexpected }

    #[serde(rename_all = "snake_case")]
    pub enum QualityVerdict { Usable, Degraded, Rejected }

    #[serde(rename_all = "snake_case")]
    pub enum BarFormat { Mt4, Mt5, TradingView, Generic }
}

dto! {
    /// Bars for a chart, as columns of real prices. All arrays have the same length.
    pub struct BarsCol {
        pub instrument_id: String,
        pub tf: Tf,
        pub t: Vec<Ms>,
        pub o: Vec<f64>,
        pub h: Vec<f64>,
        pub l: Vec<f64>,
        pub c: Vec<f64>,
        pub v: Vec<f64>,
        /// True when older bars exist before the first one returned.
        pub has_more: bool,
        /// True when the last bar is still forming at the clock.
        pub last_is_forming: bool,
        pub provenance: Provenance,
    }

    pub struct BarGap {
        pub from: Ms,
        pub to: Ms,
        pub missing: u32,
        pub kind: GapKind,
    }

    pub struct PriceSpike {
        pub at: Ms,
        /// Bar range divided by the average range around it.
        pub times_average: f64,
    }

    pub struct QualityReport {
        pub dataset_id: String,
        pub bars: u32,
        pub expected_bars: u32,
        pub coverage_pct: f64,
        /// Unexpected gaps only, largest first, at most 100.
        pub gaps: Vec<BarGap>,
        pub unexpected_missing: u32,
        pub duplicates_dropped: u32,
        pub out_of_order_fixed: u32,
        pub invalid_dropped: u32,
        pub spikes: Vec<PriceSpike>,
        pub has_volume: bool,
        pub has_spread: bool,
        pub verdict: QualityVerdict,
        pub notes: Vec<String>,
    }

    pub struct DatasetMeta {
        pub id: String,
        pub name: String,
        pub instrument_id: String,
        /// Bar length of the stored data. Longer bars are built from it, never shorter ones.
        pub base_tf: Tf,
        pub provenance: Provenance,
        /// File name, or a sentence about how the data was generated.
        pub source: String,
        /// SHA-256 of the file as imported.
        pub source_sha256: Option<String>,
        /// SHA-256 of the normalised bars. Two datasets with the same hash are the same data.
        pub content_hash: String,
        pub bars: u32,
        pub from: Ms,
        pub to: Ms,
        pub created_at: Ms,
        pub zone: Zone,
        pub license_note: String,
        pub verdict: QualityVerdict,
        /// Seed for generated data.
        pub seed: Option<u64>,
        /// True when generated data carries the true wave labels it was built from.
        pub labelled: bool,
    }

    /// A wave the generator deliberately built. Used only to measure the detector, never shown to it.
    pub struct TruthWave {
        pub start: Ms,
        pub end: Ms,
        pub direction: crate::Direction,
        /// False for a decoy: a break that was built to fail.
        pub genuine: bool,
    }

    pub struct GenerateParams {
        pub instrument_id: String,
        pub seed: u64,
        /// Trading days to generate, 5 to 260.
        pub days: u32,
        /// First day, as an instant. Defaults to a Monday.
        pub start: Option<Ms>,
        pub name: Option<String>,
    }

    pub struct ImportPreview {
        pub format: BarFormat,
        pub base_tf: Option<Tf>,
        pub delimiter: String,
        pub columns: Vec<String>,
        pub rows_seen: u32,
        pub first: Option<Ms>,
        pub last: Option<Ms>,
        pub decimals: u8,
        /// Instruments whose tick grid and price range fit the file.
        pub instrument_guesses: Vec<String>,
        pub sample: Vec<Vec<String>>,
        pub warnings: Vec<String>,
    }

    pub struct ImportBarsParams {
        pub name: String,
        pub instrument_id: String,
        pub content: String,
        pub file_name: String,
        pub zone: Zone,
        /// Fixed offset from UTC in minutes. Wins over `zone` when set.
        pub offset_min: Option<i32>,
        pub license_note: Option<String>,
    }

    pub struct ImportedDataset {
        pub meta: DatasetMeta,
        pub quality: QualityReport,
    }

    pub struct RowError {
        pub line: u32,
        pub message: String,
    }

    pub struct ImportSummary {
        pub imported: u32,
        pub duplicates: u32,
        pub skipped: u32,
        pub errors: Vec<RowError>,
        pub notes: Vec<String>,
    }
}
