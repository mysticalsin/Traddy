//! Cryptographic Four-Eyes (Maker-Checker) State Machine backed by SQLite WAL.
//!
//! Enforces:
//! - `checker_sub != maker_sub` derived strictly from verified `RequestContext.principal_id`
//! - Cross-tenant isolation (`proposal.tenant_id == ctx.tenant_id`)
//! - Immutable `payload_sha256` TOCTOU binding on approval AND execution
//! - Optimistic `resource_version` check on execution
//! - Atomic `BEGIN IMMEDIATE` single-use execution (`WHERE status = 'APPROVED'`)

use crate::rbac::{authorize, Permission};
use crate::GovernanceError;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Mutex;
use traddy_domain::TenantId;
use traddy_tenancy::{configure_sqlite_connection, RequestContext};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProposalActionKind {
    PolicyMutation,
    RuleCardPromotion,
    ChampionPromotion,
    KillSwitchDisengage,
    LegalHoldRelease,
    TenantKeyRotation,
    FeatureFlagMutation,
    SupervisedLiveProposal,
}

impl ProposalActionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PolicyMutation => "POLICY_MUTATION",
            Self::RuleCardPromotion => "RULE_CARD_PROMOTION",
            Self::ChampionPromotion => "CHAMPION_PROMOTION",
            Self::KillSwitchDisengage => "KILL_SWITCH_DISENGAGE",
            Self::LegalHoldRelease => "LEGAL_HOLD_RELEASE",
            Self::TenantKeyRotation => "TENANT_KEY_ROTATION",
            Self::FeatureFlagMutation => "FEATURE_FLAG_MUTATION",
            Self::SupervisedLiveProposal => "SUPERVISED_LIVE_PROPOSAL",
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s {
            "POLICY_MUTATION" => Some(Self::PolicyMutation),
            "RULE_CARD_PROMOTION" => Some(Self::RuleCardPromotion),
            "CHAMPION_PROMOTION" => Some(Self::ChampionPromotion),
            "KILL_SWITCH_DISENGAGE" => Some(Self::KillSwitchDisengage),
            "LEGAL_HOLD_RELEASE" => Some(Self::LegalHoldRelease),
            "TENANT_KEY_ROTATION" => Some(Self::TenantKeyRotation),
            "FEATURE_FLAG_MUTATION" => Some(Self::FeatureFlagMutation),
            "SUPERVISED_LIVE_PROPOSAL" => Some(Self::SupervisedLiveProposal),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProposalStatus {
    PendingApproval,
    Approved,
    Executed,
    Rejected,
    Expired,
}

impl ProposalStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::PendingApproval => "PENDING_APPROVAL",
            Self::Approved => "APPROVED",
            Self::Executed => "EXECUTED",
            Self::Rejected => "REJECTED",
            Self::Expired => "EXPIRED",
        }
    }

    pub fn parse_str(s: &str) -> Option<Self> {
        match s {
            "PENDING_APPROVAL" => Some(Self::PendingApproval),
            "APPROVED" => Some(Self::Approved),
            "EXECUTED" => Some(Self::Executed),
            "REJECTED" => Some(Self::Rejected),
            "EXPIRED" => Some(Self::Expired),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GovernanceProposal {
    pub proposal_id: String,
    pub tenant_id: TenantId,
    pub action_kind: ProposalActionKind,
    pub target_resource: String,
    pub resource_version: i64,
    pub payload_json: String,
    pub payload_sha256: String,
    pub maker_sub: String,
    pub checker_sub: Option<String>,
    pub executor_sub: Option<String>,
    pub status: ProposalStatus,
    pub rejection_reason: Option<String>,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    pub decided_at_ms: Option<i64>,
    pub executed_at_ms: Option<i64>,
}

pub fn compute_canonical_payload_sha256(payload: &serde_json::Value) -> String {
    let serialized = serde_json::to_string(payload).unwrap_or_else(|_| "{}".into());
    let mut h = Sha256::new();
    h.update(b"TRADDY_FOUR_EYES_PAYLOAD_V2\0");
    h.update(serialized.as_bytes());
    hex::encode(h.finalize())
}

pub struct MakerCheckerStore {
    conn: Mutex<Connection>,
}

impl MakerCheckerStore {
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
            "CREATE TABLE IF NOT EXISTS governance_proposals (
                proposal_id TEXT PRIMARY KEY,
                tenant_id TEXT NOT NULL,
                action_kind TEXT NOT NULL,
                target_resource TEXT NOT NULL,
                resource_version INTEGER NOT NULL,
                payload_json TEXT NOT NULL,
                payload_sha256 TEXT NOT NULL,
                maker_sub TEXT NOT NULL,
                checker_sub TEXT,
                executor_sub TEXT,
                status TEXT NOT NULL,
                rejection_reason TEXT,
                created_at_ms INTEGER NOT NULL,
                expires_at_ms INTEGER NOT NULL,
                decided_at_ms INTEGER,
                executed_at_ms INTEGER
            );
            CREATE INDEX IF NOT EXISTS idx_gov_proposals_tenant_status_created
                ON governance_proposals(tenant_id, status, created_at_ms DESC);
            CREATE INDEX IF NOT EXISTS idx_gov_proposals_tenant_created
                ON governance_proposals(tenant_id, created_at_ms DESC);",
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

    /// Maker creates a Four-Eyes governance proposal bound to canonical `payload_sha256` & `resource_version`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_proposal(
        &self,
        ctx: &RequestContext,
        action_kind: ProposalActionKind,
        target_resource: &str,
        resource_version: i64,
        payload: &serde_json::Value,
        ttl_ms: i64,
        now_ms: i64,
    ) -> Result<GovernanceProposal, GovernanceError> {
        if target_resource.trim().is_empty() {
            return Err(GovernanceError::InvalidProposal(
                "target_resource cannot be empty".into(),
            ));
        }
        let proposal_id = format!("prop_{}", Uuid::new_v4().simple());
        let (clean_payload, _) = traddy_audit::redact_json_value(payload);
        let payload_json = serde_json::to_string(&clean_payload)
            .map_err(|e| GovernanceError::Storage(e.to_string()))?;
        let payload_sha256 = compute_canonical_payload_sha256(&clean_payload);
        let expires_at_ms = now_ms.saturating_add(ttl_ms.clamp(5_000, 86_400_000));

        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .execute(
                "INSERT INTO governance_proposals
                 (proposal_id, tenant_id, action_kind, target_resource, resource_version, payload_json, payload_sha256, maker_sub, status, created_at_ms, expires_at_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'PENDING_APPROVAL', ?9, ?10)",
                params![
                    proposal_id,
                    ctx.tenant_id.as_str(),
                    action_kind.as_str(),
                    target_resource.trim(),
                    resource_version,
                    payload_json,
                    payload_sha256,
                    ctx.principal_id,
                    now_ms,
                    expires_at_ms
                ],
            )
            .map_err(|e| GovernanceError::Storage(e.to_string()))?;

        Ok(GovernanceProposal {
            proposal_id,
            tenant_id: ctx.tenant_id.clone(),
            action_kind,
            target_resource: target_resource.trim().to_string(),
            resource_version,
            payload_json,
            payload_sha256,
            maker_sub: ctx.principal_id.clone(),
            checker_sub: None,
            executor_sub: None,
            status: ProposalStatus::PendingApproval,
            rejection_reason: None,
            created_at_ms: now_ms,
            expires_at_ms,
            decided_at_ms: None,
            executed_at_ms: None,
        })
    }

    /// Independent Checker approves a proposal, cryptographically enforcing SoD (`checker_sub != maker_sub`),
    /// tenant boundary, RBAC, expiry, and immutable `payload_sha256` TOCTOU binding.
    pub fn approve_proposal(
        &self,
        ctx: &RequestContext,
        proposal_id: &str,
        expected_payload_sha256: &str,
        now_ms: i64,
    ) -> Result<GovernanceProposal, GovernanceError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| GovernanceError::Storage(e.to_string()))?;

        let tx_res = (|| -> Result<GovernanceProposal, GovernanceError> {
            let mut prop = Self::load_locked(&guard, proposal_id)?.ok_or_else(|| {
                GovernanceError::ProposalNotFound(proposal_id.to_string())
            })?;

            // 1. Strict same-tenant isolation (no cross-tenant Four-Eyes approval even for SuperAdmin) + RBAC check
            if prop.tenant_id != ctx.tenant_id {
                return Err(GovernanceError::CrossTenantForbidden {
                    actor_tenant: ctx.tenant_id.to_string(),
                    target_tenant: prop.tenant_id.to_string(),
                });
            }
            authorize(ctx, Permission::ApproveFourEyesProposal, &prop.tenant_id)?;

            // 2. Cryptographic Separation of Duties: Maker CANNOT approve their own proposal!
            if ctx.principal_id.trim().eq_ignore_ascii_case(prop.maker_sub.trim()) {
                return Err(GovernanceError::SelfApprovalForbidden {
                    principal: ctx.principal_id.clone(),
                    proposal_id: proposal_id.to_string(),
                });
            }

            // 3. State check
            if prop.status != ProposalStatus::PendingApproval {
                return Err(GovernanceError::InvalidStateTransition {
                    proposal_id: proposal_id.to_string(),
                    current: prop.status.as_str().to_string(),
                    attempted: "APPROVED".into(),
                });
            }

            // 4. Expiry check
            if now_ms > prop.expires_at_ms {
                guard
                    .execute(
                        "UPDATE governance_proposals SET status = 'EXPIRED', decided_at_ms = ?1
                         WHERE proposal_id = ?2 AND status = 'PENDING_APPROVAL'",
                        params![now_ms, proposal_id],
                    )
                    .map_err(|e| GovernanceError::Storage(e.to_string()))?;
                return Err(GovernanceError::ProposalExpired(proposal_id.to_string()));
            }

            // 5. TOCTOU payload_sha256 binding
            if !traddy_audit::constant_time_eq(
                prop.payload_sha256.as_bytes(),
                expected_payload_sha256.trim().as_bytes(),
            ) {
                return Err(GovernanceError::PayloadHashMismatch {
                    proposal_id: proposal_id.to_string(),
                });
            }

            let changed = guard
                .execute(
                    "UPDATE governance_proposals
                     SET status = 'APPROVED', checker_sub = ?1, decided_at_ms = ?2
                     WHERE proposal_id = ?3 AND tenant_id = ?4 AND status = 'PENDING_APPROVAL'",
                    params![ctx.principal_id, now_ms, proposal_id, prop.tenant_id.as_str()],
                )
                .map_err(|e| GovernanceError::Storage(e.to_string()))?;
            if changed != 1 {
                return Err(GovernanceError::InvalidStateTransition {
                    proposal_id: proposal_id.to_string(),
                    current: "CONCURRENT_MODIFICATION".into(),
                    attempted: "APPROVED".into(),
                });
            }

            prop.status = ProposalStatus::Approved;
            prop.checker_sub = Some(ctx.principal_id.clone());
            prop.decided_at_ms = Some(now_ms);
            Ok(prop)
        })();

        match tx_res {
            Ok(p) => {
                guard
                    .execute_batch("COMMIT;")
                    .map_err(|e| GovernanceError::Storage(e.to_string()))?;
                Ok(p)
            }
            Err(e) => {
                let _ = guard.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    pub fn reject_proposal(
        &self,
        ctx: &RequestContext,
        proposal_id: &str,
        reason: &str,
        now_ms: i64,
    ) -> Result<GovernanceProposal, GovernanceError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| GovernanceError::Storage(e.to_string()))?;

        let tx_res = (|| -> Result<GovernanceProposal, GovernanceError> {
            let mut prop = Self::load_locked(&guard, proposal_id)?.ok_or_else(|| {
                GovernanceError::ProposalNotFound(proposal_id.to_string())
            })?;
            if prop.tenant_id != ctx.tenant_id {
                return Err(GovernanceError::CrossTenantForbidden {
                    actor_tenant: ctx.tenant_id.to_string(),
                    target_tenant: prop.tenant_id.to_string(),
                });
            }
            authorize(ctx, Permission::ApproveFourEyesProposal, &prop.tenant_id)?;
            if prop.status != ProposalStatus::PendingApproval {
                return Err(GovernanceError::InvalidStateTransition {
                    proposal_id: proposal_id.to_string(),
                    current: prop.status.as_str().to_string(),
                    attempted: "REJECTED".into(),
                });
            }
            guard
                .execute(
                    "UPDATE governance_proposals
                     SET status = 'REJECTED', checker_sub = ?1, rejection_reason = ?2, decided_at_ms = ?3
                     WHERE proposal_id = ?4 AND status = 'PENDING_APPROVAL'",
                    params![ctx.principal_id, reason.trim(), now_ms, proposal_id],
                )
                .map_err(|e| GovernanceError::Storage(e.to_string()))?;
            prop.status = ProposalStatus::Rejected;
            prop.checker_sub = Some(ctx.principal_id.clone());
            prop.rejection_reason = Some(reason.trim().to_string());
            prop.decided_at_ms = Some(now_ms);
            Ok(prop)
        })();

        match tx_res {
            Ok(p) => {
                guard
                    .execute_batch("COMMIT;")
                    .map_err(|e| GovernanceError::Storage(e.to_string()))?;
                Ok(p)
            }
            Err(e) => {
                let _ = guard.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    /// Atomically consumes an `APPROVED` proposal exactly once, verifying `payload_sha256` & `resource_version`.
    pub fn execute_approved_proposal(
        &self,
        ctx: &RequestContext,
        proposal_id: &str,
        current_resource_version: i64,
        expected_payload_sha256: &str,
        now_ms: i64,
    ) -> Result<GovernanceProposal, GovernanceError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        guard
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| GovernanceError::Storage(e.to_string()))?;

        let tx_res = (|| -> Result<GovernanceProposal, GovernanceError> {
            let mut prop = Self::load_locked(&guard, proposal_id)?.ok_or_else(|| {
                GovernanceError::ProposalNotFound(proposal_id.to_string())
            })?;
            if prop.tenant_id != ctx.tenant_id {
                return Err(GovernanceError::CrossTenantForbidden {
                    actor_tenant: ctx.tenant_id.to_string(),
                    target_tenant: prop.tenant_id.to_string(),
                });
            }
            authorize(ctx, Permission::ApproveFourEyesProposal, &prop.tenant_id)?;
            if prop.status != ProposalStatus::Approved {
                return Err(GovernanceError::InvalidStateTransition {
                    proposal_id: proposal_id.to_string(),
                    current: prop.status.as_str().to_string(),
                    attempted: "EXECUTED".into(),
                });
            }
            if now_ms > prop.expires_at_ms {
                return Err(GovernanceError::ProposalExpired(proposal_id.to_string()));
            }
            if prop.checker_sub.as_deref().is_none()
                || prop
                    .checker_sub
                    .as_deref()
                    .unwrap_or("")
                    .eq_ignore_ascii_case(&prop.maker_sub)
            {
                return Err(GovernanceError::SelfApprovalForbidden {
                    principal: prop.maker_sub.clone(),
                    proposal_id: proposal_id.to_string(),
                });
            }
            if prop.resource_version != current_resource_version {
                return Err(GovernanceError::ResourceVersionConflict {
                    proposal_id: proposal_id.to_string(),
                    expected: prop.resource_version,
                    actual: current_resource_version,
                });
            }
            if !traddy_audit::constant_time_eq(
                prop.payload_sha256.as_bytes(),
                expected_payload_sha256.trim().as_bytes(),
            ) {
                return Err(GovernanceError::PayloadHashMismatch {
                    proposal_id: proposal_id.to_string(),
                });
            }

            let changed = guard
                .execute(
                    "UPDATE governance_proposals
                     SET status = 'EXECUTED', executor_sub = ?1, executed_at_ms = ?2
                     WHERE proposal_id = ?3 AND tenant_id = ?4 AND status = 'APPROVED'",
                    params![ctx.principal_id, now_ms, proposal_id, prop.tenant_id.as_str()],
                )
                .map_err(|e| GovernanceError::Storage(e.to_string()))?;
            if changed != 1 {
                return Err(GovernanceError::InvalidStateTransition {
                    proposal_id: proposal_id.to_string(),
                    current: "ALREADY_EXECUTED".into(),
                    attempted: "EXECUTED".into(),
                });
            }

            prop.status = ProposalStatus::Executed;
            prop.executor_sub = Some(ctx.principal_id.clone());
            prop.executed_at_ms = Some(now_ms);
            Ok(prop)
        })();

        match tx_res {
            Ok(p) => {
                guard
                    .execute_batch("COMMIT;")
                    .map_err(|e| GovernanceError::Storage(e.to_string()))?;
                Ok(p)
            }
            Err(e) => {
                let _ = guard.execute_batch("ROLLBACK;");
                Err(e)
            }
        }
    }

    /// Direct tenant-scoped lookup by `proposal_id` (enforces cross-tenant fail-closed isolation).
    pub fn get_proposal_for_tenant(
        &self,
        tenant_id: &TenantId,
        proposal_id: &str,
    ) -> Result<Option<GovernanceProposal>, GovernanceError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        match Self::load_locked(&guard, proposal_id)? {
            Some(prop) if prop.tenant_id == *tenant_id => Ok(Some(prop)),
            _ => Ok(None),
        }
    }

    pub fn list_for_tenant(
        &self,
        tenant_id: &TenantId,
        status_filter: Option<ProposalStatus>,
        limit: usize,
    ) -> Result<Vec<GovernanceProposal>, GovernanceError> {
        let guard = self.conn.lock().unwrap_or_else(|p| p.into_inner());
        let mut out = Vec::new();
        if let Some(st) = status_filter {
            let mut stmt = guard
                .prepare_cached(
                    "SELECT proposal_id, tenant_id, action_kind, target_resource, resource_version, payload_json, payload_sha256,
                            maker_sub, checker_sub, executor_sub, status, rejection_reason, created_at_ms, expires_at_ms, decided_at_ms, executed_at_ms
                     FROM governance_proposals
                     WHERE tenant_id = ?1 AND status = ?2
                     ORDER BY created_at_ms DESC LIMIT ?3",
                )
                .map_err(|e| GovernanceError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![tenant_id.as_str(), st.as_str(), limit as i64], Self::map_row)
                .map_err(|e| GovernanceError::Storage(e.to_string()))?;
            for r in rows {
                out.push(r.map_err(|e| GovernanceError::Storage(e.to_string()))?);
            }
        } else {
            let mut stmt = guard
                .prepare_cached(
                    "SELECT proposal_id, tenant_id, action_kind, target_resource, resource_version, payload_json, payload_sha256,
                            maker_sub, checker_sub, executor_sub, status, rejection_reason, created_at_ms, expires_at_ms, decided_at_ms, executed_at_ms
                     FROM governance_proposals
                     WHERE tenant_id = ?1
                     ORDER BY created_at_ms DESC LIMIT ?2",
                )
                .map_err(|e| GovernanceError::Storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![tenant_id.as_str(), limit as i64], Self::map_row)
                .map_err(|e| GovernanceError::Storage(e.to_string()))?;
            for r in rows {
                out.push(r.map_err(|e| GovernanceError::Storage(e.to_string()))?);
            }
        }
        Ok(out)
    }

    fn load_locked(
        conn: &Connection,
        proposal_id: &str,
    ) -> Result<Option<GovernanceProposal>, GovernanceError> {
        conn.query_row(
            "SELECT proposal_id, tenant_id, action_kind, target_resource, resource_version, payload_json, payload_sha256,
                    maker_sub, checker_sub, executor_sub, status, rejection_reason, created_at_ms, expires_at_ms, decided_at_ms, executed_at_ms
             FROM governance_proposals WHERE proposal_id = ?1",
            params![proposal_id],
            Self::map_row,
        )
        .optional()
        .map_err(|e| GovernanceError::Storage(e.to_string()))
    }

    fn map_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<GovernanceProposal> {
        let tid_raw: String = r.get(1)?;
        let kind_raw: String = r.get(2)?;
        let status_raw: String = r.get(10)?;
        Ok(GovernanceProposal {
            proposal_id: r.get(0)?,
            tenant_id: TenantId::new(&tid_raw).unwrap_or_else(|_| TenantId::default_local()),
            action_kind: ProposalActionKind::parse_str(&kind_raw)
                .unwrap_or(ProposalActionKind::PolicyMutation),
            target_resource: r.get(3)?,
            resource_version: r.get(4)?,
            payload_json: r.get(5)?,
            payload_sha256: r.get(6)?,
            maker_sub: r.get(7)?,
            checker_sub: r.get(8)?,
            executor_sub: r.get(9)?,
            status: ProposalStatus::parse_str(&status_raw)
                .unwrap_or(ProposalStatus::PendingApproval),
            rejection_reason: r.get(11)?,
            created_at_ms: r.get(12)?,
            expires_at_ms: r.get(13)?,
            decided_at_ms: r.get(14)?,
            executed_at_ms: r.get(15)?,
        })
    }
}
