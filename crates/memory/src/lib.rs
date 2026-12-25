//! Hindsight Memory Adapter (`retain`, `recall`, `reflect`) & Typed Knowledge Graph.
//!
//! Aligned verbatim with cloned upstream `hindsightai/hindsight` (MIT, commit `fc7ea87f381d`):
//! - `POST /v1/default/banks/{bank_id}/memories` (Retain)
//! - `POST /v1/default/banks/{bank_id}/memories/recall` (4-arm semantic+keyword+graph+temporal Recall)
//! - `POST /v1/default/banks/{bank_id}/reflect` (Reflect)
//! - `GET  /v1/default/banks/{bank_id}/graph` (Graph)
//! - `GET  /v1/default/banks/{bank_id}/stats` (Stats)
//!
//! Embedded local SQLite WAL + bank-partitioned pre-lowercased hybrid lexical/128-d vector index
//! provides deterministic zero-dependency offline execution with strict `as_of_ms` zero-leakage filtering.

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

    pub fn upstream_bank_slug(self) -> &'static str {
        match self {
            MemoryBank::CourseEvidence => "traddy-course-evidence",
            MemoryBank::ApprovedRules => "traddy-approved-rules",
            MemoryBank::WaveExamples => "traddy-wave-examples",
            MemoryBank::Counterexamples => "traddy-counterexamples",
            MemoryBank::PaperTrades => "traddy-paper-trades",
            MemoryBank::RejectedSetups => "traddy-rejected-setups",
            MemoryBank::ModelErrors => "traddy-model-errors",
            MemoryBank::ResearchHypotheses => "traddy-research-hypotheses",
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

/// Verified upstream `hindsightai/hindsight` (`fc7ea87f381d`) REST route builder.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HindsightUpstreamContract {
    pub base_url: String,
    pub pinned_upstream_commit: String,
}

