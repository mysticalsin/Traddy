# Neon Swarm V8 Enterprise — System Architecture

## 1. High-Level Multi-Tenant Enterprise Dataflow & Fail-Closed Authority Boundaries

```mermaid
flowchart LR
  subgraph Perimeter["Enterprise Security & Multi-Tenant Perimeter (crates/tenancy + crates/governance)"]
    AUTH["AuthN/AuthZ + Live Revocation<br/>(HS256/Ed25519 JWT, SHA-256 API Keys,<br/>Single-Use WS ?ticket=, Close 4401)"]
    TEN["Tenant Directory & GCRA Quota<br/>(DesktopLocal / SaasPooled / SaasSilo /<br/>OnPremAirGapped, Pinning, 429 Retry-After)"]
    KMS["Envelope KMS (AES-256-GCM AAD)<br/>(TENANT_DATA vs REGULATORY_AUDIT Split)"]
    GOV["Four-Eyes Maker-Checker & Legal Holds<br/>(TOCTOU SHA-256 + SoD, SEC 17a-4 WORM,<br/>Ed25519 Attestation, SIEM CEF/ECS)"]
  end

  subgraph Core["Rust High-Performance Core (18-Crate Acyclic DAG, Tokio Bounded Channels)"]
    MSE["Market State Engine<br/>(Incremental O(1) Features)"]
    WAVE["Wave State Machine<br/>(15m BOS -> FVG -> 5m CHoCH)"]
    CONF["Confluence & News Engine<br/>(6 Independent Evidence Groups)"]
    ADV["Adversarial Panel (8+1)<br/>(Blinded Debate -> Causal Calibration)"]
    RISK["Authoritative Risk Gate<br/>(Fail-Closed + Funded Policies)"]
  end

  subgraph Exec["Tenant-Isolated Execution & Persistence (Paper Default / Manual Live Only)"]
    PAPER["Tenant-Scoped Paper Broker<br/>(Atomic SQLite WAL Tx + Composite PKs)"]
    PROP["Manual Live Proposal<br/>(Expiring Ticket — Never Auto-Clicked)"]
    AUDIT["Immutable Hash-Chained Audit Ledger<br/>(Ed25519 WORM + JSON-Safe DLP Redactor)"]
    MEM["Tenant-Isolated Hindsight Memory + KG<br/>(8 Banks, Strict as-of Filter, Public-Default ACL)"]
    PG["PostgreSQL 16 Blueprints<br/>(deploy/postgres/0001..0003 FORCE RLS)"]
  end

  subgraph Surfaces["Decoupled Rendering, Cloud MCP & Enterprise Packaging"]
    UI["Monochrome Workstation<br/>(13 Workspaces incl. Enterprise Ops + 240 FPS LOD)"]
    MCP["Cloudflare Workers MCP<br/>(Pre-DO BOLA/Auth, DO SQLite, Batched D1)"]
    OPS["Distroless Containers, Helm & Air-Gap<br/>(5-Stage BuildKit 64.48 MB, StatefulSet, NetPol)"]
  end

  AUTH --> TEN --> MSE
  TEN --> GOV
  KMS --> AUDIT
  MSE --> WAVE --> CONF --> ADV --> RISK
  RISK -->|Approved Paper| PAPER --> AUDIT
  RISK -->|Reviewed Ticket| PROP --> AUDIT
  RISK -->|Veto / WAIT| AUDIT
  PAPER --> MEM
  AUDIT --> UI
  GOV --> UI
  MSE --> UI
  MEM --> MCP
  OPS -.-> Perimeter
```

## 2. Independent Thread & Scheduling Isolation (240 FPS Standard)

