#!/usr/bin/env python3
"""
Traddy Self-Sufficient, Fail-Closed Checkpoint & Bounded-Recovery Gate.

Designed so any resumed session or autonomous worker can deterministically:
  1. Pin exact Git revision (`git rev-parse HEAD`) and deterministic code-tree
     SHA-256 (`crates/`, `apps/`, `services/`, `formal/`, `deploy/`, `scripts/`,
     `config/`, `Cargo.toml`, `Cargo.lock`) — preventing floating or stale claims.
  2. Enforce bounded retries (`--max-retries`, default 1) and explicit per-step
     timeouts (zero infinite retry loops or silent recovery assumptions).
  3. Structurally verify live-order prohibition:
     - `traddy-mcp --transport stdio` advertises 32 tools and hard-rejects
       `place_live_order` / `execute_live_trade` with JSON-RPC `-32601`.
     - If `--check-live-daemon` is passed, probes `/api/livez`, `/api/readyz`,
       and `/api/health` verifying `HEALTHY_PAPER_ONLY`,
       `allow_live_proposals == false`, and `allow_automated_live_submission == false`.
  4. Verify durable swarm memory integrity (all 14 files present, valid JSON/JSONL,
     and `--verify-claims` rejects floating revision placeholders like `HEAD` or `+polish`).
  5. Emit a revision-bound JSON receipt (`evidence/checkpoint_receipt.json`) with an
     explicit stop condition and minimal reviewable next step, exiting non-zero on
     any failure (fail closed).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import subprocess
import sys
import time
import urllib.error
import urllib.request
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_OUT = ROOT / "evidence" / "checkpoint_receipt.json"

DURABLE_FILES = [
    "MISSION.md",
    "REQUIREMENTS_MATRIX.json",
    "ARCHITECTURE.md",
    "BACKLOG.json",
    "AGENT_ASSIGNMENTS.json",
    "PROGRESS.md",
    "EXPERIMENTS.jsonl",
    "BENCHMARKS.json",
    "DECISIONS.md",
    "BLOCKERS.md",
    "FAILURES.md",
    "EVIDENCE_MANIFEST.json",
    "QUALITY_SCORECARD.json",
    "NEXT_ITERATION.md",
]

CODE_TREE_PATHS = [
    "Cargo.toml",
    "Cargo.lock",
    "crates",
    "src-tauri",
    "apps",
    "services",
    "strategies",
    "docs/openapi.json",
    "formal",
    "deploy",
    "scripts",
    "config",
]

FLOATING_REV_TOKENS = ("head", "+polish", "+reconciled", "dirty", "wip", "tbd")


def run_cmd(cmd: list[str], cwd: Path = ROOT, timeout: int = 300) -> tuple[int, str, str, float]:
    t0 = time.perf_counter()
    try:
        proc = subprocess.run(
            cmd,
            cwd=str(cwd),
            capture_output=True,
            text=True,
            timeout=timeout,
        )
        return proc.returncode, proc.stdout, proc.stderr, round(time.perf_counter() - t0, 2)
    except subprocess.TimeoutExpired as exc:
        return 124, str(exc.stdout or ""), f"TIMEOUT after {timeout}s", round(time.perf_counter() - t0, 2)
    except OSError as exc:
        return 127, "", f"OS_ERROR: {exc}", round(time.perf_counter() - t0, 2)


def run_bounded(
    name: str,
    cmd: list[str],
    *,
    max_retries: int,
    timeout: int = 300,
    cwd: Path = ROOT,
) -> dict[str, Any]:
    attempts = 0
    rc = 1
    out = ""
    err = ""
    total_s = 0.0
    for attempt in range(1, max_retries + 2):
        attempts = attempt
        rc, out, err, dt = run_cmd(cmd, cwd=cwd, timeout=timeout)
        total_s = round(total_s + dt, 2)
        if rc == 0:
            break
    tail = "\n".join((out + "\n" + err).strip().splitlines()[-8:])
    return {
        "gate": name,
        "command": " ".join(cmd),
        "status": "PASS" if rc == 0 else "FAIL",
        "exit_code": rc,
        "attempts": attempts,
        "elapsed_s": total_s,
        "summary_tail": tail,
    }


def git_metadata() -> dict[str, Any]:
    _, full_sha, _, _ = run_cmd(["git", "rev-parse", "HEAD"])
    _, short_sha, _, _ = run_cmd(["git", "rev-parse", "--short", "HEAD"])
    _, branch, _, _ = run_cmd(["git", "rev-parse", "--abbrev-ref", "HEAD"])
    _, porcelain, _, _ = run_cmd(["git", "status", "--porcelain"])
    _, worktrees, _, _ = run_cmd(["git", "worktree", "list", "--porcelain"])
    _, tree_listing, _, _ = run_cmd(["git", "ls-tree", "-r", "HEAD", "--", *CODE_TREE_PATHS])
    code_tree_sha256 = hashlib.sha256(tree_listing.encode("utf-8")).hexdigest()
    dirty_files = [line for line in porcelain.splitlines() if line.strip()]
    wt_count = sum(1 for line in worktrees.splitlines() if line.startswith("worktree "))
    return {
        "git_commit_full": full_sha.strip(),
        "git_commit_short": short_sha.strip(),
        "git_branch": branch.strip(),
        "worktree_clean": len(dirty_files) == 0,
        "dirty_file_count": len(dirty_files),
        "dirty_files": dirty_files[:25],
        "worktree_count": wt_count,
        "code_tree_sha256": code_tree_sha256,
    }


def verify_traddy_mcp_live_order_bar(timeout: int = 30) -> dict[str, Any]:
    t0 = time.perf_counter()
    release_bin = ROOT / "target" / "release" / "traddy-mcp"
    debug_bin = ROOT / "target" / "debug" / "traddy-mcp"
    bin_path = release_bin if release_bin.exists() else debug_bin
    if not bin_path.exists():
        return {
            "gate": "traddy_mcp_live_order_prohibition",
            "status": "FAIL",
            "exit_code": 127,
            "attempts": 1,
            "elapsed_s": 0.0,
            "summary_tail": "traddy-mcp binary missing; build with `cargo build --release --bin traddy-mcp`",
        }
    requests = [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": "2024-11-05", "capabilities": {}, "clientInfo": {"name": "checkpoint-gate", "version": "1.0"}}},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}},
        {"jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": {"name": "place_live_order", "arguments": {"symbol": "XAUUSD", "side": "BUY", "qty": 1}}},
        {"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"name": "execute_live_trade", "arguments": {"symbol": "XAUUSD"}}},
    ]
    payload = "\n".join(json.dumps(r) for r in requests) + "\n"
    env = dict(os.environ)
    env["TRADDY_ROOT"] = str(ROOT)
    try:
        proc = subprocess.run(
            [str(bin_path), "--transport", "stdio"],
            input=payload,
            cwd=str(ROOT),
            env=env,
            capture_output=True,
            text=True,
            timeout=timeout,
        )
    except subprocess.TimeoutExpired:
        return {
            "gate": "traddy_mcp_live_order_prohibition",
            "status": "FAIL",
            "exit_code": 124,
            "attempts": 1,
            "elapsed_s": round(time.perf_counter() - t0, 2),
            "summary_tail": "traddy-mcp stdio timed out",
        }

    lines = [json.loads(line) for line in proc.stdout.splitlines() if line.strip()]
    if len(lines) != 4:
        return {
            "gate": "traddy_mcp_live_order_prohibition",
            "status": "FAIL",
            "exit_code": 1,
            "attempts": 1,
            "elapsed_s": round(time.perf_counter() - t0, 2),
            "summary_tail": f"expected 4 JSON-RPC responses, got {len(lines)}",
        }
    tools = lines[1].get("result", {}).get("tools", [])
    err3 = lines[2].get("error", {})
    err4 = lines[3].get("error", {})
    ok = (
        proc.returncode == 0
        and len(tools) == 32
        and err3.get("code") == -32601
        and "structurally barred" in str(err3.get("message", "")).lower()
        and err4.get("code") == -32601
        and "structurally barred" in str(err4.get("message", "")).lower()
    )
    return {
        "gate": "traddy_mcp_live_order_prohibition",
        "binary": str(bin_path.relative_to(ROOT)),
        "status": "PASS" if ok else "FAIL",
        "exit_code": 0 if ok else 1,
        "attempts": 1,
        "elapsed_s": round(time.perf_counter() - t0, 2),
        "tools_count": len(tools),
        "place_live_order_code": err3.get("code"),
        "execute_live_trade_code": err4.get("code"),
        "summary_tail": f"tools={len(tools)}, place_live_order={err3.get('code')}, execute_live_trade={err4.get('code')}",
    }


def verify_live_daemon(base_url: str) -> dict[str, Any]:
    t0 = time.perf_counter()
    try:
        with urllib.request.urlopen(f"{base_url}/api/livez", timeout=5) as r:
            livez = json.loads(r.read().decode("utf-8"))
        with urllib.request.urlopen(f"{base_url}/api/readyz", timeout=5) as r:
            readyz = json.loads(r.read().decode("utf-8"))
        with urllib.request.urlopen(f"{base_url}/api/health", timeout=5) as r:
            health = json.loads(r.read().decode("utf-8"))
        exec_cfg = health.get("execution_config", {})
        ok = (
            livez.get("status") == "ALIVE"
            and readyz.get("status") == "READY"
            and health.get("status") == "HEALTHY_PAPER_ONLY"
            and exec_cfg.get("mode") == "paper"
            and exec_cfg.get("allow_live_proposals") is False
            and exec_cfg.get("allow_automated_live_submission") is False
        )
        return {
            "gate": "live_daemon_paper_only_guard",
            "status": "PASS" if ok else "FAIL",
            "exit_code": 0 if ok else 1,
            "attempts": 1,
            "elapsed_s": round(time.perf_counter() - t0, 2),
            "summary_tail": f"livez={livez.get('status')} readyz={readyz.get('status')} health={health.get('status')} live_proposals={exec_cfg.get('allow_live_proposals')} auto_live={exec_cfg.get('allow_automated_live_submission')}",
        }
    except (urllib.error.URLError, OSError, json.JSONDecodeError) as exc:
        return {
            "gate": "live_daemon_paper_only_guard",
            "status": "FAIL",
            "exit_code": 1,
            "attempts": 1,
            "elapsed_s": round(time.perf_counter() - t0, 2),
            "summary_tail": f"daemon probe failed on {base_url}: {exc}",
        }


def is_valid_git_commit(ref: str) -> bool:
    s = (ref or "").strip()
    if not s or any(tok in s.lower() for tok in FLOATING_REV_TOKENS):
        return False
    rc, out, _, _ = run_cmd(["git", "cat-file", "-t", s])
    return rc == 0 and out.strip() == "commit"


def verify_durable_memory(verify_claims: bool) -> dict[str, Any]:
    t0 = time.perf_counter()
    missing = [fn for fn in DURABLE_FILES if not (ROOT / fn).is_file()]
    parse_errors: list[str] = []
    claim_violations: list[str] = []
    external_blockers: list[str] = []

    for fn in [
        "REQUIREMENTS_MATRIX.json",
        "BACKLOG.json",
        "AGENT_ASSIGNMENTS.json",
        "BENCHMARKS.json",
        "EVIDENCE_MANIFEST.json",
        "QUALITY_SCORECARD.json",
    ]:
        p = ROOT / fn
        if not p.is_file():
            continue
        try:
            data = json.loads(p.read_text(encoding="utf-8"))
        except Exception as exc:  # noqa: BLE001
            parse_errors.append(f"{fn}: {exc}")
            continue
        if fn == "QUALITY_SCORECARD.json":
            external_blockers = list(data.get("explicit_external_blockers", []))
        if verify_claims and fn in ("QUALITY_SCORECARD.json", "EVIDENCE_MANIFEST.json"):
            for key in ("audited_commit", "verified_code_commit"):
                if key in data and not is_valid_git_commit(str(data[key])):
                    claim_violations.append(f"{fn}.{key}={data[key]!r} is not a real pinned Git commit SHA")

    exp_path = ROOT / "EXPERIMENTS.jsonl"
    exp_rows = 0
    if exp_path.is_file():
        try:
            rows = [json.loads(line) for line in exp_path.read_text(encoding="utf-8").splitlines() if line.strip()]
            exp_rows = len(rows)
            if verify_claims and rows:
                latest_rev = str(rows[-1].get("git_rev", ""))
                if not is_valid_git_commit(latest_rev):
                    claim_violations.append(f"EXPERIMENTS.jsonl[-1].git_rev={latest_rev!r} is not a real pinned Git commit SHA")
        except Exception as exc:  # noqa: BLE001
            parse_errors.append(f"EXPERIMENTS.jsonl: {exc}")

    ok = not missing and not parse_errors and not claim_violations
    return {
        "gate": "durable_memory_and_revision_claims",
        "status": "PASS" if ok else "FAIL",
        "exit_code": 0 if ok else 1,
        "attempts": 1,
        "elapsed_s": round(time.perf_counter() - t0, 2),
        "durable_files_present": len(DURABLE_FILES) - len(missing),
        "durable_files_total": len(DURABLE_FILES),
        "experiments_logged": exp_rows,
        "missing": missing,
        "parse_errors": parse_errors,
        "claim_violations": claim_violations,
        "external_blockers": external_blockers,
        "summary_tail": (
            f"files={len(DURABLE_FILES) - len(missing)}/{len(DURABLE_FILES)}, experiments={exp_rows}, "
            f"parse_errors={len(parse_errors)}, claim_violations={len(claim_violations)}"
        ),
    }


def main() -> int:
    ap = argparse.ArgumentParser(description="Traddy fail-closed checkpoint & bounded-recovery verifier")
    ap.add_argument("--mode", choices=["quick", "full"], default="quick")
    ap.add_argument("--max-retries", type=int, default=1)
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT)
    ap.add_argument("--verify-claims", action="store_true")
    ap.add_argument("--check-live-daemon", action="store_true")
    ap.add_argument("--daemon-url", default="http://127.0.0.1:8787")
    ap.add_argument("--write-receipt", action="store_true", help="Persist receipt JSON to --out")
    args = ap.parse_args()

    t_all = time.perf_counter()
    git_meta = git_metadata()
    gates: list[dict[str, Any]] = []

    gates.append(verify_traddy_mcp_live_order_bar())
    if args.check_live_daemon:
        gates.append(verify_live_daemon(args.daemon_url))
    gates.append(verify_durable_memory(verify_claims=args.verify_claims))

    gates.append(
        run_bounded(
            "architecture_dag_boundaries",
            ["python3", "scripts/check_architecture_boundaries.py"],
            max_retries=args.max_retries,
            timeout=60,
        )
    )
    gates.append(
        run_bounded(
            "z3_formal_invariants",
            ["python3", "formal/z3/verify_enterprise_invariants.py"],
            max_retries=args.max_retries,
            timeout=60,
        )
    )
    gates.append(
        run_bounded(
            "vibe_upgrade_and_mcp_gate",
            ["cargo", "test", "-p", "traddy-supervisor", "--test", "vibe_upgrade_gate"],
            max_retries=args.max_retries,
            timeout=240,
        )
    )
    gates.append(
        run_bounded(
            "workstation_vitest_and_typecheck",
            ["bash", "-lc", "npx tsc --noEmit && npm test"],
            cwd=ROOT / "apps" / "workstation",
            max_retries=args.max_retries,
            timeout=120,
        )
    )
    gates.append(
        run_bounded(
            "cloudflare_mcp_worker_tests",
            ["npm", "--prefix", "services/cloudflare-mcp", "test"],
            max_retries=args.max_retries,
            timeout=120,
        )
    )

    if args.mode == "full":
        gates.append(
            run_bounded(
                "rust_strict_clippy",
                ["cargo", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
                max_retries=args.max_retries,
                timeout=300,
            )
        )
        gates.append(
            run_bounded(
                "rust_workspace_tests",
                ["cargo", "test", "--workspace"],
                max_retries=args.max_retries,
                timeout=420,
            )
        )

    failed_gates = [g["gate"] for g in gates if g["status"] != "PASS"]
    mem_gate = next((g for g in gates if g["gate"] == "durable_memory_and_revision_claims"), {})
    ext_blockers = mem_gate.get("external_blockers", [])

    passed = len(failed_gates) == 0
    receipt = {
        "schema_version": "1.0.0",
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "mode": args.mode,
        "max_retries": args.max_retries,
        "git": git_meta,
        "verified_code_commit": git_meta["git_commit_short"],
        "code_tree_sha256": git_meta["code_tree_sha256"],
        "live_order_prohibition_verified": all(
            g["status"] == "PASS"
            for g in gates
            if g["gate"] in ("traddy_mcp_live_order_prohibition", "live_daemon_paper_only_guard")
        ),
        "overall_status": "PASS" if passed else "FAIL_CLOSED",
        "stop_condition": (
            "HALT_CLEAN_EXTERNAL_HUMAN_BLOCKERS_ONLY"
            if passed
            else "FAIL_CLOSED_LOCAL_DEFECT_OR_ENV_BLOCKER"
        ),
        "failed_gates": failed_gates,
        "total_elapsed_s": round(time.perf_counter() - t_all, 2),
        "gates": gates,
        "external_human_blockers": ext_blockers,
        "minimal_reviewable_next_step": (
            "Review local main commits and explicitly authorize git push / external course or feed inputs (BLOCKER-01..04, BLOCKER-06); keep live orders barred until separate authorization."
            if passed
            else f"Resolve failed gate(s) {failed_gates} before claiming checkpoint completion."
        ),
    }

    if args.write_receipt:
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(json.dumps(receipt, indent=2) + "\n", encoding="utf-8")

    print(json.dumps(receipt, indent=2))
    return 0 if passed else 1


if __name__ == "__main__":
    sys.exit(main())
