# Third-Party Open-Source Notices & Attribution Manifest

Generated directly from [`Cargo.toml`](Cargo.toml), [`apps/workstation/package.json`](apps/workstation/package.json), [`services/cloudflare-mcp/package.json`](services/cloudflare-mcp/package.json), and [`research/REPO_SCORECARD.csv`](research/REPO_SCORECARD.csv).

All embedded dependencies use permissive licenses (`MIT`, `Apache-2.0`, `BSD-*`, `ISC`, `MPL-2.0`). Copyleft (`GPL`/`AGPL`) repositories are strictly excluded from core linking.

## 1. Direct Rust Workspace Dependencies (`Cargo.toml`)

| Crate | Spec | Usage |
|---|---|---|
| `aes-gcm` | `0.10` | Per-tenant AES-256-GCM envelope encryption (`crates/tenancy`) |
| `argon2` | `0.5` | Memory-hard Argon2id KDF for backup & credential hashing (`crates/audit`, `crates/tenancy`) |
| `arrow-array` | `53` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `arrow-ipc` | `53` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `arrow-schema` | `53` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `axum` | `0.7` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `base64` | `0.22` | JWT/JWKS & attestation Base64/Base64URL encoding (`crates/tenancy`, `crates/supervisor`) |
| `chacha20poly1305` | `0.10` | RFC 8439 AEAD encrypted WAL backup & restore (`crates/audit`, `crates/supervisor`) |
| `chrono` | `0.4` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `dashmap` | `6.1` | Lock-free concurrent tenant registry & quota state (`crates/supervisor`, `crates/tenancy`) |
| `ed25519-dalek` | `2.1` | Ed25519 JWKS token signing & compliance attestation packs (`crates/tenancy`, `crates/supervisor`) |
| `hex` | `0.4` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `hkdf` | `0.12` | HKDF-SHA256 tenant DEK derivation (`crates/tenancy`) |
| `hmac` | `0.12` | HS256 JWT & webhook HMAC verification (`crates/tenancy`, `crates/adapter`) |
| `parquet` | `53` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `petgraph` | `0.6` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `postgres` | `0.19` | PostgreSQL 16 live `FORCE ROW LEVEL SECURITY` & SEC 17a-4 WORM runtime driver (`crates/tenancy/src/pg_rls.rs`) |
| `proptest` | `1.5` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `quick-xml` | `0.37` | Streaming RSS 2.0 / Atom / RDF XML parser for live calendar & news feeds (`crates/market-data`) |
| `rand` | `0.8` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `rand_chacha` | `0.3` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `rayon` | `1.10` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `regex` | `1.11` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `reqwest` | `0.12` | Host-allowlisted HTTPS public feed client (`rustls-tls`, zero OpenSSL; `crates/market-data`) |
| `rusqlite` | `0.32` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `rust_decimal` | `1.36` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `rust_decimal_macros` | `1.36` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `serde` | `1.0` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `serde_json` | `1.0` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `sha2` | `0.10` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `subtle` | `2.6` | Constant-time cryptographic comparisons (`crates/tenancy`, `crates/supervisor`) |
| `thiserror` | `2.0` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `tokio` | `1.42` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `toml` | `0.8` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `tower-http` | `0.6` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `tracing` | `0.1` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `tracing-subscriber` | `0.3` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `url` | `2.5` | Strict URL, SSRF redirect & origin parsing (`crates/market-data`, `crates/supervisor`, `crates/tenancy`) |
| `uuid` | `1.11` | Core Rust workspace dependency (see `Cargo.lock` & `evidence/SBOM.cdx.json`) |
| `zeroize` | `1.8` | Automatic secret/key memory zeroing on drop (`crates/tenancy`, `crates/audit`) |
| `tauri` | `2` | Native macOS `.app`/`.dmg` desktop shell (`src-tauri/Cargo.toml`, MIT/Apache-2.0) |
| `tauri-build` | `2` | Native macOS Tauri v2 build-time bundle & capability codegen (`src-tauri/Cargo.toml`, MIT/Apache-2.0) |

