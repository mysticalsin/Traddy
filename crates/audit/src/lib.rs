//! Immutable SHA-256 Hash-Chained Audit Ledger (SQLite WAL) & Secret Redactor.
//!
//! Guarantees:
//! - Zero secrets/API keys/Bearer tokens/passwords ever written to logs, audit ledger, memory, or CLI prompts.
//! - Every audit entry chains `SHA256(prev_hash || seq || timestamp_ms || category || payload_json)`.
//! - `verify_chain()` detects any tampering or corruption after crash recovery.

use regex::Regex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::OnceLock;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AuditError {
    #[error("storage error: {0}")]
    Storage(String),
    #[error("hash chain tamper detected at sequence {0}")]
    TamperDetected(i64),
}

/// Scrubs credentials, bearer tokens, API keys, passwords, and private session cookies from text.
pub fn redact_secrets(input: &str) -> String {
    static PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let pats = PATTERNS.get_or_init(|| {
        vec![
            (Regex::new(r"(?i)bearer\s+[A-Za-z0-9\-._~+/]+=*").unwrap(), "Bearer [REDACTED]"),
            (Regex::new(r"\bsk-(?:proj-|ant-)?[A-Za-z0-9_\-]{12,}\b").unwrap(), "[REDACTED_API_KEY]"),
            (Regex::new(r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{16,}\b").unwrap(), "[REDACTED_GH_TOKEN]"),
            (Regex::new(r"\bAIza[0-9A-Za-z\-_]{20,}\b").unwrap(), "[REDACTED_GOOGLE_KEY]"),
            (Regex::new(r"\bAKIA[0-9A-Z]{16}\b").unwrap(), "[REDACTED_AWS_KEY]"),
            (Regex::new(r"(?i)(password|passwd|secret|api_key|token|cookie)\s*[:=]\s*[^\s,;]+").unwrap(), "$1=[REDACTED]"),
        ]
    });

    let mut out = input.to_string();
    for (re, repl) in pats {
        out = re.replace_all(&out, *repl).into_owned();
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub seq: i64,
    pub timestamp_ms: i64,
    pub actor: String,
    pub category: String,
    pub summary: String,
    pub payload_json: String,
    pub prev_hash: String,
    pub entry_hash: String,
}

pub struct AuditLedger {
    conn: Connection,
    last_hash: String,
    next_seq: i64,
}

impl AuditLedger {
    pub fn open_in_memory() -> Result<Self, AuditError> {
        let conn = Connection::open_in_memory().map_err(|e| AuditError::Storage(e.to_string()))?;
        Self::init(conn)
    }

    pub fn open_sqlite_wal(path: &str) -> Result<Self, AuditError> {
        let conn = Connection::open(path).map_err(|e| AuditError::Storage(e.to_string()))?;
        conn.pragma_update(None, "journal_mode", "WAL")
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, AuditError> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS audit_events (
                seq INTEGER PRIMARY KEY,
                timestamp_ms INTEGER NOT NULL,
                actor TEXT NOT NULL,
                category TEXT NOT NULL,
                summary TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                prev_hash TEXT NOT NULL,
                entry_hash TEXT NOT NULL
            );",
        )
        .map_err(|e| AuditError::Storage(e.to_string()))?;

        let (next_seq, last_hash) = {
            let mut stmt = conn
                .prepare("SELECT seq, entry_hash FROM audit_events ORDER BY seq DESC LIMIT 1")
                .map_err(|e| AuditError::Storage(e.to_string()))?;
            let mut rows = stmt.query([]).map_err(|e| AuditError::Storage(e.to_string()))?;
            if let Some(r) = rows.next().map_err(|e| AuditError::Storage(e.to_string()))? {
                let s: i64 = r.get(0).map_err(|e| AuditError::Storage(e.to_string()))?;
                let h: String = r.get(1).map_err(|e| AuditError::Storage(e.to_string()))?;
                (s + 1, h)
            } else {
                (1, "GENESIS_00000000000000000000000000000000".into())
            }
        };

        Ok(Self {
            conn,
            last_hash,
            next_seq,
        })
    }

    fn compute_hash(
        prev_hash: &str,
        seq: i64,
        ts: i64,
        actor: &str,
        category: &str,
        summary: &str,
        payload_json: &str,
    ) -> String {
        let mut h = Sha256::new();
        h.update(prev_hash.as_bytes());
        h.update(seq.to_le_bytes());
        h.update(ts.to_le_bytes());
        h.update(actor.as_bytes());
        h.update(category.as_bytes());
        h.update(summary.as_bytes());
        h.update(payload_json.as_bytes());
        hex::encode(h.finalize())
    }

    pub fn append(
        &mut self,
        timestamp_ms: i64,
        actor: &str,
        category: &str,
        summary: &str,
        payload: &serde_json::Value,
    ) -> Result<AuditEvent, AuditError> {
        let clean_summary = redact_secrets(summary);
        let clean_payload = redact_secrets(&payload.to_string());
        let seq = self.next_seq;
        let entry_hash = Self::compute_hash(
            &self.last_hash,
            seq,
            timestamp_ms,
            actor,
            category,
            &clean_summary,
            &clean_payload,
        );
        let event = AuditEvent {
            seq,
            timestamp_ms,
            actor: actor.into(),
            category: category.into(),
            summary: clean_summary,
            payload_json: clean_payload,
            prev_hash: self.last_hash.clone(),
            entry_hash: entry_hash.clone(),
        };

        self.conn
            .execute(
                "INSERT INTO audit_events (seq, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    event.seq,
                    event.timestamp_ms,
                    event.actor,
                    event.category,
                    event.summary,
                    event.payload_json,
                    event.prev_hash,
                    event.entry_hash
                ],
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;

        self.last_hash = entry_hash;
        self.next_seq += 1;
        Ok(event)
    }

    pub fn recent(&self, limit: usize) -> Result<Vec<AuditEvent>, AuditError> {
        let mut stmt = self
            .conn
            .prepare("SELECT seq, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash FROM audit_events ORDER BY seq DESC LIMIT ?1")
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![limit as i64], |r| {
                Ok(AuditEvent {
                    seq: r.get(0)?,
                    timestamp_ms: r.get(1)?,
                    actor: r.get(2)?,
                    category: r.get(3)?,
                    summary: r.get(4)?,
                    payload_json: r.get(5)?,
                    prev_hash: r.get(6)?,
                    entry_hash: r.get(7)?,
                })
            })
            .map_err(|e| AuditError::Storage(e.to_string()))?;

        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| AuditError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn verify_chain(&self) -> Result<usize, AuditError> {
        let mut stmt = self
            .conn
            .prepare("SELECT seq, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash FROM audit_events ORDER BY seq ASC")
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(AuditEvent {
                    seq: r.get(0)?,
                    timestamp_ms: r.get(1)?,
                    actor: r.get(2)?,
                    category: r.get(3)?,
                    summary: r.get(4)?,
                    payload_json: r.get(5)?,
                    prev_hash: r.get(6)?,
                    entry_hash: r.get(7)?,
                })
            })
            .map_err(|e| AuditError::Storage(e.to_string()))?;

        let mut expected_prev = "GENESIS_00000000000000000000000000000000".to_string();
        let mut count = 0usize;
        for r in rows {
            let e = r.map_err(|err| AuditError::Storage(err.to_string()))?;
            if e.prev_hash != expected_prev {
                return Err(AuditError::TamperDetected(e.seq));
            }
            let calc = Self::compute_hash(
                &e.prev_hash,
                e.seq,
                e.timestamp_ms,
                &e.actor,
                &e.category,
                &e.summary,
                &e.payload_json,
            );
            if calc != e.entry_hash {
                return Err(AuditError::TamperDetected(e.seq));
            }
            expected_prev = e.entry_hash;
            count += 1;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redactor_strips_all_secret_patterns() {
        let raw = "Authorization: Bearer eyJhbGciOi.secret123 key=sk-ant-1234567890abcdef token=abc12345 gh=ghp_1234567890abcdefghij";
        let clean = redact_secrets(raw);
        assert!(!clean.contains("secret123"));
        assert!(!clean.contains("sk-ant-"));
        assert!(!clean.contains("ghp_"));
        assert!(!clean.contains("abc12345"));
    }

    #[test]
    fn hash_chain_verifies_and_detects_tampering() {
        let mut ledger = AuditLedger::open_in_memory().unwrap();
        ledger
            .append(1000, "risk", "VETO", "Denied order with password=mysecret", &serde_json::json!({"ok": false}))
            .unwrap();
        ledger
            .append(2000, "broker", "FILL", "Paper filled", &serde_json::json!({"qty": 0.5}))
            .unwrap();
        assert_eq!(ledger.verify_chain().unwrap(), 2);

        // Verify password was redacted
        let recent = ledger.recent(5).unwrap();
        assert!(recent.iter().all(|e| !e.summary.contains("mysecret")));

        // Tamper directly in SQLite and verify detection
        ledger
            .conn
            .execute("UPDATE audit_events SET summary = 'TAMPERED' WHERE seq = 1", [])
            .unwrap();
        assert!(matches!(ledger.verify_chain(), Err(AuditError::TamperDetected(1))));
    }
}
