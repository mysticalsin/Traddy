//! Hindsight Memory Adapter (`retain`, `recall`, `reflect`) & Typed Knowledge Graph.
//!
//! Aligns directly with verified upstream `hindsightai/hindsight` (MIT, HTTP API :8888)
//! while providing an embedded zero-dependency SQLite WAL + hybrid lexical/128-d local vector
//! engine for guaranteed offline & deterministic operation.
//!
//! Non-negotiable invariants:
//! - 8 strictly isolated memory banks (`CourseEvidence`, `ApprovedRules`, `WaveExamples`,
//!   `Counterexamples`, `PaperTrades`, `RejectedSetups`, `ModelErrors`, `ResearchHypotheses`).
//! - Strict `as_of_ms` temporal filter on `recall`: NEVER retrieves records where
//!   `event_time_ms > as_of_ms` OR `outcome_available_at_ms > as_of_ms` (zero future leakage!).
//! - `reflect` emits `ResearchHypothesis` proposals ONLY — NEVER auto-mutates `ApprovedRules`.
//! - All content passes through `traddy_audit::redact_secrets` before storage.

use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::visit::EdgeRef;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use thiserror::Error;
use traddy_audit::redact_secrets;

#[derive(Debug, Error)]
pub enum MemoryError {
    #[error("storage error: {0}")]
    Storage(String),
    #[error("forbidden mutation: reflections cannot automatically alter approved rules")]
    ReflectionCannotMutateRules,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum MemoryBank {
    CourseEvidence,
    ApprovedRules,
    WaveExamples,
    Counterexamples,
    PaperTrades,
    RejectedSetups,
    ModelErrors,
    ResearchHypotheses,
}

impl MemoryBank {
    pub fn as_str(self) -> &'static str {
        match self {
            MemoryBank::CourseEvidence => "COURSE_EVIDENCE",
            MemoryBank::ApprovedRules => "APPROVED_RULES",
            MemoryBank::WaveExamples => "WAVE_EXAMPLES",
            MemoryBank::Counterexamples => "COUNTEREXAMPLES",
            MemoryBank::PaperTrades => "PAPER_TRADES",
            MemoryBank::RejectedSetups => "REJECTED_SETUPS",
            MemoryBank::ModelErrors => "MODEL_ERRORS",
            MemoryBank::ResearchHypotheses => "RESEARCH_HYPOTHESES",
        }
    }

