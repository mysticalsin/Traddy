# Open-Source Reuse Research & Architecture Decision Matrix (65 Repositories)

All category counts, SPDX licenses, URLs, decisions, and benchmark rationales below are **programmatically reconciled** against [`research/REPO_SCORECARD.csv`](REPO_SCORECARD.csv).

## 1. Reconciled Category Coverage

| V8 Category | Required Min | Audited | Adopted / Adapters / Evaluated | License Vetoes |
|---|---:|---:|---|---:|
| Trading/Backtesting | 20 | 20 | Reference benchmarks only (`NautilusTrader`, `Barter-rs`, `HftBacktest`, `vectorbt`) (0) | 5 |
| Quantitative | 10 | 10 | Reference benchmarks only (`QuantStats`, `Riskfolio-Lib`, `Qlib`, `TA-Lib`) (0) | 0 |
| Charting | 5 | 7 | `wgpu`, `Tauri`, `Lightweight Charts` (3) | 0 |
| Journal/Replay | 5 | 5 | Deferred reference (`Portfolio Performance`); custom Rust journal/replay chosen after 4 copyleft vetoes (0) | 4 |
| Orchestration | 5 | 6 | `OpenAI Codex CLI`, `MCP Rust SDK`, `Gemini CLI`, `Claude Code`, `Ollama`, `llama.cpp` (6) | 0 |
| Memory/Graph | 5 | 5 | `petgraph`, `Hindsight` (2) | 0 |
| Computer Interaction | 5 | 5 | `Hover`, `NVIDIA NOCA` (2) | 1 |
| Data Infrastructure | 5 | 7 | `Apache Arrow-rs`, `SQLite (rusqlite)`, `Polars`, `Rattler`, `DuckDB` (5) | 0 |
| **Total** | **60** | **65** | **18 Adopted / Adapters / Evaluated** | **10** |

## 2. Per-Subsystem Multi-Candidate Comparison (>=2 Candidates Evaluated per Subsystem)

| Subsystem | Candidate A (Selected) | Candidate B (Runner-Up) | Candidate C (Reference/Vetoed) | Decision Rationale |
|---|---|---|---|---|
| **Core Backtesting & Risk** | Custom Rust (`crates/replay` + `rayon`) | `barter-rs/barter-rs` (MIT, Rust) | `nautechsystems/nautilus_trader` (LGPL-3.0) | Custom Rayon Rust core avoids LGPL linking and gives exact ICC 15m/5m causal state machine + conservative stop-first fills at >150k bars/s. |
| **Columnar Market Storage** | `apache/arrow-rs` + `parquet` (Apache-2.0, Rust) | `apache/datafusion` (Apache-2.0, Rust) | `questdb/questdb` (Apache-2.0, Java) | `arrow-rs` + Snappy Parquet provides zero-copy DuckDB/Polars interchange without adding a database daemon or JVM boundary. |
| **Historical SQL Analytics** | `duckdb/duckdb` (MIT) + embedded SQL over Parquet | `pola-rs/polars` (MIT, Rust) | `apache/datafusion` (Apache-2.0) | Exported Snappy Parquet feeds native `duckdb` CLI when present and embedded read-only SQL fallback everywhere with zero lookahead. |
| **Charting & 240 FPS Pipeline** | `gfx-rs/wgpu` WGSL + HiDPI Canvas (`crates/render-bench`) | `tradingview/lightweight-charts` (Apache-2.0, TS) | `linebender/vello` (Apache-2.0, Rust) | Custom 32-byte `GpuCandleInstance` WGSL shader + HiDPI Canvas gives deterministic multi-pane overlays, recovered 13-level Fibs, and zero DOM lock-in. |
| **Desktop Shell** | `tauri-apps/tauri` v2 (Apache-2.0/MIT, Rust) | `emilk/egui` (MIT/Apache-2.0, Rust) | Electron (excluded for RAM/RSS bloat) | Tauri v2 pairs native macOS WebView with embedded loopback Rust supervisor at <80 MB RSS. |
| **Persistent Agent Memory** | `hindsightai/hindsight` (MIT) + `rusqlite` WAL fallback | `lancedb/lancedb` (Apache-2.0, Rust) | `qdrant/qdrant` (Apache-2.0, Rust) | Hindsight 8-bank `retain`/`recall`/`reflect` contract + strict `as_of_ms` zero-leakage works offline in <0.5 ms and syncs upstream on `:8888`. |
| **Knowledge Graph** | `petgraph/petgraph` (MIT/Apache-2.0, Rust) | `getzep/graphiti` (Apache-2.0, Python) | Neo4j (excluded daemon) | Deterministic 11-entity Rust `petgraph` executes reverse-BFS provenance + ACL filtering in <0.1 ms with zero external runtime. |
| **UI Observation (Read-Only)** | W3C ARIA + `promptadvisers/hover` (MIT, Rust) | `NVIDIA/NOCA` (Apache-2.0, Go/Python) | `mediar-ai/screenpipe` (Vetoed license) | Semantic accessibility tree + sandboxed stdio `HoverReadOnlyAdapter` + `NocaReadOnlySandboxAdapter` verified for cross-adapter parity; live submit clicks permanently disabled. |
| **Local AI & CLI Routing** | `ollama` (MIT) + `llama.cpp` (MIT) + `gemini`/`codex`/`claude` CLIs | `openai/codex` (Apache-2.0) | `google-gemini/gemini-cli` (Apache-2.0) | Multi-provider quota-aware router defaults to `$0.00` incremental API budget with zero-outbound `LocalOnly` mode and course exfiltration blocking. |
| **Environment & Package Mgmt** | `cargo` + `pnpm` + `conda/rattler` (evaluated for Python quant env) | `uv` (Astral, Rust) | R `rattle` GUI (disambiguated & rejected) | Clarified "Rattle" -> `conda/rattler` (BSD-3-Clause Rust conda resolver powering `pixi`). Core runtime stays pure `cargo` + `pnpm`; `rattler`/`pixi` is recommended for optional offline Python/Polars/DuckDB notebooks. |

## 3. Weighting, License Veto & Minimal Stack Policy

- **Formula:** `0.30 × Fit + 0.25 × Correctness + 0.20 × Maintenance/Security + 0.15 × Integration Effort + 0.10 × Performance`.
- **License Gate:** Copyleft (`GPL-*`, `AGPL-*`) and mixed/proprietary licenses are vetoed from direct embedding in the permissive Rust core (`VETO_LICENSE`); user-installed CLIs (`claude`, `codex`, `gemini`) run strictly as opt-in constrained subprocesses.
- **Language Boundaries:** Rust is the sole hot-path language. Go is NOT introduced into core services because Rust Tokio/Axum + Rayon eliminates IPC/FFI boundaries (Go remains scoped solely to upstream `NVIDIA/NOCA` if deployed). TypeScript is restricted strictly to `services/cloudflare-mcp` (Workers) and `apps/workstation` (UI).
