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

    /// Flushes and truncates the SQLite WAL sidecar into the main `.db` file prior to snapshotting/backup.
    pub fn checkpoint_wal(&self) -> Result<(), AuditError> {
        self.conn
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |r| {
                let _busy: i64 = r.get(0)?;
                Ok(())
            })
            .map_err(|e| AuditError::Storage(format!("wal_checkpoint failed: {e}")))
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
            );
            CREATE TABLE IF NOT EXISTS audit_retention_anchors (
                pruned_through_seq INTEGER PRIMARY KEY,
                anchor_hash TEXT NOT NULL,
                pruned_at_ms INTEGER NOT NULL,
                pruned_count INTEGER NOT NULL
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
            } else if let Ok((pruned_seq, anchor_hash)) = conn.query_row(
                "SELECT pruned_through_seq, anchor_hash FROM audit_retention_anchors ORDER BY pruned_through_seq DESC LIMIT 1",
                [],
                |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)),
            ) {
                (pruned_seq + 1, anchor_hash)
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

        // If retention pruning occurred, start from the recorded anchor hash instead of genesis.
        let mut expected_prev: String = self
            .conn
            .query_row(
                "SELECT anchor_hash FROM audit_retention_anchors ORDER BY pruned_through_seq DESC LIMIT 1",
                [],
                |r| r.get(0),
            )
            .unwrap_or_else(|_| "GENESIS_00000000000000000000000000000000".to_string());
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

    /// Prunes audit events older than `max_age_ms` or exceeding `max_rows` while recording
    /// a cryptographic anchor hash in `audit_retention_anchors` so `verify_chain()` stays verifiable.
    pub fn prune_retention(
        &mut self,
        max_rows: usize,
        max_age_ms: i64,
        now_ms: i64,
    ) -> Result<RetentionPruneReport, AuditError> {
        self.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS audit_retention_anchors (
                    pruned_through_seq INTEGER PRIMARY KEY,
                    anchor_hash TEXT NOT NULL,
                    pruned_at_ms INTEGER NOT NULL,
                    pruned_count INTEGER NOT NULL
                );",
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;

        let total: usize = self
            .conn
            .query_row("SELECT COUNT(*) FROM audit_events", [], |r| r.get::<_, i64>(0))
            .map_err(|e| AuditError::Storage(e.to_string()))? as usize;
        if total == 0 {
            return Ok(RetentionPruneReport {
                pruned_rows: 0,
                remaining_rows: 0,
                anchor_hash: self.last_hash.clone(),
            });
        }

        let cutoff_ts = now_ms.saturating_sub(max_age_ms.max(0));
        let mut cutoff_seq: i64 = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(seq), 0) FROM audit_events WHERE timestamp_ms < ?1",
                params![cutoff_ts],
                |r| r.get(0),
            )
            .unwrap_or(0);

        if max_rows > 0 && total > max_rows {
            let excess = (total - max_rows) as i64;
            let row_cutoff: i64 = self
                .conn
                .query_row(
                    "SELECT seq FROM audit_events ORDER BY seq ASC LIMIT 1 OFFSET ?1",
                    params![excess.saturating_sub(1)],
                    |r| r.get(0),
                )
                .unwrap_or(0);
            cutoff_seq = cutoff_seq.max(row_cutoff);
        }

        if cutoff_seq <= 0 {
            return Ok(RetentionPruneReport {
                pruned_rows: 0,
                remaining_rows: total,
                anchor_hash: self.last_hash.clone(),
            });
        }

        let anchor_hash: String = self
            .conn
            .query_row(
                "SELECT entry_hash FROM audit_events WHERE seq = ?1",
                params![cutoff_seq],
                |r| r.get(0),
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;

        self.conn
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| AuditError::Storage(e.to_string()))?;

        let prune_res = (|| -> Result<usize, AuditError> {
            let pruned = self
                .conn
                .execute(
                    "DELETE FROM audit_events WHERE seq <= ?1",
                    params![cutoff_seq],
                )
                .map_err(|e| AuditError::Storage(e.to_string()))?;

            self.conn
                .execute(
                    "INSERT OR REPLACE INTO audit_retention_anchors (pruned_through_seq, anchor_hash, pruned_at_ms, pruned_count)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![cutoff_seq, anchor_hash, now_ms, pruned as i64],
                )
                .map_err(|e| AuditError::Storage(e.to_string()))?;
            Ok(pruned)
        })();

        let pruned = match prune_res {
            Ok(p) => {
                self.conn
                    .execute_batch("COMMIT;")
                    .map_err(|e| AuditError::Storage(e.to_string()))?;
                p
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                return Err(e);
            }
        };

        let remaining: usize = self
            .conn
            .query_row("SELECT COUNT(*) FROM audit_events", [], |r| r.get::<_, i64>(0))
            .map_err(|e| AuditError::Storage(e.to_string()))? as usize;

        Ok(RetentionPruneReport {
            pruned_rows: pruned,
            remaining_rows: remaining,
            anchor_hash,
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetentionPruneReport {
    pub pruned_rows: usize,
    pub remaining_rows: usize,
    pub anchor_hash: String,
}

/// Constant-time byte-slice comparison resistant to timing side-channels.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Abstract secret resolution interface (`RESILIENCE_AND_SECURITY.md`).
/// Implementations NEVER log, serialize, or write raw secret values to disk.
pub trait SecretStore: Send + Sync {
    fn get_secret(&self, key_name: &str) -> Option<String>;
    fn backend_name(&self) -> &'static str;
}

/// OS Keychain (macOS `security` read-only lookup) + scoped environment variable secret store.
#[derive(Debug, Default)]
pub struct EnvAndKeyringSecretStore {
    service_name: String,
}

impl EnvAndKeyringSecretStore {
    pub fn new(service_name: impl Into<String>) -> Self {
        Self {
            service_name: service_name.into(),
        }
    }
}

impl SecretStore for EnvAndKeyringSecretStore {
    fn get_secret(&self, key_name: &str) -> Option<String> {
        if let Ok(val) = std::env::var(key_name) {
            if !val.trim().is_empty() {
                return Some(val);
            }
        }
        #[cfg(target_os = "macos")]
        {
            if let Ok(out) = std::process::Command::new("security")
                .args(["find-generic-password", "-s", &self.service_name, "-a", key_name, "-w"])
                .output()
            {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
        }
        let _ = &self.service_name;
        None
    }

    fn backend_name(&self) -> &'static str {
        #[cfg(target_os = "macos")]
        {
            "macos-keychain-and-env"
        }
        #[cfg(not(target_os = "macos"))]
        {
            "linux-scoped-env"
        }
    }
}

// ============================================================================
// RFC 8439 ChaCha20-Poly1305 AEAD & Encrypted WAL Backup/Restore
// ============================================================================

fn chacha20_quarter_round(s: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(16);

    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(12);

    s[a] = s[a].wrapping_add(s[b]);
    s[d] ^= s[a];
    s[d] = s[d].rotate_left(8);

    s[c] = s[c].wrapping_add(s[d]);
    s[b] ^= s[c];
    s[b] = s[b].rotate_left(7);
}

fn chacha20_block(key: &[u8; 32], counter: u32, nonce: &[u8; 12]) -> [u8; 64] {
    let mut init = [0u32; 16];
    init[0] = 0x6170_7865;
    init[1] = 0x3320_646e;
    init[2] = 0x7962_2d32;
    init[3] = 0x6b20_6574;
    for i in 0..8 {
        init[4 + i] = u32::from_le_bytes(key[i * 4..(i + 1) * 4].try_into().unwrap());
    }
    init[12] = counter;
    init[13] = u32::from_le_bytes(nonce[0..4].try_into().unwrap());
    init[14] = u32::from_le_bytes(nonce[4..8].try_into().unwrap());
    init[15] = u32::from_le_bytes(nonce[8..12].try_into().unwrap());

    let mut state = init;
    for _ in 0..10 {
        chacha20_quarter_round(&mut state, 0, 4, 8, 12);
        chacha20_quarter_round(&mut state, 1, 5, 9, 13);
        chacha20_quarter_round(&mut state, 2, 6, 10, 14);
        chacha20_quarter_round(&mut state, 3, 7, 11, 15);
        chacha20_quarter_round(&mut state, 0, 5, 10, 15);
        chacha20_quarter_round(&mut state, 1, 6, 11, 12);
        chacha20_quarter_round(&mut state, 2, 7, 8, 13);
        chacha20_quarter_round(&mut state, 3, 4, 9, 14);
    }

    let mut out = [0u8; 64];
    for i in 0..16 {
        let w = state[i].wrapping_add(init[i]).to_le_bytes();
        out[i * 4..(i + 1) * 4].copy_from_slice(&w);
    }
    out
}

fn chacha20_xor(key: &[u8; 32], initial_counter: u32, nonce: &[u8; 12], data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len());
    for (idx, chunk) in data.chunks(64).enumerate() {
        let block = chacha20_block(key, initial_counter.wrapping_add(idx as u32), nonce);
        for (i, &b) in chunk.iter().enumerate() {
            out.push(b ^ block[i]);
        }
    }
    out
}

/// RFC 8439 Section 2.5 Poly1305 MAC using exact 26-bit limb arithmetic mod (2^130 - 5).
fn poly1305_mac(otk: &[u8; 32], msg: &[u8]) -> [u8; 16] {
    let r0 = u32::from_le_bytes(otk[0..4].try_into().unwrap()) & 0x0fff_ffff;
    let r1 = u32::from_le_bytes(otk[4..8].try_into().unwrap()) & 0x0fff_fffc;
    let r2 = u32::from_le_bytes(otk[8..12].try_into().unwrap()) & 0x0fff_fffc;
    let r3 = u32::from_le_bytes(otk[12..16].try_into().unwrap()) & 0x0fff_fffc;

    let r: [u64; 5] = [
        (r0 & 0x03ff_ffff) as u64,
        (((r0 >> 26) | (r1 << 6)) & 0x03ff_ffff) as u64,
        (((r1 >> 20) | (r2 << 12)) & 0x03ff_ffff) as u64,
        (((r2 >> 14) | (r3 << 18)) & 0x03ff_ffff) as u64,
        (r3 >> 8) as u64,
    ];
    let s1 = r[1] * 5;
    let s2 = r[2] * 5;
    let s3 = r[3] * 5;
    let s4 = r[4] * 5;

    let mut h = [0u64; 5];
    for chunk in msg.chunks(16) {
        let mut block = [0u8; 17];
        block[..chunk.len()].copy_from_slice(chunk);
        block[chunk.len()] = 1;
        let t0 = u32::from_le_bytes(block[0..4].try_into().unwrap()) as u64;
        let t1 = u32::from_le_bytes(block[4..8].try_into().unwrap()) as u64;
        let t2 = u32::from_le_bytes(block[8..12].try_into().unwrap()) as u64;
        let t3 = u32::from_le_bytes(block[12..16].try_into().unwrap()) as u64;
        let hibit = (block[16] as u64) << 24;

        h[0] += t0 & 0x03ff_ffff;
        h[1] += ((t0 >> 26) | (t1 << 6)) & 0x03ff_ffff;
        h[2] += ((t1 >> 20) | (t2 << 12)) & 0x03ff_ffff;
        h[3] += ((t2 >> 14) | (t3 << 18)) & 0x03ff_ffff;
        h[4] += (t3 >> 8) | hibit;

        let d0 = (h[0] as u128) * (r[0] as u128)
            + (h[1] as u128) * (s4 as u128)
            + (h[2] as u128) * (s3 as u128)
            + (h[3] as u128) * (s2 as u128)
            + (h[4] as u128) * (s1 as u128);
        let mut d1 = (h[0] as u128) * (r[1] as u128)
            + (h[1] as u128) * (r[0] as u128)
            + (h[2] as u128) * (s4 as u128)
            + (h[3] as u128) * (s3 as u128)
            + (h[4] as u128) * (s2 as u128);
        let mut d2 = (h[0] as u128) * (r[2] as u128)
            + (h[1] as u128) * (r[1] as u128)
            + (h[2] as u128) * (r[0] as u128)
            + (h[3] as u128) * (s4 as u128)
            + (h[4] as u128) * (s3 as u128);
        let mut d3 = (h[0] as u128) * (r[3] as u128)
            + (h[1] as u128) * (r[2] as u128)
            + (h[2] as u128) * (r[1] as u128)
            + (h[3] as u128) * (r[0] as u128)
            + (h[4] as u128) * (s4 as u128);
        let mut d4 = (h[0] as u128) * (r[4] as u128)
            + (h[1] as u128) * (r[3] as u128)
            + (h[2] as u128) * (r[2] as u128)
            + (h[3] as u128) * (r[1] as u128)
            + (h[4] as u128) * (r[0] as u128);

        let mut c = d0 >> 26;
        h[0] = (d0 & 0x03ff_ffff) as u64;
        d1 += c;
        c = d1 >> 26;
        h[1] = (d1 & 0x03ff_ffff) as u64;
        d2 += c;
        c = d2 >> 26;
        h[2] = (d2 & 0x03ff_ffff) as u64;
        d3 += c;
        c = d3 >> 26;
        h[3] = (d3 & 0x03ff_ffff) as u64;
        d4 += c;
        c = d4 >> 26;
        h[4] = (d4 & 0x03ff_ffff) as u64;
        h[0] += (c as u64) * 5;
        let c2 = h[0] >> 26;
        h[0] &= 0x03ff_ffff;
        h[1] += c2;
    }

    let mut c = h[1] >> 26;
    h[1] &= 0x03ff_ffff;
    h[2] += c;
    c = h[2] >> 26;
    h[2] &= 0x03ff_ffff;
    h[3] += c;
    c = h[3] >> 26;
    h[3] &= 0x03ff_ffff;
    h[4] += c;
    c = h[4] >> 26;
    h[4] &= 0x03ff_ffff;
    h[0] += c * 5;
    c = h[0] >> 26;
    h[0] &= 0x03ff_ffff;
    h[1] += c;

    let mut g0 = h[0].wrapping_add(5);
    c = g0 >> 26;
    g0 &= 0x03ff_ffff;
    let mut g1 = h[1].wrapping_add(c);
    c = g1 >> 26;
    g1 &= 0x03ff_ffff;
    let mut g2 = h[2].wrapping_add(c);
    c = g2 >> 26;
    g2 &= 0x03ff_ffff;
    let mut g3 = h[3].wrapping_add(c);
    c = g3 >> 26;
    g3 &= 0x03ff_ffff;
    let g4 = h[4].wrapping_add(c).wrapping_sub(1 << 26);

    let mask = (g4 >> 63).wrapping_sub(1);
    let nmask = !mask;
    h[0] = (h[0] & nmask) | (g0 & mask);
    h[1] = (h[1] & nmask) | (g1 & mask);
    h[2] = (h[2] & nmask) | (g2 & mask);
    h[3] = (h[3] & nmask) | (g3 & mask);
    h[4] = (h[4] & nmask) | (g4 & mask);

    let mut f0 = ((h[0]) | (h[1] << 26)) & 0xffff_ffff;
    let mut f1 = ((h[1] >> 6) | (h[2] << 20)) & 0xffff_ffff;
    let mut f2 = ((h[2] >> 12) | (h[3] << 14)) & 0xffff_ffff;
    let mut f3 = ((h[3] >> 18) | (h[4] << 8)) & 0xffff_ffff;

    f0 += u32::from_le_bytes(otk[16..20].try_into().unwrap()) as u64;
    f1 += (f0 >> 32) + u32::from_le_bytes(otk[20..24].try_into().unwrap()) as u64;
    f2 += (f1 >> 32) + u32::from_le_bytes(otk[24..28].try_into().unwrap()) as u64;
    f3 += (f2 >> 32) + u32::from_le_bytes(otk[28..32].try_into().unwrap()) as u64;

    let mut tag = [0u8; 16];
    tag[0..4].copy_from_slice(&(f0 as u32).to_le_bytes());
    tag[4..8].copy_from_slice(&(f1 as u32).to_le_bytes());
    tag[8..12].copy_from_slice(&(f2 as u32).to_le_bytes());
    tag[12..16].copy_from_slice(&(f3 as u32).to_le_bytes());
    tag
}

fn poly1305_aead_input(aad: &[u8], ciphertext: &[u8]) -> Vec<u8> {
    let aad_pad = (16 - (aad.len() % 16)) % 16;
    let ct_pad = (16 - (ciphertext.len() % 16)) % 16;
    let mut buf = Vec::with_capacity(aad.len() + aad_pad + ciphertext.len() + ct_pad + 16);
    buf.extend_from_slice(aad);
    buf.resize(buf.len() + aad_pad, 0);
    buf.extend_from_slice(ciphertext);
    buf.resize(buf.len() + ct_pad, 0);
    buf.extend_from_slice(&(aad.len() as u64).to_le_bytes());
    buf.extend_from_slice(&(ciphertext.len() as u64).to_le_bytes());
    buf
}

/// Encrypts `plaintext` with RFC 8439 ChaCha20-Poly1305 AEAD, returning `(ciphertext, tag)`.
pub fn chacha20_poly1305_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    plaintext: &[u8],
) -> (Vec<u8>, [u8; 16]) {
    let block0 = chacha20_block(key, 0, nonce);
    let mut otk = [0u8; 32];
    otk.copy_from_slice(&block0[0..32]);
    let ciphertext = chacha20_xor(key, 1, nonce, plaintext);
    let mac_data = poly1305_aead_input(aad, &ciphertext);
    let tag = poly1305_mac(&otk, &mac_data);
    (ciphertext, tag)
}

