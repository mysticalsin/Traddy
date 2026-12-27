#!/usr/bin/env python3
"""
Targeted Tier-1 Mutation Testing Gate for Traddy Enterprise (ADR-E07 / Gate 8).

Injects 18 surgical Tier-1 safety, tenant-isolation, compliance, crypto, and
risk mutations one at a time, compiles & runs each crate's test suite, restores
the byte-for-byte original file in `finally:`, and enforces:
  - >= 90% overall mutation kill rate
  - 100% kill rate on all Tier-1 safety predicates

Writes structured report to `evidence/mutation_report.json`.
"""

import json
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EVIDENCE_OUT = ROOT / "evidence" / "mutation_report.json"

MUTANTS = [
    {
        "id": "M01_BOOT_AUTH_GUARD",
        "tier": "tier1_safety",
        "crate": "traddy-tenancy",
        "file": "crates/tenancy/src/auth.rs",
        "description": "Disable fail-closed enterprise boot AuthN guard",
        "find": "        if !auth_configured {\n            return Err(TenancyError::FailClosedBoot(",
        "replace": "        if false && !auth_configured {\n            return Err(TenancyError::FailClosedBoot(",
    },
    {
        "id": "M02_BOOT_KMS_GUARD",
        "tier": "tier1_safety",
        "crate": "traddy-tenancy",
        "file": "crates/tenancy/src/auth.rs",
        "description": "Disable fail-closed enterprise boot KMS guard",
        "find": "        if !kms_configured {\n            return Err(TenancyError::FailClosedBoot(",
        "replace": "        if false && !kms_configured {\n            return Err(TenancyError::FailClosedBoot(",
    },
    {
        "id": "M03_AIRGAP_EGRESS_GUARD",
        "tier": "tier1_safety",
        "crate": "traddy-tenancy",
        "file": "crates/tenancy/src/auth.rs",
        "description": "Disable on-prem air-gapped external egress prohibition",
        "find": "    if mode == DeploymentMode::OnPremAirGapped && external_egress_enabled {",
        "replace": "    if false && mode == DeploymentMode::OnPremAirGapped && external_egress_enabled {",
    },
    {
        "id": "M04_JWT_LIVE_REVOCATION",
        "tier": "tier1_safety",
        "crate": "traddy-tenancy",
        "file": "crates/tenancy/src/auth.rs",
        "description": "Disable live JWT credential revocation check",
        "find": "        if self.is_token_revoked(&tenant_id, &claims.jti) {",
        "replace": "        if false && self.is_token_revoked(&tenant_id, &claims.jti) {",
    },
    {
        "id": "M05_KMS_GDPR_CRYPTO_SHRED",
        "tier": "tier1_safety",
        "crate": "traddy-tenancy",
        "file": "crates/tenancy/src/kms.rs",
        "description": "Disable GDPR crypto-shredded DEK recreation barrier",
        "find": "        if any_shredded.is_some() {",
        "replace": "        if false && any_shredded.is_some() {",
    },
    {
        "id": "M06_FOUR_EYES_SOD_SELF_APPROVAL",
        "tier": "tier1_safety",
        "crate": "traddy-governance",
        "file": "crates/governance/src/maker_checker.rs",
        "description": "Disable Four-Eyes Maker != Checker Separation of Duties guard",
        "find": "            if ctx.principal_id.trim().eq_ignore_ascii_case(prop.maker_sub.trim()) {",
        "replace": "            if false && ctx.principal_id.trim().eq_ignore_ascii_case(prop.maker_sub.trim()) {",
    },
    {
        "id": "M07_FOUR_EYES_TOCTOU_HASH",
        "tier": "tier1_safety",
        "crate": "traddy-governance",
        "file": "crates/governance/src/maker_checker.rs",
        "description": "Disable Four-Eyes TOCTOU payload_sha256 binding on approval",
        "find": "            // 5. TOCTOU payload_sha256 binding\n            if !traddy_audit::constant_time_eq(",
        "replace": "            // 5. TOCTOU payload_sha256 binding\n            if false && !traddy_audit::constant_time_eq(",
    },
    {
        "id": "M08_FOUR_EYES_SINGLE_USE_EXECUTE",
        "tier": "tier1_safety",
        "crate": "traddy-governance",
        "file": "crates/governance/src/maker_checker.rs",
        "description": "Disable Four-Eyes single-use atomic status=APPROVED check",
        "find": "            if prop.status != ProposalStatus::Approved {",
        "replace": "            if false && prop.status != ProposalStatus::Approved {",
    },
    {
        "id": "M09_FOUR_EYES_APPROVE_TENANT_ISOLATION",
        "tier": "tier1_safety",
        "crate": "traddy-governance",
        "file": "crates/governance/src/maker_checker.rs",
        "description": "Disable strict same-tenant guard on Four-Eyes approval (DST regression lock)",
        "find": "            // 1. Strict same-tenant isolation (no cross-tenant Four-Eyes approval even for SuperAdmin) + RBAC check\n            if prop.tenant_id != ctx.tenant_id {",
        "replace": "            // 1. Strict same-tenant isolation (no cross-tenant Four-Eyes approval even for SuperAdmin) + RBAC check\n            if false && prop.tenant_id != ctx.tenant_id {",
    },
    {
        "id": "M10_FOUR_EYES_VERSION_CONFLICT",
        "tier": "tier1_safety",
        "crate": "traddy-governance",
        "file": "crates/governance/src/maker_checker.rs",
        "description": "Disable optimistic resource_version drift check on Four-Eyes execution",
        "find": "            if prop.resource_version != current_resource_version {",
        "replace": "            if false && prop.resource_version != current_resource_version {",
    },
    {
        "id": "M11_RBAC_CROSS_TENANT_ABAC",
        "tier": "tier1_safety",
        "crate": "traddy-governance",
        "file": "crates/governance/src/rbac.rs",
        "description": "Disable RBAC/ABAC cross-tenant isolation guard",
        "find": "    if ctx.tenant_id != *target_tenant_id && !ctx.has_role(Role::SuperAdmin) {",
        "replace": "    if false && ctx.tenant_id != *target_tenant_id && !ctx.has_role(Role::SuperAdmin) {",
    },
    {
        "id": "M12_SAFETY_FEATURE_FLAG_BLOCKLIST",
        "tier": "tier1_safety",
        "crate": "traddy-governance",
        "file": "crates/governance/src/flags.rs",
        "description": "Disable safety-critical feature flag substring blocklist",
        "find": "fn is_forbidden_safety_flag(normalized: &str) -> bool {\n    FORBIDDEN_SAFETY_PATTERNS\n        .iter()\n        .any(|pat| normalized.contains(pat))\n}",
        "replace": "fn is_forbidden_safety_flag(_normalized: &str) -> bool {\n    false\n}",
    },
    {
        "id": "M13_RISK_KILL_SWITCH_VETO",
        "tier": "tier1_safety",
        "crate": "traddy-risk",
        "file": "crates/risk/src/lib.rs",
        "description": "Disable emergency supervisor kill-switch veto in RiskGate",
        "find": "        if kill_switch_engaged {\n            vetoes.push(RiskVeto {\n                code: \"KILL_SWITCH_ACTIVE\".into(),",
        "replace": "        if false && kill_switch_engaged {\n            vetoes.push(RiskVeto {\n                code: \"KILL_SWITCH_ACTIVE\".into(),",
    },
    {
        "id": "M14_RISK_AUTOMATED_LIVE_FORBIDDEN",
        "tier": "tier1_safety",
        "crate": "traddy-risk",
        "file": "crates/risk/src/lib.rs",
        "description": "Disable permanent automated real-money submission prohibition",
        "find": "        if intent.is_live_order_attempt {\n            vetoes.push(RiskVeto {\n                code: \"AUTOMATED_LIVE_FORBIDDEN\".into(),",
        "replace": "        if false && intent.is_live_order_attempt {\n            vetoes.push(RiskVeto {\n                code: \"AUTOMATED_LIVE_FORBIDDEN\".into(),",
    },
    {
        "id": "M15_RISK_TOPSTEP_V4_REMOTE_OVERRIDE",
        "tier": "tier1_safety",
        "crate": "traddy-risk",
        "file": "crates/risk/src/lib.rs",
        "description": "Disable mandatory Topstep V4 remote order trigger veto",
        "find": "                if p.is_topstep() && intent.is_remote_trigger {",
        "replace": "                if false && p.is_topstep() && intent.is_remote_trigger {",
    },
    {
        "id": "M16_AUDIT_LEGAL_HOLD_BARRIER",
        "tier": "tier1_safety",
        "crate": "traddy-audit",
        "file": "crates/audit/src/lib.rs",
        "description": "Disable SEC 17a-4 atomic Legal Hold prune barrier",
        "find": "            if let Some((hold_id, hold_tenant)) = active_hold {",
        "replace": "            if let Some((hold_id, hold_tenant)) = Option::<(String, String)>::None { let _ = active_hold;",
    },
    {
        "id": "M17_AUDIT_HASH_CHAIN_TAMPER_CHECK",
        "tier": "tier1_safety",
        "crate": "traddy-audit",
        "file": "crates/audit/src/lib.rs",
        "description": "Disable cryptographic audit ledger hash-chain tamper check",
        "find": "            if calc != e.entry_hash {\n                return Err(AuditError::TamperDetected(e.seq));",
        "replace": "            if false && calc != e.entry_hash {\n                return Err(AuditError::TamperDetected(e.seq));",
    },
    {
        "id": "M18_BROKER_UNKNOWN_ORDER_LOCK",
        "tier": "tier1_safety",
        "crate": "traddy-paper-broker",
        "file": "crates/paper-broker/src/lib.rs",
        "description": "Disable PaperBroker UNKNOWN order safety lock",
        "find": "        if self.has_unknown_order(account_id) {\n            return Err(PaperBrokerError::UnknownOrderLock(account_id.into()));",
        "replace": "        if false && self.has_unknown_order(account_id) {\n            return Err(PaperBrokerError::UnknownOrderLock(account_id.into()));",
    },
    {
        "id": "M19_MCP_LIVE_ORDER_BAR",
        "tier": "tier1_safety",
        "crate": "traddy-supervisor",
        "file": "crates/supervisor/src/vibe_api.rs",
        "description": "Disable structural live-order prohibition on traddy-mcp",
        "find": "    if is_barred_live_order_tool(name) {\n        return Err(McpToolError::MethodNotFound(format!(",
        "replace": "    if false && is_barred_live_order_tool(name) {\n        return Err(McpToolError::MethodNotFound(format!(",
        "test_args": ["--test", "vibe_upgrade_gate", "traddy_mcp_stdio_roundtrip_and_live_order_prohibition"],
    },
    {
        "id": "M20_XRAY_ZERO_WEIGHT_EXCLUSION",
        "tier": "tier1_safety",
        "crate": "traddy-risk",
        "file": "crates/risk/src/portfolio_xray.rs",
        "description": "Disable pre-alignment zero-weight asset exclusion in Portfolio Risk X-Ray",
        "find": "        if asset.weight == 0.0 {\n            excluded_zero_weight_symbols.push(asset.symbol.clone());\n            continue;\n        }",
        "replace": "        if false && asset.weight == 0.0 {\n            excluded_zero_weight_symbols.push(asset.symbol.clone());\n            continue;\n        }",
    },
]


