use crate::*;

dto_enum! {
    #[serde(rename_all = "snake_case")]
    pub enum Impact { None, Low, Medium, High }

    #[serde(rename_all = "snake_case")]
    pub enum Surprise { Better, Worse, InLine, Unknown }

    #[serde(rename_all = "snake_case")]
    pub enum PriceMove { Up, Down }

    #[serde(rename_all = "snake_case")]
    pub enum HypothesisVerdict { NotTested, TooFewEvents, Agrees, Disagrees, NoClearEffect }
}

dto! {
    pub struct NewsRevision {
        pub at: Ms,
        pub field: String,
        pub before: Option<f64>,
        pub after: Option<f64>,
    }

    pub struct NewsEvent {
        pub id: String,
        /// Release time.
        pub at: Ms,
        pub currency: String,
        pub title: String,
        pub impact: Impact,
        /// Values as first published. Revisions are kept apart so replay never sees them early.
        pub actual: Option<f64>,
        pub forecast: Option<f64>,
        pub previous: Option<f64>,
        pub unit: Option<String>,
        /// What the provider's colour said: green, red or empty. Kept apart from better or worse on purpose.
        pub provider_color: Option<String>,
        pub surprise: Surprise,
        /// Surprise divided by its usual size for this event.
        pub surprise_z: Option<f64>,
        pub is_speech: bool,
        pub source: String,
        pub source_url: Option<String>,
        pub provenance: Provenance,
        pub revisions: Vec<NewsRevision>,
    }

    pub struct NewsFilter {
        pub from: Option<Ms>,
        pub to: Option<Ms>,
        pub currencies: Option<Vec<String>>,
        pub min_impact: Option<Impact>,
        pub text: Option<String>,
        pub limit: Option<u32>,
        /// Shows only what was known at this instant.
        #[serde(default)]
        pub as_of: Option<Ms>,
    }

    pub struct NewsCalendar {
        pub events: Vec<NewsEvent>,
        pub covers_from: Option<Ms>,
        pub covers_to: Option<Ms>,
        pub sources: Vec<String>,
        pub total: u32,
    }

    pub struct NewsImportParams {
        pub content: String,
        pub file_name: String,
        pub source: String,
        pub source_url: Option<String>,
        pub zone: Zone,
        pub offset_min: Option<i32>,
    }

    /// Somebody's belief about how a release moves a market. Shown next to what the data says, never used as a
    /// signal.
    pub struct NewsHypothesis {
        pub id: String,
        pub instrument_id: String,
        /// Matched against event titles without case.
        pub event: String,
        pub if_better: Option<PriceMove>,
        pub if_worse: Option<PriceMove>,
        /// 0 to 4, as marked by its author.
        pub weight: u8,
        pub namespace: String,
        pub original: String,
        pub verdict: HypothesisVerdict,
        pub evidence: Option<String>,
    }

    pub struct ImpactParams {
        pub event: String,
        pub dataset_id: String,
        /// Overlapping high-impact events inside the window are left out when true.
        pub exclude_overlaps: Option<bool>,
        pub as_of: Option<Ms>,
    }

    pub struct ImpactWindow {
        pub minutes: u32,
        /// Average move in average true ranges, signed. Positive is up.
        pub all: Option<Estimate>,
        pub better: Option<Estimate>,
        pub worse: Option<Estimate>,
        /// The same clock time on days without the event.
        pub matched: Option<Estimate>,
        /// Average absolute move divided by the matched windows' average absolute move.
        pub size_ratio: Option<f64>,
        pub avg_up_excursion: Option<f64>,
        pub avg_down_excursion: Option<f64>,
    }

    pub struct ImpactSample {
        pub event_id: String,
        pub at: Ms,
        pub surprise: Surprise,
        pub surprise_z: Option<f64>,
        /// Move after 60 minutes in average true ranges.
        pub move_60: Option<f64>,
        /// Minutes until the wave engine confirmed a wave, within four hours.
        pub wave_after_min: Option<u32>,
        pub excluded: Option<String>,
    }

    pub struct ImpactStudy {
        pub event: String,
        pub dataset_id: String,
        pub instrument_id: String,
        pub provenance: Provenance,
        pub events_found: u32,
        pub events_used: u32,
        pub windows: Vec<ImpactWindow>,
        pub samples: Vec<ImpactSample>,
        pub hypotheses: Vec<NewsHypothesis>,
        pub caveats: Vec<String>,
    }

    pub struct EventName {
        pub title: String,
        pub currency: String,
        pub n: u32,
        pub impact: Impact,
    }
}
