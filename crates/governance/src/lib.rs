//! Enterprise Governance, RBAC/ABAC, Cryptographic Four-Eyes (Maker-Checker),
//! Transactional SIEM Outbox, Signed Compliance Attestation Packs, and Canary Feature Flags.

pub mod flags;
pub mod maker_checker;
pub mod rbac;
pub mod siem;

pub use flags::{FeatureFlagEvaluation, FeatureFlagRule, FeatureFlagStore};
pub use maker_checker::{
    compute_canonical_payload_sha256, GovernanceProposal, MakerCheckerStore, ProposalActionKind,
    ProposalStatus,
};
pub use rbac::{authorize, Permission};
pub use siem::{
    format_audit_event_cef, format_audit_event_ecs, sign_compliance_attestation_pack,
    verify_compliance_attestation_pack, ComplianceAttestationPayload, SiemFormat, SiemOutbox,
    SiemOutboxEntry, SignedComplianceAttestationPack,
};

use thiserror::Error;

#[derive(Debug, Error)]
pub enum GovernanceError {
    #[error("permission denied: principal '{principal}' lacks {permission}")]
    PermissionDenied {
        principal: String,
        permission: String,
    },
    #[error("cross-tenant governance operation denied (actor '{actor_tenant}', target '{target_tenant}')")]
    CrossTenantForbidden {
        actor_tenant: String,
        target_tenant: String,
    },
    #[error("four-eyes separation of duties violated: principal '{principal}' cannot self-approve proposal '{proposal_id}'")]
    SelfApprovalForbidden {
        principal: String,
        proposal_id: String,
    },
    #[error("proposal '{0}' not found")]
    ProposalNotFound(String),
    #[error("proposal '{0}' expired before completion")]
    ProposalExpired(String),
    #[error("TOCTOU payload hash mismatch for proposal '{proposal_id}'")]
    PayloadHashMismatch { proposal_id: String },
    #[error("optimistic resource version conflict on proposal '{proposal_id}': expected {expected}, actual {actual}")]
    ResourceVersionConflict {
        proposal_id: String,
        expected: i64,
        actual: i64,
    },
    #[error("invalid proposal transition on '{proposal_id}': {current} -> {attempted}")]
    InvalidStateTransition {
        proposal_id: String,
        current: String,
        attempted: String,
    },
    #[error("invalid proposal: {0}")]
    InvalidProposal(String),
    #[error("safety-critical invariant '{0}' cannot be toggled via feature flags")]
    ForbiddenSafetyFlag(String),
    #[error("attestation verification failed: {0}")]
    AttestationInvalid(String),
    #[error("storage error: {0}")]
    Storage(String),
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::SigningKey;
    use proptest::prelude::*;
    use rand::rngs::OsRng;
    use traddy_audit::AuditLedger;
    use traddy_domain::TenantId;
    use traddy_tenancy::{AuthMethod, RequestContext, Role};

    fn ctx(tid: &str, principal: &str, roles: Vec<Role>) -> RequestContext {
        RequestContext::verified(
            TenantId::new(tid).unwrap(),
            principal,
            roles,
            AuthMethod::TenantJwtEd25519,
            None,
            1_000,
            Some("jti-1".into()),
        )
    }