    pub fn all() -> &'static [MemoryBank] {
        &[
            MemoryBank::CourseEvidence,
            MemoryBank::ApprovedRules,
            MemoryBank::WaveExamples,
            MemoryBank::Counterexamples,
            MemoryBank::PaperTrades,
            MemoryBank::RejectedSetups,
            MemoryBank::ModelErrors,
            MemoryBank::ResearchHypotheses,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryRecord {
    pub id: String,
    pub bank: MemoryBank,
    pub instrument: Option<String>,
    pub timeframe: Option<String>,
    pub regime: Option<String>,
    pub strategy_version: String,
    pub source_hash: String,
    pub event_time_ms: i64,
    pub outcome_available_at_ms: i64,
    pub confidence: f64,
    pub content: String,
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecallQuery {
    pub text: String,
    pub banks: Vec<MemoryBank>,
    pub instrument: Option<String>,
    pub timeframe: Option<String>,
    pub regime: Option<String>,
    pub as_of_ms: i64, // STRICT TEMPORAL CUTOFF
    pub top_k: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecallHit {
    pub record: MemoryRecord,
    pub lexical_score: f64,
    pub vector_score: f64,
    pub freshness_score: f64,
    pub combined_score: f64,
    pub comparability_reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReflectionHypothesis {
    pub hypothesis_id: String,
    pub generated_at_ms: i64,
    pub based_on_memory_ids: Vec<String>,
    pub proposal: String,
    pub requires_oos_validation_and_human_approval: bool, // ALWAYS true
}

/// Deterministic local 128-dim signed character-trigram embedding (zero external API required).
fn local_embed_128(text: &str) -> [f32; 128] {
    let mut vec = [0.0f32; 128];
    let lower = text.to_lowercase();
    let bytes = lower.as_bytes();
    if bytes.len() < 3 {
        for &b in bytes {
            vec[(b as usize) % 128] += 1.0;
        }
    } else {
        for win in bytes.windows(3) {
            let h = ((win[0] as u32).wrapping_mul(31)
                ^ (win[1] as u32).wrapping_mul(131)
                ^ (win[2] as u32).wrapping_mul(977)) as usize;
            let idx = h % 128;
            let sign = if (h >> 7) & 1 == 0 { 1.0 } else { -1.0 };
            vec[idx] += sign;
        }
    }
    let norm = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 1e-6 {
        for x in &mut vec {
            *x /= norm;
        }
    }
    vec
}

fn cosine_128(a: &[f32; 128], b: &[f32; 128]) -> f64 {
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    ((dot as f64) + 1.0) * 0.5
}

fn lexical_overlap(query: &str, doc: &str) -> f64 {
    let q_terms: HashSet<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.len() >= 2)
        .map(String::from)
        .collect();
    if q_terms.is_empty() {
        return 0.0;
    }
    let d_lower = doc.to_lowercase();
    let hits = q_terms.iter().filter(|t| d_lower.contains(t.as_str())).count();
    hits as f64 / q_terms.len() as f64
}

pub struct HindsightMemory {
    conn: Connection,
    pub upstream_endpoint: String,
    pub local_fallback_active: bool,
    records: Vec<(MemoryRecord, [f32; 128])>,
}

impl HindsightMemory {
    pub fn open_in_memory(upstream_endpoint: &str) -> Result<Self, MemoryError> {
        let conn = Connection::open_in_memory().map_err(|e| MemoryError::Storage(e.to_string()))?;
        Self::init(conn, upstream_endpoint)
    }

    pub fn open_sqlite_wal(path: &str, upstream_endpoint: &str) -> Result<Self, MemoryError> {
        let conn = Connection::open(path).map_err(|e| MemoryError::Storage(e.to_string()))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| MemoryError::Storage(e.to_string()))?;
        Self::init(conn, upstream_endpoint)
    }

    fn init(conn: Connection, upstream_endpoint: &str) -> Result<Self, MemoryError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS hindsight_memories (
                id TEXT PRIMARY KEY,
                bank TEXT NOT NULL,
                event_time_ms INTEGER NOT NULL,
                outcome_available_at_ms INTEGER NOT NULL,
                payload_json TEXT NOT NULL
            );",
        )
        .map_err(|e| MemoryError::Storage(e.to_string()))?;

        let mut records = Vec::new();
        {
            let mut stmt = conn
                .prepare("SELECT payload_json FROM hindsight_memories ORDER BY event_time_ms ASC")
                .map_err(|e| MemoryError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| MemoryError::Storage(e.to_string()))?;
            for r in rows {
                let json = r.map_err(|e| MemoryError::Storage(e.to_string()))?;
                if let Ok(rec) = serde_json::from_str::<MemoryRecord>(&json) {
                    let emb = local_embed_128(&rec.content);
                    records.push((rec, emb));
                }
            }
        }

        Ok(Self {
            conn,
            upstream_endpoint: upstream_endpoint.into(),
            local_fallback_active: true,
            records,
        })
    }

    /// Hindsight verb 1: `retain` — stores a redacted, provenance-tagged record in an explicit bank.
    pub fn retain(&mut self, mut record: MemoryRecord) -> Result<MemoryRecord, MemoryError> {
        record.content = redact_secrets(&record.content);
        let json = serde_json::to_string(&record).map_err(|e| MemoryError::Storage(e.to_string()))?;
        self.conn
            .execute(
                "INSERT OR REPLACE INTO hindsight_memories (id, bank, event_time_ms, outcome_available_at_ms, payload_json)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    record.id,
                    record.bank.as_str(),
                    record.event_time_ms,
                    record.outcome_available_at_ms,
                    json
                ],
            )
            .map_err(|e| MemoryError::Storage(e.to_string()))?;

        let emb = local_embed_128(&record.content);
        if let Some(pos) = self.records.iter().position(|(r, _)| r.id == record.id) {
            self.records[pos] = (record.clone(), emb);
        } else {
            self.records.push((record.clone(), emb));
        }
        Ok(record)
    }