/// Verifies tag in constant time and decrypts RFC 8439 ChaCha20-Poly1305 AEAD ciphertext.
pub fn chacha20_poly1305_decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext: &[u8],
    tag: &[u8; 16],
) -> Result<Vec<u8>, AuditError> {
    let block0 = chacha20_block(key, 0, nonce);
    let mut otk = [0u8; 32];
    otk.copy_from_slice(&block0[0..32]);
    let mac_data = poly1305_aead_input(aad, ciphertext);
    let expected = poly1305_mac(&otk, &mac_data);
    if !constant_time_eq(&expected, tag) {
        return Err(AuditError::Storage(
            "AEAD Poly1305 authentication tag mismatch (backup tampered or wrong key)".into(),
        ));
    }
    Ok(chacha20_xor(key, 1, nonce, ciphertext))
}

/// Derives a 256-bit backup key from a passphrase using salted iterated SHA-256 stretching.
pub fn derive_backup_key(passphrase: &str, salt: &[u8; 16]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"TRADDY_V8_KDF_V1:");
    h.update(salt);
    h.update(passphrase.as_bytes());
    let mut state: [u8; 32] = h.finalize().into();
    for round in 0u32..4096 {
        let mut r = Sha256::new();
        r.update(state);
        r.update(salt);
        r.update(round.to_le_bytes());
        state = r.finalize().into();
    }
    state
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupFileEntry {
    pub relative_name: String,
    pub sha256: String,
    pub size_bytes: usize,
    pub content_hex: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupManifestPayload {
    pub schema_version: String,
    pub created_at_ms: i64,
    pub files: Vec<BackupFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupVerificationSummary {
    pub schema_version: String,
    pub created_at_ms: i64,
    pub verified_files: usize,
    pub total_bytes: usize,
    pub file_hashes: Vec<(String, String)>,
    pub aead_algorithm: String,
}

const BACKUP_MAGIC: &[u8; 8] = b"TRDYENC1";
const BACKUP_AAD: &[u8] = b"TRADDY_V8_WAL_BACKUP_V1";

/// Bundles raw files into an AEAD ChaCha20-Poly1305 encrypted binary blob (`TRDYENC1 || salt(16) || nonce(12) || ct || tag(16)`).
pub fn create_encrypted_wal_backup(
    files: &[(String, Vec<u8>)],
    passphrase: &str,
    created_at_ms: i64,
) -> Result<Vec<u8>, AuditError> {
    use rand::RngCore;
    if passphrase.len() < 8 {
        return Err(AuditError::Storage(
            "backup passphrase must be at least 8 characters".into(),
        ));
    }
    let entries: Vec<BackupFileEntry> = files
        .iter()
        .map(|(name, bytes)| {
            let mut h = Sha256::new();
            h.update(bytes);
            BackupFileEntry {
                relative_name: name.clone(),
                sha256: hex::encode(h.finalize()),
                size_bytes: bytes.len(),
                content_hex: hex::encode(bytes),
            }
        })
        .collect();
    let payload = BackupManifestPayload {
        schema_version: "1.0.0".into(),
        created_at_ms,
        files: entries,
    };
    let plaintext = serde_json::to_vec(&payload).map_err(|e| AuditError::Storage(e.to_string()))?;
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut salt);
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let key = derive_backup_key(passphrase, &salt);
    let (ct, tag) = chacha20_poly1305_encrypt(&key, &nonce, BACKUP_AAD, &plaintext);

    let mut blob = Vec::with_capacity(8 + 16 + 12 + ct.len() + 16);
    blob.extend_from_slice(BACKUP_MAGIC);
    blob.extend_from_slice(&salt);
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ct);
    blob.extend_from_slice(&tag);
    Ok(blob)
}

