# Vesper — Institutional Trading Intelligence Workstation

*(Powered by the Neon Swarm V8 Rust Engine / internal `traddy-*` crates · Native Apple Silicon macOS `.dmg` & Enterprise Multi-Tenant Edition)*

Local-first and banking-grade multi-tenant quantitative trading research, paper execution, risk & options analytics, and institutional governance workstation preserving every requirement from V1 through V8 plus Enterprise SaaS/On-Prem multi-tenancy.

> **Safety & Integrity Policy:**
> - **Paper-only mode is structurally enforced.** `allow_automated_live_submission` is hard-locked `false`, live order execution is structurally barred off MCP (`-32601`), and portfolio rebalancing is strictly value-only (`value_only_proposal: true`, `executes_orders: false`). Live mode cannot submit automated real-money orders.
> - **Deterministic Risk Authority:** Missing limits fail closed (`config.example.toml`). Neither a single LLM nor multi-agent consensus can override `crates/risk::RiskGate`.
> - **No Fabricated Teachings or Metrics:** Original Sami videos, SCI originals, Wall Street Academy portal lessons, and live 2026 TradingView settings remain explicitly tracked as missing/partial in [`evidence/COURSE_COVERAGE_REPORT.md`](evidence/COURSE_COVERAGE_REPORT.md). All benchmarks transparently declare host hardware.

## Architecture Overview

