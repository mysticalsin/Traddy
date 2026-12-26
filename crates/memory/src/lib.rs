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
use std::collections::{BinaryHeap, HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use thiserror::Error;
use traddy_audit::redact_secrets;
use traddy_domain::{MarketRegime, TenantId, Timeframe};
use traddy_tenancy::configure_sqlite_connection;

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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecallReceipt {
    pub query_text: String,
    pub as_of_ms: i64,
    pub banks_searched: Vec<String>,
    pub candidates_scanned: usize,
    pub future_records_blocked: usize,
    pub returned_count: usize,
    pub latency_us: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MemoryTelemetry {
    pub schema_version: String,
    pub total_records: usize,
    pub recall_queries_served: u64,
    pub avg_recall_latency_us: f64,
    pub last_rebuild_ms: i64,
    pub local_fallback_active: bool,
    pub bank_counts: HashMap<String, usize>,
}

#[derive(Clone)]
struct ScoredHit {
    score_bits: u64,
    idx: usize,
    hit: RecallHit,
}

impl PartialEq for ScoredHit {
    fn eq(&self, other: &Self) -> bool {
        self.score_bits == other.score_bits && self.idx == other.idx
    }
}
impl Eq for ScoredHit {}
impl PartialOrd for ScoredHit {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for ScoredHit {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Min-heap order by score so pop() evicts lowest-scoring candidate cleanly
        other
            .score_bits
            .cmp(&self.score_bits)
            .then_with(|| other.idx.cmp(&self.idx))
    }
}

fn canonical_timeframe_matches(record_tf: Option<&str>, query_tf: &str) -> bool {
    let Some(rec_raw) = record_tf else {
        return false;
    };
    if rec_raw.eq_ignore_ascii_case(query_tf) {
        return true;
    }
    match (
        Timeframe::parse_flexible(rec_raw),
        Timeframe::parse_flexible(query_tf),
    ) {
        (Some(a), Some(b)) => a == b,
        _ => false,
    }
}

fn canonical_regime_matches(record_reg: Option<&str>, query_reg: &str) -> bool {
    let Some(rec_raw) = record_reg else {
        return false;
    };
    if rec_raw.eq_ignore_ascii_case(query_reg) {
        return true;
    }
    let a = MarketRegime::parse_flexible(rec_raw);
    let b = MarketRegime::parse_flexible(query_reg);
    a != MarketRegime::Unknown && a == b
}

pub struct HindsightMemory {
    conn: Connection,
    tenant_id: TenantId,
    pub upstream_endpoint: String,
    pub upstream_contract: HindsightUpstreamContract,
    pub local_fallback_active: bool,
    pub schema_version: String,
    pub last_rebuild_ms: i64,
    recall_queries_served: AtomicU64,
    total_recall_us: AtomicU64,
    /// EXP-002 optimization: bank-partitioned storage + pre-lowercased docs (zero query-time String allocs)
    by_bank: HashMap<MemoryBank, Vec<IndexedRecord>>,
    /// O(1) lookup eliminating bank-move RAM desync (ONT-10) and O(N) `export_all().find()` scans!
    id_index: HashMap<String, (MemoryBank, usize)>,
}

impl HindsightMemory {
    pub fn open_in_memory(upstream_endpoint: &str) -> Result<Self, MemoryError> {
        Self::open_in_memory_for_tenant(TenantId::default_local(), upstream_endpoint)
    }

    pub fn open_in_memory_for_tenant(
        tenant_id: TenantId,
        upstream_endpoint: &str,
    ) -> Result<Self, MemoryError> {
        let conn = Connection::open_in_memory().map_err(|e| MemoryError::Storage(e.to_string()))?;
        Self::init(conn, tenant_id, upstream_endpoint)
    }

    pub fn open_sqlite_wal(path: &str, upstream_endpoint: &str) -> Result<Self, MemoryError> {
        Self::open_sqlite_wal_for_tenant(TenantId::default_local(), path, upstream_endpoint)
    }

    pub fn open_sqlite_wal_for_tenant(
        tenant_id: TenantId,
        path: &str,
        upstream_endpoint: &str,
    ) -> Result<Self, MemoryError> {
        let conn = Connection::open(path).map_err(|e| MemoryError::Storage(e.to_string()))?;
        Self::init(conn, tenant_id, upstream_endpoint)
    }

    pub fn tenant_id(&self) -> &TenantId {
        &self.tenant_id
    }

    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// Flushes and truncates the SQLite WAL sidecar into the main `.db` file prior to snapshotting/backup.
    pub fn checkpoint_wal(&self) -> Result<(), MemoryError> {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                let _busy: i64 = r.get(0)?;
                Ok(())
            })
            .map_err(|e| MemoryError::Storage(format!("wal_checkpoint failed: {e}")))
    }

    fn init(
        conn: Connection,
        tenant_id: TenantId,
        upstream_endpoint: &str,
    ) -> Result<Self, MemoryError> {
        configure_sqlite_connection(&conn).map_err(|e| MemoryError::Storage(e.to_string()))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS memory_meta (
                key TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS hindsight_memories (
                id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL DEFAULT 'default',
                bank TEXT NOT NULL,
                event_time_ms INTEGER NOT NULL,
                outcome_available_at_ms INTEGER NOT NULL,
                payload_json TEXT NOT NULL
            );",
        )
        .map_err(|e| MemoryError::Storage(e.to_string()))?;

        // Smooth idempotent migration + drop unused dead index `idx_hindsight_bank_time`
        let _ = conn.execute(
            "ALTER TABLE hindsight_memories ADD COLUMN tenant_id TEXT NOT NULL DEFAULT 'default'",
            [],
        );
        conn.execute_batch(
            "DROP INDEX IF EXISTS idx_hindsight_bank_time;
             CREATE INDEX IF NOT EXISTS idx_hindsight_tenant_time
                ON hindsight_memories(tenant_id, event_time_ms ASC);
             CREATE INDEX IF NOT EXISTS idx_hindsight_tenant_bank_time
                ON hindsight_memories(tenant_id, bank, event_time_ms ASC);
             CREATE INDEX IF NOT EXISTS idx_hindsight_tenant_bank_causal
                ON hindsight_memories(tenant_id, bank, outcome_available_at_ms DESC);",
        )
        .map_err(|e| MemoryError::Storage(e.to_string()))?;

        let schema_version = "2.0.0".to_string();
        conn.execute(
            "INSERT INTO memory_meta (key, value) VALUES ('schema_version', ?1)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![&schema_version],
        )
        .map_err(|e| MemoryError::Storage(e.to_string()))?;
        conn.execute(
            "INSERT INTO memory_meta (key, value) VALUES ('embedding_dim', '128')
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [],
        )
        .map_err(|e| MemoryError::Storage(e.to_string()))?;

        let mut mem = Self {
            conn,
            tenant_id,
            upstream_endpoint: upstream_endpoint.into(),
            upstream_contract: HindsightUpstreamContract::new(upstream_endpoint),
            local_fallback_active: true,
            schema_version,
            last_rebuild_ms: 0,
            recall_queries_served: AtomicU64::new(0),
            total_recall_us: AtomicU64::new(0),
            by_bank: HashMap::new(),
            id_index: HashMap::new(),
        };
        let _ = mem.rebuild_index()?;
        Ok(mem)
    }

    /// Rebuilds the in-memory tenant-scoped bank-partitioned hybrid lexical/vector index directly from SQLite WAL
    /// using composite index `idx_hindsight_tenant_time(tenant_id, event_time_ms ASC)`.
    pub fn rebuild_index(&mut self) -> Result<usize, MemoryError> {
        self.by_bank.clear();
        self.id_index.clear();
        for &b in MemoryBank::all() {
            self.by_bank.insert(b, Vec::new());
        }
        let mut count = 0usize;
        {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "SELECT payload_json FROM hindsight_memories
                     WHERE tenant_id = ?1
                     ORDER BY event_time_ms ASC",
                )
                .map_err(|e| MemoryError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![self.tenant_id.as_str()], |r| r.get::<_, String>(0))
                .map_err(|e| MemoryError::Storage(e.to_string()))?;
            for r in rows {
                let json = r.map_err(|e| MemoryError::Storage(e.to_string()))?;
                if let Ok(rec) = serde_json::from_str::<MemoryRecord>(&json) {
                    let lower = rec.content.to_lowercase();
                    let emb = local_embed_128_lower(&lower);
                    let bank = rec.bank;
                    let id = rec.id.clone();
                    let bucket = self.by_bank.entry(bank).or_default();
                    let pos = bucket.len();
                    bucket.push(IndexedRecord {
                        record: rec,
                        content_lower: lower,
                        embedding: emb,
                    });
                    self.id_index.insert(id, (bank, pos));
                    count += 1;
                }
            }
        }
        self.last_rebuild_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        Ok(count)
    }

    /// O(1) lookup of any retained record by `id` (replaces O(N) `export_all().find()`).
    pub fn get_record(&self, id: &str) -> Option<&MemoryRecord> {
        let (bank, idx) = self.id_index.get(id)?;
        self.by_bank.get(bank)?.get(*idx).map(|ir| &ir.record)
    }

    fn insert_in_memory_indexed(&mut self, record: MemoryRecord) {
        let lower = record.content.to_lowercase();
        let emb = local_embed_128_lower(&lower);
        let new_bank = record.bank;
        let id = record.id.clone();

        // Remove from prior bank if `id` already existed (fixes ONT-10 bank-move RAM desync!)
        if let Some((old_bank, old_idx)) = self.id_index.get(&id).copied() {
            if old_bank == new_bank {
                if let Some(bucket) = self.by_bank.get_mut(&new_bank) {
                    if old_idx < bucket.len() && bucket[old_idx].record.id == id {
                        bucket[old_idx] = IndexedRecord {
                            record,
                            content_lower: lower,
                            embedding: emb,
                        };
                        return;
                    }
                }
            } else if let Some(old_bucket) = self.by_bank.get_mut(&old_bank) {
                if old_idx < old_bucket.len() && old_bucket[old_idx].record.id == id {
                    old_bucket.swap_remove(old_idx);
                    if let Some(moved) = old_bucket.get(old_idx) {
                        self.id_index
                            .insert(moved.record.id.clone(), (old_bank, old_idx));
                    }
                }
            }
        }

        let bucket = self.by_bank.entry(new_bank).or_default();
        let pos = bucket.len();
        bucket.push(IndexedRecord {
            record,
            content_lower: lower,
            embedding: emb,
        });
        self.id_index.insert(id, (new_bank, pos));
    }

    pub fn telemetry(&self) -> MemoryTelemetry {
        let counts = self.bank_counts();
        let total_records = counts.values().sum();
        let queries = self.recall_queries_served.load(Ordering::Relaxed);
        let total_us = self.total_recall_us.load(Ordering::Relaxed);
        let avg_us = if queries > 0 {
            ((total_us as f64 / queries as f64) * 100.0).round() / 100.0
        } else {
            0.0
        };
        MemoryTelemetry {
            schema_version: self.schema_version.clone(),
            total_records,
            recall_queries_served: queries,
            avg_recall_latency_us: avg_us,
            last_rebuild_ms: self.last_rebuild_ms,
            local_fallback_active: self.local_fallback_active,
            bank_counts: counts,
        }
    }

    /// Hindsight verb 1: `retain` — stores a redacted, tenant-scoped, provenance-tagged record in an explicit bank.
    pub fn retain(&mut self, mut record: MemoryRecord) -> Result<MemoryRecord, MemoryError> {
        record.content = redact_secrets(&record.content);
        for t in &mut record.tags {
            *t = redact_secrets(t);
        }
        let json = serde_json::to_string(&record).map_err(|e| MemoryError::Storage(e.to_string()))?;
        {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "INSERT INTO hindsight_memories (id, tenant_id, bank, event_time_ms, outcome_available_at_ms, payload_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(id) DO UPDATE SET
                        tenant_id = excluded.tenant_id,
                        bank = excluded.bank,
                        event_time_ms = excluded.event_time_ms,
                        outcome_available_at_ms = excluded.outcome_available_at_ms,
                        payload_json = excluded.payload_json",
                )
                .map_err(|e| MemoryError::Storage(e.to_string()))?;
            stmt.execute(params![
                record.id,
                self.tenant_id.as_str(),
                record.bank.as_str(),
                record.event_time_ms,
                record.outcome_available_at_ms,
                json
            ])
            .map_err(|e| MemoryError::Storage(e.to_string()))?;
        }

        self.insert_in_memory_indexed(record.clone());
        Ok(record)
    }

    /// Batched transactional retain (`BEGIN IMMEDIATE ... COMMIT`) eliminating N+1 autocommit stalls on bulk ingest.
    pub fn retain_batch(
        &mut self,
        records: Vec<MemoryRecord>,
    ) -> Result<Vec<MemoryRecord>, MemoryError> {
        if records.is_empty() {
            return Ok(Vec::new());
        }
        self.conn
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| MemoryError::Storage(e.to_string()))?;

        let mut cleaned = Vec::with_capacity(records.len());
        let tx_res = (|| -> Result<(), MemoryError> {
            let mut stmt = self
                .conn
                .prepare_cached(
                    "INSERT INTO hindsight_memories (id, tenant_id, bank, event_time_ms, outcome_available_at_ms, payload_json)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(id) DO UPDATE SET
                        tenant_id = excluded.tenant_id,
                        bank = excluded.bank,
                        event_time_ms = excluded.event_time_ms,
                        outcome_available_at_ms = excluded.outcome_available_at_ms,
                        payload_json = excluded.payload_json",
                )
                .map_err(|e| MemoryError::Storage(e.to_string()))?;
            for mut record in records {
                record.content = redact_secrets(&record.content);
                for t in &mut record.tags {
                    *t = redact_secrets(t);
                }
                let json = serde_json::to_string(&record)
                    .map_err(|e| MemoryError::Storage(e.to_string()))?;
                stmt.execute(params![
                    record.id,
                    self.tenant_id.as_str(),
                    record.bank.as_str(),
                    record.event_time_ms,
                    record.outcome_available_at_ms,
                    json
                ])
                .map_err(|e| MemoryError::Storage(e.to_string()))?;
                cleaned.push(record);
            }
            Ok(())
        })();

        match tx_res {
            Ok(()) => {
                self.conn
                    .execute_batch("COMMIT;")
                    .map_err(|e| MemoryError::Storage(e.to_string()))?;
                for rec in &cleaned {
                    self.insert_in_memory_indexed(rec.clone());
                }
                Ok(cleaned)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    /// Hindsight verb 2: `recall` — bank-partitioned hybrid lexical + local vector search with STRICT `as_of_ms` cutoff.
    pub fn recall(&self, query: &RecallQuery) -> Vec<RecallHit> {
        self.recall_with_receipt(query).0
    }

    /// Runs `recall` using canonical Timeframe/MarketRegime normalization and a bounded top-K `BinaryHeap`,
    /// returning both ranked `RecallHit`s and an auditable `RecallReceipt`.
    pub fn recall_with_receipt(&self, query: &RecallQuery) -> (Vec<RecallHit>, RecallReceipt) {
        let t0 = Instant::now();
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
        let mut heap: BinaryHeap<ScoredHit> = BinaryHeap::with_capacity(top_k + 1);
        let mut candidates_scanned = 0usize;
        let mut future_records_blocked = 0usize;

        for bank in target_banks {
            let Some(records) = self.by_bank.get(bank) else {
                continue;
            };
            for idx_rec in records {
                candidates_scanned += 1;
                let rec = &idx_rec.record;
                // NON-NEGOTIABLE ZERO FUTURE LEAKAGE FILTER
                if rec.event_time_ms > query.as_of_ms || rec.outcome_available_at_ms > query.as_of_ms {
                    future_records_blocked += 1;
                    continue;
                }
                if let Some(ref inst) = query.instrument {
                    if !rec
                        .instrument
                        .as_deref()
                        .is_some_and(|ri| ri.eq_ignore_ascii_case(inst))
                    {
                        continue;
                    }
                }
                if let Some(ref tf) = query.timeframe {
                    if !canonical_timeframe_matches(rec.timeframe.as_deref(), tf) {
                        continue;
                    }
                }
                if let Some(ref reg) = query.regime {
                    if !canonical_regime_matches(rec.regime.as_deref(), reg) {
                        continue;
                    }
                }

                let lex = lexical_overlap_precomputed(&q_terms, &idx_rec.content_lower);
                let vec_s = cosine_128(&q_emb, &idx_rec.embedding);
                let age_days = ((query.as_of_ms - rec.event_time_ms).max(0) as f64) / 86_400_000.0;
                let fresh = 1.0 / (1.0 + age_days * 0.05);
                let combined =
                    (0.50 * lex + 0.35 * vec_s + 0.15 * fresh) * rec.confidence.clamp(0.1, 1.0);
                let rounded = (combined * 1000.0).round() / 1000.0;
                let score_bits = rounded.max(0.0).to_bits();

                if heap.len() == top_k {
                    if let Some(min_top) = heap.peek() {
                        if score_bits <= min_top.score_bits {
                            continue;
                        }
                    }
                }

                heap.push(ScoredHit {
                    score_bits,
                    idx: candidates_scanned,
                    hit: RecallHit {
                        record: rec.clone(),
                        lexical_score: (lex * 1000.0).round() / 1000.0,
                        vector_score: (vec_s * 1000.0).round() / 1000.0,
                        freshness_score: (fresh * 1000.0).round() / 1000.0,
                        combined_score: rounded,
                        comparability_reason: format!(
                            "bank={} inst={} as_of_verified=true",
                            rec.bank.as_str(),
                            rec.instrument.as_deref().unwrap_or("ANY")
                        ),
                    },
                });
                if heap.len() > top_k {
                    heap.pop();
                }
            }
        }

        let mut hits: Vec<RecallHit> = heap.into_iter().map(|s| s.hit).collect();
        hits.sort_by(|a, b| {
            b.combined_score
                .partial_cmp(&a.combined_score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let latency_us = t0.elapsed().as_micros() as u64;
        self.recall_queries_served.fetch_add(1, Ordering::Relaxed);
        self.total_recall_us.fetch_add(latency_us, Ordering::Relaxed);

        let receipt = RecallReceipt {
            query_text: query.text.clone(),
            as_of_ms: query.as_of_ms,
            banks_searched: target_banks.iter().map(|b| b.as_str().to_string()).collect(),
            candidates_scanned,
            future_records_blocked,
            returned_count: hits.len(),
            latency_us,
        };
        (hits, receipt)
    }

    /// Hindsight verb 3: `reflect` — clusters recalled post-outcome memories by instrument, bank,
    /// and recurring failure/setup patterns, synthesizing a versioned ResearchHypothesis strictly into
    /// `MemoryBank::ResearchHypotheses`; NEVER modifies `ApprovedRules`.
    pub fn reflect(
        &mut self,
        topic: &str,
        as_of_ms: i64,
    ) -> Result<ReflectionHypothesis, MemoryError> {
        let hits = self.recall(&RecallQuery {
            text: topic.into(),
            banks: vec![
                MemoryBank::PaperTrades,
                MemoryBank::RejectedSetups,
                MemoryBank::Counterexamples,
                MemoryBank::ModelErrors,
            ],
            instrument: None,
            timeframe: None,
            regime: None,
            as_of_ms,
            top_k: 16,
        });
        let ids: Vec<String> = hits.iter().map(|h| h.record.id.clone()).collect();
        let mut by_inst: HashMap<String, usize> = HashMap::new();
        let mut by_bank: HashMap<&'static str, usize> = HashMap::new();
        let mut pattern_hits: HashMap<&'static str, usize> = HashMap::new();
        for h in &hits {
            let inst = h
                .record
                .instrument
                .clone()
                .unwrap_or_else(|| "MULTI_INSTRUMENT".into());
            *by_inst.entry(inst).or_insert(0) += 1;
            *by_bank.entry(h.record.bank.as_str()).or_insert(0) += 1;
            let low = h.record.content.to_lowercase();
            for pat in ["wick", "session", "gap", "stop", "news", "fvg", "choch", "slippage"] {
                if low.contains(pat) {
                    *pattern_hits.entry(pat).or_insert(0) += 1;
                }
            }
        }
        let dominant_inst = by_inst
            .into_iter()
            .max_by_key(|(_, c)| *c)
            .map(|(k, c)| format!("{k} ({c})"))
            .unwrap_or_else(|| "NONE".into());
        let mut top_patterns: Vec<(&'static str, usize)> = pattern_hits.into_iter().collect();
        top_patterns.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        let pattern_summary = if top_patterns.is_empty() {
            "insufficient post-outcome cluster evidence".to_string()
        } else {
            top_patterns
                .iter()
                .take(3)
                .map(|(p, c)| format!("{p}={c}"))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let bank_summary: String = by_bank
            .iter()
            .map(|(b, c)| format!("{b}:{c}"))
            .collect::<Vec<_>>()
            .join(", ");

        let hyp_id = format!("HYP-{}", uuid::Uuid::new_v4().simple());
        let proposal = format!(
            "Clustered reflection on '{topic}' from {} post-outcome memories (as_of={as_of_ms}; dominant_instrument={dominant_inst}; banks=[{bank_summary}]; recurring_patterns=[{pattern_summary}]): test candidate refinement via purged walk-forward OOS backtest before human review.",
            ids.len()
        );

        self.retain(MemoryRecord {
            id: hyp_id.clone(),
            bank: MemoryBank::ResearchHypotheses,
            instrument: None,
            timeframe: None,
            regime: None,
            strategy_version: "reflection-v2-clustered".into(),
            source_hash: "HINDSIGHT_REFLECT".into(),
            event_time_ms: as_of_ms,
            outcome_available_at_ms: as_of_ms,
            confidence: (0.35 + (ids.len().min(10) as f64) * 0.04).clamp(0.35, 0.75),
            content: proposal.clone(),
            tags: vec![
                "REFLECTION_HYPOTHESIS".into(),
                "UNAPPROVED".into(),
                "CLUSTERED".into(),
            ],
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
            .execute(
                "DELETE FROM hindsight_memories WHERE id = ?1 AND tenant_id = ?2",
                params![id, self.tenant_id.as_str()],
            )
            .map_err(|e| MemoryError::Storage(e.to_string()))?;
        if let Some((bank, idx)) = self.id_index.remove(id) {
            if let Some(bucket) = self.by_bank.get_mut(&bank) {
                if idx < bucket.len() && bucket[idx].record.id == id {
                    bucket.swap_remove(idx);
                    if let Some(moved) = bucket.get(idx) {
                        self.id_index
                            .insert(moved.record.id.clone(), (bank, idx));
                    }
                }
            }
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

    /// Wire verb: upstream `POST /v1/default/banks/{bank_id}/memories/recall`.
    pub fn try_recall_upstream(&mut self, bank: MemoryBank, query: &RecallQuery) -> HindsightSyncReport {
        let url = self.upstream_contract.recall_url(bank);
        let payload = serde_json::json!({
            "query": redact_secrets(&query.text),
            "as_of_ms": query.as_of_ms,
            "top_k": query.top_k,
            "instrument": query.instrument,
            "timeframe": query.timeframe,
            "regime": query.regime,
        })
        .to_string();
        self.send_upstream_http("POST", &url, Some(&payload))
    }

    /// Wire verb: upstream `POST /v1/default/banks/{bank_id}/reflect`.
    pub fn try_reflect_upstream(&mut self, bank: MemoryBank, topic: &str) -> HindsightSyncReport {
        let url = self.upstream_contract.reflect_url(bank);
        let payload = serde_json::json!({
            "query": redact_secrets(topic),
            "budget": "mid"
        })
        .to_string();
        self.send_upstream_http("POST", &url, Some(&payload))
    }

    /// Wire verb: upstream `GET /v1/default/banks/{bank_id}/graph`.
    pub fn try_graph_upstream(&mut self, bank: MemoryBank) -> HindsightSyncReport {
        let url = self.upstream_contract.graph_url(bank);
        self.send_upstream_http("GET", &url, None)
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

fn default_acl_scope() -> String {
    "PUBLIC_RESEARCH".to_string()
}

/// Typed Knowledge Graph (`KNOWLEDGE_GRAPH.md`) backed by `petgraph::DiGraph`.
/// Enforces all 11 canonical V8 entity types, citation locators, and ACL scoping.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KgNode {
    pub id: String,
    pub node_type: String,
    pub label: String,
    pub namespace: String,
    pub source_hash: Option<String>,
    pub verified: bool,
    #[serde(default)]
    pub locator: Option<String>,
    #[serde(default = "default_acl_scope")]
    pub acl_scope: String, // "PUBLIC_RESEARCH" | "LOCAL_PRIVATE_COURSE" | "ACCOUNT_PRIVATE"
    #[serde(default)]
    pub evidence_excerpt: Option<String>,
    #[serde(default)]
    pub event_time_ms: Option<i64>,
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
            let already = self
                .graph
                .edges_connecting(a, b)
                .any(|e| e.weight() == relation);
            if !already {
                self.graph.add_edge(a, b, relation.to_string());
            }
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

    /// Dynamically links a retained `MemoryRecord` into the Knowledge Graph as a `TradeExample`,
    /// `FailureMode`, `Experiment`, or `Lesson` node connected to matching `Instrument` and `StrategyVersion`.
    pub fn link_memory_record(&mut self, rec: &MemoryRecord) {
        let (node_type, acl_scope) = match rec.bank {
            MemoryBank::CourseEvidence => ("Lesson", "LOCAL_PRIVATE_COURSE"),
            MemoryBank::ApprovedRules => ("Rule", "PUBLIC_RESEARCH"),
            MemoryBank::WaveExamples | MemoryBank::PaperTrades => ("TradeExample", "ACCOUNT_PRIVATE"),
            MemoryBank::Counterexamples | MemoryBank::RejectedSetups | MemoryBank::ModelErrors => {
                ("FailureMode", "PUBLIC_RESEARCH")
            }
            MemoryBank::ResearchHypotheses => ("Experiment", "PUBLIC_RESEARCH"),
        };
        let node_id = format!("MEM-{}", rec.id);
        let snippet: String = rec.content.chars().take(120).collect();
        self.add_node(KgNode {
            id: node_id.clone(),
            node_type: node_type.into(),
            label: format!("{}: {}", rec.bank.as_str(), rec.id),
            namespace: rec
                .instrument
                .clone()
                .unwrap_or_else(|| rec.bank.as_str().to_string()),
            source_hash: Some(rec.source_hash.clone()),
            verified: matches!(
                rec.bank,
                MemoryBank::CourseEvidence | MemoryBank::ApprovedRules | MemoryBank::PaperTrades
            ),
            locator: Some(format!("hindsight://{}/{}", rec.bank.as_str(), rec.id)),
            acl_scope: acl_scope.into(),
            evidence_excerpt: Some(snippet),
            event_time_ms: Some(rec.event_time_ms),
        });
        if let Some(ref inst) = rec.instrument {
            let inst_id = format!("INSTR-{}", inst.to_uppercase());
            if !self.index.contains_key(&inst_id) {
                self.add_node(KgNode {
                    id: inst_id.clone(),
                    node_type: "Instrument".into(),
                    label: inst.to_uppercase(),
                    namespace: "MARKET".into(),
                    source_hash: Some("canonical-registry".into()),
                    verified: true,
                    locator: Some(format!("crates/domain/src/lib.rs#{inst}")),
                    acl_scope: "PUBLIC_RESEARCH".into(),
                    evidence_excerpt: Some(format!("Canonical instrument metadata for {inst}")),
                    event_time_ms: None,
                });
            }
            self.add_edge(&node_id, &inst_id, "OBSERVED_ON");
        }
        self.add_edge(&node_id, "STRAT-V1", "EVIDENCE_FOR");
    }

    /// Queries the Knowledge Graph with entity type, namespace, text search, and ACL enforcement.
    /// When `allow_private_acl` is `false`, `LOCAL_PRIVATE_COURSE` and `ACCOUNT_PRIVATE` nodes are hidden.
    pub fn query_graph(
        &self,
        entity_type: Option<&str>,
        namespace: Option<&str>,
        text: Option<&str>,
        allow_private_acl: bool,
    ) -> KnowledgeGraphSnapshot {
        let q_low = text.map(|t| t.trim().to_lowercase()).filter(|s| !s.is_empty());
        let allowed_ids: HashSet<String> = self
            .graph
            .node_weights()
            .filter(|n| {
                if !allow_private_acl && n.acl_scope != "PUBLIC_RESEARCH" {
                    return false;
                }
                if let Some(et) = entity_type.filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL")) {
                    if !n.node_type.eq_ignore_ascii_case(et) {
                        return false;
                    }
                }
                if let Some(ns) = namespace.filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("ALL")) {
                    if !n.namespace.eq_ignore_ascii_case(ns) {
                        return false;
                    }
                }
                if let Some(ref q) = q_low {
                    let hay = format!(
                        "{} {} {} {} {}",
                        n.id,
                        n.label,
                        n.node_type,
                        n.locator.as_deref().unwrap_or(""),
                        n.evidence_excerpt.as_deref().unwrap_or("")
                    )
                    .to_lowercase();
                    if !hay.contains(q.as_str()) {
                        return false;
                    }
                }
                true
            })
            .map(|n| n.id.clone())
            .collect();

        let nodes: Vec<KgNode> = self
            .graph
            .node_weights()
            .filter(|n| allowed_ids.contains(&n.id))
            .cloned()
            .collect();
        let edges: Vec<KgEdge> = self
            .graph
            .edge_references()
            .filter_map(|e| {
                let f = &self.graph[e.source()].id;
                let t = &self.graph[e.target()].id;
                if allowed_ids.contains(f) && allowed_ids.contains(t) {
                    Some(KgEdge {
                        from_id: f.clone(),
                        to_id: t.clone(),
                        relation: e.weight().clone(),
                    })
                } else {
                    None
                }
            })
            .collect();
        KnowledgeGraphSnapshot { nodes, edges }
    }

    /// Traverses incoming provenance edges (reverse BFS) from `node_id` back to root `Instructor`/`Course`/`Lesson` sources.
    pub fn provenance_chain(&self, node_id: &str, allow_private_acl: bool) -> Vec<KgNode> {
        let Some(&start_idx) = self.index.get(node_id) else {
            return Vec::new();
        };
        let mut visited: HashSet<NodeIndex> = HashSet::new();
        let mut queue: VecDeque<NodeIndex> = VecDeque::new();
        let mut chain = Vec::new();
        queue.push_back(start_idx);
        visited.insert(start_idx);

        while let Some(cur) = queue.pop_front() {
            let node = &self.graph[cur];
            if !allow_private_acl && node.acl_scope != "PUBLIC_RESEARCH" {
                continue;
            }
            chain.push(node.clone());
            for edge in self.graph.edges_directed(cur, petgraph::Direction::Incoming) {
                let src = edge.source();
                if visited.insert(src) {
                    queue.push_back(src);
                }
            }
        }
        chain
    }

    pub fn seeded_verified() -> Self {
        let mut kg = Self::new();
        let mk = |id: &str,
                  nt: &str,
                  label: &str,
                  ns: &str,
                  hash: Option<&str>,
                  ver: bool,
                  loc: &str,
                  acl: &str,
                  excerpt: &str| KgNode {
            id: id.into(),
            node_type: nt.into(),
            label: label.into(),
            namespace: ns.into(),
            source_hash: hash.map(|s| s.to_string()),
            verified: ver,
            locator: Some(loc.into()),
            acl_scope: acl.into(),
            evidence_excerpt: Some(excerpt.into()),
            event_time_ms: Some(1_793_620_800_000),
        };

        let nodes = vec![
            // 1. Instructor
            mk("INST-ICC", "Instructor", "ICC Intraday Manual (FR)", "ICC", Some("a8d40400dc901bfc"), true, "local://course_archive/icc_manual_fr.pdf", "PUBLIC_RESEARCH", "Primary recovered ICC methodology: 15m Body BOS, FVG correction, 5m CHoCH in London/NY window."),
            mk("INST-SAMI", "Instructor", "Sami / Sam9y (Sheets Only)", "SAMI", Some("92f33230337781eb"), false, "local://course_archive/sami_calendar.xlsx", "PUBLIC_RESEARCH", "Macro calendar sheets recovered; directional rules remain HYPOTHESIS_USER_SUPPLIED until course videos recovered."),
            mk("INST-CUE", "Instructor", "Cue Banks (WSA Unrecovered)", "CUEBANKS", Some("5a58502555db4393"), false, "local://course_archive/wsa_stub.pdf", "PUBLIC_RESEARCH", "Zero executable rules fabricated; original WSA course content pending user recovery."),
            mk("INST-SCI", "Instructor", "SCI (Missing — 0 Rules)", "SCI", None, false, "unrecovered://sci", "PUBLIC_RESEARCH", "Explicitly missing source archive; zero fabricated rules."),
            // 2. Course
            mk("COURSE-ICC-MANUAL", "Course", "ICC Operational Manual (Recovered)", "ICC", Some("a8d40400dc901bfc"), true, "local://course_archive/icc_manual_fr.pdf#toc", "LOCAL_PRIVATE_COURSE", "Private licensed operator course text; never exfiltrated to external APIs."),
            mk("COURSE-SAMI-SHEETS", "Course", "Sami Macro Calendar Workbooks", "SAMI", Some("92f33230337781eb"), false, "local://course_archive/sami_calendar.xlsx#sheet1", "LOCAL_PRIVATE_COURSE", "Recovered macro calendar spreadsheets tracking La Tempête (A-C) vs Le Calme (A-P)."),
            // 3. Lesson
            mk("LES-ICC-S1", "Lesson", "Sec 1.2 & 2.1: Original Creator & No-Trade Zone", "ICC", Some("a8d40400dc901bfc"), true, "icc_manual_fr.pdf#sec-1.2-2.1", "PUBLIC_RESEARCH", "Abstain inside active swing bounds; Original Creator defines structural invalidation."),
            mk("LES-ICC-S3", "Lesson", "Sec 3.1-3.3: BOS / FVG / 5m CHoCH", "ICC", Some("a8d40400dc901bfc"), true, "icc_manual_fr.pdf#sec-3.1-3.3", "PUBLIC_RESEARCH", "Require 15m candle body close BOS, correction into FVG/discount, then 5m CHoCH inside London/NY window."),
            mk("LES-ICC-S4", "Lesson", "Sec 4.2-4.3: Partial TP1, BE Shift & Stop Discipline", "ICC", Some("a8d40400dc901bfc"), true, "icc_manual_fr.pdf#sec-4.2-4.3", "PUBLIC_RESEARCH", "Take 60% partial at TP1 (1.5R), move stop to break-even, run 40% to TP2 (3.0R); never widen stops."),
            // 4. Rule
            mk("RULE-BOS-15M", "Rule", "ICC-R03: 15M Body Close BOS", "ICC", Some("a8d40400dc901bfc"), true, "crates/strategy/src/wave.rs#ICC-R03", "PUBLIC_RESEARCH", "15m candle body must close beyond confirmed structural swing; wick-only breaks rejected."),
            mk("RULE-FVG", "Rule", "ICC-R04: 3-Candle FVG Correction", "ICC", Some("a8d40400dc901bfc"), true, "crates/indicators/src/lib.rs#FvgDetector", "PUBLIC_RESEARCH", "Wait for pullback into discount/premium or 3-candle Fair Value Gap before seeking entry."),
            mk("RULE-CHOCH-5M", "Rule", "ICC-R05: 5M CHoCH Liquidity Window", "ICC", Some("a8d40400dc901bfc"), true, "crates/strategy/src/wave.rs#ICC-R05", "PUBLIC_RESEARCH", "Confirm 5m counter-swing body break strictly inside London (~08:00 ET) or NY (~09:30 ET) windows."),
            mk("RULE-RISK-1PCT", "Rule", "ICC-R06: Structural Stop & Risk Cap", "ICC", Some("a8d40400dc901bfc"), true, "crates/risk/src/lib.rs#RiskGate", "PUBLIC_RESEARCH", "Anchor stop behind Local Creator; deterministic RiskGate caps max loss, drawdown, and exposure."),
            // 5. Exception
            mk("EXC-WICK", "Exception", "Wick-Only Sweep -> WAIT", "ICC", Some("a8d40400dc901bfc"), true, "crates/strategy/src/wave.rs#WICK_ONLY_BREAK", "PUBLIC_RESEARCH", "Liquidity sweeps closing back inside swing range invalidate breakout and force NoTradeZone."),
            mk("EXC-OFF-SESSION", "Exception", "Off-Session Asia Chop -> WAIT", "ICC", Some("a8d40400dc901bfc"), true, "crates/strategy/src/wave.rs#OUTSIDE_SESSION_WINDOW", "PUBLIC_RESEARCH", "Signals outside London/NY open volume windows are rejected automatically."),
            // 6. Instrument
            mk("INSTR-XAUUSD", "Instrument", "XAUUSD (Spot Gold)", "MARKET", Some("canonical-registry"), true, "crates/domain/src/lib.rs#XAUUSD", "PUBLIC_RESEARCH", "Tick 0.01, multiplier 100 oz/lot; primary ICC gold benchmark instrument."),
            mk("INSTR-USDJPY", "Instrument", "USDJPY (FX Major)", "MARKET", Some("canonical-registry"), true, "crates/domain/src/lib.rs#USDJPY", "PUBLIC_RESEARCH", "Tick 0.001, USD base notional; sensitive to US CPI & yield differentials."),
            mk("INSTR-US30", "Instrument", "US30 (Dow Index)", "MARKET", Some("canonical-registry"), true, "crates/domain/src/lib.rs#US30", "PUBLIC_RESEARCH", "Tick 1.0; tracks Sami rate-expectation hypotheses."),
            mk("INSTR-MNQ", "Instrument", "MNQ (Micro E-mini Nasdaq)", "MARKET", Some("canonical-registry"), true, "crates/domain/src/lib.rs#MNQ", "PUBLIC_RESEARCH", "Tick 0.25, $2/pt; Topstep futures evaluation benchmark."),
            // 7. NewsEvent
            mk("NEWS-TEMPETE", "NewsEvent", "Sami La Tempête (A-C) vs Le Calme (A-P)", "SAMI", Some("92f33230337781eb"), false, "crates/strategy/src/news.rs#SamiPhase", "PUBLIC_RESEARCH", "Distinguishes immediate surprise shock (Actual - Consensus) from regime drift (Actual - Prior)."),
            mk("NEWS-US-CPI", "NewsEvent", "US CPI m/m & Core CPI ***", "SAMI", Some("92f33230337781eb"), false, "crates/strategy/src/news.rs#SAMI-IND-01", "PUBLIC_RESEARCH", "High-impact US inflation print; context-only, requires post-release wave confirmation."),
            // 8. StrategyVersion
            mk("STRAT-V1", "StrategyVersion", "ICC Wave v1.0 (Pine v6 + Rust Parity)", "ICC", Some("a8d40400dc901bfc"), true, "strategies/pine/icc_canonical_wave_v6.pine", "PUBLIC_RESEARCH", "Typed Strategy IR compiling symmetrically to TradingView Pine v6 Strategy/Indicator and Rust parity engine."),
            // 9. Experiment
            mk("EXP-WF-01", "Experiment", "Purged Nested Walk-Forward & 4-Way Ablations", "RESEARCH", Some("a8d40400dc901bfc"), true, "crates/replay/src/lib.rs#run_nested_walk_forward_and_evolution", "PUBLIC_RESEARCH", "Evaluates ConfluenceFull vs WaveOnly vs LevelsOnly vs NewsOnly strictly on holdout-excluded bars."),
            // 10. TradeExample
            mk("TRD-EX-XAU-01", "TradeExample", "XAUUSD Bullish 15m BOS + FVG + 5m CHoCH (Paper)", "ICC", Some("a8d40400dc901bfc"), true, "crates/strategy/src/wave.rs#BENCH-01-BULL-ICC-WAVE", "ACCOUNT_PRIVATE", "Canonical bullish ICC 3-phase wave example reaching TP1 1.5R + BE shift inside NY open."),
            // 11. FailureMode
            mk("FAIL-WICK-TRAP", "FailureMode", "Liquidity Wick-Sweep False Breakout Trap", "RESEARCH", Some("a8d40400dc901bfc"), true, "crates/strategy/src/wave.rs#BENCH-03-WICK-SWEEP-HIGH", "PUBLIC_RESEARCH", "Chasing an unclosed or wick-only break above swing high causes immediate mean-reversion stop-out."),
            mk("FAIL-NEWS-WHIPSAW", "FailureMode", "Macro Release Two-Way Spread Whipsaw", "RESEARCH", Some("92f33230337781eb"), true, "crates/inference/src/lib.rs#TRAP-CPI", "PUBLIC_RESEARCH", "Entering inside +/-15m of CPI/FOMC/Powell risks 3x spread expansion and gap-through stop fills."),
        ];
        for n in nodes {
            kg.add_node(n);
        }
        kg.add_edge("INST-ICC", "COURSE-ICC-MANUAL", "AUTHORED");
        kg.add_edge("INST-SAMI", "COURSE-SAMI-SHEETS", "AUTHORED");
        kg.add_edge("COURSE-ICC-MANUAL", "LES-ICC-S1", "CONTAINS");
        kg.add_edge("COURSE-ICC-MANUAL", "LES-ICC-S3", "CONTAINS");
        kg.add_edge("COURSE-ICC-MANUAL", "LES-ICC-S4", "CONTAINS");
        kg.add_edge("LES-ICC-S3", "RULE-BOS-15M", "DEFINES");
        kg.add_edge("LES-ICC-S3", "RULE-FVG", "DEFINES");
        kg.add_edge("LES-ICC-S3", "RULE-CHOCH-5M", "DEFINES");
        kg.add_edge("LES-ICC-S4", "RULE-RISK-1PCT", "DEFINES");
        kg.add_edge("RULE-BOS-15M", "EXC-WICK", "INVALIDATED_BY");
        kg.add_edge("RULE-CHOCH-5M", "EXC-OFF-SESSION", "INVALIDATED_BY");
        kg.add_edge("RULE-BOS-15M", "STRAT-V1", "COMPILED_INTO");
        kg.add_edge("RULE-FVG", "STRAT-V1", "COMPILED_INTO");
        kg.add_edge("RULE-CHOCH-5M", "STRAT-V1", "COMPILED_INTO");
        kg.add_edge("RULE-RISK-1PCT", "STRAT-V1", "COMPILED_INTO");
        kg.add_edge("COURSE-SAMI-SHEETS", "NEWS-TEMPETE", "HYPOTHESIS");
        kg.add_edge("NEWS-TEMPETE", "NEWS-US-CPI", "CONTAINS");
        kg.add_edge("NEWS-US-CPI", "EXP-WF-01", "CONTEXT");
        kg.add_edge("NEWS-US-CPI", "FAIL-NEWS-WHIPSAW", "RISK_OF");
        kg.add_edge("EXC-WICK", "FAIL-WICK-TRAP", "PREVENTS");
        kg.add_edge("STRAT-V1", "EXP-WF-01", "EVALUATED_BY");
        kg.add_edge("STRAT-V1", "TRD-EX-XAU-01", "PRODUCED");
        kg.add_edge("TRD-EX-XAU-01", "INSTR-XAUUSD", "OBSERVED_ON");
        kg.add_edge("EXP-WF-01", "INSTR-XAUUSD", "TESTED_ON");
        kg.add_edge("EXP-WF-01", "INSTR-USDJPY", "TESTED_ON");
        kg.add_edge("EXP-WF-01", "INSTR-US30", "TESTED_ON");
        kg.add_edge("EXP-WF-01", "INSTR-MNQ", "TESTED_ON");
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

    #[test]
    fn wave15_hindsight_rebuild_receipt_clustering_and_11_entity_kg_acl_provenance() {
        // 1. Hindsight schema v2, RecallReceipt, Precision@2, rebuild_index, and clustered reflect
        let mut mem = HindsightMemory::open_in_memory("http://127.0.0.1:8888").unwrap();
        assert_eq!(mem.schema_version, "2.0.0");
        let records = [
            ("R1", MemoryBank::RejectedSetups, "XAUUSD", 1000, 1000, "XAUUSD 15m wick sweep rejected inside no-trade zone"),
            ("R2", MemoryBank::Counterexamples, "XAUUSD", 2000, 2000, "XAUUSD wick trap fake breakout during off-session asia"),
            ("R3", MemoryBank::PaperTrades, "USDJPY", 3000, 3000, "USDJPY clean 15m body BOS FVG continuation hit TP2"),
            ("R4", MemoryBank::PaperTrades, "XAUUSD", 9000, 9500, "XAUUSD future outcome must stay hidden before 9500"),
        ];
        for (id, bank, inst, et, ot, txt) in records {
            mem.retain(MemoryRecord {
                id: id.into(),
                bank,
                instrument: Some(inst.into()),
                timeframe: Some("15m".into()),
                regime: Some("RANGE".into()),
                strategy_version: "1.0.0".into(),
                source_hash: "sha256-test".into(),
                event_time_ms: et,
                outcome_available_at_ms: ot,
                confidence: 0.9,
                content: txt.into(),
                tags: vec!["TEST".into()],
            })
            .unwrap();
        }
        assert_eq!(mem.rebuild_index().unwrap(), 4);

        let (hits, receipt) = mem.recall_with_receipt(&RecallQuery {
            text: "XAUUSD wick sweep rejected".into(),
            banks: vec![],
            instrument: Some("XAUUSD".into()),
            timeframe: None,
            regime: None,
            as_of_ms: 5000,
            top_k: 2,
        });
        assert_eq!(hits.len(), 2);
        // Precision@2 == 1.0 (both top hits are XAUUSD wick/trap records R1 & R2)
        assert!(hits.iter().all(|h| h.record.id == "R1" || h.record.id == "R2"));
        assert_eq!(receipt.future_records_blocked, 1);
        assert_eq!(receipt.returned_count, 2);

        let hyp = mem.reflect("wick", 5000).unwrap();
        assert!(hyp.proposal.contains("dominant_instrument=XAUUSD"));
        assert!(hyp.proposal.contains("wick="));
        let tel = mem.telemetry();
        assert_eq!(tel.schema_version, "2.0.0");
        assert!(tel.recall_queries_served >= 2);
        assert_eq!(tel.total_records, 5);

        // 2. Knowledge Graph contains ALL 11 canonical entity types, 100% verified citations, ACL isolation & provenance chain
        let mut kg = KnowledgeGraph::seeded_verified();
        let full = kg.snapshot();
        let types: HashSet<String> = full.nodes.iter().map(|n| n.node_type.clone()).collect();
        for required in [
            "Instructor",
            "Course",
            "Lesson",
            "Rule",
            "Exception",
            "Instrument",
            "NewsEvent",
            "StrategyVersion",
            "Experiment",
            "TradeExample",
            "FailureMode",
        ] {
            assert!(types.contains(required), "missing KG entity type {required}");
        }
        // 100% of verified nodes carry BOTH source_hash AND locator!
        for n in full.nodes.iter().filter(|n| n.verified) {
            assert!(n.source_hash.is_some(), "verified node {} missing source_hash", n.id);
            assert!(n.locator.is_some(), "verified node {} missing locator", n.id);
        }

        // ACL enforcement: allow_private_acl=false hides LOCAL_PRIVATE_COURSE & ACCOUNT_PRIVATE nodes!
        let public_only = kg.query_graph(None, None, None, false);
        assert!(public_only.nodes.iter().all(|n| n.acl_scope == "PUBLIC_RESEARCH"));
        assert!(!public_only.nodes.iter().any(|n| n.id == "COURSE-ICC-MANUAL"));
        let with_private = kg.query_graph(None, None, None, true);
        assert!(with_private.nodes.iter().any(|n| n.id == "COURSE-ICC-MANUAL"));

        // Provenance chain from STRAT-V1 reaches back to RULE-BOS-15M -> LES-ICC-S3 -> COURSE-ICC-MANUAL -> INST-ICC
        let chain = kg.provenance_chain("STRAT-V1", true);
        let chain_ids: HashSet<String> = chain.iter().map(|n| n.id.clone()).collect();
        assert!(chain_ids.contains("RULE-BOS-15M"));
        assert!(chain_ids.contains("LES-ICC-S3"));
        assert!(chain_ids.contains("INST-ICC"));

        // Dynamic memory record linking creates node + OBSERVED_ON + EVIDENCE_FOR edges
        kg.link_memory_record(&hits[0].record);
        let dyn_q = kg.query_graph(Some("FailureMode"), None, Some(&hits[0].record.id), true);
        assert_eq!(dyn_q.nodes.len(), 1);
    }

    #[test]
    fn ont10_bank_move_evicts_old_bank_and_canonical_timeframe_regime_match() {
        let mut mem = HindsightMemory::open_in_memory("http://127.0.0.1:8888").unwrap();
        mem.retain(MemoryRecord {
            id: "MOV-1".into(),
            bank: MemoryBank::RejectedSetups,
            instrument: Some("XAUUSD".into()),
            timeframe: Some("15m/5m".into()),
            regime: Some("HIGH_VOL_EVENT".into()),
            strategy_version: "1.0.0".into(),
            source_hash: "s1".into(),
            event_time_ms: 1000,
            outcome_available_at_ms: 1000,
            confidence: 0.9,
            content: "XAUUSD London BOS rejected initially".into(),
            tags: vec![],
        })
        .unwrap();
        assert_eq!(mem.bank_counts()["REJECTED_SETUPS"], 1);
        assert_eq!(mem.bank_counts()["WAVE_EXAMPLES"], 0);

        // Move same ID to WaveExamples -> MUST evict from RejectedSetups so total stays 1!
        mem.retain(MemoryRecord {
            id: "MOV-1".into(),
            bank: MemoryBank::WaveExamples,
            instrument: Some("XAUUSD".into()),
            timeframe: Some("15m/5m".into()),
            regime: Some("HIGH_VOL_EVENT".into()),
            strategy_version: "1.0.0".into(),
            source_hash: "s1".into(),
            event_time_ms: 1000,
            outcome_available_at_ms: 1000,
            confidence: 0.95,
            content: "XAUUSD London BOS confirmed wave".into(),
            tags: vec![],
        })
        .unwrap();
        assert_eq!(mem.bank_counts()["REJECTED_SETUPS"], 0);
        assert_eq!(mem.bank_counts()["WAVE_EXAMPLES"], 1);
        assert_eq!(mem.get_record("MOV-1").unwrap().bank, MemoryBank::WaveExamples);

        // Canonical timeframe ("M15" matches "15m/5m") AND canonical regime ("HIGH_VOL_NEWS_SHOCK" matches "HIGH_VOL_EVENT")!
        let hits = mem.recall(&RecallQuery {
            text: "London BOS".into(),
            banks: vec![MemoryBank::WaveExamples],
            instrument: Some("XAUUSD".into()),
            timeframe: Some("M15".into()),
            regime: Some("HIGH_VOL_NEWS_SHOCK".into()),
            as_of_ms: 2000,
            top_k: 5,
        });
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].record.id, "MOV-1");
    }

    proptest::proptest! {
        #[test]
        fn causal_recall_never_leaks_future_outcomes(
            as_of_ms in 10_000i64..1_000_000i64,
            future_delta in 1i64..500_000i64,
        ) {
            let mut mem = HindsightMemory::open_in_memory("http://127.0.0.1:0").unwrap();
            mem.retain(MemoryRecord {
                id: "FUTURE-REC".into(),
                bank: MemoryBank::PaperTrades,
                instrument: Some("XAUUSD".into()),
                timeframe: Some("M15".into()),
                regime: None,
                strategy_version: "1.0".into(),
                source_hash: "h".into(),
                event_time_ms: as_of_ms - 100,
                outcome_available_at_ms: as_of_ms + future_delta,
                confidence: 0.9,
                content: "XAUUSD future outcome secret".into(),
                tags: vec![],
            })
            .unwrap();
            let hits = mem.recall(&RecallQuery {
                text: "XAUUSD future outcome secret".into(),
                banks: vec![MemoryBank::PaperTrades],
                instrument: Some("XAUUSD".into()),
                timeframe: None,
                regime: None,
                as_of_ms,
                top_k: 10,
            });
            proptest::prop_assert!(hits.is_empty());
        }

        #[test]
        fn tenant_scoped_memory_never_leaks_across_tenants(
            t1 in "[a-z][a-z0-9]{2,8}",
            t2 in "[a-z][a-z0-9]{2,8}",
            token in "[A-Za-z0-9]{6,14}",
        ) {
            proptest::prop_assume!(t1 != t2);
            let tid1 = traddy_domain::TenantId::new(&t1).unwrap();
            let tid2 = traddy_domain::TenantId::new(&t2).unwrap();
            let mut mem1 = HindsightMemory::open_in_memory_for_tenant(tid1, "http://127.0.0.1:0").unwrap();
            let mem2 = HindsightMemory::open_in_memory_for_tenant(tid2, "http://127.0.0.1:0").unwrap();
            mem1.retain(MemoryRecord {
                id: "T1-SECRET".into(),
                bank: MemoryBank::WaveExamples,
                instrument: Some("XAUUSD".into()),
                timeframe: Some("M15".into()),
                regime: None,
                strategy_version: "1.0".into(),
                source_hash: "s".into(),
                event_time_ms: 1000,
                outcome_available_at_ms: 1000,
                confidence: 0.9,
                content: format!("AlphaDesk secret token {token}"),
                tags: vec![],
            })
            .unwrap();
            let hits_t2 = mem2.recall(&RecallQuery {
                text: token,
                banks: vec![MemoryBank::WaveExamples],
                instrument: None,
                timeframe: None,
                regime: None,
                as_of_ms: 5000,
                top_k: 5,
            });
            proptest::prop_assert!(hits_t2.is_empty());
        }
    }
}

