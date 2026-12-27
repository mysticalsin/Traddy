import React, { useCallback, useEffect, useState } from "react";
import { api } from "../api";
import { WorkspaceStatusState } from "../components/WorkspaceStatusState";
import { ToggleSwitch } from "../components/AgentlyPrimitives";
import { IdentityOpsPanels } from "../components/IdentityOpsPanels";

interface EnterpriseGovernanceWorkspaceProps {
  onToast?: (msg: string, tone?: "ok" | "warn" | "danger") => void;
  onTenantInfoLoaded?: (info: { tenant_id: string; deployment_mode: string; principal_id: string }) => void;
}

const PROPOSAL_KINDS = [
  { value: "POLICY_MUTATION", label: "Policy Mutation" },
  { value: "RULE_CARD_PROMOTION", label: "Rule Card Promotion" },
  { value: "CHAMPION_PROMOTION", label: "Champion Promotion" },
  { value: "KILL_SWITCH_DISENGAGE", label: "Kill-Switch Disengage" },
  { value: "LEGAL_HOLD_RELEASE", label: "Legal Hold Release" },
  { value: "TENANT_KEY_ROTATION", label: "Tenant Key Rotation" },
  { value: "FEATURE_FLAG_MUTATION", label: "Feature Flag Mutation" },
  { value: "SUPERVISED_LIVE_PROPOSAL", label: "Supervised Live Proposal" },
];