To sustain a `4.167 ms` frame budget on 240 Hz displays without frame drops during heavy background research:
1. **Render Thread:** Pure presentation & GPU/Canvas LOD geometry batching (`crates/render-bench` + `apps/workstation` Canvas2D/WGSL layer) reading lock-free viewport snapshots (`0.0704 ms` p95 `4×100k` concurrent LOD, `0` drops).
2. **Market Ingestion & Incremental Analysis Thread(s):** O(1) incremental indicators (`2.25M bars/s`), causal swing updates, and `MarketStateSnapshot` emission (`0.0007 ms` p95 incremental update).
3. **Parallel Backtest / Evolution Pool:** Bounded Rayon worker pool executing walk-forward sweeps, Monte Carlo bootstraps, and ablations off the UI/hot path (`94,674` experiments/hr).
4. **Asynchronous Inference & CLI Pool:** Quota-aware subprocess/local-model router with strict timeouts, circuit breakers, and `\$0` default incremental budget; deterministic fast path skips LLM calls whenever structural/wave/risk prerequisites fail.

## 3. Cargo Workspace Layout (18 Acyclic Crates — Verified by `scripts/check_architecture_boundaries.py`)

- `crates/domain` — Refined domain types (`ValidSymbol`, `PositiveDecimal`, `StrictRiskLimits`), monetary `Decimal`/ticks, canonical instruments, session/DST calendars, `config.schema.json` parity.
- `crates/tenancy` — `TenantId`, `DeploymentMode`, `RequestContext`, HS256 + Ed25519 `kid`-aware JWKS rotation (`JwksKeyRing`), RFC 7643/7644 SCIM 2.0 Users/Groups (`identity.rs`) with immediate principal revocation, SHA-256 scoped API key AuthN, RBAC/ABAC, live revocation & single-use WS tickets, GCRA per-tenant rate limiter, AES-256-GCM AAD envelope KMS with GDPR crypto-shred split, `TenantDirectory`, and live PostgreSQL 16 `FORCE ROW LEVEL SECURITY` + WORM runtime driver (`pg_rls.rs`).
- `crates/governance` — Four-Eyes Maker-Checker workflow (`TOCTOU` canonical SHA-256 + `resource_version` + SoD + single-use execution), SEC 17a-4(f) Legal Holds, Ed25519 WORM compliance attestation packs, SIEM CEF/ECS outbox, guarded feature flags.
- `crates/market-data` — Columnar Arrow/Parquet/`TRDYCOL2` storage, data quality validation, Market Digital Twin virtual clock.
- `crates/indicators` — Incremental O(1) indicators, causal pivots, FVG detector, level reaction, wave quality metrics, and causal 20-bar OHLCV microstructure footprint (`CVD`, `POC`/`VAH`/`VAL`, diagonal imbalances, absorption, `VPIN` stamped `RESEARCH_HYPOTHESIS`).
- `crates/strategy` — Course-grounded rule cards, Wave FSM, Confluence Engine, News Event Study (honest `Option<f64>` M1 returns), Strategy IDE IR/Pine compiler, Strategy Evolution Lab with Deflated Sharpe Ratio (`DSR`), CSCV Probability of Backtest Overfitting (`PBO`), Politis–Romano 40-step Monte Carlo equity cones, and Walk-Forward Stability (`WFE`).
- `crates/risk` — Fail-closed Risk Gate, ICC sizing formula, Funded Account Center provider policy engine, Topstep V4 hard override.
- `crates/replay` — Event-driven backtester, realistic 1× slippage fill/cost simulation, prefix-invariant causal regime labeling, causal trade `MAE`/`MFE`, TradeZella metrics, AI Trading Coach.
- `crates/paper-broker` — Tenant-isolated atomic-transaction SQLite WAL OMS (composite tenant PKs), reconciliation (`reconcile_unknown_with_price`), `ForwardPaperLedger`, expiring manual live proposals.
- `crates/memory` — Tenant-isolated Hindsight (`retain`/`recall`/`reflect`) adapter + composite-indexed SQLite WAL + `petgraph` 11-entity ACL Knowledge Graph (public-default fail-closed).
- `crates/inference` — Safe CLI discovery, Google Model Access quota router, privacy redactor, 8+1 Adversarial Panel with strictly causal replay calibration (`ONT-03`).
- `crates/observation` — Hover, NVIDIA NOCA, macOS AXUI, browser accessibility manifests & explicitly opt-in synthetic UI fixtures (`ONT-04`).
- `crates/adapter` — MT4/MT5, TopstepX, TradingView webhook paper receiver, GrokBot, Tradovate/cTrader/NinjaTrader contracts.
- `crates/audit` — Tenant-indexed hash-chained SQLite WAL ledger, audited `chacha20poly1305` + `argon2` + `hkdf` + `ed25519-dalek` AEAD WAL backups, atomic anchored pruning blocked by active legal holds, JSON-safe DLP redactor (`ONT-02`).
- `crates/supervisor` — Bounded Tokio pipeline, `EnterpriseRuntime` (fail-closed middleware, dynamic CORS, live WS `WsAuthEpoch` + SCIM principal revocation, O(1) `/api/livez`, `/api/readyz` drain, Prometheus `/metrics`), `enterprise_identity` (`/.well-known/jwks.json`, JWKS rotation, SCIM 2.0 `/api/v1/scim/v2/*`, `/api/v1/tenants` lifecycle FSM, `/api/v1/telemetry/traces`, `$0.00` DLP-redacted `/api/v1/copilot/ask`), RBAC-gated 4 KiB WebSocket control plane, Axum REST/WebSocket API, `traddy_ralph` CLI.
- `crates/dst-harness` — 10,000-seed Deterministic Simulation Testing (DST) chaos engine with bug-injection self-tests, 1,000-scenario degenerate stress suite, and exhaustive Rust BFS model checker matching TLA+ TLC 1:1.
- `crates/render-bench` — 240 FPS LOD viewport geometry batcher, WGSL instanced shader validator, and headless RGBA8 multi-chart raster benchmark harness.
- `crates/desktop` — Tauri v2 macOS shell bridge & build configuration.

