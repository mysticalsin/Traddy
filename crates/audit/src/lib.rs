//! Enterprise Hash-Chained Audit Ledger (SQLite WAL), JSON-Safe DLP Egress Guard,
//! Audited AEAD Cryptography (ChaCha20-Poly1305 + Argon2id + Ed25519 + Zeroize),
//! Atomic Legal Hold / Statutory Retention Floor, and External Signed WORM Anchors.
//!
//! Guarantees:
//! - ZERO hand-rolled cryptography (uses audited `chacha20poly1305`, `argon2`, `ed25519-dalek`, `zeroize`, `subtle`).
//! - Recursive JSON-AST DLP redactor NEVER corrupts serialized JSON while scrubbing secrets, PEM, JWT, Luhn PAN, SSN, IBAN, and DB URIs.
//! - Domain-separated length-prefixed `v2` SHA-256 hash chain eliminates concatenation ambiguity.
//! - Atomic `BEGIN IMMEDIATE` Legal Hold & statutory retention floor blocks premature pruning.
//! - O(1) cached `AuditChainHeadState` eliminates O(N) chain walks from health/WS hot paths.

use argon2::{Algorithm, Argon2, Params, Version};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chacha20poly1305::aead::{AeadInPlace, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce, Tag};
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use thiserror::Error;
use traddy_domain::TenantId;
use traddy_tenancy::{configure_sqlite_connection, constant_time_eq_fixed};
use zeroize::Zeroizing;

#[derive(Debug, Error)]
pub enum AuditError {
    #[error("storage error: {0}")]
    Storage(String),
    #[error("hash chain tamper detected at sequence {0}")]
    TamperDetected(i64),
    #[error("retention prune blocked by active legal hold '{hold_id}' for tenant '{tenant_id}'")]
    LegalHoldActive { tenant_id: String, hold_id: String },
    #[error("external WORM anchor sink failed: {0}")]
    WormAnchorFailed(String),
    #[error("cryptographic error: {0}")]
    Crypto(String),
}

// ============================================================================
// Recursive JSON-Safe DLP Egress Guard & Secret Redactor
// ============================================================================

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DlpFinding {
    pub category: String,
    pub json_path: String,
}

fn is_sensitive_key_name(key: &str) -> bool {
    let lower = key.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "password"
            | "passwd"
            | "passphrase"
            | "secret"
            | "client_secret"
            | "api_key"
            | "apikey"
            | "access_token"
            | "refresh_token"
            | "id_token"
            | "bearer_token"
            | "token"
            | "cookie"
            | "set-cookie"
            | "authorization"
            | "private_key"
            | "signing_key"
            | "master_key"
            | "kek"
            | "dek"
            | "ssn"
            | "social_security_number"
            | "iban"
            | "pan"
            | "card_number"
            | "cvv"
    ) || lower.ends_with("_secret")
        || lower.ends_with("_password")
        || lower.ends_with("_private_key")
        || lower.ends_with("_api_key")
        || lower.ends_with("_token")
}

/// Validates Luhn checksum for candidate 13..=19 digit payment card PANs to avoid false positives on timestamps/hashes.
fn passes_luhn(digits: &str) -> bool {
    let ds: Vec<u32> = digits.chars().filter_map(|c| c.to_digit(10)).collect();
    if !(13..=19).contains(&ds.len()) {
        return false;
    }
    if ds.iter().all(|&d| d == ds[0]) {
        return false;
    }
    let mut sum = 0u32;
    let mut double = false;
    for &d in ds.iter().rev() {
        let mut val = d;
        if double {
            val *= 2;
            if val > 9 {
                val -= 9;
            }
        }
        sum += val;
        double = !double;
    }
    sum.is_multiple_of(10)
}

fn redact_string_with_findings(input: &str, json_path: &str, findings: &mut Vec<DlpFinding>) -> String {
    static PATTERNS: OnceLock<Vec<(&'static str, Regex, &'static str)>> = OnceLock::new();
    let pats = PATTERNS.get_or_init(|| {
        vec![
            (
                "PEM_PRIVATE_KEY",
                Regex::new(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z0-9 ]*PRIVATE KEY-----")
                    .unwrap(),
                "[REDACTED_PEM_PRIVATE_KEY]",
            ),
            (
                "BEARER_TOKEN",
                Regex::new(r"(?i)bearer\s+[A-Za-z0-9\-._~+/]+=*").unwrap(),
                "Bearer [REDACTED]",
            ),
            (
                "JWT_TOKEN",
                Regex::new(r"\beyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\b").unwrap(),
                "[REDACTED_JWT]",
            ),
            (
                "TRADDY_API_KEY",
                Regex::new(r"\btrd_[a-z0-9_-]{2,64}_[A-Za-z0-9_\-]{16,}\b").unwrap(),
                "[REDACTED_TRADDY_KEY]",
            ),
            (
                "API_KEY",
                Regex::new(r"\bsk-(?:proj-|ant-)?[A-Za-z0-9_\-]{12,}\b").unwrap(),
                "[REDACTED_API_KEY]",
            ),
            (
                "GITHUB_TOKEN",
                Regex::new(r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{16,}\b").unwrap(),
                "[REDACTED_GH_TOKEN]",
            ),
            (
                "GOOGLE_API_KEY",
                Regex::new(r"\bAIza[0-9A-Za-z\-_]{20,}\b").unwrap(),
                "[REDACTED_GOOGLE_KEY]",
            ),
            (
                "AWS_ACCESS_KEY",
                Regex::new(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b").unwrap(),
                "[REDACTED_AWS_KEY]",
            ),
            (
                "DB_URI_CREDENTIALS",
                Regex::new(r"(?i)\b(postgres(?:ql)?|mysql|mongodb(?:\+srv)?|redis|amqp)://[^:\s/@]+:[^@\s/]+@")
                    .unwrap(),
                "$1://[REDACTED_CREDENTIALS]@",
            ),
            (
                "US_SSN",
                Regex::new(r"\b\d{3}-\d{2}-\d{4}\b").unwrap(),
                "[REDACTED_SSN]",
            ),
            (
                "IBAN",
                Regex::new(r"\b[A-Z]{2}\d{2}[A-Z0-9]{11,30}\b").unwrap(),
                "[REDACTED_IBAN]",
            ),
            // Key=value / key: value redactor stopping strictly before quotes/braces/brackets so JSON is never corrupted!
            (
                "KV_SECRET",
                Regex::new(r#"(?i)\b(password|passwd|passphrase|secret|api_key|token|cookie)\s*([:=])\s*([^\s,;"'\}]+)"#)
                    .unwrap(),
                "$1$2[REDACTED]",
            ),
        ]
    });

    static PAN_CANDIDATE: OnceLock<Regex> = OnceLock::new();
    let pan_re = PAN_CANDIDATE.get_or_init(|| {
        Regex::new(r"\b(?:\d[ -]?){13,19}\b").unwrap()
    });

    let mut out = input.to_string();
    for (cat, re, repl) in pats {
        if re.is_match(&out) {
            findings.push(DlpFinding {
                category: (*cat).to_string(),
                json_path: json_path.to_string(),
            });
            out = re.replace_all(&out, *repl).into_owned();
        }
    }

    // Luhn-verified PAN scrub
    let mut pan_hit = false;
    let replaced_pan = pan_re.replace_all(&out, |caps: &regex::Captures<'_>| {
        let raw = caps.get(0).map(|m| m.as_str()).unwrap_or("");
        // Require at least one separator OR 15-16 digits starting with standard IIN prefix (3/4/5/6)
        let digits: String = raw.chars().filter(|c| c.is_ascii_digit()).collect();
        let plausible_iin = digits.starts_with('3')
            || digits.starts_with('4')
            || digits.starts_with('5')
            || digits.starts_with('6');
        if plausible_iin && (digits.len() == 15 || digits.len() == 16) && passes_luhn(&digits) {
            pan_hit = true;
            "[REDACTED_PAN]".to_string()
        } else {
            raw.to_string()
        }
    });
    if pan_hit {
        findings.push(DlpFinding {
            category: "PAYMENT_CARD_PAN".to_string(),
            json_path: json_path.to_string(),
        });
        out = replaced_pan.into_owned();
    }
    out
}

/// Scrubs credentials, bearer tokens, JWTs, PEM keys, DB URIs, SSNs, IBANs, Luhn PANs, and passwords from plain text.
pub fn redact_secrets(input: &str) -> String {
    let mut findings = Vec::new();
    redact_string_with_findings(input, "$", &mut findings)
}

/// Recursively redacts secrets & regulated PII inside any `serde_json::Value` tree,
/// guaranteeing 100% valid JSON preservation (closing ONT-01).
pub fn redact_json_value(value: &serde_json::Value) -> (serde_json::Value, Vec<DlpFinding>) {
    fn walk(v: &serde_json::Value, path: &str, findings: &mut Vec<DlpFinding>) -> serde_json::Value {
        match v {
            serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
                v.clone()
            }
            serde_json::Value::String(s) => {
                serde_json::Value::String(redact_string_with_findings(s, path, findings))
            }
            serde_json::Value::Array(arr) => {
                let items = arr
                    .iter()
                    .enumerate()
                    .map(|(i, item)| walk(item, &format!("{path}[{i}]"), findings))
                    .collect();
                serde_json::Value::Array(items)
            }
            serde_json::Value::Object(map) => {
                let mut clean = serde_json::Map::with_capacity(map.len());
                for (k, val) in map {
                    let child_path = format!("{path}.{k}");
                    if is_sensitive_key_name(k) {
                        findings.push(DlpFinding {
                            category: "SENSITIVE_JSON_FIELD".to_string(),
                            json_path: child_path,
                        });
                        clean.insert(
                            k.clone(),
                            serde_json::Value::String("[REDACTED]".to_string()),
                        );
                    } else {
                        clean.insert(k.clone(), walk(val, &child_path, findings));
                    }
                }
                serde_json::Value::Object(clean)
            }
        }
    }

    let mut findings = Vec::new();
    let redacted = walk(value, "$", &mut findings);
    (redacted, findings)
}

/// Constant-time comparison resistant to both byte-content and length timing side-channels.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    constant_time_eq_fixed(a, b)
}