impl HindsightUpstreamContract {
    pub fn new(base_url: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            pinned_upstream_commit: "fc7ea87f381d".into(),
        }
    }

    pub fn retain_url(&self, bank: MemoryBank) -> String {
        format!("{}/v1/default/banks/{}/memories", self.base_url, bank.upstream_bank_slug())
    }

    pub fn recall_url(&self, bank: MemoryBank) -> String {
        format!("{}/v1/default/banks/{}/memories/recall", self.base_url, bank.upstream_bank_slug())
    }

    pub fn reflect_url(&self, bank: MemoryBank) -> String {
        format!("{}/v1/default/banks/{}/reflect", self.base_url, bank.upstream_bank_slug())
    }

    pub fn graph_url(&self, bank: MemoryBank) -> String {
        format!("{}/v1/default/banks/{}/graph", self.base_url, bank.upstream_bank_slug())
    }

    pub fn stats_url(&self, bank: MemoryBank) -> String {
        format!("{}/v1/default/banks/{}/stats", self.base_url, bank.upstream_bank_slug())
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

struct IndexedRecord {
    record: MemoryRecord,
    content_lower: String,
    embedding: [f32; 128],
}

/// Deterministic local 128-dim signed character-trigram embedding (zero external API required).
fn local_embed_128_lower(lower: &str) -> [f32; 128] {
    let mut vec = [0.0f32; 128];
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

#[inline]
fn cosine_128(a: &[f32; 128], b: &[f32; 128]) -> f64 {
    let mut dot = 0.0f32;
    for i in 0..128 {
        dot += a[i] * b[i];
    }
    ((dot as f64) + 1.0) * 0.5
}

#[inline]
fn lexical_overlap_precomputed(query_terms: &[String], doc_lower: &str) -> f64 {
    if query_terms.is_empty() {
        return 0.0;
    }
    let mut hits = 0usize;
    for t in query_terms {
        if doc_lower.contains(t.as_str()) {
            hits += 1;
        }
    }
    hits as f64 / query_terms.len() as f64
}

pub struct HindsightMemory {
    conn: Connection,
    pub upstream_endpoint: String,
    pub upstream_contract: HindsightUpstreamContract,
    pub local_fallback_active: bool,
    /// EXP-002 optimization: bank-partitioned storage + pre-lowercased docs (zero query-time String allocs)
    by_bank: HashMap<MemoryBank, Vec<IndexedRecord>>,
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

        let mut by_bank: HashMap<MemoryBank, Vec<IndexedRecord>> = HashMap::new();
        for &b in MemoryBank::all() {
            by_bank.insert(b, Vec::new());
        }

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
                    let lower = rec.content.to_lowercase();
                    let emb = local_embed_128_lower(&lower);
                    by_bank.entry(rec.bank).or_default().push(IndexedRecord {
                        record: rec,
                        content_lower: lower,
                        embedding: emb,
                    });
                }
            }
        }

        Ok(Self {
            conn,
            upstream_endpoint: upstream_endpoint.into(),
            upstream_contract: HindsightUpstreamContract::new(upstream_endpoint),
            local_fallback_active: true,
            by_bank,
        })
    }

    /// Hindsight verb 1: `retain` — stores a redacted, provenance-tagged record in an explicit bank.
    pub fn retain(&mut self, mut record: MemoryRecord) -> Result<MemoryRecord, MemoryError> {
        record.content = redact_secrets(&record.content);
        for t in &mut record.tags {
            *t = redact_secrets(t);
        }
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

        let lower = record.content.to_lowercase();
        let emb = local_embed_128_lower(&lower);
        let bucket = self.by_bank.entry(record.bank).or_default();
        if let Some(pos) = bucket.iter().position(|ir| ir.record.id == record.id) {
            bucket[pos] = IndexedRecord {
                record: record.clone(),
                content_lower: lower,
                embedding: emb,
            };
        } else {
            bucket.push(IndexedRecord {
                record: record.clone(),
                content_lower: lower,
                embedding: emb,
            });
        }
        Ok(record)
    }

    /// Hindsight verb 2: `recall` — bank-partitioned hybrid lexical + local vector search with STRICT `as_of_ms` cutoff.
    pub fn recall(&self, query: &RecallQuery) -> Vec<RecallHit> {
        let q_lower = query.text.to_lowercase();
        let q_emb = local_embed_128_lower(&q_lower);
        let q_terms_set: HashSet<&str> = q_lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| s.len() >= 2)
            .collect();
        let q_terms: Vec<String> = q_terms_set.into_iter().map(String::from).collect();

        let target_banks: &[MemoryBank] = if query.banks.is_empty() {
            MemoryBank::all()
        } else {
            &query.banks
        };

        let top_k = query.top_k.max(1);
        let mut hits: Vec<RecallHit> = Vec::with_capacity(top_k * 2);

        for bank in target_banks {
            let Some(records) = self.by_bank.get(bank) else {
                continue;
            };
            for idx_rec in records {
                let rec = &idx_rec.record;
                // NON-NEGOTIABLE ZERO FUTURE LEAKAGE FILTER
                if rec.event_time_ms > query.as_of_ms || rec.outcome_available_at_ms > query.as_of_ms {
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

                let lex = lexical_overlap_precomputed(&q_terms, &idx_rec.content_lower);
                let vec_s = cosine_128(&q_emb, &idx_rec.embedding);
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
        }

        hits.sort_by(|a, b| {
            b.combined_score
                .partial_cmp(&a.combined_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        hits.truncate(top_k);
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
        for &b in MemoryBank::all() {
            let n = self.by_bank.get(&b).map(|v| v.len()).unwrap_or(0);
            counts.insert(b.as_str().to_string(), n);
        }
        counts
    }

    pub fn export_all(&self) -> Vec<MemoryRecord> {
        let mut out = Vec::new();
        for &b in MemoryBank::all() {
            if let Some(list) = self.by_bank.get(&b) {
                for ir in list {
                    out.push(ir.record.clone());
                }
            }
        }
        out.sort_by_key(|r| r.event_time_ms);
        out
    }

    pub fn delete_record(&mut self, id: &str) -> Result<bool, MemoryError> {
        let affected = self
            .conn
            .execute("DELETE FROM hindsight_memories WHERE id = ?1", params![id])
            .map_err(|e| MemoryError::Storage(e.to_string()))?;
        for list in self.by_bank.values_mut() {
            list.retain(|ir| ir.record.id != id);
        }
        Ok(affected > 0)
    }

    /// Attempts live HTTP/1.1 wire delivery to upstream `hindsightai/hindsight@fc7ea87f381d`
    /// (`POST /v1/default/banks/{bank_id}/memories`) with a strict 200ms timeout.
    /// Automatically fails over to embedded SQLite WAL (`local_fallback_active = true`) if unreachable.
    pub fn try_sync_retain_upstream(&mut self, record: &MemoryRecord) -> HindsightSyncReport {
        let url = self.upstream_contract.retain_url(record.bank);
        let safe_tags: Vec<String> = record.tags.iter().map(|t| redact_secrets(t)).collect();
        let payload = serde_json::json!({
            "items": [{
                "content": redact_secrets(&record.content),
                "context": format!(
                    "bank={} instrument={} timeframe={} regime={} strategy={} source_sha256={}",
                    record.bank.as_str(),
                    record.instrument.as_deref().unwrap_or("GLOBAL"),
                    record.timeframe.as_deref().unwrap_or("MULTI"),
                    record.regime.as_deref().unwrap_or("UNSPECIFIED"),
                    record.strategy_version,
                    record.source_hash
                ),
                "timestamp": record.event_time_ms,
                "metadata": {
                    "record_id": record.id,
                    "outcome_available_at_ms": record.outcome_available_at_ms,
                    "confidence": record.confidence,
                    "tags": safe_tags,
                }
            }]
        })
        .to_string();

        self.send_upstream_http("POST", &url, Some(&payload))
    }

    /// Probes upstream `hindsightai/hindsight@fc7ea87f381d` (`GET /v1/default/banks/{bank_id}/stats`).
    pub fn probe_upstream_stats(&mut self, bank: MemoryBank) -> HindsightSyncReport {
        let url = self.upstream_contract.stats_url(bank);
        self.send_upstream_http("GET", &url, None)
    }

    fn send_upstream_http(
        &mut self,
        method: &str,
        full_url: &str,
        body: Option<&str>,
    ) -> HindsightSyncReport {
        use std::io::{Read, Write};
        use std::net::{TcpStream, ToSocketAddrs};
        use std::time::Duration;

        let stripped = full_url.strip_prefix("http://").unwrap_or(full_url);
        let (host_port, path) = match stripped.find('/') {
            Some(idx) => (&stripped[..idx], &stripped[idx..]),
            None => (stripped, "/"),
        };

        let timeout = Duration::from_millis(200);
        let addr = match host_port.to_socket_addrs().ok().and_then(|mut it| it.next()) {
            Some(a) => a,
            None => {
                self.local_fallback_active = true;
                return HindsightSyncReport {
                    attempted_upstream: true,
                    upstream_reachable: false,
                    http_status: None,
                    endpoint_url: full_url.to_string(),
                    fallback_used: true,
                    error: Some(format!("unresolvable upstream host '{host_port}'")),
                };
            }
        };

        // Defense-in-depth SSRF guard: upstream Hindsight sync is restricted to local loopback only.
        if !addr.ip().is_loopback() {
            self.local_fallback_active = true;
            return HindsightSyncReport {
                attempted_upstream: true,
                upstream_reachable: false,
                http_status: None,
                endpoint_url: full_url.to_string(),
                fallback_used: true,
                error: Some(format!(
                    "SSRF_GUARD_BLOCKED: non-loopback upstream address '{}' denied",
                    addr.ip()
                )),
            };
        }

        let mut stream = match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => s,
            Err(e) => {
                self.local_fallback_active = true;
                return HindsightSyncReport {
                    attempted_upstream: true,
                    upstream_reachable: false,
                    http_status: None,
                    endpoint_url: full_url.to_string(),
                    fallback_used: true,
                    error: Some(format!("upstream unreachable (SQLite WAL fallback active): {e}")),
                };
            }
        };
        let _ = stream.set_read_timeout(Some(timeout));
        let _ = stream.set_write_timeout(Some(timeout));

        let req = if let Some(b) = body {
            format!(
                "{method} {path} HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{b}",
                b.len()
            )
        } else {
            format!("{method} {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n\r\n")
        };

        if let Err(e) = stream.write_all(req.as_bytes()) {
            self.local_fallback_active = true;
            return HindsightSyncReport {
                attempted_upstream: true,
                upstream_reachable: false,
                http_status: None,
                endpoint_url: full_url.to_string(),
                fallback_used: true,
                error: Some(format!("upstream write error: {e}")),
            };
        }

        let mut resp = String::new();
        let _ = stream.read_to_string(&mut resp);
        let code = resp
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse::<u16>().ok());
        let ok = matches!(code, Some(200..=299));
        self.local_fallback_active = !ok;
        HindsightSyncReport {
            attempted_upstream: true,
            upstream_reachable: ok,
            http_status: code,
            endpoint_url: full_url.to_string(),
            fallback_used: !ok,
            error: if ok {
                None
            } else {
                Some(format!("upstream returned status {:?}", code))
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HindsightSyncReport {
    pub attempted_upstream: bool,
    pub upstream_reachable: bool,
    pub http_status: Option<u16>,
    pub endpoint_url: String,
    pub fallback_used: bool,
    pub error: Option<String>,
}

/// Typed Knowledge Graph (`KNOWLEDGE_GRAPH.md`) backed by `petgraph::DiGraph`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KgNode {
    pub id: String,
    pub node_type: String,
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

    pub fn seeded_verified() -> Self {
        let mut kg = Self::new();
        let nodes = vec![
            KgNode { id: "INST-ICC".into(), node_type: "Instructor".into(), label: "ICC Intraday Manual (FR)".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "INST-SAMI".into(), node_type: "Instructor".into(), label: "Sami / Sam9y (Sheets Only)".into(), namespace: "SAMI".into(), source_hash: Some("92f33230337781eb".into()), verified: false },
            KgNode { id: "INST-CUE".into(), node_type: "Instructor".into(), label: "Cue Banks (WSA Unrecovered)".into(), namespace: "CUEBANKS".into(), source_hash: Some("5a58502555db4393".into()), verified: false },
            KgNode { id: "INST-SCI".into(), node_type: "Instructor".into(), label: "SCI (Missing — 0 Rules)".into(), namespace: "SCI".into(), source_hash: None, verified: false },
            KgNode { id: "LES-ICC-S1".into(), node_type: "Lesson".into(), label: "Sec 1.2 & 2.1: Original Creator".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "LES-ICC-S3".into(), node_type: "Lesson".into(), label: "Sec 3.1-3.3: BOS/FVG/CHoCH".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "RULE-BOS-15M".into(), node_type: "Rule".into(), label: "ICC-R03: 15M Body BOS".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "RULE-FVG".into(), node_type: "Rule".into(), label: "ICC-R04: 3-Candle FVG".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "RULE-CHOCH-5M".into(), node_type: "Rule".into(), label: "ICC-R05: 5M CHoCH Window".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "EXC-WICK".into(), node_type: "Exception".into(), label: "Wick Sweep -> WAIT".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "NEWS-TEMPETE".into(), node_type: "NewsEvent".into(), label: "Sami Tempête vs Calme".into(), namespace: "SAMI".into(), source_hash: Some("92f33230337781eb".into()), verified: false },
            KgNode { id: "STRAT-V1".into(), node_type: "StrategyVersion".into(), label: "ICC Wave v1.0 (Pine+Rust)".into(), namespace: "ICC".into(), source_hash: Some("a8d40400dc901bfc".into()), verified: true },
            KgNode { id: "EXP-WF-01".into(), node_type: "Experiment".into(), label: "Multi-Regime Ablations".into(), namespace: "RESEARCH".into(), source_hash: None, verified: true },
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
        kg.add_edge("INST-SAMI", "NEWS-TEMPETE", "HYPOTHESIS");
        kg.add_edge("NEWS-TEMPETE", "EXP-WF-01", "CONTEXT");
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
    fn upstream_hindsight_routes_match_verified_v1_contract() {
        let c = HindsightUpstreamContract::new("http://127.0.0.1:8888/");
        assert_eq!(
            c.recall_url(MemoryBank::WaveExamples),
            "http://127.0.0.1:8888/v1/default/banks/traddy-wave-examples/memories/recall"
        );
        assert_eq!(
            c.reflect_url(MemoryBank::ResearchHypotheses),
            "http://127.0.0.1:8888/v1/default/banks/traddy-research-hypotheses/reflect"
        );
    }

    #[test]
    fn recall_strictly_blocks_future_outcomes_zero_leakage() {
        let mut mem = HindsightMemory::open_in_memory("http://127.0.0.1:8888").unwrap();
        mem.retain(MemoryRecord {
            id: "M-FUTURE-OUTCOME".into(),
            bank: MemoryBank::PaperTrades,
            instrument: Some("XAUUSD".into()),
            timeframe: Some("15m".into()),
            regime: Some("TREND".into()),
            strategy_version: "1.0.0".into(),
            source_hash: "sha".into(),
            event_time_ms: 1000,
            outcome_available_at_ms: 5000,
            confidence: 0.9,
            content: "XAUUSD bullish wave hit TP2 +3R".into(),
            tags: vec![],
        })
        .unwrap();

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

    #[test]
    fn upstream_http_wire_sync_delivers_and_fails_over_cleanly_to_local_wal() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        // Spin up a real local mock Hindsight v1 listener on an ephemeral port
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let mut captured_req = String::new();
            if let Ok((mut stream, _)) = listener.accept() {
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(250)));
                let mut buf = [0u8; 4096];
                if let Ok(n) = stream.read(&mut buf) {
                    captured_req = String::from_utf8_lossy(&buf[..n]).to_string();
                }
                let resp = "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}";
                let _ = stream.write_all(resp.as_bytes());
            }
            captured_req
        });

        let mut mem = HindsightMemory::open_in_memory(&format!("http://{addr}")).unwrap();
        let rec = mem
            .retain(MemoryRecord {
                id: "MEM-HTTP-WIRE-01".into(),
                bank: MemoryBank::WaveExamples,
                instrument: Some("XAUUSD".into()),
                timeframe: Some("15m".into()),
                regime: Some("TREND".into()),
                strategy_version: "1.0.0".into(),
                source_hash: "a8d40400dc901bfc".into(),
                event_time_ms: 10_000,
                outcome_available_at_ms: 12_000,
                confidence: 0.91,
                content: "Wire sync test with secret=sk-ant-neverleak9999999".into(),
                tags: vec!["WIRE_TEST".into()],
            })
            .unwrap();
        let sync = mem.try_sync_retain_upstream(&rec);
        let captured = server.join().unwrap();
        assert!(sync.upstream_reachable);
        assert_eq!(sync.http_status, Some(200));
        assert!(!sync.fallback_used);
        assert!(!mem.local_fallback_active);
        assert!(captured.starts_with("POST /v1/default/banks/traddy-wave-examples/memories HTTP/1.1"));
        assert!(!captured.contains("sk-ant-neverleak"));

        // Now test unreachable port -> automatic failover back to local SQLite WAL
        let dead_listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let dead_addr = dead_listener.local_addr().unwrap();
        drop(dead_listener);
        let mut offline_mem =
            HindsightMemory::open_in_memory(&format!("http://{dead_addr}")).unwrap();
        let fail_sync = offline_mem.probe_upstream_stats(MemoryBank::WaveExamples);
        assert!(!fail_sync.upstream_reachable);
        assert!(fail_sync.fallback_used);
        assert!(offline_mem.local_fallback_active);
    }

    #[test]
    fn non_loopback_upstream_blocked_by_ssrf_guard_and_tags_redacted() {
        let mut mem = HindsightMemory::open_in_memory("http://169.254.169.254:80").unwrap();
        let rec = mem
            .retain(MemoryRecord {
                id: "MEM-SSRF-TAG-01".into(),
                bank: MemoryBank::ModelErrors,
                instrument: Some("XAUUSD".into()),
                timeframe: None,
                regime: None,
                strategy_version: "1.0.0".into(),
                source_hash: "test".into(),
                event_time_ms: 10_000,
                outcome_available_at_ms: 10_000,
                confidence: 0.5,
                content: "Check tag redaction".into(),
                tags: vec!["tag_key=sk-ant-tagsecret999999".into()],
            })
            .unwrap();
        assert!(rec.tags.iter().all(|t| !t.contains("sk-ant-tagsecret")));

        let rep = mem.probe_upstream_stats(MemoryBank::ModelErrors);
        assert!(!rep.upstream_reachable);
        assert!(rep.fallback_used);
        assert!(rep
            .error
            .as_deref()
            .unwrap_or("")
            .contains("SSRF_GUARD_BLOCKED"));
    }
}