- **18-Crate Rust Workspace (`crates/`):**
  - `domain` — Canonical `Decimal`/tick money, strict instrument registry (`XAUUSD`≠`GC`, `NAS100`≠`MNQ`≠`NQ`≠`QQQ`, `NASDAQ_UNRESOLVED` fails closed, `USDJPY`≠`6J` inverse), DST-aware session windows, tenant & deployment mode types (`DesktopLocal`, `SaasPooled`, `SaasSilo`, `OnPremAirGapped`), fail-closed config.
  - `tenancy` — Multi-tenant AuthN/AuthZ (Ed25519 JWKS + HS256 JWT + `trd_` API keys), RBAC, Four-Eyes Maker-Checker Separation of Duties, RFC 7643/7644 SCIM 2.0 provisioning, per-tenant HKDF envelope KMS, tenant lifecycle FSM, feature flags & quotas, plus production **PostgreSQL 16 `FORCE ROW LEVEL SECURITY`** & SEC 17a-4(f) WORM Legal Hold runtime (`pg_rls.rs`).
  - `governance` — Deterministic policy enforcement, institutional compliance guardrails, and rule-lifecycle governance checks.
  - `market-data` — Apache Arrow IPC & Parquet Snappy columnar bars (`ColumnarBars`), sandboxed read-only SQL analytics, SHA-256 dataset hashing, quality validator, **Market Digital Twin** virtual clock (pause/seek/step/checkpoint/hidden future).
  - `indicators` — O(1) incremental EMA/SMA/ATR/VWAP, strictly causal non-repainting `CausalSwingDetector`, ICC 3-candle `FvgDetector`, level reaction classifier, wave quality metrics, and microstructure footprint analytics.
  - `strategy` — Separate-namespace `RuleRegistry` (`ICC`, `Sami`, `CueBanks`, `SCI`), ICC `WaveStateMachine`, independent-group `ConfluenceEngine`, Sami *La Tempête*/*Le Calme* `NewsIntelligenceEngine`, typed `StrategyIr` -> Pine Script v6 & Rust parity compiler, `StrategyEvolutionLab` (purged walk-forward, sealed holdout, DSR, CSCV PBO, BH-FDR, block-bootstrap Monte Carlo), plus **European BSM Multi-Leg Options & No-Arbitrage IV Surface Diagnostics**, **16-Factor Lookahead-Banned Alpha Zoo**, **Shared-Date Strategy Compare & Decay Scanner**, and **Shadow Account ICC Replay**.
  - `risk` — Fail-closed `RiskGate`, ICC Sec 4.1 exact position sizing, **Funded Account Center** policy registry (mandatory V4 Topstep remote-order hard denial), **Portfolio Risk X-Ray** (Euler marginal risk contributions, VaR/CVaR, Ulcer/Pain Index, Kupiec/Christoffersen/Basel Traffic Light, Correlation Regimes), **Brinson–Fachler & Carino Multi-Period Attribution**, and **Deterministic Value-Only Portfolio Rebalance Planner** (`executes_orders: false`).
  - `replay` — Parallel Rayon event-driven simulator with realistic spread/commissions/slippage/conservative stop-first fills, TradeZella analytics, and deterministic **AI Trading Coach**.
  - `paper-broker` — SQLite WAL idempotent order state machine (`Unknown` locks account until reconciled) + expiring manual-only live proposals.
  - `memory` — **Hindsight v2.0.0** (`retain`, `recall`, `reflect`) adapter with 8 isolated banks, strict `as_of` zero-leakage filtering, and `petgraph` 11-entity ACL **Knowledge Graph**.
  - `inference` — Safe CLI discovery (`claude`, `codex`, `gemini`, `ollama`), Google Model Access quota-aware router (`$0.00` default incremental budget, local fallback, licensed-course exfiltration blocker), prompt-injection sanitizer, and 8+1 **Adversarial Agents Panel**.
  - `observation` & `adapter` — Verified read-only manifests for **Hover** (`promptadvisers/hover`), **NVIDIA NOCA** (`NVIDIA/NOCA`), macOS AXUI, MT4/MT5 read-only exporters, TopstepX policy lock, TradingView forward-paper alert ledger, and GrokBot MCP.
  - `audit` — SHA-256 hash-chained SQLite WAL ledger, SIEM export, Ed25519 compliance attestation packs & secret redactor.
  - `supervisor` — Tokio/Axum multi-tenant runtime (`traddy-supervisor`) serving 45+ documented OpenAPI 3.1.0 endpoints (`/api/*`, `/api/openapi.json`, `/.well-known/jwks.json`, `/metrics`, WebSockets with short-lived tickets), 6 Multi-Agent Desk Committees, 5 Research Playbooks, secret-masked `DRY_RUN_OUTBOX`, read-only DLP-redacted Traddy Copilot, and the native zero-API-key **26-tool `traddy-mcp`** binary (`--transport stdio|http`, live orders barred `-32601`).
  - `dst-harness` — 10,000-seed deterministic simulation testing (DST) chaos engine, 1,000-scenario degenerate stress suite, and exhaustive Rust BFS state-space verifier.
  - `render-bench` & `desktop` — 240 FPS (4.167 ms) LOD GPU geometry batching benchmark harness + Tauri v2 macOS shell bridge (`src-tauri/tauri.conf.json`).
- **Cloudflare Workers Authenticated MCP (`services/cloudflare-mcp/`):** 6 read tools + 4 restricted write tools, zero live-order endpoints, Web Crypto constant-time auth, tenant isolation, replay & idempotency protection, Topstep remote trigger hard denial.
- **Agently Monochrome 14-Workspace Workstation (`apps/workstation/`):** Complete Dark (`#101010`/`#191919`/`#F5F5F5`) and Light (`#FAFAFA`/`#FFFFFF`/`#151515`) shell themes, independent recovered chart color profiles (`config/chart_profiles.json`), pooled WebGL2 multi-timeframe charts, `Risk & Options` (`R`), `Enterprise Governance` (`G`), `Cmd/Ctrl+J` Read-Only Copilot Drawer, `Cmd/Ctrl+K` Command Palette, Backtest fill filters, and OWASP formula-injection-safe CSV/JSON exports.

## Reproducible Build, Test & Run Instructions

```bash
# 0. One-command idempotent bootstrap & full verification
./setup.sh

# 1. Self-sufficient, fail-closed revision-bound checkpoint gate (all 10 gates)
python3 scripts/traddy_checkpoint_gate.py --mode full --verify-claims --write-receipt

# 2. Run all 18 Rust crate unit, property, PG16 FORCE RLS, security & MCP tests + strict Clippy
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked

# 3. Run Formal Verification Fortress (10k-seed DST, Z3 SMT 6/6 proofs, 20/20 Tier-1 mutation gate)
cargo run --release --locked -p traddy-dst-harness -- --seeds 10000 --degenerate 1000 --out-dir evidence
python3 formal/z3/verify_enterprise_invariants.py
python3 scripts/run_mutation_gate.py

# 4. Run 240 FPS render benchmark (Linux & native Apple Silicon macOS)
cargo run --release --locked -p traddy-render-bench -- --out evidence/benchmarks.json

# 5. Build & test the 14-workspace Agently workstation UI & Cloudflare MCP Worker
pnpm --dir apps/workstation install --frozen-lockfile
pnpm --dir apps/workstation exec tsc --noEmit && pnpm --dir apps/workstation test && pnpm --dir apps/workstation build
pnpm --dir services/cloudflare-mcp install --frozen-lockfile && pnpm --dir services/cloudflare-mcp test

# 6. Build release supervisor + native 26-tool traddy-mcp binary
cargo build --release --locked -p traddy-supervisor --bin traddy-supervisor --bin traddy-mcp

# 7. Launch unified local workstation + Rust supervisor (paper-only default, WAL outside repo)
TRADDY_ROOT="$(pwd)" TRADDY_DATA_DIR="$HOME/.traddy_private/wal" ./target/release/traddy-supervisor
# Local API + UI binds exclusively to 127.0.0.1:8787 (OpenAPI 3.1.0 at /api/openapi.json)

# 8. Optional: Run native zero-API-key MCP server (stdio or HTTP /mcp; live orders barred -32601)
TRADDY_ROOT="$(pwd)" ./target/release/traddy-mcp --transport stdio
```

## CI & Container Assurance

- **GitHub Actions (`.github/workflows/ci.yml`):** 5 parallel/staged jobs verified green on `main`:
  1. `rust-core-and-db-gates` (`ubuntu-24.04`, Rust `1.101.0`, Architecture DAG checker, Clippy `-D warnings`, workspace + live PG16 `FORCE RLS` + SQLite `EXPLAIN QUERY PLAN` + 26-tool `traddy-mcp` smoke check).
  2. `verification-fortress` (10k-seed DST + 1k degenerate stress + Z3 SMT `6/6 PROVED_UNSAT` + `20/20` Tier-1 mutation kill gate).
  3. `frontend-and-mcp` (14-workspace Workstation `tsc`, Vitest, Vite production build + Cloudflare MCP Worker tests).
  4. `macos-apple-silicon` (native `macos-latest` Apple Silicon Clippy, core & supervisor tests, native render bench, release `traddy-supervisor` + `traddy-mcp` smoke check).
  5. `docker-layer-cache-build` (multi-stage BuildKit distroless image bundling both `traddy-supervisor` and `traddy-mcp`, fail-closed `saas_pooled` boot test, and distroless MCP live-order bar test).

## Key Evidence & Governance Artifacts

- [`docs/openapi.json`](docs/openapi.json) — Checked-in OpenAPI 3.1.0 specification locked by structural parity test against `GET /api/openapi.json`
- [`config.example.toml`](config.example.toml) & [`config.schema.json`](config.schema.json) — 9-section fail-closed configuration & Draft 2020-12 JSON Schema
- [`docs/INSTALL_AND_RECOVERY.md`](docs/INSTALL_AND_RECOVERY.md) — Setup, RFC 8439 AEAD WAL backup/restore, crash recovery & macOS Tauri v2 runbook
- [`evidence/checkpoint_receipt.json`](evidence/checkpoint_receipt.json) — Latest fail-closed revision-bound checkpoint gate receipt
- [`evidence/discovery.json`](evidence/discovery.json) — Live host hardware, toolchains, CLIs, and pinned upstream commits
- [`evidence/SOURCE_MANIFEST.json`](evidence/SOURCE_MANIFEST.json) & [`evidence/COURSE_COVERAGE_REPORT.md`](evidence/COURSE_COVERAGE_REPORT.md) — SHA-256 Drive source recovery & explicit missing-source blockers
- [`research/REPO_SCORECARD.csv`](research/REPO_SCORECARD.csv), [`research/REUSE_DECISION_MATRIX.md`](research/REUSE_DECISION_MATRIX.md) & [`evidence/OSS_BENCHMARK_COMPARISON.md`](evidence/OSS_BENCHMARK_COMPARISON.md) — Reconciled 65-repo reuse research & empirical benchmarks
- [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) & [`evidence/SBOM.cdx.json`](evidence/SBOM.cdx.json) — Attribution manifest (incl. MIT `HKUDS/Vibe-Trading`) & CycloneDX 1.5 SBOM (`363` components)
- [`evidence/benchmarks.json`](evidence/benchmarks.json) — Measured latency, WGSL shader validation, bounded queue, CPU/RSS & throughput benchmarks
- [`docs/REQUIREMENT_TRACEABILITY_MATRIX.md`](docs/REQUIREMENT_TRACEABILITY_MATRIX.md) & [`docs/DATABASE_QUERY_AUDIT.md`](docs/DATABASE_QUERY_AUDIT.md) — Complete V1–V8 + Enterprise traceability & DB index audit
- [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md) & [`docs/ONTOLOGICAL_AUDIT.md`](docs/ONTOLOGICAL_AUDIT.md) — STRIDE threat matrix, safety invariants & ontological audit
- [`docs/QUALITY_SCORECARD.md`](docs/QUALITY_SCORECARD.md) & [`evidence/QA_AUDIT_REPORT.md`](evidence/QA_AUDIT_REPORT.md) — Independent QA scorecard & remaining external blockers