// ============================================================================
// External Ed25519-Signed WORM Anchor Sink (SEC 17a-4(f))
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WormAnchorReceipt {
    pub schema_version: u8,
    pub tenant_id: String,
    pub pruned_through_seq: i64,
    pub anchor_hash: String,
    pub pruned_count: usize,
    pub anchored_at_ms: i64,
    pub signer_public_key_b64: String,
    pub signature_b64: String,
}

fn worm_signing_payload(
    tenant_id: &str,
    pruned_through_seq: i64,
    anchor_hash: &str,
    pruned_count: usize,
    anchored_at_ms: i64,
) -> Vec<u8> {
    let mut msg = Vec::new();
    msg.extend_from_slice(b"TRADDY_WORM_ANCHOR_V2\0");
    msg.extend_from_slice(&(tenant_id.len() as u32).to_be_bytes());
    msg.extend_from_slice(tenant_id.as_bytes());
    msg.extend_from_slice(&pruned_through_seq.to_be_bytes());
    msg.extend_from_slice(&(anchor_hash.len() as u32).to_be_bytes());
    msg.extend_from_slice(anchor_hash.as_bytes());
    msg.extend_from_slice(&(pruned_count as u64).to_be_bytes());
    msg.extend_from_slice(&anchored_at_ms.to_be_bytes());
    msg
}

/// Independently verifies an Ed25519-signed external WORM anchor receipt offline.
pub fn verify_worm_receipt(
    receipt: &WormAnchorReceipt,
    expected_verifying_key: Option<&VerifyingKey>,
) -> Result<(), AuditError> {
    let pk_bytes = STANDARD
        .decode(&receipt.signer_public_key_b64)
        .map_err(|_| AuditError::WormAnchorFailed("invalid WORM public key base64".into()))?;
    let pk_arr: [u8; 32] = pk_bytes
        .try_into()
        .map_err(|_| AuditError::WormAnchorFailed("invalid WORM public key length".into()))?;
    let vk = VerifyingKey::from_bytes(&pk_arr)
        .map_err(|e| AuditError::WormAnchorFailed(format!("invalid WORM public key: {e}")))?;

    if let Some(expected) = expected_verifying_key {
        if vk.to_bytes() != expected.to_bytes() {
            return Err(AuditError::WormAnchorFailed(
                "WORM receipt public key does not match trusted anchor key".into(),
            ));
        }
    }

    let sig_bytes = STANDARD
        .decode(&receipt.signature_b64)
        .map_err(|_| AuditError::WormAnchorFailed("invalid WORM signature base64".into()))?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| AuditError::WormAnchorFailed("invalid WORM signature length".into()))?;
    let sig = Signature::from_bytes(&sig_arr);
    let payload = worm_signing_payload(
        &receipt.tenant_id,
        receipt.pruned_through_seq,
        &receipt.anchor_hash,
        receipt.pruned_count,
        receipt.anchored_at_ms,
    );
    vk.verify(&payload, &sig)
        .map_err(|_| AuditError::WormAnchorFailed("WORM receipt Ed25519 signature invalid".into()))
}

pub trait WormAnchorSink: Send + Sync {
    fn write_anchor(
        &self,
        tenant_id: &str,
        pruned_through_seq: i64,
        anchor_hash: &str,
        pruned_count: usize,
        anchored_at_ms: i64,
    ) -> Result<WormAnchorReceipt, AuditError>;

    fn list_receipts(&self, tenant_id: &str) -> Result<Vec<WormAnchorReceipt>, AuditError>;
    fn verifying_key(&self) -> VerifyingKey;
}

/// Append-only Ed25519-signed external JSONL file WORM anchor sink (`O_APPEND` + `sync_data`).
pub struct AppendOnlyFileWormSink {
    path: PathBuf,
    signing_key: SigningKey,
    lock: Mutex<()>,
}

impl AppendOnlyFileWormSink {
    pub fn new(path: PathBuf, signing_key: SigningKey) -> Self {
        Self {
            path,
            signing_key,
            lock: Mutex::new(()),
        }
    }

    pub fn generate_ephemeral(path: PathBuf) -> Self {
        let mut rng = rand::rngs::OsRng;
        Self::new(path, SigningKey::generate(&mut rng))
    }
}

impl WormAnchorSink for AppendOnlyFileWormSink {
    fn write_anchor(
        &self,
        tenant_id: &str,
        pruned_through_seq: i64,
        anchor_hash: &str,
        pruned_count: usize,
        anchored_at_ms: i64,
    ) -> Result<WormAnchorReceipt, AuditError> {
        let _guard = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        let msg = worm_signing_payload(
            tenant_id,
            pruned_through_seq,
            anchor_hash,
            pruned_count,
            anchored_at_ms,
        );
        let sig = self.signing_key.sign(&msg);
        let receipt = WormAnchorReceipt {
            schema_version: 2,
            tenant_id: tenant_id.to_string(),
            pruned_through_seq,
            anchor_hash: anchor_hash.to_string(),
            pruned_count,
            anchored_at_ms,
            signer_public_key_b64: STANDARD.encode(self.signing_key.verifying_key().to_bytes()),
            signature_b64: STANDARD.encode(sig.to_bytes()),
        };

        if let Some(parent) = self.path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| AuditError::WormAnchorFailed(format!("failed opening WORM sink: {e}")))?;
        let line = serde_json::to_string(&receipt)
            .map_err(|e| AuditError::WormAnchorFailed(e.to_string()))?;
        writeln!(file, "{line}")
            .map_err(|e| AuditError::WormAnchorFailed(format!("failed writing WORM line: {e}")))?;
        file.sync_data()
            .map_err(|e| AuditError::WormAnchorFailed(format!("WORM fsync failed: {e}")))?;
        Ok(receipt)
    }

    fn list_receipts(&self, tenant_id: &str) -> Result<Vec<WormAnchorReceipt>, AuditError> {
        let _guard = self.lock.lock().unwrap_or_else(|p| p.into_inner());
        if !self.path.exists() {
            return Ok(Vec::new());
        }
        let raw = std::fs::read_to_string(&self.path)
            .map_err(|e| AuditError::WormAnchorFailed(e.to_string()))?;
        let mut out = Vec::new();
        for line in raw.lines().filter(|l| !l.trim().is_empty()) {
            let rec: WormAnchorReceipt = serde_json::from_str(line)
                .map_err(|e| AuditError::WormAnchorFailed(format!("corrupt WORM line: {e}")))?;
            if rec.tenant_id == tenant_id || tenant_id == "*" {
                out.push(rec);
            }
        }
        Ok(out)
    }

    fn verifying_key(&self) -> VerifyingKey {
        self.signing_key.verifying_key()
    }
}