## 2. Workstation UI Dependencies (`apps/workstation/package.json`)

| Package | Version | Scope |
|---|---|---|
| `@fontsource-variable/inter` | `^5.3.2` | `dependencies` |
| `lucide-react` | `^0.468.0` | `dependencies` |
| `react` | `^18.3.1` | `dependencies` |
| `react-dom` | `^18.3.1` | `dependencies` |
| `@types/react` | `^18.3.18` | `devDependencies` |
| `@types/react-dom` | `^18.3.5` | `devDependencies` |
| `@vitejs/plugin-react` | `^4.3.4` | `devDependencies` |
| `typescript` | `^5.7.2` | `devDependencies` |
| `vite` | `^6.0.5` | `devDependencies` |
| `vitest` | `^2.1.8` | `devDependencies` |

## 3. Cloudflare MCP Gateway Dependencies (`services/cloudflare-mcp/package.json`)

| Package | Version | Scope |
|---|---|---|
| `typescript` | `^5.7.2` | `devDependencies` |

## 4. Audited Upstream Adapters & Optional CLI Integrations (`research/REPO_SCORECARD.csv`)

| Project | Repository | Pinned Commit | License | Integration Boundary |
|---|---|---|---|---|
| wgpu | [gfx-rs/wgpu](https://github.com/gfx-rs/wgpu) | `a0c9d51b7b2e` | `Apache-2.0` | `ADOPT` |
| Tauri | [tauri-apps/tauri](https://github.com/tauri-apps/tauri) | `3da58562fd5b` | `Apache-2.0` | `ADOPT` |
| Lightweight Charts | [tradingview/lightweight-charts](https://github.com/tradingview/lightweight-charts) | `f095ffc36457` | `Apache-2.0` | `ADOPT_REFERENCE` |
| Hover | [promptadvisers/hover](https://github.com/promptadvisers/hover) | `cfbc3a775b2f` | `MIT` | `ADOPT_OPTIONAL_ADAPTER` |
| NVIDIA NOCA | [NVIDIA/NOCA](https://github.com/NVIDIA/NOCA) | `0807956d52a0` | `Apache-2.0` | `ADOPT_OPTIONAL_ADAPTER` |
| Apache Arrow-rs | [apache/arrow-rs](https://github.com/apache/arrow-rs) | `1ab61900ff1c` | `Apache-2.0` | `ADOPT` |
| SQLite (rusqlite) | [rusqlite/rusqlite](https://github.com/rusqlite/rusqlite) | `6b558a67e04c` | `MIT` | `ADOPT` |
| Polars | [pola-rs/polars](https://github.com/pola-rs/polars) | `09801af683a1` | `MIT` | `ADOPT_RESEARCH` |
| Rattler | [conda/rattler](https://github.com/conda/rattler) | `58c76cae6b07` | `BSD-3-Clause` | `EVALUATE` |
| DuckDB | [duckdb/duckdb](https://github.com/duckdb/duckdb) | `0a7e8df597f6` | `MIT` | `ADOPT_RESEARCH` |
| petgraph | [petgraph/petgraph](https://github.com/petgraph/petgraph) | `926546ca7a02` | `Apache-2.0` | `ADOPT` |
| Hindsight | [hindsightai/hindsight](https://github.com/hindsightai/hindsight) | `fc7ea87f381d` | `MIT` | `ADOPT_ADAPTER` |
| OpenAI Codex CLI | [openai/codex](https://github.com/openai/codex) | `f8cc658d4616` | `Apache-2.0` | `ADOPT_CLI_ADAPTER` |
| MCP Rust SDK | [modelcontextprotocol/rust-sdk](https://github.com/modelcontextprotocol/rust-sdk) | `19201edde5c1` | `MIT` | `ADOPT_REFERENCE` |
| Gemini CLI | [google-gemini/gemini-cli](https://github.com/google-gemini/gemini-cli) | `65067659da4d` | `Apache-2.0` | `ADOPT_CLI_ADAPTER` |
| Claude Code | [anthropics/claude-code](https://github.com/anthropics/claude-code) | `49394378c543` | `Proprietary-CLI` | `ADOPT_CLI_ADAPTER` |
| Ollama | [ollama/ollama](https://github.com/ollama/ollama) | `74d2531df978` | `MIT` | `ADOPT_LOCAL_FALLBACK` |
| llama.cpp | [ggml-org/llama.cpp](https://github.com/ggml-org/llama.cpp) | `5090ef2882aa` | `MIT` | `ADOPT_LOCAL_FALLBACK` |
| Vibe-Trading (Data Intelligence Lab @ HKU) | [HKUDS/Vibe-Trading](https://github.com/HKUDS/Vibe-Trading) | `e3cc15a0ad9f` | `MIT` | `ADOPT_REFERENCE` |

## 5. Adapted Open-Source Reference Notices (MIT License)

### HKUDS/Vibe-Trading — Data Intelligence Lab @ HKU

- **Upstream Repository**: [https://github.com/HKUDS/Vibe-Trading](https://github.com/HKUDS/Vibe-Trading)
- **Organization**: Data Intelligence Lab @ HKU (`HKUDS`)
- **Pinned Reference Commit**: `e3cc15a0ad9f`
- **License**: `MIT`
- **Adapted Concepts & Formulas (Clean-Room Rust Re-Engineering in Traddy)**:
  - **Options BSM/IV Surface Diagnostics**: Black-Scholes-Merton pricing/Greeks diagnostics and implied-volatility surface analytics.
  - **Portfolio Risk X-Ray & VaR Backtests**: Portfolio concentration/correlation risk x-ray and Basel VaR traffic-light backtest evaluation (`crates/risk/src/portfolio_xray.rs`).
  - **Brinson–Fachler Attribution, Carino Multi-Period Linking & Value-Only Rebalance Planner**: Exact single-period allocation/selection/interaction decomposition, second-order symmetric Carino coincidence limit linking, and zero-order dollar-conserving allocation delta proposals (`crates/risk/src/portfolio_xray.rs`).
  - **Lookahead-Banned Alpha Factor Zoo & Cost Replay**: Causal, lookahead-banned alpha factor screening with transaction-cost decay replay.
  - **Shadow Account Replay**: Behavioral shadow account replay and fee/rule-adherence drag attribution.
  - **Multi-Agent Desk Presets**: Institutional multi-agent committee presets, preset name validation, per-step attempt caps, and SHA-256 checkpoint digests (`crates/supervisor/src/vibe_desk.rs`).
  - **Scheduled Briefs & Alert Rules Outbox**: Factual, metric-grounded scheduled research playbooks, local-first `DRY_RUN_OUTBOX` alert evaluation, and linear-time secret masking (`crates/supervisor/src/vibe_desk.rs`).
  - **Stdio/HTTP MCP Design**: Tool schema and transport patterns for Traddy's Stdio and HTTP MCP interfaces.

```text
MIT License

Copyright (c) 2026 Vibe-Trading Contributors (Data Intelligence Lab @ HKU / HKUDS)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## 6. File-Level MPL-2.0 Pine Script Attribution Notice

### Order Flow Imbalance Finder By Turk (`strategies/pine/tony_suite/turk_orderflow_imbalance.pine`)

- **File**: [`strategies/pine/tony_suite/turk_orderflow_imbalance.pine`](strategies/pine/tony_suite/turk_orderflow_imbalance.pine)
- **Author / Copyright**: `© twalteur` (Tony Walteur)
- **License**: Mozilla Public License Version 2.0 (`MPL-2.0`, file-level weak copyleft; applies solely to `strategies/pine/tony_suite/turk_orderflow_imbalance.pine`)
- **Source Availability**: Full Pine Script v5 source code is distributed directly in this repository at `strategies/pine/tony_suite/turk_orderflow_imbalance.pine` with its `MPL-2.0` license header intact.

```text
This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/.
```

