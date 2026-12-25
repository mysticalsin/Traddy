# External Blockers Ledger (`BLOCKERS.md`)

Updated: 2026-12-25T07:24:36.511222+00:00

1. **BLOCKER-01 — Missing Original Course Media (External User Input Required):**
   - Sami / Sam9y Forex original video recordings (`Videos/` Drive folder confirmed empty).
   - Original SCI course not located in authorized Drive (acronym NOT guessed; 0 SCI rules fabricated).
   - Wall Street Academy (`app.wsatraining.com`) authenticated portal for Cue Banks not accessed (respecting access controls).
2. **BLOCKER-02 — Current 2026 TradingView Live Settings & Private Pine Scripts:**
   - Historical Sep 2021 TradingView markup (`Markups.png`), exact Fib settings (`Fibonacci_settings.png`), and 6 MT4 CueFX `.tpl` templates were recovered; current live TradingView settings/scripts require user confirmation/export.
3. **BLOCKER-03 — Target Apple Silicon macOS Hardware & 240 Hz Display:**
   - Current engineering host is headless Linux `x86_64`. Apple Metal present-to-glass 240 Hz verification, macOS Keychain/AXUIElement grants, and local `claude`/`codex`/`gemini`/`ollama` CLI & Google AI Pro/Ultra subscription verification require running on the user's Mac (`./preflight.sh` + `cargo tauri build`).
4. **BLOCKER-04 — Licensed Live Market Data & Authorized Demo Broker Credentials:**
   - Current replay/backtests use explicitly stamped synthetic fixtures (`is_synthetic: true`) plus CSV fill import capability; live forward paper testing requires user-supplied authorized feeds & demo accounts.