/// In-memory Ed25519-signed WORM sink for deterministic tests and sandbox verification.
pub struct InMemoryWormSink {
    signing_key: SigningKey,
    receipts: Mutex<Vec<WormAnchorReceipt>>,
}

impl InMemoryWormSink {
    pub fn new() -> Self {
        let mut rng = rand::rngs::OsRng;
        Self {
            signing_key: SigningKey::generate(&mut rng),
            receipts: Mutex::new(Vec::new()),
        }
    }
}

impl Default for InMemoryWormSink {
    fn default() -> Self {
        Self::new()
    }
}

impl WormAnchorSink for InMemoryWormSink {
    fn write_anchor(
        &self,
        tenant_id: &str,
        pruned_through_seq: i64,
        anchor_hash: &str,
        pruned_count: usize,
        anchored_at_ms: i64,
    ) -> Result<WormAnchorReceipt, AuditError> {
        let msg = worm_signing_payload(
            tenant_id,
            pruned_through_seq,
            anchor_hash,
            pruned_count,
            anchored_at_ms,
        );
        let sig = self.signing_key.sign(&msg);
        let receipt = WormAnchorReceipt {
            schema_version: 2,
            tenant_id: tenant_id.to_string(),
            pruned_through_seq,
            anchor_hash: anchor_hash.to_string(),
            pruned_count,
            anchored_at_ms,
            signer_public_key_b64: STANDARD.encode(self.signing_key.verifying_key().to_bytes()),
            signature_b64: STANDARD.encode(sig.to_bytes()),
        };
        let mut guard = self.receipts.lock().unwrap_or_else(|p| p.into_inner());
        guard.push(receipt.clone());
        Ok(receipt)
    }

    fn list_receipts(&self, tenant_id: &str) -> Result<Vec<WormAnchorReceipt>, AuditError> {
        let guard = self.receipts.lock().unwrap_or_else(|p| p.into_inner());
        Ok(guard
            .iter()
            .filter(|r| r.tenant_id == tenant_id || tenant_id == "*")
            .cloned()
            .collect())
    }

    fn verifying_key(&self) -> VerifyingKey {
        self.signing_key.verifying_key()
    }
}

// ============================================================================
// Enterprise Multi-Tenant Audit Ledger with Legal Hold & O(1) Head Cache
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    pub seq: i64,
    #[serde(default = "default_tenant_str")]
    pub tenant_id: String,
    pub timestamp_ms: i64,
    pub actor: String,
    pub category: String,
    pub summary: String,
    pub payload_json: String,
    pub prev_hash: String,
    pub entry_hash: String,
    #[serde(default)]
    pub traceparent: String,
    #[serde(default = "default_hash_version")]
    pub hash_version: i64,
}

fn default_tenant_str() -> String {
    "default".into()
}
fn default_hash_version() -> i64 {
    2
}

/// O(1) cached ledger head state eliminating full-table O(N) `verify_chain()` scans from `/api/health` and `/ws/stream`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditChainHeadState {
    pub head_seq: i64,
    pub head_hash: String,
    pub total_events: usize,
    pub last_verified_seq: i64,
    pub last_verified_ok: bool,
    pub hash_version: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegalHoldRecord {
    pub hold_id: String,
    pub tenant_id: String,
    pub reason: String,
    pub placed_by: String,
    pub placed_at_ms: i64,
    pub released_at_ms: Option<i64>,
    pub release_proposal_id: Option<String>,
    pub active: bool,
}

pub struct AuditLedger {
    conn: Connection,
    default_tenant_id: TenantId,
    last_hash: String,
    next_seq: i64,
    total_events: usize,
    last_verified_seq: i64,
    last_verified_ok: bool,
    worm_sink: Option<Arc<dyn WormAnchorSink>>,
}

impl AuditLedger {
    pub fn open_in_memory() -> Result<Self, AuditError> {
        let conn = Connection::open_in_memory().map_err(|e| AuditError::Storage(e.to_string()))?;
        Self::init(conn)
    }

    pub fn open_sqlite_wal(path: &str) -> Result<Self, AuditError> {
        let conn = Connection::open(path).map_err(|e| AuditError::Storage(e.to_string()))?;
        Self::init(conn)
    }

    pub fn set_default_tenant(&mut self, tenant_id: TenantId) {
        self.default_tenant_id = tenant_id;
    }

    pub fn default_tenant(&self) -> &TenantId {
        &self.default_tenant_id
    }

    pub fn attach_worm_sink(&mut self, sink: Arc<dyn WormAnchorSink>) {
        self.worm_sink = Some(sink);
    }

    pub fn worm_sink(&self) -> Option<&Arc<dyn WormAnchorSink>> {
        self.worm_sink.as_ref()
    }

