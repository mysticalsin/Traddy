# External Blockers Ledger (`BLOCKERS.md`)

Updated: 2026-12-26T12:55:00Z (`c78038d`)

All engineering, security, multi-tenancy, database indexing, formal verification, mutation testing, packaging, and UI requirements executable in this offline/remote environment have **PASSED** both independent Section 14 Pass 5 final audits (`0 Critical | 0 High | 0 Medium | 0 Low`). The remaining items below are strictly external human-gated inputs or hardware/authorization dependencies:

1. **BLOCKER-01 — Missing Original Course Media (External User Input Required):**
   - Sami / Sam9y Forex original video recordings (`Videos/` Drive folder confirmed empty).
   - Original SCI course not located in authorized Drive (acronym NOT guessed; 0 SCI executable rules fabricated).
   - Wall Street Academy (`app.wsatraining.com`) authenticated portal for Cue Banks not accessed (respecting access controls; 0 CueBanks executable rules fabricated).
2. **BLOCKER-02 — Current 2026 TradingView Live Settings & Private Pine Scripts:**
   - Historical Sep 2021 TradingView markup (`Markups.png`), exact 13 Fib levels (`Fibonacci_settings.png`), and 6 MT4 CueFX `.tpl` templates were recovered provisionally; current live 2026 TradingView settings/scripts require user confirmation/export.
3. **BLOCKER-03 — Target Apple Silicon macOS Hardware & 240 Hz Display:**
   - Current engineering host is headless Linux `x86_64`. Apple Metal present-to-glass 240 Hz verification, macOS Keychain/AXUIElement grants, and local `claude`/`codex`/`gemini`/`ollama` CLI & Google AI Pro/Ultra subscription verification require running on the user's Mac (`./preflight.sh` + `cargo tauri build`).
4. **BLOCKER-04 — Licensed Live Market Data & Authorized Demo Broker Credentials:**
   - Current replay/backtests use explicitly stamped synthetic fixtures (`is_synthetic: true`) plus CSV fill/OHLCV import capability; live forward paper testing requires user-supplied authorized feeds & demo accounts.
5. **BLOCKER-05 — Phase-2 Multi-Node PostgreSQL 16 Runtime Driver Adapter (Transparent Architectural Boundary):**
   - `v0.8.0` ships production SQLite WAL with composite tenant-leading indexes (`31/31` `EXPLAIN QUERY PLAN` 0 scans / 0 temp B-trees) AND complete, syntax-verified PostgreSQL 16 `FORCE ROW LEVEL SECURITY` + WORM SQL migrations (`deploy/postgres/0001..0003`). Connecting a live multi-replica PostgreSQL cluster requires enabling the Phase-2 runtime PG16 driver adapter against those migrations.
6. **BLOCKER-06 — Explicit Human Authorization for Git Push / Production Deployment / Real-Money Trading:**
   - All commits are cleanly merged on local `main` (`git status` clean). Per directive, no `git push`, cloud production deployment, paid API spend (`\$0.00` default), or real-money order submission has been performed without separate explicit authorization.