    #[test]
    fn four_eyes_maker_checker_blocks_self_approval_toctou_cross_tenant_and_double_exec() {
        let store = MakerCheckerStore::open_in_memory().unwrap();
        let maker = ctx("bank_alpha", "risk.alice", vec![Role::RiskOfficer]);
        let checker = ctx("bank_alpha", "risk.bob", vec![Role::RiskOfficer]);
        let outsider = ctx("bank_beta", "risk.eve", vec![Role::RiskOfficer]);
        let viewer = ctx("bank_alpha", "viewer.carl", vec![Role::Viewer]);

        let payload = serde_json::json!({"max_daily_loss_pct": "2.5", "reason": "Desk limit"});
        let prop = store
            .create_proposal(
                &maker,
                ProposalActionKind::PolicyMutation,
                "risk_limits",
                3,
                &payload,
                60_000,
                10_000,
            )
            .unwrap();

        // 1. Self-approval MUST fail closed!
        assert!(matches!(
            store.approve_proposal(&maker, &prop.proposal_id, &prop.payload_sha256, 11_000),
            Err(GovernanceError::SelfApprovalForbidden { .. })
        ));

        // 2. Cross-tenant checker MUST fail closed!
        assert!(matches!(
            store.approve_proposal(&outsider, &prop.proposal_id, &prop.payload_sha256, 11_000),
            Err(GovernanceError::CrossTenantForbidden { .. })
        ));

        // 3. Viewer lacks approval permission!
        assert!(matches!(
            store.approve_proposal(&viewer, &prop.proposal_id, &prop.payload_sha256, 11_000),
            Err(GovernanceError::PermissionDenied { .. })
        ));

        // 4. TOCTOU wrong payload_sha256 MUST fail closed!
        assert!(matches!(
            store.approve_proposal(&checker, &prop.proposal_id, "0000tamperedhash", 11_000),
            Err(GovernanceError::PayloadHashMismatch { .. })
        ));

        // 5. Legitimate independent checker approves
        let approved = store
            .approve_proposal(&checker, &prop.proposal_id, &prop.payload_sha256, 12_000)
            .unwrap();
        assert_eq!(approved.status, ProposalStatus::Approved);

        // 6. Resource version drift fails closed on execution
        assert!(matches!(
            store.execute_approved_proposal(&checker, &prop.proposal_id, 4, &prop.payload_sha256, 13_000),
            Err(GovernanceError::ResourceVersionConflict { .. })
        ));

        // 7. Single-use atomic execution succeeds once, then rejects replay!
        let executed = store
            .execute_approved_proposal(&checker, &prop.proposal_id, 3, &prop.payload_sha256, 13_000)
            .unwrap();
        assert_eq!(executed.status, ProposalStatus::Executed);
        let replay = store.execute_approved_proposal(&checker, &prop.proposal_id, 3, &prop.payload_sha256, 14_000);
        assert!(matches!(
            replay,
            Err(GovernanceError::InvalidStateTransition { ref current, .. }) if current == "EXECUTED"
        ));
    }

    #[test]
    fn siem_outbox_signed_attestation_pack_and_safety_flags() {
        let mut ledger = AuditLedger::open_in_memory().unwrap();
        let tid = TenantId::new("bank_alpha").unwrap();
        let ev = ledger
            .append_for_tenant(
                &tid,
                50_000,
                "risk.bob",
                "FOUR_EYES_APPROVED",
                "Approved risk update",
                &serde_json::json!({"ok": true}),
                "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01",
            )
            .unwrap();

        let outbox = SiemOutbox::open_in_memory().unwrap();
        outbox.enqueue(&ev, 7).unwrap();
        let cef = outbox.export_for_tenant(&tid, SiemFormat::Cef, true, 10).unwrap();
        assert_eq!(cef.len(), 1);
        assert!(cef[0].starts_with("CEF:0|Traddy|TradingIntelligence|0.8.0|FOUR_EYES_APPROVED|"));
        assert!(cef[0].contains("tenantId=bank_alpha"));
        let ecs = outbox.export_for_tenant(&tid, SiemFormat::EcsJsonl, true, 10).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&ecs[0]).unwrap();
        assert_eq!(parsed["organization"]["id"], "bank_alpha");

        // Signed Compliance Attestation Pack
        let mut rng = OsRng;
        let sk = SigningKey::generate(&mut rng);
        let mut pack = sign_compliance_attestation_pack(
            ComplianceAttestationPayload {
                schema_version: "2.0.0".into(),
                tenant_id: tid.clone(),
                generated_at_ms: 51_000,
                generated_by: "auditor.jane".into(),
                deployment_mode: "saas_silo".into(),
                audit_head: ledger.head_state(),
                verified_chain_count: ledger.verify_chain().unwrap(),
                active_legal_holds: vec![],
                recent_governance_proposals: vec![],
                worm_anchor_receipts: vec![],
                frameworks: vec!["SEC-17a-4".into(), "MiFID-II".into(), "SOC2-TypeII".into()],
            },
            &sk,
        )
        .unwrap();
        verify_compliance_attestation_pack(&pack, Some(&sk.verifying_key())).unwrap();
        // Tamper pack -> signature rejects!
        pack.payload.verified_chain_count = 999;
        assert!(verify_compliance_attestation_pack(&pack, Some(&sk.verifying_key())).is_err());

