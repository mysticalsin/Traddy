//! Parameters and small results that exist only at the API boundary.
use traddy_domain::*;

dto! {
    pub struct Empty {}

    pub struct IdParams { pub id: String }

    pub struct IdsParams { pub ids: Vec<String> }

    pub struct QueryParams { pub query: String }

    pub struct KillParams {
        pub engage: bool,
        /// Needed to release.
        pub reason: Option<String>,
    }

    pub struct AuditParams {
        pub kind: Option<String>,
        pub text: Option<String>,
        pub before_seq: Option<u32>,
        pub limit: Option<u32>,
    }

    pub struct RestoreParams { pub json: String }

    pub struct EraseParams {
        /// Must be the word ERASE.
        pub confirm: String,
    }

    pub struct BenchParams { pub units: u32 }

    pub struct InstrumentSaveParams {
        pub instrument: Instrument,
        /// The trader has checked these numbers against their own broker.
        pub confirmed: bool,
    }

    pub struct PreviewParams { pub content: String, pub file_name: String }

    pub struct DatasetEditParams { pub id: String, pub name: Option<String>, pub license_note: Option<String> }

    pub struct DataBarsParams {
        pub dataset_id: String,
        pub tf: Tf,
        pub after: Option<Ms>,
        pub before: Option<Ms>,
        pub limit: Option<u32>,
    }

    pub struct MarketAtParams { pub dataset_id: String, pub at: Option<Ms> }

    pub struct MarketOverlayParams { pub dataset_id: String, pub tf: Tf, pub from: Ms, pub at: Option<Ms> }

    pub struct SessionOverlayParams { pub id: String, pub tf: Tf, pub from: Ms }

    pub struct ForwardIngestParams {
        pub secret: String,
        /// The alert message as received.
        pub body: String,
    }

    pub struct SpecParams { pub spec: StrategySpec }

    pub struct SpecDiffParams { pub before: StrategySpec, pub after: StrategySpec }

    pub struct SpecPineParams { pub spec: StrategySpec, pub instrument_id: String }

    pub struct SpecTraceParams {
        pub spec: StrategySpec,
        pub dataset_id: String,
        /// Traces the last bar closed at or before this instant. Empty is the end of the data.
        pub at: Option<Ms>,
    }

    pub struct SpecRunParams { pub spec: StrategySpec, pub dataset_id: String, pub costs: Option<BrokerConfig> }

    pub struct TextParams { pub text: String }

    pub struct RuleLabel { pub rule_id: String, pub label: String }

    pub struct StrategyStatusParams { pub id: String, pub status: StrategyStatus, pub note: Option<String> }

    pub struct AdvanceParams { pub id: String, pub units: u32 }

    pub struct ReasonParams { pub id: String, pub reason: String }

    pub struct TextFile { pub name: String, pub mime: String, pub content: String }

    pub struct BeliefsParams { pub text: String, pub namespace: String }

    pub struct BeliefFilter { pub instrument_id: Option<String> }

    pub struct NamespaceParams { pub namespace: String }

    pub struct SourceNameParams { pub source: String }

    pub struct TradeUpdateParams { pub id: String, pub patch: TradePatch }

    pub struct AttachParams { pub trade_id: String, pub name: String, pub mime: String, pub base64: String }

    pub struct AttachmentParams { pub trade_id: String, pub attachment_id: String }

    pub struct DayNoteParams { pub date: String, pub text: String }

    pub struct DrillBarsParams { pub drill_id: String, pub item_id: String, pub tf: Tf }

    pub struct DrillAnswerParams { pub drill_id: String, pub item_id: String, pub answer: DrillAnswer, pub elapsed_ms: Ms }

    pub struct SignPolicyParams {
        pub id: String,
        pub name: String,
        /// The trader has read the firm's current page and these numbers match it.
        pub confirmed: bool,
    }

    pub struct SearchParams { pub query: String, pub namespace: Option<String>, pub limit: Option<u32> }

    pub struct PackParams { pub files: Vec<PackFile> }

    pub struct MemoryListParams { pub bank: Option<Bank>, pub limit: Option<u32> }

    pub struct MemoryDeleteParams { pub id: Option<String>, pub bank: Option<Bank> }

    pub struct DecideParams { pub id: String, pub approve: bool, pub note: String }

    pub struct GraphParams { pub focus: Option<String>, pub limit: Option<u32> }

    pub struct SwarmReviewParams { pub session_id: String }

    pub struct LimitParams { pub limit: Option<u32> }

    pub struct SwarmEvaluateParams { pub dataset_id: String, pub holdout_pct: Option<f64> }

    pub struct ProviderParams { pub id: String, pub enabled: bool }

    pub struct AskParams { pub provider: String, pub review_id: String }
}
