# Neon Swarm V8 — System Architecture

## 1. High-Level Dataflow & Fail-Closed Authority Boundaries

```mermaid
flowchart LR
  subgraph Sources["Authorized Inputs & Observation (Read-Only)"]
    MD["Market Data / Digital Twin<br/>(Immutable Bars, Ticks, News)"]
    OBS["Observation Adapters<br/>(Hover / NOCA / AXUI / TV Alerts)"]
    CORP["Private Source Corpus<br/>(SHA-256 Verified Manifest)"]
  end

  subgraph Core["Rust High-Performance Core (Zero-Copy / Tokio Bounded Channels)"]
    MSE["Market State Engine<br/>(Incremental O(1) Features)"]
    WAVE["Wave State Machine<br/>(15m BOS -> FVG -> 5m CHoCH)"]
    CONF["Confluence & News Engine<br/>(6 Independent Evidence Groups)"]
    ADV["Adversarial Panel (8+1)<br/>(Blinded Debate -> Judge)"]
    RISK["Authoritative Risk Gate<br/>(Fail-Closed + Funded Policies)"]
  end

  subgraph Exec["Execution & Persistence (Paper Default / Manual Live Only)"]
    PAPER["Paper Broker<br/>(Idempotent FSM + Reconciliation)"]
    PROP["Manual Live Proposal<br/>(Expiring Ticket — Never Auto-Clicked)"]
    AUDIT["Immutable Audit Ledger<br/>(SHA-256 Hash-Chained SQLite WAL)"]
    MEM["Hindsight Memory + KG<br/>(8 Banks, Strict as-of Filter)"]
  end

  subgraph Surfaces["Decoupled Rendering & Cloud Intelligence"]
    UI["Monochrome Workstation<br/>(12 Workspaces + 240 FPS Bench/LOD)"]
    MCP["Cloudflare Workers MCP<br/>(6 Read / 4 Paper Write, Zero Live Order)"]
  end

  MD --> MSE
  OBS --> MSE
  CORP --> WAVE
  MSE --> WAVE --> CONF --> ADV --> RISK
  RISK -->|Approved Paper| PAPER --> AUDIT
  RISK -->|Reviewed Ticket| PROP --> AUDIT
  RISK -->|Veto / WAIT| AUDIT
  PAPER --> MEM
  AUDIT --> UI
  MSE --> UI
  MEM --> MCP
```

## 2. Independent Thread & Scheduling Isolation (240 FPS Standard)

To sustain a 4.167 ms frame budget on 240 Hz displays without frame drops during heavy background research:
1. **Render Thread:** Pure presentation & GPU/Canvas LOD geometry batching (`crates/render-bench` + `apps/workstation` Canvas/WebGL layer) reading lock-free viewport snapshots.
2. **Market Ingestion & Incremental Analysis Thread(s):** O(1) incremental indicators, causal swing updates, and `MarketStateSnapshot` emission (<100 ms p95 target, sub-millisecond measured locally).
3. **Parallel Backtest / Evolution Pool:** Bounded worker pool executing walk-forward sweeps, Monte Carlo bootstraps, and ablations off the UI/hot path.
4. **Asynchronous Inference & CLI Pool:** Quota-aware subprocess/local-model router with strict timeouts, circuit breakers, and `$0` default incremental budget; deterministic fast path skips LLM calls whenever structural/wave/risk prerequisites fail.

## 3. Cargo Workspace Layout (`crates/`)

- `crates/domain` — Monetary `Decimal`/ticks, canonical instruments, session/DST calendars, config schema.
- `crates/market-data` — Columnar storage, data quality validation, Market Digital Twin virtual clock.
- `crates/indicators` — Incremental O(1) indicators, causal pivots, FVG detector, level reaction & wave quality metrics.
- `crates/strategy` — Course-grounded rule cards, Wave FSM, Confluence Engine, News Event Study, Strategy IDE IR/Pine compiler, Strategy Evolution Lab.
- `crates/risk` — Fail-closed Risk Gate, ICC sizing formula, Funded Account Center provider policy engine.
- `crates/replay` — Event-driven backtester, realistic fill/cost simulation, TradeZella metrics, AI Trading Coach.
- `crates/paper-broker` — Idempotent paper OMS, reconciliation, SQLite WAL store, expiring manual live proposals.
- `crates/memory` — Hindsight (`retain`/`recall`/`reflect`) adapter + SQLite/vector fallback + `petgraph` Knowledge Graph.
- `crates/inference` — Safe CLI discovery, Google Model Access quota router, privacy redactor, 8+1 Adversarial Panel.
- `crates/observation` — Hover, NVIDIA NOCA, macOS AXUI, browser accessibility manifests & synthetic UI fixtures.
- `crates/adapter` — MT4/MT5, TopstepX, TradingView webhook paper receiver, GrokBot, Tradovate/cTrader/NinjaTrader contracts.
- `crates/audit` — Hash-chained SQLite WAL ledger & secret scrubber.
- `crates/supervisor` — Bounded Tokio pipeline, kill switch, circuit breaker, Axum REST/WebSocket API.
- `crates/render-bench` — 240 FPS LOD viewport geometry batcher & multi-chart 100k-bar benchmark harness.
- `crates/desktop` — Tauri v2 macOS shell bridge & build configuration.