        // Safety-critical feature flags are hard-forbidden
        let mut flags = FeatureFlagStore::with_enterprise_defaults();
        assert!(flags
            .upsert_rule(FeatureFlagRule {
                key: "automated_live_submission".into(),
                description: "attempt".into(),
                global_enabled: true,
                canary_percent: 100,
                tenant_overrides: Default::default(),
            })
            .is_err());
        assert!(!flags.evaluate("automated_live_submission", &tid).enabled);
    }

    proptest! {
        #[test]
        fn maker_can_never_self_approve_any_principal_or_tenant(
            tenant in "[a-z][a-z0-9_]{2,12}",
            principal in "[a-z][a-z0-9._-]{2,20}",
        ) {
            let store = MakerCheckerStore::open_in_memory().unwrap();
            let maker_ctx = ctx(&tenant, &principal, vec![Role::SuperAdmin, Role::TenantAdmin, Role::RiskOfficer]);
            let prop = store
                .create_proposal(
                    &maker_ctx,
                    ProposalActionKind::KillSwitchDisengage,
                    "kill_switch",
                    1,
                    &serde_json::json!({"engage": false}),
                    60_000,
                    1000,
                )
                .unwrap();
            let res = store.approve_proposal(&maker_ctx, &prop.proposal_id, &prop.payload_sha256, 1500);
            let is_self_denied = matches!(res, Err(GovernanceError::SelfApprovalForbidden { .. }));
            prop_assert!(is_self_denied);
        }

        #[test]
        fn cross_tenant_checker_can_never_approve_proposal(
            t1 in "[a-z][a-z0-9]{2,10}",
            t2 in "[a-z][a-z0-9]{2,10}",
        ) {
            prop_assume!(t1 != t2);
            let store = MakerCheckerStore::open_in_memory().unwrap();
            let maker = ctx(&t1, "maker@t1", vec![Role::TenantAdmin]);
            let attacker = ctx(&t2, "checker@t2", vec![Role::SuperAdmin, Role::RiskOfficer]);
            let prop = store
                .create_proposal(
                    &maker,
                    ProposalActionKind::PolicyMutation,
                    "policy",
                    1,
                    &serde_json::json!({"max_risk": 0.5}),
                    60_000,
                    1000,
                )
                .unwrap();
            let res = store.approve_proposal(&attacker, &prop.proposal_id, &prop.payload_sha256, 1500);
            let is_cross = matches!(res, Err(GovernanceError::CrossTenantForbidden { .. }));
            prop_assert!(is_cross);
        }

        #[test]
        fn toctou_payload_hash_mismatch_always_rejected(
            wrong_hash in "[0-9a-f]{64}",
        ) {
            let store = MakerCheckerStore::open_in_memory().unwrap();
            let maker = ctx("alpha_bank", "alice@alpha", vec![Role::TenantAdmin]);
            let checker = ctx("alpha_bank", "bob@alpha", vec![Role::RiskOfficer]);
            let prop = store
                .create_proposal(
                    &maker,
                    ProposalActionKind::FeatureFlagMutation,
                    "flags",
                    1,
                    &serde_json::json!({"flag": "ui_dark"}),
                    60_000,
                    1000,
                )
                .unwrap();
            prop_assume!(wrong_hash != prop.payload_sha256);
            let res = store.approve_proposal(&checker, &prop.proposal_id, &wrong_hash, 1500);
            let is_hash_err = matches!(res, Err(GovernanceError::PayloadHashMismatch { .. }));
            prop_assert!(is_hash_err);
        }

        #[test]
        fn rbac_non_superadmin_never_crosses_tenant_boundary(
            t1 in "[a-z][a-z0-9]{2,10}",
            t2 in "[a-z][a-z0-9]{2,10}",
        ) {
            prop_assume!(t1 != t2);
            let actor = ctx(&t1, "admin@t1", vec![Role::TenantAdmin, Role::RiskOfficer, Role::ComplianceAuditor]);
            let target = TenantId::new(&t2).unwrap();
            prop_assert!(authorize(&actor, Permission::ReadTelemetry, &target).is_err());
            prop_assert!(authorize(&actor, Permission::ApproveFourEyesProposal, &target).is_err());
        }
    }
}