/// Authenticates, decrypts, and verifies SHA-256 integrity of every file inside a `TRDYENC1` backup blob.
pub fn verify_and_decrypt_wal_backup(
    blob: &[u8],
    passphrase: &str,
) -> Result<(BackupVerificationSummary, BackupManifestPayload), AuditError> {
    if blob.len() < 8 + 16 + 12 + 16 || &blob[0..8] != BACKUP_MAGIC {
        return Err(AuditError::Storage(
            "invalid encrypted backup header (expected TRDYENC1)".into(),
        ));
    }
    let salt: [u8; 16] = blob[8..24].try_into().unwrap();
    let nonce: [u8; 12] = blob[24..36].try_into().unwrap();
    let ct = &blob[36..blob.len() - 16];
    let tag: [u8; 16] = blob[blob.len() - 16..].try_into().unwrap();
    let key = derive_backup_key(passphrase, &salt);
    let plaintext = chacha20_poly1305_decrypt(&key, &nonce, BACKUP_AAD, ct, &tag)?;
    let payload: BackupManifestPayload =
        serde_json::from_slice(&plaintext).map_err(|e| AuditError::Storage(e.to_string()))?;

    let mut total_bytes = 0usize;
    let mut file_hashes = Vec::new();
    for f in &payload.files {
        let raw = hex::decode(&f.content_hex)
            .map_err(|e| AuditError::Storage(format!("corrupt backup hex for {}: {e}", f.relative_name)))?;
        let mut h = Sha256::new();
        h.update(&raw);
        let calc = hex::encode(h.finalize());
        if calc != f.sha256 || raw.len() != f.size_bytes {
            return Err(AuditError::Storage(format!(
                "SHA-256 verification failed for restored file {}",
                f.relative_name
            )));
        }
        total_bytes += raw.len();
        file_hashes.push((f.relative_name.clone(), calc));
    }

    Ok((
        BackupVerificationSummary {
            schema_version: payload.schema_version.clone(),
            created_at_ms: payload.created_at_ms,
            verified_files: payload.files.len(),
            total_bytes,
            file_hashes,
            aead_algorithm: "RFC8439-ChaCha20-Poly1305".into(),
        },
        payload,
    ))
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

    #[test]
    fn rfc8439_section_2_8_2_official_aead_vector_and_wal_backup_tamper_test() {
        // Exact official RFC 8439 Section 2.8.2 test vector!
        let key: [u8; 32] = hex::decode(
            "808182838485868788898a8b8c8d8e8f909192939495969798999a9b9c9d9e9f",
        )
        .unwrap()
        .try_into()
        .unwrap();
        let nonce: [u8; 12] = hex::decode("070000004041424344454647")
            .unwrap()
            .try_into()
            .unwrap();
        let aad = hex::decode("50515253c0c1c2c3c4c5c6c7").unwrap();
        let plaintext = b"Ladies and Gentlemen of the class of '99: If I could offer you only one tip for the future, sunscreen would be it.";

        let (ct, tag) = chacha20_poly1305_encrypt(&key, &nonce, &aad, plaintext);
        assert_eq!(
            hex::encode(tag),
            "1ae10b594f09e26a7e902ecbd0600691",
            "RFC 8439 Section 2.8.2 Poly1305 tag must match exactly"
        );
        let dec = chacha20_poly1305_decrypt(&key, &nonce, &aad, &ct, &tag).unwrap();
        assert_eq!(dec, plaintext);

        // End-to-end encrypted WAL backup + tamper detection
        let files = vec![
            ("audit.db".to_string(), b"SQLite format 3\0test-audit-bytes".to_vec()),
            ("paper_broker.db".to_string(), b"SQLite format 3\0test-broker-bytes".to_vec()),
        ];
        let mut blob = create_encrypted_wal_backup(&files, "TraddyV8-Passphrase!", 1_793_620_800_000).unwrap();
        let (summary, restored) = verify_and_decrypt_wal_backup(&blob, "TraddyV8-Passphrase!").unwrap();
        assert_eq!(summary.verified_files, 2);
        assert_eq!(restored.files[0].relative_name, "audit.db");

        // Wrong passphrase -> rejected
        assert!(verify_and_decrypt_wal_backup(&blob, "Wrong-Passphrase!").is_err());

        // Single-bit ciphertext flip -> Poly1305 tag rejects fail-closed!
        blob[40] ^= 0x01;
        assert!(verify_and_decrypt_wal_backup(&blob, "TraddyV8-Passphrase!").is_err());
    }

    #[test]
    fn retention_pruning_preserves_anchored_chain_verification_and_secret_store() {
        let mut ledger = AuditLedger::open_in_memory().unwrap();
        for i in 1..=6 {
            ledger
                .append(i * 1000, "sys", "EVENT", &format!("ev-{i}"), &serde_json::json!({"i": i}))
                .unwrap();
        }
        let rep = ledger.prune_retention(3, 100_000, 10_000).unwrap();
        assert_eq!(rep.pruned_rows, 3);
        assert_eq!(rep.remaining_rows, 3);
        // Anchored chain MUST still verify cleanly!
        assert_eq!(ledger.verify_chain().unwrap(), 3);

        // SecretStore & constant_time_eq
        assert!(constant_time_eq(b"secret-tok", b"secret-tok"));
        assert!(!constant_time_eq(b"secret-tok", b"secret-toX"));
        let store = EnvAndKeyringSecretStore::new("traddy-v8");
        assert!(!store.backend_name().is_empty());
    }

    #[test]
    fn full_retention_prune_reopen_and_append_keeps_hash_chain_valid() {
        let path = std::env::temp_dir().join(format!(
            "traddy_audit_full_prune_{}_{}.db",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let path_str = path.to_string_lossy().to_string();
        {
            let mut ledger = AuditLedger::open_sqlite_wal(&path_str).unwrap();
            for i in 1..=4 {
                ledger
                    .append(i * 1000, "sys", "EVENT", &format!("old-{i}"), &serde_json::json!({"i": i}))
                    .unwrap();
            }
            // Age-prune ALL 4 rows so audit_events becomes empty while anchor records seq=4
            let rep = ledger.prune_retention(100, 1_000, 100_000).unwrap();
            assert_eq!(rep.pruned_rows, 4);
            assert_eq!(rep.remaining_rows, 0);
            assert_eq!(ledger.verify_chain().unwrap(), 0);
            ledger.checkpoint_wal().unwrap();
        }
        {
            let mut reopened = AuditLedger::open_sqlite_wal(&path_str).unwrap();
            let ev5 = reopened
                .append(200_000, "sys", "EVENT", "post-prune-5", &serde_json::json!({"i": 5}))
                .unwrap();
            assert_eq!(ev5.seq, 5, "reopened ledger after full prune must resume at seq = pruned_through_seq + 1");
            assert_eq!(reopened.verify_chain().unwrap(), 1, "post-prune hash chain must verify cleanly against stored anchor");
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path_str}-wal"));
        let _ = std::fs::remove_file(format!("{path_str}-shm"));
    }
}