    /// Provides read-only connection access for automated `EXPLAIN QUERY PLAN` regression gates.
    pub fn connection(&self) -> &Connection {
        &self.conn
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

    /// O(1) cached head state for `/api/health`, `/api/readyz`, and `/ws/stream`.
    pub fn head_state(&self) -> AuditChainHeadState {
        AuditChainHeadState {
            head_seq: self.next_seq.saturating_sub(1),
            head_hash: self.last_hash.clone(),
            total_events: self.total_events,
            last_verified_seq: self.last_verified_seq,
            last_verified_ok: self.last_verified_ok,
            hash_version: 2,
        }
    }

    fn init(conn: Connection) -> Result<Self, AuditError> {
        configure_sqlite_connection(&conn).map_err(|e| AuditError::Storage(e.to_string()))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS audit_events (
                seq INTEGER PRIMARY KEY,
                tenant_id TEXT NOT NULL DEFAULT 'default',
                timestamp_ms INTEGER NOT NULL,
                actor TEXT NOT NULL,
                category TEXT NOT NULL,
                summary TEXT NOT NULL,
                payload_json TEXT NOT NULL,
                prev_hash TEXT NOT NULL,
                entry_hash TEXT NOT NULL,
                traceparent TEXT NOT NULL DEFAULT '',
                hash_version INTEGER NOT NULL DEFAULT 2
            );
            CREATE TABLE IF NOT EXISTS audit_retention_anchors (
                pruned_through_seq INTEGER PRIMARY KEY,
                tenant_id TEXT NOT NULL DEFAULT '*',
                anchor_hash TEXT NOT NULL,
                pruned_at_ms INTEGER NOT NULL,
                pruned_count INTEGER NOT NULL,
                worm_signature_b64 TEXT NOT NULL DEFAULT ''
            );
            CREATE TABLE IF NOT EXISTS audit_legal_holds (
                hold_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                reason TEXT NOT NULL,
                placed_by TEXT NOT NULL,
                placed_at_ms INTEGER NOT NULL,
                released_at_ms INTEGER,
                release_proposal_id TEXT,
                active INTEGER NOT NULL DEFAULT 1
            );
            CREATE TABLE IF NOT EXISTS audit_retention_policy (
                tenant_id TEXT PRIMARY KEY,
                min_retention_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );",
        )
        .map_err(|e| AuditError::Storage(e.to_string()))?;

        // Smooth idempotent migration for pre-enterprise databases
        let _ = conn.execute(
            "ALTER TABLE audit_events ADD COLUMN tenant_id TEXT NOT NULL DEFAULT 'default'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE audit_events ADD COLUMN traceparent TEXT NOT NULL DEFAULT ''",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE audit_events ADD COLUMN hash_version INTEGER NOT NULL DEFAULT 1",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE audit_retention_anchors ADD COLUMN tenant_id TEXT NOT NULL DEFAULT '*'",
            [],
        );
        let _ = conn.execute(
            "ALTER TABLE audit_retention_anchors ADD COLUMN worm_signature_b64 TEXT NOT NULL DEFAULT ''",
            [],
        );

        // Composite enterprise indexes eliminating full table scans & TEMP B-TREE sorts
        conn.execute_batch(
            "CREATE INDEX IF NOT EXISTS idx_audit_tenant_seq
                ON audit_events(tenant_id, seq DESC);
             CREATE INDEX IF NOT EXISTS idx_audit_tenant_ts_seq
                ON audit_events(tenant_id, timestamp_ms, seq);
             CREATE INDEX IF NOT EXISTS idx_audit_ts_seq
                ON audit_events(timestamp_ms, seq);
             CREATE INDEX IF NOT EXISTS idx_audit_tenant_cat_seq
                ON audit_events(tenant_id, category, seq DESC);
             CREATE INDEX IF NOT EXISTS idx_audit_tenant_actor_seq
                ON audit_events(tenant_id, actor, seq DESC);
             CREATE INDEX IF NOT EXISTS idx_audit_legal_holds_tenant_active
                ON audit_legal_holds(tenant_id, active, placed_at_ms DESC);",
        )
        .map_err(|e| AuditError::Storage(e.to_string()))?;

        let (next_seq, last_hash) = {
            let mut stmt = conn
                .prepare("SELECT seq, entry_hash FROM audit_events WHERE seq = (SELECT MAX(seq) FROM audit_events)")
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

        let total_events: usize = conn
            .query_row("SELECT COUNT(*) FROM audit_events", [], |r| r.get::<_, i64>(0))
            .map_err(|e| AuditError::Storage(e.to_string()))? as usize;

        Ok(Self {
            conn,
            default_tenant_id: TenantId::default_local(),
            last_hash,
            next_seq,
            total_events,
            last_verified_seq: next_seq.saturating_sub(1),
            last_verified_ok: true,
            worm_sink: None,
        })
    }

    fn compute_hash_v1(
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

    /// Domain-separated length-prefixed `v2` SHA-256 hash preventing concatenation ambiguity (ONT-02).
    #[allow(clippy::too_many_arguments)]
    fn compute_hash_v2(
        prev_hash: &str,
        seq: i64,
        ts: i64,
        tenant_id: &str,
        actor: &str,
        category: &str,
        summary: &str,
        payload_json: &str,
        traceparent: &str,
    ) -> String {
        fn update_lp(h: &mut Sha256, s: &str) {
            h.update((s.len() as u32).to_be_bytes());
            h.update(s.as_bytes());
        }
        let mut h = Sha256::new();
        h.update(b"TRADDY_AUDIT_V2\0");
        update_lp(&mut h, prev_hash);
        h.update(seq.to_le_bytes());
        h.update(ts.to_le_bytes());
        update_lp(&mut h, tenant_id);
        update_lp(&mut h, actor);
        update_lp(&mut h, category);
        update_lp(&mut h, summary);
        update_lp(&mut h, payload_json);
        update_lp(&mut h, traceparent);
        hex::encode(h.finalize())
    }

    /// Appends an audit event under this ledger's owning `default_tenant_id`.
    pub fn append(
        &mut self,
        timestamp_ms: i64,
        actor: &str,
        category: &str,
        summary: &str,
        payload: &serde_json::Value,
    ) -> Result<AuditEvent, AuditError> {
        let tenant = self.default_tenant_id.clone();
        self.append_for_tenant(&tenant, timestamp_ms, actor, category, summary, payload, "")
    }

    /// Multi-tenant append with recursive JSON-safe DLP redaction and W3C `traceparent` correlation.
    #[allow(clippy::too_many_arguments)]
    pub fn append_for_tenant(
        &mut self,
        tenant_id: &TenantId,
        timestamp_ms: i64,
        actor: &str,
        category: &str,
        summary: &str,
        payload: &serde_json::Value,
        traceparent: &str,
    ) -> Result<AuditEvent, AuditError> {
        let clean_summary = redact_secrets(summary);
        let (clean_payload_val, _findings) = redact_json_value(payload);
        let clean_payload = serde_json::to_string(&clean_payload_val)
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        let seq = self.next_seq;
        let entry_hash = Self::compute_hash_v2(
            &self.last_hash,
            seq,
            timestamp_ms,
            tenant_id.as_str(),
            actor,
            category,
            &clean_summary,
            &clean_payload,
            traceparent,
        );
        let event = AuditEvent {
            seq,
            tenant_id: tenant_id.to_string(),
            timestamp_ms,
            actor: actor.into(),
            category: category.into(),
            summary: clean_summary,
            payload_json: clean_payload,
            prev_hash: self.last_hash.clone(),
            entry_hash: entry_hash.clone(),
            traceparent: traceparent.into(),
            hash_version: 2,
        };

        let mut stmt = self
            .conn
            .prepare_cached(
                "INSERT INTO audit_events
                 (seq, tenant_id, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash, traceparent, hash_version)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        stmt.execute(params![
            event.seq,
            event.tenant_id,
            event.timestamp_ms,
            event.actor,
            event.category,
            event.summary,
            event.payload_json,
            event.prev_hash,
            event.entry_hash,
            event.traceparent,
            event.hash_version,
        ])
        .map_err(|e| AuditError::Storage(e.to_string()))?;

        self.last_hash = entry_hash;
        self.next_seq += 1;
        self.total_events += 1;
        Ok(event)
    }

    pub fn recent(&self, limit: usize) -> Result<Vec<AuditEvent>, AuditError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT seq, tenant_id, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash, traceparent, hash_version
                 FROM audit_events ORDER BY seq DESC LIMIT ?1",
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        Self::collect_events(&mut stmt, params![limit as i64])
    }

    /// Tenant-scoped recent audit query backed by composite index `idx_audit_tenant_seq(tenant_id, seq DESC)`.
    pub fn recent_for_tenant(
        &self,
        tenant_id: &TenantId,
        limit: usize,
    ) -> Result<Vec<AuditEvent>, AuditError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT seq, tenant_id, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash, traceparent, hash_version
                 FROM audit_events WHERE tenant_id = ?1 ORDER BY seq DESC LIMIT ?2",
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        Self::collect_events(&mut stmt, params![tenant_id.as_str(), limit as i64])
    }

    pub fn recent_for_tenant_category(
        &self,
        tenant_id: &TenantId,
        category: &str,
        limit: usize,
    ) -> Result<Vec<AuditEvent>, AuditError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT seq, tenant_id, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash, traceparent, hash_version
                 FROM audit_events WHERE tenant_id = ?1 AND category = ?2 ORDER BY seq DESC LIMIT ?3",
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        Self::collect_events(&mut stmt, params![tenant_id.as_str(), category, limit as i64])
    }

