# Open-Source Reuse Research & Architecture Decision Matrix (65 Repositories)

Full scored table with live-verified GitHub commit SHAs, SPDX licenses, star counts, push dates, weighted scores, and integration estimates is in [`research/REPO_SCORECARD.csv`](REPO_SCORECARD.csv).

## 1. Category Coverage (65 Candidates Verified via GitHub API, 0 Errors)

| V8 Category | Required Min | Audited | Adopted / Adapters | License Vetoes |
|---|---:|---:|---:|---:|
| Trading & Backtesting | 20 | 20 | Reference benchmarks (`NautilusTrader`, `Barter-rs`, `HftBacktest`) | 8 (GPL/AGPL/LGPL/NOASSERTION) |
| Quantitative & Analytics | 10 | 10 | Reference (`QuantStats`, `Empyrical`, `ta-rs`) | 2 |
| Charting & GPU Rendering | 5 | 7 | `wgpu`, `Tauri`, `Lightweight Charts` (ref) + custom 240 FPS renderer | 0 |
| Journal & Replay | 5 | 5 | Reference (`Eleven-Trading/TradeNote`, `Flowsurface`); verified `ElektraInitiative/TradeNote` returns HTTP 404 | 2 |
| Orchestration & Model Access | 5 | 6 | `Gemini CLI`, `Codex CLI`, `Claude Code`, `Ollama`, `llama.cpp`, `MCP Rust SDK` | 1 (custom/NOASSERTION CLI binaries invoked only as isolated subprocesses) |
| Memory & Knowledge Graph | 5 | 5 | `hindsightai/hindsight` (MIT, 76k★), `petgraph` (MIT/Apache-2.0) | 0 |
| Computer Interaction | 5 | 5 | `promptadvisers/hover` (MIT), `NVIDIA/NOCA` (Apache-2.0) | 0 |
| Data Infrastructure & Packaging | 5 | 7 | `apache/arrow-rs`, `rusqlite`, `pola-rs/polars` (research), `duckdb` (research), `conda/rattler` (eval) | 0 |
| **Total** | **60** | **65** | **18 Adopted / Adapters / Research** | **13 License Vetoes** |

## 2. Weighting & License Veto Policy

Score = `0.30 × Fit + 0.25 × Correctness + 0.20 × Maintenance/Security + 0.15 × Integration Effort + 0.10 × Performance`.
Copyleft (`GPL-*`, `AGPL-*`), `SSPL-*`, or unverified (`NOASSERTION`/`UNKNOWN`) repositories are **vetoed** from direct embedding in the permissive Rust core (`VETO_LICENSE`), and kept strictly as methodology/benchmark references or isolated external subprocesses where user-installed.

## 3. Minimal Coherent Selected Stack & Language Boundaries

- **Rust (Default Core — Zero Unnecessary Language Boundaries):** `domain`, `market-data` (Arrow-compatible columnar buffers + SQLite WAL), `indicators`, `strategy`, `risk`, `replay`, `paper-broker`, `memory` (Hindsight HTTP + local SQLite/FTS5/vector + `petgraph` KG), `inference` (CLI router + Adversarial Panel), `observation`, `adapter`, `audit`, `supervisor` (`axum`/`tokio`), `render-bench` (wgpu-ready geometry batcher/LOD), `desktop` (Tauri v2).
- **Go:** **Not added to core hot path** — benchmarks show Rust natively handles both sub-millisecond market analytics and concurrent Tokio/Axum services without FFI/IPC serialization overhead. Go is scoped exclusively to upstream `NVIDIA/NOCA` if/when deployed as an isolated external sandbox controller.
- **Rattler (`conda/rattler`) Clarification:** Clarified user's mention of "Rattle": `conda/rattler` (Rust-native BSD-3-Clause package/environment manager powering `pixi`) is evaluated for reproducible offline Python/DuckDB/Polars quantitative research environments — **not** R's legacy `rattle` GUI and **not** a Rust replacement.
- **TypeScript:** Strictly scoped to two natural boundary surfaces: (1) Cloudflare Workers Authenticated MCP Gateway (`services/cloudflare-mcp`), and (2) Monochrome 12-Workspace Workstation UI (`apps/workstation`) hosted in browser or Tauri webview.
- **Pine Script v6:** TradingView validation parity scripts (`strategies/pine/`).
