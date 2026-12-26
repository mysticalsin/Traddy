use crate::*;

dto_enum! {
    /// Missing: known to exist, not in hand. Located: a place is on record, bytes are not here. Imported: here.
    #[serde(rename_all = "snake_case")]
    pub enum SourceStatus { Missing, Located, Imported }

    #[serde(rename_all = "snake_case")]
    pub enum CardStatus { Draft, InReview, Approved, Rejected, Superseded }

    #[serde(rename_all = "snake_case")]
    pub enum ReviewVerdict { Agree, Disagree, Unsure }
}

dto! {
    pub struct Source {
        pub id: String,
        /// Instructor or author. Teachings from different namespaces are never merged.
        pub namespace: String,
        pub title: String,
        /// course, manual, workbook, notes, recording, article or other
        pub kind: String,
        pub status: SourceStatus,
        /// Where the original lives. Stays on this machine.
        pub location: Option<String>,
        pub document_ids: Vec<String>,
        pub note: String,
        pub updated_at: Ms,
    }

    pub struct Passage {
        pub id: String,
        /// Page, line, heading or timestamp.
        pub locator: String,
        pub text: String,
    }

    pub struct Document {
        pub id: String,
        pub source_id: Option<String>,
        pub namespace: String,
        pub title: String,
        pub file_name: String,
        pub sha256: String,
        pub bytes: u32,
        pub imported_at: Ms,
        pub passages: Vec<Passage>,
        /// Secrets found and blanked before storing.
        pub redactions: u32,
        pub warnings: Vec<String>,
    }

    pub struct DocumentSummary {
        pub id: String,
        pub source_id: Option<String>,
        pub namespace: String,
        pub title: String,
        pub file_name: String,
        pub sha256: String,
        pub bytes: u32,
        pub imported_at: Ms,
        pub passages: u32,
        pub cards: u32,
        pub redactions: u32,
    }

    pub struct DocumentImportParams {
        pub file_name: String,
        pub content: String,
        pub namespace: String,
        pub title: Option<String>,
        pub source_id: Option<String>,
    }

    pub struct SearchHit {
        pub document_id: String,
        pub passage_id: String,
        pub title: String,
        pub namespace: String,
        pub locator: String,
        pub snippet: String,
        pub score: f64,
    }

    pub struct Citation {
        pub document_id: Option<String>,
        pub passage_id: Option<String>,
        pub locator: String,
        /// Short exact words from the source.
        pub quote: String,
    }

    pub struct CardParam {
        pub key: String,
        pub label: String,
        pub value: f64,
        pub min: f64,
        pub max: f64,
        pub step: f64,
        pub unit: String,
        /// True when the number is an engineering choice and not something the source says.
        pub hypothesis: bool,
    }

    pub struct CardReview {
        pub reviewer: String,
        pub at: Ms,
        pub verdict: ReviewVerdict,
        pub note: String,
    }

    pub struct CardVersion {
        pub version: u32,
        pub at: Ms,
        pub change: String,
    }

    /// One rule, its evidence and who agreed to it. Nothing unapproved can lead to a paper proposal.
    pub struct RuleCard {
        pub id: String,
        pub namespace: String,
        pub title: String,
        pub statement: String,
        pub interpretation: String,
        pub params: Vec<CardParam>,
        pub evidence: Vec<Citation>,
        pub counterexamples: Vec<String>,
        /// Ids of cards that say something incompatible.
        pub contradicts: Vec<String>,
        pub ambiguities: Vec<String>,
        pub status: CardStatus,
        pub reviews: Vec<CardReview>,
        pub version: u32,
        pub history: Vec<CardVersion>,
        /// True for the definitions the wave engine needs before it may propose.
        pub gates_proposals: bool,
        /// Automated tests that pin this rule's behaviour.
        pub tests: Vec<String>,
        pub updated_at: Ms,
    }

    pub struct CardReviewParams {
        pub id: String,
        pub reviewer: String,
        pub verdict: ReviewVerdict,
        pub note: String,
    }

    pub struct CardDecisionParams {
        pub id: String,
        pub approve: bool,
        pub note: String,
    }

    pub struct CoverageRow {
        pub namespace: String,
        pub sources: u32,
        pub imported: u32,
        pub missing: u32,
        pub documents: u32,
        pub cards: u32,
        pub approved: u32,
        /// Share of approved cards with at least one exact citation.
        pub cited_pct: Option<f64>,
        pub contradictions: u32,
    }

    pub struct Coverage {
        pub rows: Vec<CoverageRow>,
        pub gaps: Vec<String>,
        pub complete: bool,
    }

    pub struct PackFile {
        pub name: String,
        pub content: String,
    }

    /// Result of loading a specification pack from the trader's own disk.
    pub struct PackImport {
        pub sources: u32,
        pub hypotheses: u32,
        pub documents: u32,
        pub policies: u32,
        pub notes: Vec<String>,
        pub ignored: Vec<String>,
    }
}