## 4. Database, Formal Verification & Packaging Topology

- **Storage Architecture (`v0.8.0`):** Dual-verified embedded SQLite WAL (`PRAGMA journal_mode=WAL`, `synchronous=FULL`, `foreign_keys=ON`, `busy_timeout=5000`, `temp_store=MEMORY`; `31/31` audited `EXPLAIN QUERY PLAN` queries = `0` unindexed `SCAN`, `0` `USE TEMP B-TREE`) AND live-verified PostgreSQL 16.16 runtime driver (`crates/tenancy/src/pg_rls.rs` + `deploy/postgres/0001..0004_rls_worm_hardening.sql`; **27** `FORCE ROW LEVEL SECURITY` tables, `v_rls_coverage_violations = 0`, `10,835` rows / `5` tenants, `12/12` `EXPLAIN ANALYZE` plans = `0` Seq Scans under `enable_seqscan=on`, SQLSTATE `42501` anti-spoofing, `SECURITY DEFINER` WORM Legal Hold & 2,190-day retention triggers, 8-thread `508`-event concurrent hash chain). *(Note: the PostgreSQL migration owner must be a superuser or `BYPASSRLS` role for the `SECURITY DEFINER` bootstrap/WORM functions, while runtime `traddy_app` runs strictly with `NOBYPASSRLS`.)*
- **Formal Methods:** `formal/tla/*.tla` (4 TLC specs: `13,394` states / `3,355` distinct, `0` errors), `formal/z3/verify_enterprise_invariants.py` (`6/6` `PROVED_UNSAT`), `scripts/run_mutation_gate.py` (`18/18` killed = `100%` Tier-1), `scripts/check_architecture_boundaries.py` (`18` crates, acyclic DAG, `0` violations).
- **Enterprise Packaging:** 5-stage BuildKit layer-cached distroless `Dockerfile` (`64.48 MB`, `3.78×` rebuild speedup) & `Dockerfile.mcp`, hardened PVC-backed Helm `StatefulSet` chart (`deploy/helm/traddy/`) with `NetworkPolicy` & `ServiceMonitor`, `docker-compose.enterprise.yml`, CI gates (`.github/workflows/ci.yml`), and air-gap bundle scripts (`deploy/airgap/`).