def run_mutant(m: dict) -> dict:
    fpath = ROOT / m["file"]
    original = fpath.read_text()
    occurrences = original.count(m["find"])
    if occurrences != 1:
        return {
            "id": m["id"],
            "tier": m["tier"],
            "crate": m["crate"],
            "file": m["file"],
            "description": m["description"],
            "outcome": "ERROR_PATTERN_NOT_UNIQUE",
            "occurrences": occurrences,
            "elapsed_ms": 0.0,
        }

    mutated = original.replace(m["find"], m["replace"], 1)
    t0 = time.perf_counter()
    try:
        fpath.write_text(mutated)
        test_args = m.get("test_args", ["--lib"])
        proc = subprocess.run(
            ["cargo", "test", "-p", m["crate"], *test_args],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
            timeout=180,
        )
        elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 1)
        killed = proc.returncode != 0
        # Capture first failing test name if killed
        killed_by = None
        if killed:
            for line in (proc.stdout + "\n" + proc.stderr).splitlines():
                if "... FAILED" in line:
                    killed_by = line.strip()
                    break
            if killed_by is None:
                killed_by = f"cargo test exited {proc.returncode}"
        return {
            "id": m["id"],
            "tier": m["tier"],
            "crate": m["crate"],
            "file": m["file"],
            "description": m["description"],
            "outcome": "KILLED" if killed else "SURVIVED",
            "killed_by": killed_by,
            "elapsed_ms": elapsed_ms,
        }
    finally:
        # Always restore exact original source bytes
        fpath.write_text(original)


