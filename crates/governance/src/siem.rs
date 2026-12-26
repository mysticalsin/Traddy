//! Transactional SIEM Outbox (CEF + ECS/JSONL + W3C `traceparent`) & Ed25519-Signed
//! Compliance Attestation Packs (SEC 17a-4 / MiFID II / SOC 2 / ISO 27001).

use crate::maker_checker::GovernanceProposal;
use crate::GovernanceError;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use traddy_audit::{redact_secrets, AuditChainHeadState, AuditEvent, LegalHoldRecord, WormAnchorReceipt};
use traddy_domain::TenantId;
use traddy_tenancy::configure_sqlite_connection;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SiemFormat {
    Cef,
    EcsJsonl,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SiemOutboxEntry {
    pub outbox_id: i64,
    pub tenant_id: String,
    pub category: String,
    pub actor: String,
    pub severity: u8,
    pub traceparent: String,
    pub cef_line: String,
    pub ecs_json: String,
    pub created_at_ms: i64,
    pub delivered: bool,
}

fn escape_cef(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace(['\n', '\r'], " ")
}

/// Formats an `AuditEvent` into ArcSight/Splunk Common Event Format (CEF) after DLP sanitization.
pub fn format_audit_event_cef(ev: &AuditEvent, severity: u8) -> String {
    let summary = escape_cef(&redact_secrets(&ev.summary));
    let actor = escape_cef(&ev.actor);
    let cat = escape_cef(&ev.category);
    let tid = escape_cef(&ev.tenant_id);
    let tp = escape_cef(&ev.traceparent);
    format!(
        "CEF:0|Traddy|TradingIntelligence|0.8.0|{cat}|{summary}|{sev}|tenantId={tid} suser={actor} externalId={seq} rt={ts} cs1Label=traceparent cs1={tp} cs2Label=entryHash cs2={hash}",
        sev = severity.min(10),
        seq = ev.seq,
        ts = ev.timestamp_ms,
        hash = ev.entry_hash
    )
}

/// Formats an `AuditEvent` into Elastic Common Schema (ECS) JSON after DLP sanitization.
pub fn format_audit_event_ecs(ev: &AuditEvent, severity: u8) -> String {
    serde_json::json!({
        "ecs": { "version": "8.11.0" },
        "@timestamp_ms": ev.timestamp_ms,
        "event": {
            "kind": "event",
            "category": ["trading", "compliance"],
            "action": ev.category,
            "severity": severity.min(10),
            "sequence": ev.seq,
            "hash": ev.entry_hash,
        },
        "organization": { "id": ev.tenant_id },
        "user": { "id": ev.actor },
        "trace": { "id": ev.traceparent },
        "message": redact_secrets(&ev.summary),
    })
    .to_string()
}

pub struct SiemOutbox {
    conn: Mutex<Connection>,
}

impl SiemOutbox {
    pub fn open_in_memory() -> Result<Self, GovernanceError> {
        let conn = Connection::open_in_memory()
            .map_err(|e| GovernanceError::Storage(e.to_string()))?;
        Self::init(conn)
    }

    pub fn open_sqlite_wal(path: &str) -> Result<Self, GovernanceError> {
        let conn = Connection::open(path).map_err(|e| GovernanceError::Storage(e.to_string()))?;
        Self::init(conn)
    }

    fn init(conn: Connection) -> Result<Self, GovernanceError> {
        configure_sqlite_connection(&conn)
            .map_err(|e| GovernanceError::Storage(e.to_string()))?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS siem_outbox (
                outbox_id INTEGER PRIMARY KEY AUTOINCREMENT,
                tenant_id TEXT NOT NULL,
                category TEXT NOT NULL,
                actor TEXT NOT NULL,
                severity INTEGER NOT NULL,
                traceparent TEXT NOT NULL,
                cef_line TEXT NOT NULL,
                ecs_json TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL,
                delivered INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_siem_outbox_tenant_delivered_ts
                ON siem_outbox(tenant_id, delivered, created_at_ms ASC);
            CREATE INDEX IF NOT EXISTS idx_siem_outbox_tenant_ts
                ON siem_outbox(tenant_id, created_at_ms DESC);",
        )
        .map_err(|e| GovernanceError::Storage(e.to_string()))?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn checkpoint_wal(&self) -> Result<(), GovernanceError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
            .map_err(|e| GovernanceError::Storage(e.to_string()))
    }

    pub fn with_connection<F, T>(&self, f: F) -> T
    where
        F: FnOnce(&Connection) -> T,
    {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        f(&guard)
    }

    pub fn enqueue(&self, ev: &AuditEvent, severity: u8) -> Result<i64, GovernanceError> {
        let cef = format_audit_event_cef(ev, severity);
        let ecs = format_audit_event_ecs(ev, severity);
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .execute(
                "INSERT INTO siem_outbox
                 (tenant_id, category, actor, severity, traceparent, cef_line, ecs_json, created_at_ms, delivered)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 0)",
                params![
                    ev.tenant_id,
                    ev.category,
                    ev.actor,
                    severity.min(10) as i64,
                    ev.traceparent,
                    cef,
                    ecs,
                    ev.timestamp_ms
                ],
            )
            .map_err(|e| GovernanceError::Storage(e.to_string()))?;
        Ok(guard.last_insert_rowid())
    }

    pub fn export_for_tenant(
        &self,
        tenant_id: &TenantId,
        format: SiemFormat,
        only_undelivered: bool,
        limit: usize,
    ) -> Result<Vec<String>, GovernanceError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let sql = if only_undelivered {
            "SELECT cef_line, ecs_json FROM siem_outbox
             WHERE tenant_id = ?1 AND delivered = 0
             ORDER BY created_at_ms ASC LIMIT ?2"
        } else {
            "SELECT cef_line, ecs_json FROM siem_outbox
             WHERE tenant_id = ?1
             ORDER BY created_at_ms DESC LIMIT ?2"
        };
        let mut stmt = guard
            .prepare_cached(sql)
            .map_err(|e| GovernanceError::Storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![tenant_id.as_str(), limit as i64], |r| {
                let cef: String = r.get(0)?;
                let ecs: String = r.get(1)?;
                Ok(match format {
                    SiemFormat::Cef => cef,
                    SiemFormat::EcsJsonl => ecs,
                })
            })
            .map_err(|e| GovernanceError::Storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| GovernanceError::Storage(e.to_string()))?);
        }
        Ok(out)
    }
}

