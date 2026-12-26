# Traddy — Approved Enterprise Master Plan (`docs/ENTERPRISE_MASTER_PLAN.md`)

**Status:** **APPROVED BY MAIN ORCHESTRATOR** (following 3 parallel codebase audits + Architect vs. Adversarial Red-Team Debate)  
**Target Markets:** Tier-1 Banks, Hedge Funds, Prop Firms & Heavily Regulated Financial Institutions  
**Supported Deployment Topologies:** `desktop_local` (127.0.0.1 dev/Tauri) · `saas_pooled` (Shared K8s + PostgreSQL 16+ `FORCE RLS` / tenant-scoped SQLite) · `saas_silo` (Dedicated per-tenant DB & KMS BYOK key) · `on_prem_air_gapped` (Zero egress, local HSM/KMS, local IdP/mTLS, offline signed bundle)

---

## 1. Ratified Architecture Decisions (Post-Debate Adjudication)

1. **ADR-E01 — Acyclic 18-Crate Workspace DAG:** Add `crates/tenancy` (Tier 1), `crates/governance` (Tier 3), and `crates/dst-harness` (Tier 6 leaf test driver). Zero circular dependencies enforced by `scripts/check_architecture_boundaries.py`.
2. **ADR-E02 — True Multi-Tenancy (Zero "Vibe Coder" Leaks):**
   - Server-derived `RequestContext { tenant_id, principal_id, roles, auth_method, traceparent, request_id }` — NEVER trust unverified client-supplied `tenant_id` or `reviewer_id`.
   - Replace single global `Arc<Mutex<SupervisorEngine>>` bottleneck with per-tenant `TenantRegistry` (`DashMap<TenantId, Arc<RwLock<TenantState>>>`), `(TenantId, Symbol)` `pipeline_cache` with revision counters, tenant-tagged WebSocket `SupervisorBusEvent`s (zero cross-tenant WS bleed), `(TenantId, DrillId)` blind drills, per-tenant `ModelRouter` budget/quota isolation, tenant-private `0700` RAII temp dirs for DuckDB, fail-closed `include_private=false` default on Knowledge Graph, and tenant-scoped backups.
   - Fail-closed boot guard: binding non-loopback (`0.0.0.0`) or selecting `saas_pooled` / `saas_silo` / `on_prem_air_gapped` refuses to start without configured AuthN verifier + KMS master key.