def main():
    t_start = time.perf_counter()
    results = []
    for m in MUTANTS:
        res = run_mutant(m)
        results.append(res)
        print(
            f"[{res['outcome']:8s}] {res['id']} ({res['crate']}, {res['elapsed_ms']} ms) -> {res.get('killed_by') or 'SURVIVED!'}"
        )

    total = len(results)
    killed = sum(1 for r in results if r["outcome"] == "KILLED")
    survived = sum(1 for r in results if r["outcome"] == "SURVIVED")
    errors = sum(1 for r in results if r["outcome"] not in ("KILLED", "SURVIVED"))

    tier1 = [r for r in results if r["tier"] == "tier1_safety"]
    tier1_killed = sum(1 for r in tier1 if r["outcome"] == "KILLED")
    overall_pct = round((killed / total) * 100.0, 2) if total else 0.0
    tier1_pct = round((tier1_killed / len(tier1)) * 100.0, 2) if tier1 else 0.0

    git_rev = subprocess.run(
        ["git", "rev-parse", "--short", "HEAD"], cwd=str(ROOT), capture_output=True, text=True
    ).stdout.strip()
    passed = errors == 0 and overall_pct >= 90.0 and tier1_pct == 100.0
    report = {
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "git_commit": git_rev,
        "status": "PASSED" if passed else "FAILED",
        "total_mutants": total,
        "killed": killed,
        "survived": survived,
        "errors": errors,
        "overall_kill_rate_pct": overall_pct,
        "tier1_safety_kill_rate_pct": tier1_pct,
        "total_elapsed_s": round(time.perf_counter() - t_start, 2),
        "mutants": results,
    }
    EVIDENCE_OUT.parent.mkdir(parents=True, exist_ok=True)
    EVIDENCE_OUT.write_text(json.dumps(report, indent=2) + "\n")
    print(
        f"\nMutation Gate: {report['status']} | killed={killed}/{total} ({overall_pct}%) | tier1={tier1_killed}/{len(tier1)} ({tier1_pct}%) | {report['total_elapsed_s']}s"
    )
    sys.exit(0 if passed else 1)


if __name__ == "__main__":
    main()
