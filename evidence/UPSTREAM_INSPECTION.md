# Isolated Upstream Repository Inspection Report (`UPSTREAM_INSPECTION.md`)

All three critical external integration upstreams were shallow-cloned (`--depth 1`) into isolated private staging (`/home/antigravity/.traddy_private/oss_clones/`, strictly outside Git) and source-audited directly.

## 1. Hover (`promptadvisers/hover`)
- **Pinned Commit:** `cfbc3a775b2f6aa10e6754c69a2ff5c31719b101`
- **License:** `MIT` (verified `LICENSE` & `src-rust/Cargo.toml`)
- **Actual Crate / Binary Identity:** `reflexdesk` (`v0.9.13`, Rust + Tauri v2, `src-rust/Cargo.toml`)
- **Verified Read-Only Bridge (`examples/read_status.py` & `INTEGRATIONS.md`):**
  - Invoked via stdio MCP: `<executable> mcp` (on macOS `.app/Contents/MacOS/reflexdesk`).
  - Minimal env allowlist: `RD_TEST_MCP_DIR`, `XDG_DATA_HOME`, `HOVER_DATA_DIR`.
  - Server name: `reflexdesk`; read-only capability probe tool: `status`.
  - Security invariant in upstream: *"Local bridge with both optional scopes off. The stop tool remains available. A connected client cannot change modes or answer its own approval request."*
- **Neon Swarm Integration Policy:** Strictly read-only observation with both optional desktop-action scopes OFF; never used to bypass Topstep/prop-firm restrictions or click live submit.

## 2. Hindsight (`hindsightai/hindsight`)
- **Pinned Commit:** `fc7ea87f381ddba852e4038da6d8fb1539415ec7`
- **License:** `MIT`
- **Verified Upstream HTTP REST Routes (`hindsight-api-slim/hindsight_api/api/http.py`):**
  - `POST /v1/default/banks/{bank_id}/memories` (Retain)
  - `POST /v1/default/banks/{bank_id}/memories/recall` (4-arm semantic + keyword + graph + temporal Recall)
  - `POST /v1/default/banks/{bank_id}/reflect` (Reflect)
  - `GET /v1/default/banks/{bank_id}/graph` (Memory Graph)
  - `GET /v1/default/banks/{bank_id}/memories/list` (List)
  - `POST /v1/default/banks/{bank_id}/memories/invalidate` (Invalidate)
  - `GET /v1/default/banks/{bank_id}/stats` (Bank Stats)
- **Neon Swarm Integration Policy:** `crates/memory::HindsightUpstreamContract` targets these exact routes on `http://127.0.0.1:8888`, backed by an embedded local SQLite WAL + bank-partitioned pre-tokenized hybrid lexical/128-d vector engine with strict `as_of_ms` zero-leakage filtering when the upstream daemon is offline.

## 3. NVIDIA NOCA (`NVIDIA/NOCA`)
- **Pinned Commit:** `0807956d52a0da2664259973ceb5d1e9122dd00f`
- **License:** `Apache-2.0`
- **Resolved User Reference:** *"noca"* → **NVIDIA-Labs Open Computer Agent (NOCA)** (`arXiv:2612.29645`).
- **Verified Architecture (`cmd/`, `controllers/`, `docs/cli/README.md`):**
  - Go CLI (`noca`) managing NVIDIA OpenShell sandboxes (`cmd/sandbox.go`, `cmd/guardrail.go`, `cmd/mcp_audit.go`, `cmd/mcp_auth.go`, `cmd/credentials.go`, `cmd/task.go`).
  - Isolated target controllers (`controllers/browser_controller`, `controllers/computer_controller`, `controllers/terminal_controller`, `controllers/run_macos.sh`).
- **Neon Swarm Integration Policy:** Optional isolated sandbox harness for read-only synthetic UI verification & security research only; never wired to live broker order entry.

## 4. Python vs Rust Indicator Benchmark (Section 7 Reuse Evidence)
- **Workload:** 100,000 OHLCV bars computing `EMA(8)` + `ATR(14)` + strictly causal `Swing(2,2)` + ICC 3-candle `FVG`.
- **Python 3.12 pure loop baseline:** `254.37 ms` (`393,123 bars/sec`).
- **Rust (`crates/indicators`, release):** measured alongside full suite in `BENCHMARKS.json` (sub-millisecond incremental per-bar p95 = `0.0017 ms`, confirming Rust core avoids unnecessary Python/Go hot-path boundaries).