3. **ADR-E03 — Audited Cryptography, Envelope Encryption & Compliance (SEC 17a-4 / MiFID II / SOC 2 / ISO 27001 / GDPR):**
   - Replace hand-rolled ChaCha20-Poly1305 & 4,096-round SHA-256 KDF with audited pure-Rust crates: `aes-gcm`, `chacha20poly1305`, `argon2` (Argon2id), `hkdf`, `hmac`, `sha2`, `ed25519-dalek`, `zeroize`, `subtle`.
   - 2-tier Envelope Encryption (`KmsProvider` trait: `LocalEnvelopeKms` + production AWS KMS / Vault Transit / PKCS#11 HSM config adapters) with separate `TENANT_DATA` DEK (GDPR crypto-shreddable) and `REGULATORY_AUDIT` DEK (SEC 17a-4 WORM preserved), binding `tenant_id || dek_class || dek_version || nonce` as AEAD AAD.
   - Domain-separated length-prefixed `v2` audit chain hashing + Ed25519-signed external `WormAnchorSink` + atomic `BEGIN IMMEDIATE` **Legal Hold** & statutory retention floor check + transactional **SIEM Outbox** (CEF + ECS/JSONL + W3C `traceparent`) + Signed Compliance Attestation Packs.
   - Recursive JSON-safe `DlpEgressGuard` (secrets, PEM, JWT, Luhn PAN, SSN, IBAN, DB URIs) — fixing JSON corruption bug in `redact_secrets`.
4. **ADR-E04 — Cryptographic Four-Eyes (Maker-Checker) & Live Revocation:**
   - All high-risk actions (policy changes, rule/champion promotion, kill-switch disengage, tenant config/KMS/feature flags, legal-hold release, supervised live proposals) require Maker + independent Checker (`checker_sub != maker_sub`, verified from AuthN principal, NEVER JSON body) bound to immutable `payload_sha256` + `resource_version` + single-use atomic execution (`BEGIN IMMEDIATE`).
   - Live SQLite-backed `RevocationStore` with `revocation_epoch: AtomicU64` — immediately rejects revoked HTTP requests (`401`) AND disconnects active `/ws/stream` sockets mid-session; replaces `?token=` WS query auth with 15s single-use WS ticket exchange (`POST /api/auth/ws-ticket`).
5. **ADR-E05 — Database Query-Plan & Index Discipline + PostgreSQL 16+ RLS:**
   - Unified SQLite WAL PRAGMAs (`WAL`, `synchronous=NORMAL`, `busy_timeout=5000`, `foreign_keys=ON`, `temp_store=MEMORY`, `cache_size=-64000`).
   - Composite `(tenant_id, ...)` indexes on all 24 tables + batched `BEGIN IMMEDIATE` transactions + `prepare_cached` + O(1) audit chain head caching + O(1) in-memory indexes (`order_count`, `get_position`, `get_record`, `partition_point`, `VecDeque`) + automated **`EXPLAIN QUERY PLAN` gate** proving zero unintended `SCAN` or `USE TEMP B-TREE`.
   - Production PostgreSQL 16+ migrations (`deploy/postgres/0001..0003`) with `NOBYPASSRLS` role, `FORCE ROW LEVEL SECURITY`, monthly partitioned `audit_events`, and WORM triggers.
6. **ADR-E06 — Cloudflare MCP Security & DO SQLite Upgrade:**
   - Tenant-bound signed tokens verified BEFORE DO routing (closing BOLA & pre-auth DO fan-out DoS); mandatory timestamp on `POST /mcp`; edge `/health` short-circuit; `SessionCoordinator` migrated to DO SQLite (`ctx.storage.sql`); durable D1 idempotency check + `batch()` queue writes + fail-closed D1 error handling + `0002_mcp_indexes.sql`.
7. **ADR-E07 — Empirical Verification Fortress (Zero Vaporware):**
   - **10,000-seed Deterministic Simulation Testing (DST)** chaos harness + bug-injection self-test + deterministic replay seed dumps (`crates/dst-harness`).
   - **1,000-scenario Degenerate Strategy & Microstructure Stress Suite**.
   - **Executed Formal Verification:** Official TLA+ specs (`formal/tla/*.tla`) checked with Java 21 `tlc2.TLC` + Z3 SMT proofs (`formal/z3/verify_enterprise_invariants.py`) + zero-dep Rust exhaustive BFS model checker.
   - **25+ `proptest` Property Tests** across security, risk, broker, audit, tenancy, governance, memory, indicators.
   - **Targeted Tier-1 Mutation Testing Gate** (`scripts/run_mutation_gate.py`) proving >=90% overall kill rate and 100% kill rate on tenant-isolation, Maker-Checker, Topstep V4, Legal Hold, and audit-tamper guards.
8. **ADR-E08 — Optimal Container Layer Caching, Helm & Air-Gap Packaging:**
   - 5-stage BuildKit `Dockerfile` (`pnpm fetch` + Rust dependency layer caching + distroless non-root runtime + `HEALTHCHECK`), `Dockerfile.mcp`, `.dockerignore`, `docker-compose.enterprise.yml`, hardened Helm chart (`deploy/helm/traddy/`), On-Prem Air-Gap bundler (`deploy/airgap/`), `.github/workflows/ci.yml` — empirically timed with `docker build` Build #1 vs 1-line-edit Build #2!
9. **ADR-E09 — Workstation Enterprise UX & Design Engineering Polish:**
   - Fix multi-chart symbol bleed, dynamic tick/precision formatting, canonical timeframe/regime Recall filters, and Journal R-multiple/session fidelity.
   - Add **Enterprise Governance & Ops Console** (Tenant/Role/Topology status, Auth/OIDC panel, Four-Eyes Maker-Checker queue with self-approval Poka-Yoke disabled, Legal Hold & WORM manager, SIEM/Compliance Attestation export, Live `/api/livez` + `/api/readyz` + `/metrics` SRE view + W3C `traceparent`).
   - Apply Emil Design Engineering & Web Interface Guidelines (skeleton screens, optimistic rollback, hover prefetch, `tabular-nums`, `prefers-reduced-motion`, frequency-gated `ease-out` motion, `:active` press feedback, concentric radii, verb-first copy) verified across **Dark `1440×900` & Light `1024×768`** via Playwright + fresh independent Browser QA!

---

## 2. Ten Non-Negotiable Acceptance Gates
1. Cross-Tenant Isolation Proof (HTTP, `pipeline_cache`, WS, blind drills, `PaperBroker` idempotency, `HindsightMemory`, `KnowledgeGraph`, `ModelRouter`, DuckDB temp, Backups, Cloudflare MCP).
2. Fail-Closed Deployment & Live Revocation Proof (boot guards, mid-session WS kick, O(1) `/api/livez`/`/api/readyz`/`/api/health`).
3. Audited Crypto & Compliance Proof (zero hand-rolled AEAD/KDF, Envelope AAD binding, Maker-Checker TOCTOU/self-approval/double-exec rejections, atomic Legal Hold vs Prune, external WORM receipt verification).
4. P0/P1 Ontological Bug Elimination Proof (JSON-safe redactor, causal calibration, M1 honesty, `PaperBroker` atomicity & explicit reconcile price, typed enums, `ForwardPaperLedger`, `config.schema.json` parity).
5. `EXPLAIN QUERY PLAN` Index Proof (zero unintended `SCAN` or `USE TEMP B-TREE` on 10k-row multi-tenant DB).
6. 10,000-Seed DST Chaos + Bug-Injection Self-Test + 1,000-Scenario Degenerate Stress Proof.
7. Executed Formal Verification Proof (TLC on Java 21 + Z3 `unsat` proofs + Rust BFS mirror).
8. Targeted Tier-1 Mutation Testing Proof (>=90% overall, 100% on Tier-1 safety predicates).
9. Empirical Docker Layer-Caching Proof (Build #1 vs 1-line-edit Build #2 verifying `CACHED` dep layers + container smoke).
10. Dual-Viewport Chromium Playwright + Fresh Independent Code & Visual QA Audits (`PASS`, `0/0/0/0`).