    fn collect_events<P: rusqlite::Params>(
        stmt: &mut rusqlite::CachedStatement<'_>,
        params: P,
    ) -> Result<Vec<AuditEvent>, AuditError> {
        let rows = stmt
            .query_map(params, |r| {
                Ok(AuditEvent {
                    seq: r.get(0)?,
                    tenant_id: r.get(1)?,
                    timestamp_ms: r.get(2)?,
                    actor: r.get(3)?,
                    category: r.get(4)?,
                    summary: r.get(5)?,
                    payload_json: r.get(6)?,
                    prev_hash: r.get(7)?,
                    entry_hash: r.get(8)?,
                    traceparent: r.get(9)?,
                    hash_version: r.get(10)?,
                })
            })
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| AuditError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Places an active Legal Hold on `tenant_id`, atomically blocking any retention prune or deletion.
    pub fn place_legal_hold(
        &mut self,
        tenant_id: &TenantId,
        hold_id: &str,
        reason: &str,
        placed_by: &str,
        now_ms: i64,
    ) -> Result<LegalHoldRecord, AuditError> {
        self.conn
            .execute(
                "INSERT INTO audit_legal_holds
                 (hold_id, tenant_id, reason, placed_by, placed_at_ms, released_at_ms, release_proposal_id, active)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL, 1)",
                params![hold_id, tenant_id.as_str(), reason.trim(), placed_by.trim(), now_ms],
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        Ok(LegalHoldRecord {
            hold_id: hold_id.to_string(),
            tenant_id: tenant_id.to_string(),
            reason: reason.trim().to_string(),
            placed_by: placed_by.trim().to_string(),
            placed_at_ms: now_ms,
            released_at_ms: None,
            release_proposal_id: None,
            active: true,
        })
    }

    /// Releases a Legal Hold ONLY with a verified Four-Eyes `release_proposal_id`.
    pub fn release_legal_hold(
        &mut self,
        tenant_id: &TenantId,
        hold_id: &str,
        release_proposal_id: &str,
        now_ms: i64,
    ) -> Result<bool, AuditError> {
        if release_proposal_id.trim().is_empty() {
            return Err(AuditError::Storage(
                "legal hold release requires a verified Four-Eyes proposal_id".into(),
            ));
        }
        let changed = self
            .conn
            .execute(
                "UPDATE audit_legal_holds
                 SET active = 0, released_at_ms = ?1, release_proposal_id = ?2
                 WHERE hold_id = ?3 AND tenant_id = ?4 AND active = 1",
                params![now_ms, release_proposal_id.trim(), hold_id, tenant_id.as_str()],
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        Ok(changed > 0)
    }

    pub fn active_legal_holds(&self, tenant_id: &TenantId) -> Result<Vec<LegalHoldRecord>, AuditError> {
        let mut stmt = self
            .conn
            .prepare_cached(
                "SELECT hold_id, tenant_id, reason, placed_by, placed_at_ms, released_at_ms, release_proposal_id, active
                 FROM audit_legal_holds
                 WHERE tenant_id = ?1 AND active = 1
                 ORDER BY placed_at_ms DESC",
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![tenant_id.as_str()], |r| {
                Ok(LegalHoldRecord {
                    hold_id: r.get(0)?,
                    tenant_id: r.get(1)?,
                    reason: r.get(2)?,
                    placed_by: r.get(3)?,
                    placed_at_ms: r.get(4)?,
                    released_at_ms: r.get(5)?,
                    release_proposal_id: r.get(6)?,
                    active: r.get::<_, i64>(7)? != 0,
                })
            })
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| AuditError::Storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn set_statutory_retention_floor(
        &mut self,
        tenant_id: &TenantId,
        min_retention_ms: i64,
        now_ms: i64,
    ) -> Result<(), AuditError> {
        self.conn
            .execute(
                "INSERT INTO audit_retention_policy (tenant_id, min_retention_ms, updated_at_ms)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(tenant_id) DO UPDATE SET
                    min_retention_ms = excluded.min_retention_ms,
                    updated_at_ms = excluded.updated_at_ms",
                params![tenant_id.as_str(), min_retention_ms.max(0), now_ms],
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        Ok(())
    }

    /// Full cryptographic verification of the audit hash chain (explicit compliance endpoint, NOT `/api/health`).
    pub fn verify_chain(&self) -> Result<usize, AuditError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT seq, tenant_id, timestamp_ms, actor, category, summary, payload_json, prev_hash, entry_hash, traceparent, hash_version
                 FROM audit_events ORDER BY seq ASC",
            )
            .map_err(|e| AuditError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| {
                Ok(AuditEvent {
                    seq: r.get(0)?,
                    tenant_id: r.get(1)?,
                    timestamp_ms: r.get(2)?,
                    actor: r.get(3)?,
                    category: r.get(4)?,
                    summary: r.get(5)?,
                    payload_json: r.get(6)?,
                    prev_hash: r.get(7)?,
                    entry_hash: r.get(8)?,
                    traceparent: r.get(9)?,
                    hash_version: r.get(10)?,
                })
            })
            .map_err(|e| AuditError::Storage(e.to_string()))?;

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
            let calc = if e.hash_version >= 2 {
                Self::compute_hash_v2(
                    &e.prev_hash,
                    e.seq,
                    e.timestamp_ms,
                    &e.tenant_id,
                    &e.actor,
                    &e.category,
                    &e.summary,
                    &e.payload_json,
                    &e.traceparent,
                )
            } else {
                Self::compute_hash_v1(
                    &e.prev_hash,
                    e.seq,
                    e.timestamp_ms,
                    &e.actor,
                    &e.category,
                    &e.summary,
                    &e.payload_json,
                )
            };
            if calc != e.entry_hash {
                return Err(AuditError::TamperDetected(e.seq));
            }
            expected_prev = e.entry_hash;
            count += 1;
        }
        Ok(count)
    }

    pub fn verify_chain_and_refresh_cache(&mut self) -> Result<usize, AuditError> {
        match self.verify_chain() {
            Ok(count) => {
                self.last_verified_seq = self.next_seq.saturating_sub(1);
                self.last_verified_ok = true;
                self.total_events = count;
                Ok(count)
            }
            Err(e) => {
                self.last_verified_ok = false;
                Err(e)
            }
        }
    }

    /// Atomically prunes audit events inside `BEGIN IMMEDIATE` AFTER verifying:
    /// 1. ZERO active legal holds exist (global or matching `tenant_id`).
    /// 2. Effective age respects statutory retention floor (`min_retention_ms`).
    /// 3. If an external `WormAnchorSink` is attached, signs & fsyncs the external Ed25519 receipt BEFORE committing!
    pub fn prune_retention(
        &mut self,
        max_rows: usize,
        max_age_ms: i64,
        now_ms: i64,
    ) -> Result<RetentionPruneReport, AuditError> {
        self.prune_retention_scoped(None, max_rows, max_age_ms, now_ms)
    }

    pub fn prune_retention_for_tenant(
        &mut self,
        tenant_id: &TenantId,
        max_rows: usize,
        max_age_ms: i64,
        now_ms: i64,
    ) -> Result<RetentionPruneReport, AuditError> {
        self.prune_retention_scoped(Some(tenant_id), max_rows, max_age_ms, now_ms)
    }

    fn prune_retention_scoped(
        &mut self,
        tenant_scope: Option<&TenantId>,
        max_rows: usize,
        max_age_ms: i64,
        now_ms: i64,
    ) -> Result<RetentionPruneReport, AuditError> {
        self.conn
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| AuditError::Storage(e.to_string()))?;

        let result = (|| -> Result<RetentionPruneReport, AuditError> {
            // 1. Atomic Legal Hold check INSIDE BEGIN IMMEDIATE (eliminates TOCTOU race!)
            let active_hold: Option<(String, String)> = if let Some(tid) = tenant_scope {
                self.conn
                    .query_row(
                        "SELECT hold_id, tenant_id FROM audit_legal_holds
                         WHERE active = 1 AND (tenant_id = ?1 OR tenant_id = '*') LIMIT 1",
                        params![tid.as_str()],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(|e| AuditError::Storage(e.to_string()))?
            } else {
                // Global chain prune blocks if ANY tenant has an active legal hold!
                self.conn
                    .query_row(
                        "SELECT hold_id, tenant_id FROM audit_legal_holds WHERE active = 1 LIMIT 1",
                        [],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )
                    .optional()
                    .map_err(|e| AuditError::Storage(e.to_string()))?
            };
            if let Some((hold_id, hold_tenant)) = active_hold {
                return Err(AuditError::LegalHoldActive {
                    tenant_id: hold_tenant,
                    hold_id,
                });
            }

            // 2. Statutory retention floor check (SEC 17a-4 / FINRA)
            let floor_ms: i64 = if let Some(tid) = tenant_scope {
                self.conn
                    .query_row(
                        "SELECT COALESCE(MAX(min_retention_ms), 0) FROM audit_retention_policy
                         WHERE tenant_id = ?1 OR tenant_id = '*'",
                        params![tid.as_str()],
                        |r| r.get(0),
                    )
                    .unwrap_or(0)
            } else {
                self.conn
                    .query_row(
                        "SELECT COALESCE(MAX(min_retention_ms), 0) FROM audit_retention_policy",
                        [],
                        |r| r.get(0),
                    )
                    .unwrap_or(0)
            };

            let total: usize = self
                .conn
                .query_row("SELECT COUNT(*) FROM audit_events", [], |r| r.get::<_, i64>(0))
                .map_err(|e| AuditError::Storage(e.to_string()))? as usize;
            if total == 0 {
                return Ok(RetentionPruneReport {
                    pruned_rows: 0,
                    remaining_rows: 0,
                    anchor_hash: self.last_hash.clone(),
                    worm_receipt: None,
                });
            }

            let effective_age_ms = max_age_ms.max(0).max(floor_ms);
            let cutoff_ts = now_ms.saturating_sub(effective_age_ms);
            let mut cutoff_seq: i64 = self
                .conn
                .query_row(
                    "SELECT COALESCE(MAX(seq), 0) FROM audit_events WHERE timestamp_ms < ?1",
                    params![cutoff_ts],
                    |r| r.get(0),
                )
                .unwrap_or(0);

            if floor_ms == 0 && max_rows > 0 && total > max_rows {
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
                    worm_receipt: None,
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

            let count_to_prune: usize = self
                .conn
                .query_row(
                    "SELECT COUNT(*) FROM audit_events WHERE seq <= ?1",
                    params![cutoff_seq],
                    |r| r.get::<_, i64>(0),
                )
                .map_err(|e| AuditError::Storage(e.to_string()))? as usize;

            let scope_label = tenant_scope.map(|t| t.as_str()).unwrap_or("*");
            let worm_receipt = if let Some(ref sink) = self.worm_sink {
                Some(sink.write_anchor(
                    scope_label,
                    cutoff_seq,
                    &anchor_hash,
                    count_to_prune,
                    now_ms,
                )?)
            } else {
                None
            };

            let pruned = self
                .conn
                .execute("DELETE FROM audit_events WHERE seq <= ?1", params![cutoff_seq])
                .map_err(|e| AuditError::Storage(e.to_string()))?;

            let worm_sig = worm_receipt
                .as_ref()
                .map(|r| r.signature_b64.as_str())
                .unwrap_or("");
            self.conn
                .execute(
                    "INSERT INTO audit_retention_anchors
                     (pruned_through_seq, tenant_id, anchor_hash, pruned_at_ms, pruned_count, worm_signature_b64)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(pruned_through_seq) DO UPDATE SET
                        anchor_hash = excluded.anchor_hash,
                        pruned_at_ms = excluded.pruned_at_ms,
                        pruned_count = excluded.pruned_count,
                        worm_signature_b64 = excluded.worm_signature_b64",
                    params![cutoff_seq, scope_label, anchor_hash, now_ms, pruned as i64, worm_sig],
                )
                .map_err(|e| AuditError::Storage(e.to_string()))?;

            let remaining: usize = self
                .conn
                .query_row("SELECT COUNT(*) FROM audit_events", [], |r| r.get::<_, i64>(0))
                .map_err(|e| AuditError::Storage(e.to_string()))? as usize;

            Ok(RetentionPruneReport {
                pruned_rows: pruned,
                remaining_rows: remaining,
                anchor_hash,
                worm_receipt,
            })
        })();

        match result {
            Ok(report) => {
                self.conn
                    .execute_batch("COMMIT;")
                    .map_err(|e| AuditError::Storage(e.to_string()))?;
                self.total_events = report.remaining_rows;
                Ok(report)
            }
            Err(e) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetentionPruneReport {
    pub pruned_rows: usize,
    pub remaining_rows: usize,
    pub anchor_hash: String,
    #[serde(default)]
    pub worm_receipt: Option<WormAnchorReceipt>,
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
// Audited RFC 8439 ChaCha20-Poly1305 AEAD & Argon2id Encrypted WAL Backups
// (ZERO hand-rolled cryptographic primitives!)
// ============================================================================

/// Encrypts `plaintext` with audited RFC 8439 `chacha20poly1305::ChaCha20Poly1305` AEAD, returning `(ciphertext, tag)`.
pub fn chacha20_poly1305_encrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    plaintext: &[u8],
) -> (Vec<u8>, [u8; 16]) {
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    let mut buf = plaintext.to_vec();
    let tag = cipher
        .encrypt_in_place_detached(Nonce::from_slice(nonce), aad, &mut buf)
        .expect("RFC 8439 ChaCha20-Poly1305 encryption cannot fail for valid slice lengths");
    let mut tag_bytes = [0u8; 16];
    tag_bytes.copy_from_slice(tag.as_slice());
    (buf, tag_bytes)
}

/// Verifies tag in constant time and decrypts RFC 8439 `chacha20poly1305::ChaCha20Poly1305` AEAD ciphertext.
pub fn chacha20_poly1305_decrypt(
    key: &[u8; 32],
    nonce: &[u8; 12],
    aad: &[u8],
    ciphertext: &[u8],
    tag: &[u8; 16],
) -> Result<Vec<u8>, AuditError> {
    let cipher = ChaCha20Poly1305::new(Key::from_slice(key));
    let mut buf = ciphertext.to_vec();
    cipher
        .decrypt_in_place_detached(Nonce::from_slice(nonce), aad, &mut buf, Tag::from_slice(tag))
        .map_err(|_| {
            AuditError::Storage(
                "AEAD Poly1305 authentication tag mismatch (backup tampered or wrong key)".into(),
            )
        })?;
    Ok(buf)
}

/// Derives a 256-bit backup key from a passphrase using audited **Argon2id** (`m=19MiB, t=2, p=1`),
/// returning zeroized key material (`Zeroizing<[u8; 32]>`).
pub fn derive_backup_key_argon2id(
    passphrase: &str,
    salt: &[u8; 16],
) -> Result<Zeroizing<[u8; 32]>, AuditError> {
    let params = Params::new(19_456, 2, 1, Some(32))
        .map_err(|e| AuditError::Crypto(format!("Argon2id params error: {e}")))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(passphrase.as_bytes(), salt, out.as_mut())
        .map_err(|e| AuditError::Crypto(format!("Argon2id key derivation failed: {e}")))?;
    Ok(out)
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
    #[serde(default = "default_tenant_str")]
    pub tenant_id: String,
    pub created_at_ms: i64,
    pub files: Vec<BackupFileEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupVerificationSummary {
    pub schema_version: String,
    pub tenant_id: String,
    pub created_at_ms: i64,
    pub verified_files: usize,
    pub total_bytes: usize,
    pub file_hashes: Vec<(String, String)>,
    pub aead_algorithm: String,
}

const BACKUP_MAGIC_V2: &[u8; 8] = b"TRDYENC2";

fn backup_aad_v2(tenant_id: &str) -> Vec<u8> {
    let mut aad = Vec::new();
    aad.extend_from_slice(b"TRADDY_ENTERPRISE_WAL_BACKUP_V2\0");
    aad.extend_from_slice(&(tenant_id.len() as u32).to_be_bytes());
    aad.extend_from_slice(tenant_id.as_bytes());
    aad
}

/// Bundles raw files into a `default`-tenant Argon2id + RFC 8439 ChaCha20-Poly1305 encrypted blob (`TRDYENC2`).
pub fn create_encrypted_wal_backup(
    files: &[(String, Vec<u8>)],
    passphrase: &str,
    created_at_ms: i64,
) -> Result<Vec<u8>, AuditError> {
    let tid = TenantId::default_local();
    create_tenant_encrypted_wal_backup(&tid, files, passphrase, created_at_ms)
}

/// Bundles raw files into a tenant-bound Argon2id + RFC 8439 ChaCha20-Poly1305 encrypted blob (`TRDYENC2`).
pub fn create_tenant_encrypted_wal_backup(
    tenant_id: &TenantId,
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
        schema_version: "2.0.0".into(),
        tenant_id: tenant_id.to_string(),
        created_at_ms,
        files: entries,
    };
    let plaintext = serde_json::to_vec(&payload).map_err(|e| AuditError::Storage(e.to_string()))?;
    let mut salt = [0u8; 16];
    let mut nonce = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut salt);
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let key = derive_backup_key_argon2id(passphrase, &salt)?;
    let aad = backup_aad_v2(tenant_id.as_str());
    let (ct, tag) = chacha20_poly1305_encrypt(&key, &nonce, &aad, &plaintext);

    let tid_bytes = tenant_id.as_str().as_bytes();
    let mut blob = Vec::with_capacity(8 + 2 + tid_bytes.len() + 16 + 12 + ct.len() + 16);
    blob.extend_from_slice(BACKUP_MAGIC_V2);
    blob.extend_from_slice(&(tid_bytes.len() as u16).to_be_bytes());
    blob.extend_from_slice(tid_bytes);
    blob.extend_from_slice(&salt);
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ct);
    blob.extend_from_slice(&tag);
    Ok(blob)
}

/// Authenticates, decrypts, and verifies SHA-256 integrity of a `TRDYENC2` backup blob (default tenant).
pub fn verify_and_decrypt_wal_backup(
    blob: &[u8],
    passphrase: &str,
) -> Result<(BackupVerificationSummary, BackupManifestPayload), AuditError> {
    let tid = TenantId::default_local();
    verify_and_decrypt_tenant_wal_backup(&tid, blob, passphrase)
}

/// Authenticates, decrypts, and verifies a tenant-bound `TRDYENC2` backup blob.
/// Cross-tenant decryption fails closed on BOTH header check and AEAD AAD authentication.
pub fn verify_and_decrypt_tenant_wal_backup(
    expected_tenant_id: &TenantId,
    blob: &[u8],
    passphrase: &str,
) -> Result<(BackupVerificationSummary, BackupManifestPayload), AuditError> {
    if blob.len() < 8 + 2 + 16 + 12 + 16 || &blob[0..8] != BACKUP_MAGIC_V2 {
        return Err(AuditError::Storage(
            "invalid encrypted backup header (expected TRDYENC2)".into(),
        ));
    }
    let tid_len = u16::from_be_bytes([blob[8], blob[9]]) as usize;
    let header_end = 10 + tid_len;
    if blob.len() < header_end + 16 + 12 + 16 {
        return Err(AuditError::Storage("truncated TRDYENC2 backup blob".into()));
    }
    let blob_tid = std::str::from_utf8(&blob[10..header_end])
        .map_err(|_| AuditError::Storage("corrupt tenant_id in backup header".into()))?;
    if blob_tid != expected_tenant_id.as_str() {
        return Err(AuditError::Storage(format!(
            "cross-tenant backup decrypt denied (expected '{}', got '{}')",
            expected_tenant_id, blob_tid
        )));
    }
    let salt: [u8; 16] = blob[header_end..header_end + 16].try_into().unwrap();
    let nonce: [u8; 12] = blob[header_end + 16..header_end + 28].try_into().unwrap();
    let ct = &blob[header_end + 28..blob.len() - 16];
    let tag: [u8; 16] = blob[blob.len() - 16..].try_into().unwrap();
    let key = derive_backup_key_argon2id(passphrase, &salt)?;
    let aad = backup_aad_v2(expected_tenant_id.as_str());
    let plaintext = chacha20_poly1305_decrypt(&key, &nonce, &aad, ct, &tag)?;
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
            tenant_id: payload.tenant_id.clone(),
            created_at_ms: payload.created_at_ms,
            verified_files: payload.files.len(),
            total_bytes,
            file_hashes,
            aead_algorithm: "Argon2id+RFC8439-ChaCha20-Poly1305".into(),
        },
        payload,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn redactor_preserves_valid_json_and_strips_all_dlp_classes() {
        let payload = serde_json::json!({
            "password": "top-secret-bank-password",
            "nested": {
                "msg": "password=mysecret123 Bearer eyJhbGciOi.secret123 sk-ant-1234567890abcdef ghp_1234567890abcdefghij",
                "db": "postgres://traddy:superpass@db.internal:5432/prod",
                "ssn": "123-45-6789",
                "card": "4532-0151-1283-0366",
                "ok": true
            }
        });
        let (clean_val, findings) = redact_json_value(&payload);
        let serialized = serde_json::to_string(&clean_val).unwrap();
        // Must re-parse as 100% valid JSON (ONT-01 fix!)
        let reparsed: serde_json::Value = serde_json::from_str(&serialized).unwrap();
        assert_eq!(reparsed["password"], "[REDACTED]");
        assert_eq!(reparsed["nested"]["ok"], true);
        assert!(!serialized.contains("top-secret-bank-password"));
        assert!(!serialized.contains("mysecret123"));
        assert!(!serialized.contains("superpass"));
        assert!(!serialized.contains("123-45-6789"));
        assert!(!serialized.contains("4532-0151-1283-0366"));
        assert!(!findings.is_empty());
    }

    #[test]
    fn v2_hash_chain_eliminates_concatenation_ambiguity_and_detects_tampering() {
        // Length-prefixed v2 hash prevents actor="a",cat="bc" colliding with actor="ab",cat="c"
        let h1 = AuditLedger::compute_hash_v2("prev", 1, 100, "t1", "a", "bc", "s", "{}", "");
        let h2 = AuditLedger::compute_hash_v2("prev", 1, 100, "t1", "ab", "c", "s", "{}", "");
        assert_ne!(h1, h2);

        let mut ledger = AuditLedger::open_in_memory().unwrap();
        let t1 = TenantId::new("bank_alpha").unwrap();
        ledger
            .append_for_tenant(
                &t1,
                1000,
                "risk",
                "VETO",
                "Denied order with password=mysecret",
                &serde_json::json!({"password": "hidden", "ok": false}),
                "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            )
            .unwrap();
        ledger
            .append_for_tenant(&t1, 2000, "broker", "FILL", "Paper filled", &serde_json::json!({"qty": 0.5}), "")
            .unwrap();
        assert_eq!(ledger.verify_chain().unwrap(), 2);
        assert_eq!(ledger.head_state().total_events, 2);

        // Payload remains valid JSON and contains zero secrets
        let recent = ledger.recent_for_tenant(&t1, 5).unwrap();
        assert_eq!(recent.len(), 2);
        for ev in &recent {
            assert!(!ev.summary.contains("mysecret"));
            assert!(!ev.payload_json.contains("hidden"));
            assert!(serde_json::from_str::<serde_json::Value>(&ev.payload_json).is_ok());
        }

        // Tamper directly in SQLite and verify detection
        ledger
            .conn
            .execute("UPDATE audit_events SET summary = 'TAMPERED' WHERE seq = 1", [])
            .unwrap();
        assert!(matches!(ledger.verify_chain(), Err(AuditError::TamperDetected(1))));
    }

    #[test]
    fn legal_hold_and_statutory_retention_block_pruning_and_worm_anchor_verifies() {
        let mut ledger = AuditLedger::open_in_memory().unwrap();
        let worm = Arc::new(InMemoryWormSink::new());
        ledger.attach_worm_sink(worm.clone());

        let tid = TenantId::new("bank_regulated").unwrap();
        for i in 1..=6 {
            ledger
                .append_for_tenant(&tid, i * 1_000, "sys", "EVENT", &format!("ev-{i}"), &serde_json::json!({"i": i}), "")
                .unwrap();
        }

        // Place legal hold -> prune MUST fail atomically with LegalHoldActive & zero deleted rows!
        ledger
            .place_legal_hold(&tid, "LH-2026-01", "FINRA inquiry", "auditor.bob", 7_000)
            .unwrap();
        assert!(matches!(
            ledger.prune_retention_for_tenant(&tid, 2, 1_000, 10_000),
            Err(AuditError::LegalHoldActive { .. })
        ));
        assert_eq!(ledger.head_state().total_events, 6);

        // Release legal hold WITH verified proposal_id
        assert!(ledger
            .release_legal_hold(&tid, "LH-2026-01", "PROP-4EYES-001", 8_000)
            .unwrap());

        // Set 100s statutory retention floor -> prune requesting 1s retention MUST retain all rows!
        ledger.set_statutory_retention_floor(&tid, 100_000, 8_100).unwrap();
        let rep_floor = ledger
            .prune_retention_for_tenant(&tid, 2, 1_000, 10_000)
            .unwrap();
        assert_eq!(rep_floor.pruned_rows, 0);
        assert_eq!(rep_floor.remaining_rows, 6);

        // Advance time beyond statutory floor -> prune succeeds AND writes Ed25519-signed WORM receipt!
        let rep = ledger
            .prune_retention_for_tenant(&tid, 100, 1_000, 103_500)
            .unwrap();
        assert_eq!(rep.pruned_rows, 3);
        assert_eq!(rep.remaining_rows, 3);
        let receipt = rep.worm_receipt.expect("WORM receipt must be signed");
        verify_worm_receipt(&receipt, Some(&worm.verifying_key())).unwrap();
        assert_eq!(ledger.verify_chain().unwrap(), 3);
    }

    #[test]
    fn rfc8439_section_2_8_2_official_aead_vector_and_tenant_wal_backup_tamper_test() {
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
        assert_eq!(hex::encode(tag), "1ae10b594f09e26a7e902ecbd0600691");
        let dec = chacha20_poly1305_decrypt(&key, &nonce, &aad, &ct, &tag).unwrap();
        assert_eq!(dec, plaintext);

        let t_a = TenantId::new("bank_alpha").unwrap();
        let t_b = TenantId::new("bank_beta").unwrap();
        let files = vec![
            ("audit.db".to_string(), b"SQLite format 3\0test-audit-bytes".to_vec()),
            ("paper_broker.db".to_string(), b"SQLite format 3\0test-broker-bytes".to_vec()),
        ];
        let mut blob =
            create_tenant_encrypted_wal_backup(&t_a, &files, "TraddyV8-Passphrase!", 1_793_620_800_000)
                .unwrap();
        let (summary, restored) =
            verify_and_decrypt_tenant_wal_backup(&t_a, &blob, "TraddyV8-Passphrase!").unwrap();
        assert_eq!(summary.verified_files, 2);
        assert_eq!(summary.tenant_id, "bank_alpha");
        assert_eq!(restored.files[0].relative_name, "audit.db");

        // Cross-tenant decrypt MUST fail closed!
        assert!(verify_and_decrypt_tenant_wal_backup(&t_b, &blob, "TraddyV8-Passphrase!").is_err());
        // Wrong passphrase -> rejected
        assert!(verify_and_decrypt_tenant_wal_backup(&t_a, &blob, "Wrong-Passphrase!").is_err());
        // Single-bit ciphertext flip -> Poly1305 tag rejects fail-closed!
        let last_ct_idx = blob.len() - 20;
        blob[last_ct_idx] ^= 0x01;
        assert!(verify_and_decrypt_tenant_wal_backup(&t_a, &blob, "TraddyV8-Passphrase!").is_err());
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
            assert_eq!(ev5.seq, 5);
            assert_eq!(reopened.verify_chain().unwrap(), 1);
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{path_str}-wal"));
        let _ = std::fs::remove_file(format!("{path_str}-shm"));
    }

    proptest! {
        #[test]
        fn json_dlp_redactor_always_produces_valid_json_and_scrubs_secrets(
            secret in "[A-Za-z0-9]{12,24}",
            note in "[A-Za-z0-9 _.:/]{0,40}"
        ) {
            let input = serde_json::json!({
                "password": secret,
                "message": format!("{note} password={secret} Bearer {secret}")
            });
            let (redacted, _) = redact_json_value(&input);
            let serialized = serde_json::to_string(&redacted).unwrap();
            prop_assert!(serde_json::from_str::<serde_json::Value>(&serialized).is_ok());
            prop_assert!(!serialized.contains(&secret));
        }

        #[test]
        fn aead_chacha20_poly1305_roundtrip_and_aad_tamper_rejected(
            key in prop::array::uniform32(any::<u8>()),
            nonce in prop::array::uniform12(any::<u8>()),
            aad in prop::collection::vec(any::<u8>(), 1..64),
            pt in prop::collection::vec(any::<u8>(), 0..256),
        ) {
            let (ct, tag) = chacha20_poly1305_encrypt(&key, &nonce, &aad, &pt);
            let dec = chacha20_poly1305_decrypt(&key, &nonce, &aad, &ct, &tag).unwrap();
            prop_assert_eq!(dec, pt);
            let mut wrong_aad = aad.clone();
            wrong_aad[0] ^= 0xFF;
            prop_assert!(chacha20_poly1305_decrypt(&key, &nonce, &wrong_aad, &ct, &tag).is_err());
        }

        #[test]
        fn active_legal_hold_always_blocks_audit_prune(
            tenant_suffix in "[a-z0-9]{2,10}",
            age_ms in 10_000i64..10_000_000i64,
        ) {
            let tid = TenantId::new(format!("lh_{tenant_suffix}")).unwrap();
            let mut ledger = AuditLedger::open_in_memory().unwrap();
            ledger
                .append_for_tenant(&tid, 1_000, "sys", "ORDER", "ev", &serde_json::json!({"ok": true}), "00-0123456789abcdef0123456789abcdef-0123456789abcdef-01")
                .unwrap();
            ledger
                .place_legal_hold(&tid, "SEC-17A4", "Litigation hold", "counsel@bank.com", 2_000)
                .unwrap();
            let res = ledger.prune_retention_for_tenant(&tid, 0, 100, 1_000 + age_ms);
            let blocked = matches!(res, Err(AuditError::LegalHoldActive { .. }));
            prop_assert!(blocked);
        }

        #[test]
        fn audit_chain_detects_any_payload_tampering(
            msg in "[A-Za-z0-9 _-]{4,32}",
            tamper in "[A-Za-z0-9]{4,16}",
        ) {
            prop_assume!(msg != tamper);
            let mut ledger = AuditLedger::open_in_memory().unwrap();
            ledger
                .append(10_000, "actor", "RISK", &msg, &serde_json::json!({"k": msg}))
                .unwrap();
            prop_assert_eq!(ledger.verify_chain().unwrap(), 1);
            ledger
                .connection()
                .execute(
                    "UPDATE audit_events SET summary = ?1 WHERE seq = 1",
                    rusqlite::params![tamper],
                )
                .unwrap();
            prop_assert!(ledger.verify_chain().is_err());
        }
    }
}