export const EnterpriseGovernanceWorkspace: React.FC<EnterpriseGovernanceWorkspaceProps> = ({
  onToast,
  onTenantInfoLoaded,
}) => {
  const [loading, setLoading] = useState(() => !api.peek("/api/v1/tenants/me") || !api.peek("/api/v1/flags"));
  const [loadError, setLoadError] = useState("");
  const [tenantMe, setTenantMe] = useState<any>(() => api.peek("/api/v1/tenants/me") ?? null);
  const [livez, setLivez] = useState<any>(() => api.peek("/api/livez") ?? null);
  const [readyz, setReadyz] = useState<any>(() => api.peek("/api/readyz") ?? null);
  const [metricsRaw, setMetricsRaw] = useState<string>("");
  const [proposals, setProposals] = useState<any[]>(() => api.peek("/api/v1/governance/proposals")?.proposals || []);
  const [legalHolds, setLegalHolds] = useState<any[]>(() => api.peek("/api/v1/governance/legal-holds")?.active_holds || []);
  const [apiKeys, setApiKeys] = useState<any[]>(() => api.peek("/api/v1/auth/api-keys")?.api_keys || []);
  const [flags, setFlags] = useState<any[]>(() => api.peek("/api/v1/flags")?.flags || []);
  const [auditVerifyResult, setAuditVerifyResult] = useState<any>(null);
  const [attestationPack, setAttestationPack] = useState<any>(null);
  const [siemPreview, setSiemPreview] = useState<any>(null);
  const [siemFormat, setSiemFormat] = useState<"ecs_jsonl" | "cef">("ecs_jsonl");
  const [showMetrics, setShowMetrics] = useState(false);

  // Forms
  const [propKind, setPropKind] = useState("POLICY_MUTATION");
  const [propTarget, setPropTarget] = useState("risk_limits");
  const [propNote, setPropNote] = useState("Tighten max_risk_pct to 0.75%");
  const [holdReason, setHoldReason] = useState("SEC 17a-4 Regulatory Preservation Hold");
  const [holdDays, setHoldDays] = useState("2555");
  const [keyLabel, setKeyLabel] = useState("Institutional Risk Desk Key");
  const [keyRole, setKeyRole] = useState("risk_officer");
  const [mintedSecret, setMintedSecret] = useState<string>("");
  const [actionNotice, setActionNotice] = useState<string>("");

  const notify = (msg: string, tone: "ok" | "warn" | "danger" = "ok") => {
    setActionNotice(msg);
    onToast?.(msg, tone);
  };

  const refreshAll = useCallback(async () => {
    setLoadError("");
    try {
      const [me, lv, rz, propsRes, holdsRes, keysRes, flagsRes] = await Promise.all([
        api.tenantMe(),
        api.livez(),
        api.readyz(),
        api.listGovernanceProposals(),
        api.listLegalHolds(),
        api.listApiKeys(),
        api.listFeatureFlags(),
      ]);
      setTenantMe(me);
      setLivez(lv);
      setReadyz(rz);
      setProposals(propsRes?.proposals || []);
      setLegalHolds(holdsRes?.active_holds || []);
      setApiKeys(keysRes?.api_keys || []);
      setFlags(flagsRes?.flags || []);
      onTenantInfoLoaded?.({
        tenant_id: me?.tenant_id || "default",
        deployment_mode: lv?.deployment_mode || me?.deployment_mode || "desktop_local",
        principal_id: me?.principal_id || "local-desktop-operator",
      });
      api.metricsText().then(setMetricsRaw).catch(() => {});
    } catch (e: any) {
      setLoadError(e?.message || "Failed to load Enterprise Governance console");
    } finally {
      setLoading(false);
    }
  }, [onTenantInfoLoaded]);

  useEffect(() => {
    refreshAll();
  }, [refreshAll]);

  const submitProposal = async () => {
    try {
      const res = await api.createGovernanceProposal({
        action_kind: propKind,
        target_resource: propTarget.trim() || "risk_limits",
        resource_version: 1,
        payload: { note: propNote.trim() || "Governance change request" },
        ttl_seconds: 3600,
      });
      notify(`Submitted proposal ${res?.proposal?.proposal_id} (awaiting independent Checker)`);
      refreshAll();
    } catch (e: any) {
      notify(`Proposal rejected: ${e.message}`, "danger");
    }
  };

  const approveProposal = async (p: any) => {
    try {
      await api.approveGovernanceProposal(p.proposal_id, p.payload_sha256);
      notify(`Approved proposal ${p.proposal_id}`);
      refreshAll();
    } catch (e: any) {
      notify(`Approval blocked: ${e.message}`, "danger");
    }
  };

  const rejectProposal = async (p: any) => {
    try {
      await api.rejectGovernanceProposal(p.proposal_id, "Rejected via Enterprise Governance Console");
      notify(`Rejected proposal ${p.proposal_id}`, "warn");
      refreshAll();
    } catch (e: any) {
      notify(`Rejection failed: ${e.message}`, "danger");
    }
  };

  const executeProposal = async (p: any) => {
    try {
      await api.executeGovernanceProposal(p.proposal_id, p.payload_sha256, p.resource_version);
      notify(`Executed proposal ${p.proposal_id} atomically`);
      refreshAll();
    } catch (e: any) {
      notify(`Execution blocked: ${e.message}`, "danger");
    }
  };

  const handlePlaceHold = async () => {
    try {
      const days = Math.max(1, parseInt(holdDays, 10) || 2555);
      const res = await api.placeLegalHold(holdReason.trim() || "Regulatory Hold", days);
      const holdId = res?.legal_hold?.hold_id ?? res?.hold?.hold_id ?? "created";
      notify(`Placed SEC 17a-4 Legal Hold ${holdId} (${days}d floor)`);
      refreshAll();
    } catch (e: any) {
      notify(`Legal Hold failed: ${e.message}`, "danger");
    }
  };

  const handleVerifyAudit = async () => {
    try {
      const res = await api.verifyComplianceAudit();
      setAuditVerifyResult(res);
      const count = res?.verified_entries ?? res?.verified_events ?? 0;
      notify(`Verified ${count} immutable audit events (chain intact)`);
    } catch (e: any) {
      notify(`Audit verification failed: ${e.message}`, "danger");
    }
  };

  const handleExportSiem = async (fmt: "ecs_jsonl" | "cef") => {
    setSiemFormat(fmt);
    try {
      const res = await api.exportSiem(fmt);
      setSiemPreview(res);
      notify(`Exported ${res?.count ?? (res?.records || []).length} SIEM ${fmt.toUpperCase()} records`);
    } catch (e: any) {
      notify(`SIEM export failed: ${e.message}`, "danger");
    }
  };

  const handleFetchAttestation = async () => {
    try {
      const res = await api.complianceAttestationPack();
      setAttestationPack(res);
      notify("Generated Ed25519-signed Compliance Attestation Pack");
    } catch (e: any) {
      notify(`Attestation generation failed: ${e.message}`, "danger");
    }
  };

  const handleMintKey = async () => {
    try {
      const res = await api.createApiKey({
        label: keyLabel.trim() || "Scoped API Key",
        roles: [keyRole],
        ttl_seconds: 86400 * 30,
      });
      setMintedSecret(res?.secret_once ?? res?.raw_api_key ?? "");
      const mintedId = res?.api_key?.key_id ?? res?.metadata?.key_id ?? "minted";
      notify(`Minted scoped API key ${mintedId} (copy once)`);
      refreshAll();
    } catch (e: any) {
      notify(`API key creation failed: ${e.message}`, "danger");
    }
  };

  const handleRevokeKey = async (keyId: string) => {
    try {
      const res = await api.revokeCredential({
        token_id: keyId,
        reason: "Revoked from Enterprise Governance Console",
      });
      notify(`Revoked ${keyId} · revocation epoch #${res?.revocation_epoch ?? "updated"}`, "warn");
      refreshAll();
    } catch (e: any) {
      notify(`Revocation failed: ${e.message}`, "danger");
    }
  };

  const handleToggleFlag = async (flag: any) => {
    const prevFlags = flags;
    const nextEnabled = !flag.enabled;
    const activeTenantId = String(tenantMe?.tenant_id || "default");
    // Optimistic UI update with instant rollback on server rejection (e.g. safety-critical flag guard)
    setFlags((cur) =>
      cur.map((f) => (f.key === flag.key ? { ...f, enabled: nextEnabled } : f)),
    );
    try {
      const res = await api.upsertFeatureFlag({
        key: flag.key,
        description: flag.reason || flag.key,
        global_enabled: nextEnabled,
        canary_percent: nextEnabled ? 100 : 0,
        tenant_overrides: { [activeTenantId]: nextEnabled },
      });
      if (res?.flags) setFlags(res.flags);
      notify(`Updated flag ${flag.key} -> ${nextEnabled ? "ON" : "OFF"}`);
    } catch (e: any) {
      setFlags(prevFlags);
      notify(`Flag guard blocked change (rolled back): ${e.message}`, "danger");
    }
  };

  if (loading && !tenantMe) {
    return (
      <div className="stack">
        <div className="page-header">
          <div>
            <h1 className="page-title">Enterprise Governance & Operations</h1>
            <p className="page-subtitle">Loading multi-tenant identity, Four-Eyes approvals, SEC 17a-4 Legal Holds, and live SRE probes...</p>
          </div>
        </div>
        <div className="grid-4">
          {[0, 1, 2, 3].map((i) => (
            <div key={i} className="panel skeleton-block" style={{ height: 86 }} />
          ))}
        </div>
        <div className="grid-2">
          <div className="panel skeleton-block" style={{ height: 260 }} />
          <div className="panel skeleton-block" style={{ height: 260 }} />
        </div>
      </div>
    );
  }

  if (loadError && !tenantMe) {
    return (
      <WorkspaceStatusState
        kind="error"
        title="Enterprise Governance Unavailable"
        detail={loadError}
        onRetry={refreshAll}
      />
    );
  }

  const currentPrincipal = String(tenantMe?.principal_id || "local-desktop-operator");
  const pendingCount = proposals.filter((p) => p.status === "PENDING_APPROVAL").length;
  const httpTotalMatch = metricsRaw.match(/traddy_http_requests_total\s+(\d+)/);
  const httpTotalCount = httpTotalMatch ? Number(httpTotalMatch[1]) : null;
  const keyStatuses: any[] = tenantMe?.kms_keys ?? tenantMe?.kms_key_status ?? [];

  return (
    <div className="stack">
      <div className="page-header">
        <div>
          <h1 className="page-title">
            Enterprise Governance.{" "}
            <span className="page-title-muted">
              Compliance, Four-Eyes, and SRE control plane.
            </span>
          </h1>
          <div className="ag-dot-strip">
            <span className="ag-dot-stat">
              <span className="ag-dot ok" />
              <strong>{livez?.status || "ALIVE"}</strong> / {readyz?.status || "READY"}
            </span>
            <span className="ag-dot-stat">
              <span className={`ag-dot ${pendingCount > 0 ? "warn" : "ok"}`} />
              <strong>{pendingCount}</strong> pending approvals
            </span>
            <span className="ag-dot-stat">
              <strong>{legalHolds.length}</strong> legal holds
            </span>
            <span className="ag-dot-stat">
              RevEpoch <strong>#{tenantMe?.revocation_epoch ?? 0}</strong> · WORM Ed25519
            </span>
          </div>
        </div>
        <div className="row">
          <button className="btn small" onClick={handleVerifyAudit}>
            Verify Chain
          </button>
          <button className="btn small primary" onClick={handleFetchAttestation}>
            Sign Attestation Pack
          </button>
          <button className="btn small" onClick={refreshAll}>
            Refresh
          </button>
        </div>
      </div>

      {actionNotice && (
        <div className="panel mono" role="status" aria-live="polite" style={{ padding: "8px 12px", fontSize: 11.5 }}>
          {actionNotice}
        </div>
      )}

      <div className="grid-4">
        <div className="panel">
          <div className="kpi-label">Active Tenant & Topology</div>
          <div className="kpi-value mono">{tenantMe?.tenant_id || "default"}</div>
          <div className="kpi-meta mono">
            {String(livez?.deployment_mode || tenantMe?.deployment_mode || "desktop_local").toUpperCase()} · {currentPrincipal}
          </div>
        </div>
        <div className="panel">
          <div className="kpi-label">SRE Probes & Requests</div>
          <div className="kpi-value mono">
            {livez?.status || "ALIVE"} / {readyz?.status || "READY"}
          </div>
          <div className="kpi-meta mono">
            Uptime {livez?.uptime_secs ?? 0}s · HTTP reqs {httpTotalCount ?? "—"} · RevEpoch #{tenantMe?.revocation_epoch ?? 0}
          </div>
        </div>
        <div className="panel">
          <div className="kpi-label">Four-Eyes Approval Queue</div>
          <div className="kpi-value mono">{pendingCount} Pending</div>
          <div className="kpi-meta">
            {proposals.length} total proposals · SoD self-approval enforced
          </div>
        </div>
        <div className="panel">
          <div className="kpi-label">SEC 17a-4 Legal Holds & Audit</div>
          <div className="kpi-value mono">{legalHolds.length} Active Holds</div>
          <div className="kpi-meta mono">
            Audit seq #{auditVerifyResult?.verified_entries ?? auditVerifyResult?.verified_events ?? tenantMe?.audit_head?.total_events ?? 0} · WORM Ed25519
          </div>
        </div>
      </div>

      {/* Row 1: Four-Eyes Maker-Checker Queue + SEC 17a-4 Legal Holds & Compliance Exports */}
      <div className="grid-2">
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">Four-Eyes Maker-Checker Queue</h2>
            <span className="tag mono">TOCTOU SHA-256 + SoD</span>
          </div>
          <div className="row" style={{ flexWrap: "wrap" }}>
            <select
              aria-label="Governance Proposal Action"
              className="select mono"
              value={propKind}
              onChange={(e) => setPropKind(e.target.value)}
            >
              {PROPOSAL_KINDS.map((k) => (
                <option key={k.value} value={k.value}>
                  {k.label}
                </option>
              ))}
            </select>
            <input
              aria-label="Proposal Target Resource"
              className="input mono"
              style={{ width: 130 }}
              value={propTarget}
              onChange={(e) => setPropTarget(e.target.value)}
              placeholder="target resource"
            />
            <input
              aria-label="Proposal Rationale"
              className="input"
              style={{ flex: 1, minWidth: 160 }}
              value={propNote}
              onChange={(e) => setPropNote(e.target.value)}
              placeholder="Change rationale"
            />
            <button className="btn primary small" onClick={submitProposal}>
              Submit Proposal
            </button>
          </div>
          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Action / Target</th>
                  <th>Maker</th>
                  <th>Payload Hash</th>
                  <th>Status</th>
                  <th>Actions</th>
                </tr>
              </thead>
              <tbody>
                {proposals.length === 0 ? (
                  <tr>
                    <td colSpan={5} className="text-muted">
                      No governance proposals recorded for this tenant yet.
                    </td>
                  </tr>
                ) : (
                  proposals.slice(0, 10).map((p) => {
                    const isSelfMaker =
                      String(p.maker_sub || "").toLowerCase() === currentPrincipal.toLowerCase();
                    return (
                      <tr key={p.proposal_id}>
                        <td className="mono">
                          <div>{p.action_kind}</div>
                          <div className="text-muted" style={{ fontSize: 10.5 }}>
                            {p.target_resource} (v{p.resource_version})
                          </div>
                        </td>
                        <td className="mono" style={{ fontSize: 11 }}>{p.maker_sub}</td>
                        <td className="mono" style={{ fontSize: 10.5 }} title={p.payload_sha256}>
                          {String(p.payload_sha256 || "").slice(0, 12)}…
                        </td>
                        <td>
                          <span
                            className={`tag mono ${
                              p.status === "EXECUTED"
                                ? "ok"
                                : p.status === "REJECTED"
                                  ? "danger"
                                  : "warn"
                            }`}
                          >
                            {p.status}
                          </span>
                        </td>
                        <td>
                          <div className="row" style={{ gap: 4 }}>
                            {p.status === "PENDING_APPROVAL" && (
                              <>
                                <button
                                  className="btn small primary"
                                  disabled={isSelfMaker}
                                  title={
                                    isSelfMaker
                                      ? "Maker cannot approve their own proposal (Four-Eyes Separation of Duties)"
                                      : "Approve proposal as independent Checker"
                                  }
                                  onClick={() => approveProposal(p)}
                                >
                                  Approve
                                </button>
                                <button
                                  className="btn small danger"
                                  onClick={() => rejectProposal(p)}
                                >
                                  Reject
                                </button>
                              </>
                            )}
                            {p.status === "APPROVED" && (
                              <button
                                className="btn small primary"
                                onClick={() => executeProposal(p)}
                              >
                                Execute
                              </button>
                            )}
                          </div>
                        </td>
                      </tr>
                    );
                  })
                )}
              </tbody>
            </table>
          </div>
        </div>

        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">SEC 17a-4 Legal Holds, SIEM & Signed Attestation</h2>
            <span className="tag ok mono">WORM PROTECTED</span>
          </div>
          <div className="row" style={{ flexWrap: "wrap" }}>
            <input
              aria-label="Legal Hold Reason"
              className="input"
              style={{ flex: 1, minWidth: 180 }}
              value={holdReason}
              onChange={(e) => setHoldReason(e.target.value)}
              placeholder="Preservation notice / docket ID"
            />
            <input
              aria-label="Retention Floor Days"
              className="input mono"
              style={{ width: 84 }}
              value={holdDays}
              onChange={(e) => setHoldDays(e.target.value)}
              title="Statutory minimum retention floor in days (e.g. 2555 = 7 years)"
            />
            <button className="btn primary small" onClick={handlePlaceHold}>
              Place Hold
            </button>
          </div>
          <div className="table-wrap">
            <table className="compact-table wrap-cells">
              <thead>
                <tr>
                  <th>Hold ID</th>
                  <th>Reason</th>
                  <th>Placed By</th>
                  <th>State</th>
                </tr>
              </thead>
              <tbody>
                {legalHolds.length === 0 ? (
                  <tr>
                    <td colSpan={4} className="text-muted">
                      No active Legal Holds. Retention floor remains enforced.
                    </td>
                  </tr>
                ) : (
                  legalHolds.map((h) => {
                    const rawHold = String(h.hold_id || "");
                    const shortHold = rawHold.length > 14 ? `${rawHold.slice(0, 12)}…` : rawHold;
                    return (
                      <tr key={h.hold_id}>
                        <td className="mono" style={{ fontSize: 10.5, whiteSpace: "nowrap" }} title={rawHold}>
                          {shortHold}
                        </td>
                        <td>{h.reason}</td>
                        <td className="mono" style={{ fontSize: 10.5 }}>{h.placed_by}</td>
                        <td style={{ whiteSpace: "nowrap" }}><span className="tag warn mono">ACTIVE HOLD</span></td>
                      </tr>
                    );
                  })
                )}
              </tbody>
            </table>
          </div>

          <div className="row" style={{ justifyContent: "space-between", flexWrap: "wrap" }}>
            <div className="row" style={{ gap: 6 }}>
              <button className="btn small" onClick={() => handleExportSiem("ecs_jsonl")}>
                Export SIEM ECS
              </button>
              <button className="btn small" onClick={() => handleExportSiem("cef")}>
                Export SIEM CEF
              </button>
            </div>
            <button className="btn small" onClick={() => setShowMetrics((v) => !v)}>
              {showMetrics ? "Hide /metrics" : "Inspect /metrics"}
            </button>
          </div>

          {siemPreview && (
            <pre
              className="mono"
              style={{
                margin: 0,
                padding: 8,
                background: "var(--surface-subtle)",
                border: "1px solid var(--border)",
                borderRadius: "var(--radius-inner)",
                fontSize: 10.5,
                maxHeight: 110,
                overflow: "auto",
              }}
            >
              {`SIEM ${siemFormat.toUpperCase()} (${(siemPreview.records || []).length} events)\n`}
              {(siemPreview.records || []).slice(0, 3).join("\n") || "(no outbox events queued yet)"}
            </pre>
          )}

          {attestationPack && (
            <div
              className="mono"
              style={{
                padding: 8,
                background: "var(--surface-subtle)",
                border: "1px solid var(--positive)",
                borderRadius: "var(--radius-inner)",
                fontSize: 11,
              }}
            >
              <div className="text-pos">
                Ed25519 Signed Compliance Attestation Pack Verified
              </div>
              <div className="text-muted" style={{ fontSize: 10.5, marginTop: 3 }}>
                Frameworks: {(attestationPack.attestation_pack?.payload?.frameworks || []).join(" · ")}
              </div>
              <div className="text-muted" style={{ fontSize: 10.5 }}>
                Sig: {String(attestationPack.attestation_pack?.signature_b64 || "").slice(0, 36)}… · Key:{" "}
                {String(attestationPack.verifying_key_b64 || "").slice(0, 20)}…
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Row 2: Scoped API Keys & Live Revocation + Envelope KMS & Safety Feature Flags */}
      <div className="grid-2">
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">Scoped API Keys & Live Revocation</h2>
            <span className="tag mono">SHA-256 + Epoch Kick</span>
          </div>
          <div className="row" style={{ flexWrap: "wrap" }}>
            <input
              aria-label="New API Key Label"
              className="input"
              style={{ flex: 1, minWidth: 160 }}
              value={keyLabel}
              onChange={(e) => setKeyLabel(e.target.value)}
              placeholder="Key description"
            />
            <select
              aria-label="New API Key Role"
              className="select mono"
              value={keyRole}
              onChange={(e) => setKeyRole(e.target.value)}
            >
              <option value="viewer">viewer</option>
              <option value="trader">trader</option>
              <option value="risk_officer">risk_officer</option>
              <option value="compliance_auditor">compliance_auditor</option>
              <option value="tenant_admin">tenant_admin</option>
            </select>
            <button className="btn primary small" onClick={handleMintKey}>
              Mint Key
            </button>
          </div>

          {mintedSecret && (
            <div
              className="mono"
              style={{
                padding: 8,
                background: "var(--surface-subtle)",
                border: "1px solid var(--warning)",
                borderRadius: "var(--radius-inner)",
                fontSize: 11,
                wordBreak: "break-all",
              }}
            >
              <strong className="text-warn">Copy once (never stored in plaintext):</strong>{" "}
              {mintedSecret}
            </div>
          )}

          <div className="table-wrap">
            <table>
              <thead>
                <tr>
                  <th>Key ID</th>
                  <th>Label</th>
                  <th>Roles</th>
                  <th>State</th>
                  <th>Action</th>
                </tr>
              </thead>
              <tbody>
                {apiKeys.length === 0 ? (
                  <tr>
                    <td colSpan={5} className="text-muted">
                      No tenant API keys provisioned yet.
                    </td>
                  </tr>
                ) : (
                  apiKeys.map((k) => {
                    const rawKeyId = String(k.key_id || "");
                    const shortKeyId =
                      rawKeyId.length > 14 ? `${rawKeyId.slice(0, 12)}…` : rawKeyId;
                    return (
                      <tr key={k.key_id}>
                        <td
                          className="mono"
                          style={{ fontSize: 10.5, whiteSpace: "nowrap" }}
                          title={rawKeyId}
                        >
                          {shortKeyId}
                        </td>
                        <td
                          style={{
                            maxWidth: 130,
                            overflow: "hidden",
                            textOverflow: "ellipsis",
                            whiteSpace: "nowrap",
                          }}
                          title={k.label}
                        >
                          {k.label}
                        </td>
                        <td className="mono" style={{ fontSize: 10.5, whiteSpace: "nowrap" }}>
                          {(k.roles || []).join(", ")}
                        </td>
                        <td style={{ whiteSpace: "nowrap" }}>
                          <span className={`tag mono ${k.revoked_at_ms ? "danger" : "ok"}`}>
                            {k.revoked_at_ms ? "REVOKED" : "ACTIVE"}
                          </span>
                        </td>
                        <td style={{ whiteSpace: "nowrap" }}>
                          <button
                            className="btn small danger"
                            disabled={Boolean(k.revoked_at_ms)}
                            onClick={() => handleRevokeKey(k.key_id)}
                          >
                            Revoke
                          </button>
                        </td>
                      </tr>
                    );
                  })
                )}
              </tbody>
            </table>
          </div>
        </div>

        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">Envelope KMS DEKs & Guarded Feature Flags</h2>
            <span className="tag mono">AES-256-GCM AAD</span>
          </div>
          <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
            {keyStatuses.length === 0 ? (
              <span className="text-muted mono" style={{ fontSize: 11 }}>
                KMS ready: TENANT_DATA & REGULATORY_AUDIT DEKs initialized lazily on first write
              </span>
            ) : (
              keyStatuses.map((ks: any, idx: number) => (
                <span key={idx} className="provenance-pill mono">
                  {ks.dek_class} v{ks.active_version} · {ks.shredded ? "SHREDDED" : "ACTIVE"}
                </span>
              ))
            )}
          </div>
          <div className="table-wrap">
            <table className="compact-table wrap-cells">
              <thead>
                <tr>
                  <th>Feature Flag</th>
                  <th>State</th>
                  <th>Policy Basis</th>
                  <th>Toggle</th>
                </tr>
              </thead>
              <tbody>
                {flags.map((f) => (
                  <tr key={f.key}>
                    <td className="mono" style={{ fontSize: 11 }}>{f.key}</td>
                    <td>
                      <span className={`tag mono ${f.enabled ? "ok" : ""}`}>
                        {f.enabled ? "ON" : "OFF"}
                      </span>
                    </td>
                    <td className="text-muted" style={{ fontSize: 11 }}>{f.reason}</td>
                    <td>
                      <ToggleSwitch
                        checked={Boolean(f.enabled)}
                        onChange={() => handleToggleFlag(f)}
                        title={`${f.enabled ? "Disable" : "Enable"} ${f.key}`}
                      />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      </div>

      <IdentityOpsPanels onToast={onToast} />

      {showMetrics && (
        <div className="panel stack">
          <div className="panel-header">
            <h2 className="panel-title">Prometheus /metrics Telemetry Snapshot</h2>
            <span className="tag mono">W3C traceparent active</span>
          </div>
          <pre
            className="mono"
            style={{
              margin: 0,
              fontSize: 11,
              maxHeight: 200,
              overflow: "auto",
              whiteSpace: "pre-wrap",
            }}
          >
            {metricsRaw || "No Prometheus metrics text returned."}
          </pre>
        </div>
      )}
    </div>
  );
};
