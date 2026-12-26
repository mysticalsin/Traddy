#!/usr/bin/env python3
"""
Traddy Architecture Boundary & Static Safety Checker (ADR-E01 / ADR-E03).

Verifies:
  1. Acyclic workspace crate dependency DAG across all workspace crates.
  2. Strict architectural tier rules:
     - Tier 0 (traddy-domain): ZERO internal traddy-* crate dependencies.
     - Tier 1 (traddy-tenancy, traddy-market-data, traddy-indicators): only Tier 0 / Tier 1.
     - Tier 2 (traddy-audit, traddy-risk, traddy-strategy, traddy-replay,
               traddy-paper-broker, traddy-memory, traddy-inference,
               traddy-observation, traddy-adapter): only Tier <= 2.
     - Tier 3 (traddy-governance): only Tier <= 3; MUST NOT depend on supervisor/paper-broker/desktop.
     - Tier 4 (traddy-supervisor, traddy-render-bench, traddy-desktop): application layer.
     - Tier 5 (traddy-dst-harness): leaf verification driver; NO other crate may depend on it.
  3. Zero hand-rolled cryptographic primitives in production Rust sources.
  4. Zero `.unwrap()` calls in non-test production code of security/risk-critical crates
     (`crates/tenancy`, `crates/governance`, `crates/risk`).
"""

import json
import re
import sys
import tomllib
from collections import defaultdict, deque
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

TIERS = {
    "traddy-domain": 0,
    "traddy-tenancy": 1,
    "traddy-market-data": 1,
    "traddy-indicators": 1,
    "traddy-audit": 2,
    "traddy-risk": 2,
    "traddy-strategy": 2,
    "traddy-replay": 2,
    "traddy-paper-broker": 2,
    "traddy-memory": 2,
    "traddy-inference": 2,
    "traddy-observation": 2,
    "traddy-adapter": 2,
    "traddy-governance": 3,
    "traddy-supervisor": 4,
    "traddy-render-bench": 4,
    "traddy-desktop": 4,
    "traddy-dst-harness": 5,
}

FORBIDDEN_CRYPTO_PATTERNS = [
    (re.compile(r"\bfn\s+quarter_round\b"), "Hand-rolled ChaCha20 quarter_round"),
    (re.compile(r"\bfn\s+chacha20_block\b"), "Hand-rolled ChaCha20 block function"),
    (re.compile(r"\bfn\s+poly1305_mac\b"), "Hand-rolled Poly1305 MAC"),
    (re.compile(r"\bfn\s+derive_key_sha256_iter\b"), "Hand-rolled SHA-256 KDF loop"),
]

NO_UNWRAP_CRATES = [
    ROOT / "crates" / "tenancy" / "src",
    ROOT / "crates" / "governance" / "src",
    ROOT / "crates" / "risk" / "src",
]


def strip_cfg_test_tail(src: str) -> str:
    """Returns source lines prior to the first `#[cfg(test)]` module declaration."""
    idx = src.find("#[cfg(test)]")
    return src if idx == -1 else src[:idx]


def main():
    violations = []
    root_toml = tomllib.loads((ROOT / "Cargo.toml").read_text())
    members = root_toml.get("workspace", {}).get("members", [])

    graph = {}
    crate_names = set()
    for member in members:
        manifest_path = ROOT / member / "Cargo.toml"
        data = tomllib.loads(manifest_path.read_text())
        name = data["package"]["name"]
        crate_names.add(name)
        deps = []
        for dep_name in data.get("dependencies", {}).keys():
            if dep_name.startswith("traddy-"):
                deps.append(dep_name)
        graph[name] = sorted(deps)

    # 1. Check unknown crate tier assignments & tier boundaries
    for crate, deps in sorted(graph.items()):
        if crate not in TIERS:
            violations.append(f"Unclassified workspace crate in TIERS map: {crate}")
            continue
        crate_tier = TIERS[crate]
        for dep in deps:
            if dep not in TIERS:
                violations.append(f"Crate {crate} depends on unclassified crate {dep}")
                continue
            dep_tier = TIERS[dep]
            if dep == "traddy-dst-harness":
                violations.append(f"Production crate {crate} illegally depends on leaf traddy-dst-harness")
            if crate_tier == 0:
                violations.append(f"Tier 0 crate {crate} must have 0 internal deps, found {dep}")
            elif dep_tier > crate_tier:
                violations.append(
                    f"Tier inversion: {crate} (Tier {crate_tier}) depends on {dep} (Tier {dep_tier})"
                )
            if crate == "traddy-governance" and dep in (
                "traddy-supervisor",
                "traddy-paper-broker",
                "traddy-desktop",
            ):
                violations.append(f"Forbidden governance dependency: {crate} -> {dep}")

    # 2. Acyclic DAG check via Kahn's topological sort
    indegree = {c: 0 for c in crate_names}
    rev_edges = defaultdict(list)
    for c, deps in graph.items():
        for d in deps:
            if d in indegree:
                indegree[c] += 1
                rev_edges[d].append(c)
    q = deque([c for c, deg in indegree.items() if deg == 0])
    topo = []
    while q:
        u = q.popleft()
        topo.append(u)
        for v in rev_edges[u]:
            indegree[v] -= 1
            if indegree[v] == 0:
                q.append(v)
    if len(topo) != len(crate_names):
        cyclic = sorted(c for c, deg in indegree.items() if deg > 0)
        violations.append(f"Dependency cycle detected among crates: {cyclic}")

    # 3. Scan all Rust src files for forbidden hand-rolled crypto
    for rs_file in sorted((ROOT / "crates").glob("*/src/**/*.rs")):
        content = rs_file.read_text()
        for pat, desc in FORBIDDEN_CRYPTO_PATTERNS:
            if pat.search(content):
                violations.append(f"Forbidden crypto pattern ({desc}) in {rs_file.relative_to(ROOT)}")

    # 4. Scan security/risk production code for `.unwrap()`
    unwrap_re = re.compile(r"\.unwrap\s*\(")
    for src_dir in NO_UNWRAP_CRATES:
        if not src_dir.exists():
            continue
        for rs_file in sorted(src_dir.glob("**/*.rs")):
            prod = strip_cfg_test_tail(rs_file.read_text())
            for lineno, line in enumerate(prod.splitlines(), start=1):
                code = line.split("//", 1)[0]
                if unwrap_re.search(code):
                    violations.append(
                        f"Production `.unwrap()` forbidden in {rs_file.relative_to(ROOT)}:{lineno}: {line.strip()}"
                    )

    report = {
        "status": "PASSED" if not violations else "FAILED",
        "workspace_crates": len(crate_names),
        "dag_acyclic": len(topo) == len(crate_names),
        "topological_order": topo,
        "violations_count": len(violations),
        "violations": violations,
    }
    print(json.dumps(report, indent=2))
    sys.exit(0 if not violations else 1)


if __name__ == "__main__":
    main()
