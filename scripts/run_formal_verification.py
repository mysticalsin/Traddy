#!/usr/bin/env python3
"""
Executes Traddy's Formal Verification Suite (ADR-E07 / Acceptance Gate 7):
  1. Official TLA+ Model Checking via Java 21 + tlc2.TLC on all 4 specs in formal/tla/
  2. Z3 SMT theorem proving via formal/z3/verify_enterprise_invariants.py
  3. Optional merge of Rust exhaustive BFS model checker output if present
Writes structured report to evidence/formal_verification.json.
"""

import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TLA_DIR = ROOT / "formal" / "tla"
Z3_SCRIPT = ROOT / "formal" / "z3" / "verify_enterprise_invariants.py"
EVIDENCE_OUT = ROOT / "evidence" / "formal_verification.json"

DEFAULT_TLA_JAR = os.environ.get(
    "TLA2TOOLS_JAR",
    "/home/antigravity/.traddy_private/tools/tla2tools.jar",
)

TLA_SPECS = [
    ("PaperOrderFsm", "PaperOrderFsm.tla", "PaperOrderFsm.cfg"),
    ("MakerCheckerSoD", "MakerCheckerSoD.tla", "MakerCheckerSoD.cfg"),
    ("LegalHoldAuditWorm", "LegalHoldAuditWorm.tla", "LegalHoldAuditWorm.cfg"),
    ("TenantIsolation", "TenantIsolation.tla", "TenantIsolation.cfg"),
]


def run_tlc_spec(name: str, tla_file: str, cfg_file: str, jar_path: str):
    meta_dir = tempfile.mkdtemp(prefix=f"traddy_tlc_{name}_")
    t0 = time.perf_counter()
    try:
        cmd = [
            "java",
            "-XX:+UseParallelGC",
            "-cp",
            jar_path,
            "tlc2.TLC",
            "-deadlock",
            "-workers",
            "auto",
            "-metadir",
            meta_dir,
            "-config",
            str(TLA_DIR / cfg_file),
            str(TLA_DIR / tla_file),
        ]
        proc = subprocess.run(
            cmd,
            cwd=str(TLA_DIR),
            capture_output=True,
            text=True,
            timeout=120,
        )
        elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 2)
        out = proc.stdout + "\n" + proc.stderr
        ok = (
            proc.returncode == 0
            and "Model checking completed. No error has been found." in out
        )
        m_states = re.search(
            r"(\d+)\s+states generated,\s+(\d+)\s+distinct states found", out
        )
        m_depth = re.search(r"depth of the complete state graph search is (\d+)", out)
        return {
            "spec": name,
            "tla_file": f"formal/tla/{tla_file}",
            "cfg_file": f"formal/tla/{cfg_file}",
            "status": "PASSED" if ok else "FAILED",
            "returncode": proc.returncode,
            "states_generated": int(m_states.group(1)) if m_states else 0,
            "distinct_states": int(m_states.group(2)) if m_states else 0,
            "search_depth": int(m_depth.group(1)) if m_depth else 0,
            "elapsed_ms": elapsed_ms,
            "error_excerpt": None if ok else out[-1500:],
        }
    finally:
        shutil.rmtree(meta_dir, ignore_errors=True)


def run_z3_suite():
    t0 = time.perf_counter()
    proc = subprocess.run(
        [sys.executable, str(Z3_SCRIPT)],
        cwd=str(ROOT),
        capture_output=True,
        text=True,
        timeout=60,
    )
    elapsed_ms = round((time.perf_counter() - t0) * 1000.0, 2)
    if proc.returncode != 0:
        return {
            "all_proved": False,
            "elapsed_ms": elapsed_ms,
            "error": proc.stderr or proc.stdout,
        }
    data = json.loads(proc.stdout)
    data["total_elapsed_ms"] = elapsed_ms
    return data


def main():
    if not Path(DEFAULT_TLA_JAR).exists():
        print(f"ERROR: tla2tools.jar not found at {DEFAULT_TLA_JAR}", file=sys.stderr)
        sys.exit(2)

    tlc_results = [
        run_tlc_spec(name, tla, cfg, DEFAULT_TLA_JAR)
        for name, tla, cfg in TLA_SPECS
    ]
    z3_result = run_z3_suite()

    bfs_path = ROOT / "evidence" / "bfs_model_checker.json"
    bfs_result = json.loads(bfs_path.read_text()) if bfs_path.exists() else None

    all_tlc_ok = all(r["status"] == "PASSED" for r in tlc_results)
    all_z3_ok = bool(z3_result.get("all_proved"))
    all_bfs_ok = True if bfs_result is None else bool(bfs_result.get("all_passed"))
    overall_passed = all_tlc_ok and all_z3_ok and all_bfs_ok

    report = {
        "generated_at_utc": datetime.now(timezone.utc).isoformat(),
        "overall_status": "PASSED" if overall_passed else "FAILED",
        "tla_tlc": {
            "all_passed": all_tlc_ok,
            "specs_passed": sum(1 for r in tlc_results if r["status"] == "PASSED"),
            "specs_total": len(tlc_results),
            "total_states_generated": sum(r["states_generated"] for r in tlc_results),
            "total_distinct_states": sum(r["distinct_states"] for r in tlc_results),
            "specs": tlc_results,
        },
        "z3_smt": z3_result,
        "rust_bfs_mirror": bfs_result,
    }

    EVIDENCE_OUT.parent.mkdir(parents=True, exist_ok=True)
    EVIDENCE_OUT.write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))
    sys.exit(0 if overall_passed else 1)


if __name__ == "__main__":
    main()