/// Cryptographically signed Compliance Attestation Pack for regulator & Tier-1 bank audit export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComplianceAttestationPayload {
    pub schema_version: String,
    pub tenant_id: TenantId,
    pub generated_at_ms: i64,
    pub generated_by: String,
    pub deployment_mode: String,
    pub audit_head: AuditChainHeadState,
    pub verified_chain_count: usize,
    pub active_legal_holds: Vec<LegalHoldRecord>,
    pub recent_governance_proposals: Vec<GovernanceProposal>,
    pub worm_anchor_receipts: Vec<WormAnchorReceipt>,
    pub frameworks: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignedComplianceAttestationPack {
    pub payload: ComplianceAttestationPayload,
    pub payload_sha256: String,
    pub signer_public_key_b64: String,
    pub signature_b64: String,
}

pub fn sign_compliance_attestation_pack(
    payload: ComplianceAttestationPayload,
    signing_key: &SigningKey,
) -> Result<SignedComplianceAttestationPack, GovernanceError> {
    let serialized = serde_json::to_vec(&payload)
        .map_err(|e| GovernanceError::Storage(e.to_string()))?;
    let mut h = Sha256::new();
    h.update(b"TRADDY_COMPLIANCE_ATTESTATION_V2\0");
    h.update(&serialized);
    let digest = h.finalize();
    let payload_sha256 = hex::encode(digest);
    let sig = signing_key.sign(payload_sha256.as_bytes());
    Ok(SignedComplianceAttestationPack {
        payload,
        payload_sha256,
        signer_public_key_b64: STANDARD.encode(signing_key.verifying_key().to_bytes()),
        signature_b64: STANDARD.encode(sig.to_bytes()),
    })
}

pub fn verify_compliance_attestation_pack(
    pack: &SignedComplianceAttestationPack,
    expected_key: Option<&VerifyingKey>,
) -> Result<(), GovernanceError> {
    let serialized = serde_json::to_vec(&pack.payload)
        .map_err(|e| GovernanceError::Storage(e.to_string()))?;
    let mut h = Sha256::new();
    h.update(b"TRADDY_COMPLIANCE_ATTESTATION_V2\0");
    h.update(&serialized);
    let expected_sha = hex::encode(h.finalize());
    if !traddy_audit::constant_time_eq(expected_sha.as_bytes(), pack.payload_sha256.as_bytes()) {
        return Err(GovernanceError::AttestationInvalid(
            "attestation payload SHA-256 mismatch".into(),
        ));
    }

    let pk_bytes = STANDARD
        .decode(&pack.signer_public_key_b64)
        .map_err(|_| GovernanceError::AttestationInvalid("invalid public key base64".into()))?;
    let pk_arr: [u8; 32] = pk_bytes
        .try_into()
        .map_err(|_| GovernanceError::AttestationInvalid("invalid public key length".into()))?;
    let vk = VerifyingKey::from_bytes(&pk_arr)
        .map_err(|e| GovernanceError::AttestationInvalid(e.to_string()))?;

    if let Some(exp) = expected_key {
        if vk.to_bytes() != exp.to_bytes() {
            return Err(GovernanceError::AttestationInvalid(
                "signer public key does not match trusted compliance key".into(),
            ));
        }
    }

    let sig_bytes = STANDARD
        .decode(&pack.signature_b64)
        .map_err(|_| GovernanceError::AttestationInvalid("invalid signature base64".into()))?;
    let sig_arr: [u8; 64] = sig_bytes
        .try_into()
        .map_err(|_| GovernanceError::AttestationInvalid("invalid signature length".into()))?;
    let sig = Signature::from_bytes(&sig_arr);
    vk.verify(pack.payload_sha256.as_bytes(), &sig)
        .map_err(|_| GovernanceError::AttestationInvalid("Ed25519 signature verification failed".into()))
}
