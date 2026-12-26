//! RBAC + ABAC Authorization Policy Engine (Server-Derived Principal & Tenant Enforcement).

use crate::GovernanceError;
use serde::{Deserialize, Serialize};
use traddy_domain::TenantId;
use traddy_tenancy::{RequestContext, Role};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    ReadTelemetry,
    ReadComplianceAudit,
    SubmitPaperOrder,
    MutateRiskOrPolicy,
    DisengageKillSwitch,
    ApproveRuleOrChampion,
    ApproveFourEyesProposal,
    ManageLegalHold,
    ManageTenantKeys,
    ManageApiKeys,
    ManageFeatureFlags,
    ExportCompliancePack,
    ManageTenants,
}

impl Permission {
    pub fn allowed_roles(self) -> &'static [Role] {
        match self {
            Permission::ReadTelemetry => &[
                Role::Viewer,
                Role::Trader,
                Role::RiskOfficer,
                Role::ComplianceAuditor,
                Role::TenantAdmin,
                Role::SuperAdmin,
            ],
            Permission::ReadComplianceAudit | Permission::ExportCompliancePack => &[
                Role::ComplianceAuditor,
                Role::RiskOfficer,
                Role::TenantAdmin,
                Role::SuperAdmin,
            ],
            Permission::SubmitPaperOrder => &[Role::Trader, Role::TenantAdmin, Role::SuperAdmin],
            Permission::MutateRiskOrPolicy | Permission::DisengageKillSwitch => {
                &[Role::RiskOfficer, Role::TenantAdmin, Role::SuperAdmin]
            }
            Permission::ApproveRuleOrChampion | Permission::ApproveFourEyesProposal => &[
                Role::RiskOfficer,
                Role::ComplianceAuditor,
                Role::TenantAdmin,
                Role::SuperAdmin,
            ],
            Permission::ManageLegalHold => {
                &[Role::ComplianceAuditor, Role::TenantAdmin, Role::SuperAdmin]
            }
            Permission::ManageTenantKeys
            | Permission::ManageApiKeys
            | Permission::ManageFeatureFlags => &[Role::TenantAdmin, Role::SuperAdmin],
            Permission::ManageTenants => &[Role::SuperAdmin],
        }
    }
}

/// Evaluates RBAC role membership AND ABAC tenant isolation strictly from server-derived `RequestContext`.
pub fn authorize(
    ctx: &RequestContext,
    permission: Permission,
    target_tenant_id: &TenantId,
) -> Result<(), GovernanceError> {
    // 1. ABAC Tenant Isolation: only SuperAdmin may cross tenant boundaries (and only with explicit audit).
    if ctx.tenant_id != *target_tenant_id && !ctx.has_role(Role::SuperAdmin) {
        return Err(GovernanceError::CrossTenantForbidden {
            actor_tenant: ctx.tenant_id.to_string(),
            target_tenant: target_tenant_id.to_string(),
        });
    }

    // 2. RBAC Role check
    if !ctx.has_any_role(permission.allowed_roles()) {
        return Err(GovernanceError::PermissionDenied {
            principal: ctx.principal_id.clone(),
            permission: format!("{permission:?}"),
        });
    }

    Ok(())
}
