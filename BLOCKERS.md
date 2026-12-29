# External Blockers Ledger (`BLOCKERS.md`)

Updated: 2026-12-29T05:45:00Z (Vesper 0.8.0 E2E 4-Agent QA Sweep & Hardening Remediation)

All engineering, security, multi-tenancy, live PostgreSQL 16 `FORCE ROW LEVEL SECURITY` + SEC 17a-4 WORM verification, SCIM 2.0 / JWKS identity plane, institutional quant analytics, WebGL2 + Agently UX, formal verification, mutation testing, OpenAPI 3.1.0 route parity, and native macOS Apple Silicon `.dmg` packaging requirements executable in this remote environment have been verified and hardened.

## Resolved Earlier Blockers

- **BLOCKER-05 — RESOLVED (`2026-12-26`, PostgreSQL 16 Live Runtime Driver, `FORCE RLS` & WORM Gate):**
  - Implemented `crates/tenancy/src/pg_rls.rs` (`PgTenantPool`, transaction-scoped `SET LOCAL app.current_tenant_id`, `SECURITY DEFINER` API key bootstrap & WORM audit hash-chain helpers) and `deploy/postgres/0004_rls_worm_hardening.sql`.
  - Verified live against PostgreSQL `16.16` (`crates/supervisor/tests/pg16_live_rls_worm_gate.rs` -> `evidence/pg16_live_rls_report.json`) running as non-superuser `traddy_app` (`rolsuper=false`, `rolbypassrls=false`): **27/27** tenant tables under `FORCE ROW LEVEL SECURITY` (`v_rls_coverage_violations = 0`), **10,835** seeded rows across `5` tenants, **12/12** `EXPLAIN ANALYZE` plans with `enable_seqscan=on` showing **0 Seq Scans**, cross-tenant spoof INSERT/UPDATE & `DELETE` on `tenants`/`kms_tenant_deks` rejected with SQLSTATE `42501`, WORM triggers blocking `UPDATE`/`TRUNCATE`/`DELETE` under active Legal Holds & `< 2,190`-day statutory retention floor, and 8-thread `508`-event concurrent hash-chain verification. *(Deployment note: the database migration owner must be a superuser or `BYPASSRLS` role so the `SECURITY DEFINER` bootstrap and WORM trigger functions evaluate across tenant RLS policies while `traddy_app` remains strictly `NOBYPASSRLS`.)*

## Remaining External Human-Gated Inputs

1. **BLOCKER-01 — Missing Original Course Media (External User Input Required):**
   - Sami / Sam9y Forex original video recordings (`Videos/` Drive folder confirmed empty).
   - Original SCI course not located in authorized Drive (acronym NOT guessed; 0 SCI executable rules fabricated).
   - Wall Street Academy (`app.wsatraining.com`) authenticated portal for Cue Banks not accessed (respecting access controls; 0 CueBanks executable rules fabricated).
2. **BLOCKER-02 — Current 2026 TradingView Live Settings & Private Pine Scripts:**
   - Historical Sep 2021 TradingView markup (`Markups.png`), exact 13 Fib levels (`Fibonacci_settings.png`), and 6 MT4 CueFX `.tpl` templates were recovered provisionally; current live 2026 TradingView settings/scripts require user confirmation/export.
3. **BLOCKER-03 — Target Apple Silicon macOS Hardware & 240 Hz Display / Code Signing:**
   - Native Apple Silicon `Vesper_0.8.0_aarch64.dmg` compiles and verifies cleanly on GitHub Actions `macos-latest` (ad-hoc arm64 signature). Apple Metal present-to-glass 240 Hz verification, macOS Keychain/AXUIElement grants, Apple Developer ID notarization, and local `claude`/`codex`/`gemini`/`ollama` CLI verification require the user's Apple Silicon Mac (`docs/INSTALL_AND_RECOVERY.md` §7).
4. **BLOCKER-04 — Licensed Live Market Data & Authorized Demo Broker Credentials:**
   - Current replay/backtests use explicitly stamped synthetic fixtures (`is_synthetic: true`) plus CSV fill/OHLCV import capability; live forward paper testing requires user-supplied authorized feeds & demo accounts.
5. **BLOCKER-06 — Explicit Human Authorization for Subsequent Git Push / Production Deployment / Real-Money Trading:**
   - Commit `b66d80c` was pushed to `origin/main` under explicit user authorization to compile `Vesper_0.8.0_aarch64.dmg` on GitHub Actions `macos-latest`. Subsequent E2E QA hardening commits remain local on `main` pending explicit user authorization to push and rebuild the DMG; no cloud production deployment, paid API spend (`$0.00` default), or real-money order submission has been performed.
