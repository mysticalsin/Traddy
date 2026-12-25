# Traddy — Neon Swarm V8 Trading Intelligence Workstation

Local-first, Rust-first quantitative trading research, paper execution, and supervised manual live-order proposal workstation preserving every requirement from V1 through V8.

> **Safety & Integrity Policy:**
> - **Paper trading is the default and only automated execution mode.** `allow_automated_live_submission` is hard-locked `false`. Live mode generates expiring, manually-reviewed tickets only — never automated real-money clicks.
> - **Deterministic Risk Authority:** Missing limits fail closed (`config.example.toml`). Neither a single LLM nor multi-agent consensus can override `crates/risk::RiskGate`.
> - **No Fabricated Teachings or Metrics:** Original Sami videos, SCI originals, Wall Street Academy portal lessons, and live 2026 TradingView settings remain explicitly tracked as missing/partial in [`evidence/COURSE_COVERAGE_REPORT.md`](evidence/COURSE_COVERAGE_REPORT.md). All benchmarks transparently declare host hardware.

## Architecture Overview

- **15-Crate Rust Workspace (`crates/`):**
  - `domain` — Canonical `Decimal`/tick money, strict instrument registry (`XAUUSD`≠`GC`, `NAS100`≠`MNQ`≠`NQ`≠`QQQ`, `NASDAQ_UNRESOLVED` fails closed, `USDJPY`≠`6J` inverse), DST-aware session windows, fail-closed config.
  - `market-data` — Arrow-compatible columnar `ColumnarBars`, SHA-256 dataset hashing, quality validator, **Market Digital Twin** virtual clock (pause/seek/step/checkpoint/hidden future).
  - `indicators` — O(1) incremental EMA/SMA/ATR/VWAP, strictly causal non-repainting `CausalSwingDetector`, ICC 3-candle `FvgDetector`, level reaction classifier, wave quality metrics.
  - `strategy` — Separate-namespace `RuleRegistry` (`ICC`, `Sami`, `CueBanks`, `SCI`), ICC `WaveStateMachine` (15m body close BOS -> FVG correction -> 5m CHoCH; wick-only rejected; no wave = WAIT), independent-group `ConfluenceEngine`, Sami *La Tempête*/*Le Calme* `NewsIntelligenceEngine`, typed `StrategyIr` -> Pine Script v6 & Rust parity compiler, `StrategyEvolutionLab` (purged walk-forward, sealed holdout, BH-FDR, block-bootstrap Monte Carlo).
  - `risk` — Fail-closed `RiskGate`, ICC Sec 4.1 exact position sizing, **Funded Account Center** policy registry with mandatory V4 Topstep remote-order hard denial.
  - `replay` — Parallel Rayon event-driven simulator with realistic spread/commissions/slippage/conservative stop-first fills, TradeZella analytics, and deterministic **AI Trading Coach**.
  - `paper-broker` — SQLite WAL idempotent order state machine (`Unknown` locks account until reconciled) + expiring manual-only live proposals.
  - `memory` — **Hindsight** (`retain`, `recall`, `reflect`) adapter with 8 isolated banks, strict `as_of` zero-leakage filtering, and `petgraph` **Knowledge Graph**.
  - `inference` — Safe CLI discovery (`claude`, `codex`, `gemini`, `ollama`), Google Model Access quota-aware router (`$0.00` default incremental budget, local fallback, licensed-course exfiltration blocker), prompt-injection sanitizer, and 8+1 **Adversarial Agents Panel**.
  - `observation` & `adapter` — Verified read-only manifests for **Hover** (`promptadvisers/hover`), **NVIDIA NOCA** (`NVIDIA/NOCA`), macOS AXUI, MT4/MT5 read-only exporters, TopstepX policy lock, TradingView forward-paper alert ledger, and GrokBot MCP.
  - `audit` — SHA-256 hash-chained SQLite WAL ledger + secret redactor.
  - `supervisor` — Tokio/Axum local runtime serving `/api/*` and the built workstation UI on `http://127.0.0.1:8787`.
  - `render-bench` & `desktop` — 240 FPS (4.167 ms) LOD GPU geometry batching benchmark harness + Tauri v2 macOS shell bridge (`src-tauri/tauri.conf.json`).
- **Cloudflare Workers Authenticated MCP (`services/cloudflare-mcp/`):** 6 read tools + 4 restricted write tools, zero live-order endpoints, Web Crypto constant-time auth, tenant isolation, replay & idempotency protection, Topstep remote trigger hard denial.
- **Luxury Monochrome 12-Workspace Workstation (`apps/workstation/`):** Complete Dark (`#101010`/`#191919`/`#F5F5F5`) and Light (`#FAFAFA`/`#FFFFFF`/`#151515`) shell themes, independent recovered chart color profiles (`config/chart_profiles.json`), HiDPI Canvas multi-timeframe charts, keyboard shortcuts & `Cmd/Ctrl+K` Command Palette.

## Reproducible Build, Test & Run Instructions

```bash
# 0. One-command idempotent bootstrap & full verification
./setup.sh

# 1. Read-only hardware & CLI inventory (human-readable or JSON)
./preflight.sh
./preflight.sh --json evidence/discovery.json

# 2. Run all 15 Rust crate unit, property, security & E2E tests + Clippy
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings

# 3. Run real 240 FPS 100k-bar x 1/4/8 chart, WGSL validation & telemetry benchmarks
cargo run --release --bin traddy-render-bench -- --out evidence/benchmarks.json

# 4. Run Cloudflare Workers Authenticated JSON-RPC 2.0 MCP security & Topstep-denial tests
pnpm --dir services/cloudflare-mcp test

# 5. Build & test the 12-workspace monochrome workstation UI
pnpm --dir apps/workstation install --frozen-lockfile
pnpm --dir apps/workstation test
pnpm --dir apps/workstation build

# 6. Launch unified local workstation + Rust supervisor (paper-only default, WAL outside repo)
TRADDY_ROOT="$(pwd)" TRADDY_DATA_DIR="$HOME/.traddy_private/wal" ./target/release/traddy-supervisor
# Local API + UI binds exclusively to 127.0.0.1:8787
```

## Key Evidence & Governance Artifacts

- [`config.example.toml`](config.example.toml) & [`config.schema.json`](config.schema.json) — 9-section fail-closed configuration & Draft 2020-12 JSON Schema
- [`docs/INSTALL_AND_RECOVERY.md`](docs/INSTALL_AND_RECOVERY.md) — Setup, RFC 8439 AEAD WAL backup/restore, crash recovery & macOS Tauri v2 runbook
- [`evidence/discovery.json`](evidence/discovery.json) — Live host hardware, toolchains, CLIs, and pinned upstream commits (`hover`, `hindsight`, `NVIDIA/NOCA`, `rattler`)
- [`evidence/SOURCE_MANIFEST.json`](evidence/SOURCE_MANIFEST.json) & [`evidence/COURSE_COVERAGE_REPORT.md`](evidence/COURSE_COVERAGE_REPORT.md) — SHA-256 Drive source recovery & explicit missing-source blockers
- [`research/REPO_SCORECARD.csv`](research/REPO_SCORECARD.csv), [`research/REUSE_DECISION_MATRIX.md`](research/REUSE_DECISION_MATRIX.md) & [`evidence/OSS_BENCHMARK_COMPARISON.md`](evidence/OSS_BENCHMARK_COMPARISON.md) — Reconciled 65-repo reuse research & empirical benchmarks
- [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) & [`evidence/SBOM.cdx.json`](evidence/SBOM.cdx.json) — Attribution manifest & CycloneDX 1.5 SBOM
- [`evidence/benchmarks.json`](evidence/benchmarks.json) — Measured latency, WGSL shader validation, bounded queue, CPU/RSS & throughput benchmarks
- [`docs/REQUIREMENT_TRACEABILITY_MATRIX.md`](docs/REQUIREMENT_TRACEABILITY_MATRIX.md) — Complete V1–V8 traceability
- [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md) — STRIDE threat matrix & safety invariants
- [`docs/QUALITY_SCORECARD.md`](docs/QUALITY_SCORECARD.md) & [`evidence/QA_AUDIT_REPORT.md`](evidence/QA_AUDIT_REPORT.md) — Independent QA scorecard & remaining blockers