    /// Hindsight verb 2: `recall` — hybrid lexical + local vector search with STRICT `as_of_ms` cutoff.
    pub fn recall(&self, query: &RecallQuery) -> Vec<RecallHit> {
        let q_emb = local_embed_128(&query.text);
        let bank_set: HashSet<MemoryBank> = query.banks.iter().copied().collect();

        let mut hits = Vec::new();
        for (rec, emb) in &self.records {
            // NON-NEGOTIABLE ZERO FUTURE LEAKAGE FILTER
            if rec.event_time_ms > query.as_of_ms || rec.outcome_available_at_ms > query.as_of_ms {
                continue;
            }
            if !bank_set.is_empty() && !bank_set.contains(&rec.bank) {
                continue;
            }
            if let Some(ref inst) = query.instrument {
                if rec.instrument.as_deref() != Some(inst.as_str()) {
                    continue;
                }
            }
            if let Some(ref tf) = query.timeframe {
                if rec.timeframe.as_deref() != Some(tf.as_str()) {
                    continue;
                }
            }
            if let Some(ref reg) = query.regime {
                if rec.regime.as_deref() != Some(reg.as_str()) {
                    continue;
                }
            }

            let lex = lexical_overlap(&query.text, &rec.content);
            let vec_s = cosine_128(&q_emb, emb);
            let age_days = ((query.as_of_ms - rec.event_time_ms).max(0) as f64) / 86_400_000.0;
            let fresh = 1.0 / (1.0 + age_days * 0.05);
            let combined = (0.50 * lex + 0.35 * vec_s + 0.15 * fresh) * rec.confidence.clamp(0.1, 1.0);

            hits.push(RecallHit {
                record: rec.clone(),
                lexical_score: (lex * 1000.0).round() / 1000.0,
                vector_score: (vec_s * 1000.0).round() / 1000.0,
                freshness_score: (fresh * 1000.0).round() / 1000.0,
                combined_score: (combined * 1000.0).round() / 1000.0,
                comparability_reason: format!(
                    "bank={} inst={} as_of_verified=true",
                    rec.bank.as_str(),
                    rec.instrument.as_deref().unwrap_or("ANY")
                ),
            });
        }

        hits.sort_by(|a, b| {
            b.combined_score
                .partial_cmp(&a.combined_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits.truncate(query.top_k.max(1));
        hits
    }

    /// Hindsight verb 3: `reflect` — synthesizes a versioned ResearchHypothesis strictly into
    /// `MemoryBank::ResearchHypotheses` after outcomes are known; NEVER modifies `ApprovedRules`.
    pub fn reflect(
        &mut self,
        topic: &str,
        as_of_ms: i64,
    ) -> Result<ReflectionHypothesis, MemoryError> {
        let hits = self.recall(&RecallQuery {
            text: topic.into(),
            banks: vec![MemoryBank::PaperTrades, MemoryBank::RejectedSetups, MemoryBank::Counterexamples],
            instrument: None,
            timeframe: None,
            regime: None,
            as_of_ms,
            top_k: 5,
        });
        let ids: Vec<String> = hits.iter().map(|h| h.record.id.clone()).collect();
        let hyp_id = format!("HYP-{}", uuid::Uuid::new_v4().simple());
        let proposal = format!(
            "Hypothesis on '{topic}' synthesized from {} post-outcome memories (as_of={as_of_ms}): evaluate candidate filter via walk-forward out-of-sample backtest before human review.",
            ids.len()
        );

        self.retain(MemoryRecord {
            id: hyp_id.clone(),
            bank: MemoryBank::ResearchHypotheses,
            instrument: None,
            timeframe: None,
            regime: None,
            strategy_version: "reflection-v1".into(),
            source_hash: "HINDSIGHT_REFLECT".into(),
            event_time_ms: as_of_ms,
            outcome_available_at_ms: as_of_ms,
            confidence: 0.5,
            content: proposal.clone(),
            tags: vec!["REFLECTION_HYPOTHESIS".into(), "UNAPPROVED".into()],
        })?;

        Ok(ReflectionHypothesis {
            hypothesis_id: hyp_id,
            generated_at_ms: as_of_ms,
            based_on_memory_ids: ids,
            proposal,
            requires_oos_validation_and_human_approval: true,
        })
    }

    pub fn bank_counts(&self) -> HashMap<String, usize> {
        let mut counts = HashMap::new();
        for b in MemoryBank::all() {
            counts.insert(b.as_str().to_string(), 0);
        }
        for (r, _) in &self.records {
            *counts.entry(r.bank.as_str().to_string()).or_insert(0) += 1;
        }
        counts
    }

    pub fn export_all(&self) -> Vec<MemoryRecord> {
        self.records.iter().map(|(r, _)| r.clone()).collect()
    }

    pub fn delete_record(&mut self, id: &str) -> Result<bool, MemoryError> {
        let affected = self
            .conn
            .execute("DELETE FROM hindsight_memories WHERE id = ?1", params![id])
            .map_err(|e| MemoryError::Storage(e.to_string()))?;
        self.records.retain(|(r, _)| r.id != id);
        Ok(affected > 0)
    }
}

/// Typed Knowledge Graph (`KNOWLEDGE_GRAPH.md`) backed by `petgraph::DiGraph`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KgNode {
    pub id: String,
    pub node_type: String, // Instructor | Lesson | Rule | Exception | Level | Wave | NewsEvent | StrategyVersion | Experiment | Counterexample
    pub label: String,
    pub namespace: String,
    pub source_hash: Option<String>,
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KgEdge {
    pub from_id: String,
    pub to_id: String,
    pub relation: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KnowledgeGraphSnapshot {
    pub nodes: Vec<KgNode>,
    pub edges: Vec<KgEdge>,
}

pub struct KnowledgeGraph {
    graph: DiGraph<KgNode, String>,
    index: HashMap<String, NodeIndex>,
}

impl KnowledgeGraph {
    pub fn new() -> Self {
        Self {
            graph: DiGraph::new(),
            index: HashMap::new(),
        }
    }

    pub fn add_node(&mut self, node: KgNode) {
        if !self.index.contains_key(&node.id) {
            let id = node.id.clone();
            let idx = self.graph.add_node(node);
            self.index.insert(id, idx);
        }
    }

    pub fn add_edge(&mut self, from_id: &str, to_id: &str, relation: &str) {
        if let (Some(&a), Some(&b)) = (self.index.get(from_id), self.index.get(to_id)) {
            self.graph.add_edge(a, b, relation.to_string());
        }
    }

    pub fn snapshot(&self) -> KnowledgeGraphSnapshot {
        let nodes = self.graph.node_weights().cloned().collect();
        let edges = self
            .graph
            .edge_references()
            .map(|e| KgEdge {
                from_id: self.graph[e.source()].id.clone(),
                to_id: self.graph[e.target()].id.clone(),
                relation: e.weight().clone(),
            })
            .collect();
        KnowledgeGraphSnapshot { nodes, edges }
    }

    /// Seeds the verified provenance Knowledge Graph linking instructors, recovered sources,
    /// missing-source markers, ICC rules, Sami hypotheses, waves, news events, and counterexamples.
    pub fn seeded_verified() -> Self {
        let mut kg = Self::new();
        let nodes = vec![
            KgNode { id: "INST-ICC".into(), node_type: "Instructor".into(), label: "ICC Intraday Manual (FR)".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "INST-SAMI".into(), node_type: "Instructor".into(), label: "Sami / Sam9y Forex (Partial Workbooks)".into(), namespace: "SAMI".into(), source_hash: Some("92f33230337781eb".into()), verified: false },
            KgNode { id: "INST-CUE".into(), node_type: "Instructor".into(), label: "Cue Banks / WSA (Portal Unrecovered)".into(), namespace: "CUEBANKS".into(), source_hash: Some("5a58502555db4393".into()), verified: false },
            KgNode { id: "INST-SCI".into(), node_type: "Instructor".into(), label: "SCI (MISSING — Zero Fabricated Rules)".into(), namespace: "SCI".into(), source_hash: None, verified: false },
            KgNode { id: "LES-ICC-S1".into(), node_type: "Lesson".into(), label: "Sec 1.2 & 2.1: Original Creator & 3-Phase ICC".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "LES-ICC-S3".into(), node_type: "Lesson".into(), label: "Sec 3.1-3.3: 15m BOS, FVG, 5m CHoCH, Sessions".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "RULE-BOS-15M".into(), node_type: "Rule".into(), label: "ICC-R03: 15M Body Close BOS (No Wicks)".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "RULE-FVG".into(), node_type: "Rule".into(), label: "ICC-R04: 3-Candle FVG Retracement".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "RULE-CHOCH-5M".into(), node_type: "Rule".into(), label: "ICC-R05: 5M CHoCH in London/NY Open".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "EXC-WICK".into(), node_type: "Exception".into(), label: "Wick-Only Liquidity Sweep -> Reject/WAIT".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "NEWS-TEMPETE".into(), node_type: "NewsEvent".into(), label: "Sami La Tempête (A-C) vs Le Calme (A-P)".into(), namespace: "SAMI".into(), source_hash: Some("92f33230337781eb".into()), verified: false },
            KgNode { id: "STRAT-V1".into(), node_type: "StrategyVersion".into(), label: "ICC Canonical Wave v1.0.0 (Pine v6 + Rust)".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "EXP-WF-01".into(), node_type: "Experiment".into(), label: "Walk-Forward Ablation (Confluence vs Wave/Levels/News)".into(), namespace: "RESEARCH".into(), source_hash: None, verified: true },
        ];
        for n in nodes {
            kg.add_node(n);
        }
        kg.add_edge("INST-ICC", "LES-ICC-S1", "AUTHORED");
        kg.add_edge("INST-ICC", "LES-ICC-S3", "AUTHORED");
        kg.add_edge("LES-ICC-S3", "RULE-BOS-15M", "DEFINES");
        kg.add_edge("LES-ICC-S3", "RULE-FVG", "DEFINES");
        kg.add_edge("LES-ICC-S3", "RULE-CHOCH-5M", "DEFINES");
        kg.add_edge("RULE-BOS-15M", "EXC-WICK", "INVALIDATED_BY");
        kg.add_edge("RULE-BOS-15M", "STRAT-V1", "COMPILED_INTO");
        kg.add_edge("RULE-FVG", "STRAT-V1", "COMPILED_INTO");
        kg.add_edge("RULE-CHOCH-5M", "STRAT-V1", "COMPILED_INTO");
        kg.add_edge("INST-SAMI", "NEWS-TEMPETE", "HYPOTHESIS_SOURCE");
        kg.add_edge("NEWS-TEMPETE", "EXP-WF-01", "CONTEXT_TESTED_IN");
        kg.add_edge("STRAT-V1", "EXP-WF-01", "EVALUATED_BY");
        kg
    }
}

impl Default for KnowledgeGraph {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recall_strictly_blocks_future_outcomes_zero_leakage() {
        let mut mem = HindsightMemory::open_in_memory("http://127.0.0.1:8888").unwrap();
        // Past event whose outcome wasn't known until t = 5000!
        mem.retain(MemoryRecord {
            id: "M-FUTURE-OUTCOME".into(),
            bank: MemoryBank::PaperTrades,
            instrument: Some("XAUUSD".into()),
            timeframe: Some("15m".into()),
            regime: Some("TREND".into()),
            strategy_version: "1.0.0".into(),
            source_hash: "sha".into(),
            event_time_ms: 1000,
            outcome_available_at_ms: 5000, // FUTURE relative to t=3000!
            confidence: 0.9,
            content: "XAUUSD bullish wave hit TP2 +3R".into(),
            tags: vec![],
        })
        .unwrap();

        // Past event whose outcome was already known at t = 2000
        mem.retain(MemoryRecord {
            id: "M-PAST-SAFE".into(),
            bank: MemoryBank::WaveExamples,
            instrument: Some("XAUUSD".into()),
            timeframe: Some("15m".into()),
            regime: Some("TREND".into()),
            strategy_version: "1.0.0".into(),
            source_hash: "sha".into(),
            event_time_ms: 1000,
            outcome_available_at_ms: 2000,
            confidence: 0.9,
            content: "XAUUSD bullish 15m BOS into FVG".into(),
            tags: vec![],
        })
        .unwrap();

        let hits_at_3000 = mem.recall(&RecallQuery {
            text: "XAUUSD bullish".into(),
            banks: vec![MemoryBank::PaperTrades, MemoryBank::WaveExamples],
            instrument: Some("XAUUSD".into()),
            timeframe: None,
            regime: None,
            as_of_ms: 3000,
            top_k: 10,
        });
        assert_eq!(hits_at_3000.len(), 1);
        assert_eq!(hits_at_3000[0].record.id, "M-PAST-SAFE");

        // At t=5000, outcome is legitimately known
        let hits_at_5000 = mem.recall(&RecallQuery {
            text: "XAUUSD bullish".into(),
            banks: vec![MemoryBank::PaperTrades, MemoryBank::WaveExamples],
            instrument: Some("XAUUSD".into()),
            timeframe: None,
            regime: None,
            as_of_ms: 5000,
            top_k: 10,
        });
        assert_eq!(hits_at_5000.len(), 2);
    }

    #[test]
    fn reflect_only_writes_to_research_hypotheses_never_approved_rules() {
        let mut mem = HindsightMemory::open_in_memory("http://127.0.0.1:8888").unwrap();
        let hyp = mem.reflect("wick sweep", 10_000).unwrap();
        assert!(hyp.requires_oos_validation_and_human_approval);
        let counts = mem.bank_counts();
        assert_eq!(counts["APPROVED_RULES"], 0);
        assert_eq!(counts["RESEARCH_HYPOTHESES"], 1);
    }
}
