# Course & Source Coverage Report

> **Integrity Policy:** Original licensed course artifacts and personal Drive spreadsheets were inspected exclusively in private local staging (`/home/antigravity/.traddy_private/`) and are **excluded from this public Git repository**. Never fabricate unrecovered lessons or equate separate instructor namespaces (`Sami`, `SCI`, `ICC`, `CueBanks`) without primary-source evidence.

## 1. Recovered Authorized Sources (Verified with SHA-256)

| Source ID | Namespace | Asset | Language | Status | SHA-256 (first 16 hex) | Key Verified Extractions |
|---|---|---|---|---|---|---|
| `ICC_MANUAL_FR` | `ICC` | *MANUEL OPÉRATIONNEL D'EXÉCUTION INTRADAY : MODÈLE ICC* | FR | **RECOVERED_VERIFIED** | `a8d40400dc901bfc` | D/4H/1H macro bias, Original Creator (`Créateur Originel`), No-Trade Zone, London (~08:00 EST) & NY (~09:30 EST) windows, 15m body-close BOS Indication, 3-candle FVG Correction, 5m/1m CHoCH Continuation ("ICC inside ICC"), Structural SL behind Local Creator, 0.5%–1.0% risk, 3% daily loss, 8% max DD, 1:3–1:4 R:R, 50%–70% TP1 + BE + Runner |
| `SAMI_CALENDAR_WB` | `Sami` | *Tony's Cheat Sheet - Analyse Calendrier.xlsx* (Sam9y folder) | FR/EN | **RECOVERED_PARTIAL** | `92f33230337781eb` | Two-phase framework: Part 1 *La Tempête* (`Actual - Consensus`) vs Part 2 *Le Calme* (`Actual - Previous`), 1–3 intensity scale vs historical `Moyenne A-C`; sheets for Unemployment, Nonfarm Productivity, Unit Labour Costs, EIA Gasoline & Crude Oil |
| `SAMI_CALENDAR_ALT` | `Sami` | *Tony's Cheat Sheet - Analyse Calendrier.xlsx* (Parent folder) | FR/EN | **RECOVERED_PARTIAL** | `87a31d745d0f2045` | Additional macro tabs: US CPI, Inflation Rate MoM/YoY, Core Inflation MoM/YoY, Unemployment Rate |
| `SAMI_HEADLINE_WB` | `Sami` | *Tony's Cheat Sheet - Headline News (Sac fondamental).xlsx* | FR | **RECOVERED_PARTIAL** | `944243f6656e42d8` | Monthly fundamental narrative matrix for `USD`, `Gas`, `Gold`, `US30` |
| `FOREX_NEWS_SOURCES` | `Sami` | *Forex - News & Calendar Sources* | EN/FR | **RECOVERED_VERIFIED** | `b3eadf569225e82c` | Reference feeds: ForexLive (Orders, SessionWraps, Technical Analysis), Myfxbook Calendar, ForexFactory |
| `NOTES_MARKUPS_TV` | `CueBanks` | *Notes/Markups.png* (TradingView USD/JPY 30m, Sep 11, 2021) | EN | **RECOVERED_HISTORICAL** | `459914403e05f5e3` | TV dark theme (`#131722`/`#171B26`, `#26A69A` bull, `#EF5350` bear), `MA(18,close,0)`, `EMA(8,close,0)`, Red/Orange/Green/Blue key level color convention |
| `NOTES_FIB_SETTINGS_TV` | `CueBanks` | *Fibonacci/242191987...png* | EN | **RECOVERED_VERIFIED** | `ce08b9c0a56db21f` | Exact TV Fib levels: `0, 0.236, 0.382 (gold), 0.5, 0.618, 0.786, 0.886, 1, 1.1 (red), 1.2 (red), -0.27 (green), -0.618 (green), 1.618` |
| `NOTES_REVERSAL_PATTERNS` | `CueBanks` | *Notes/Reversal-Patterns.pdf* | EN | **RECOVERED_VERIFIED** | `b5e28ff863fa6309` | Price-action reversal reference visual guide |
| `MT4_CUEFX_TEMPLATES` | `CueBanks` | 6 MT4 `.tpl` templates (`CueFX`..`CueFX5`, `CUEFXNAKED`) + 65 indicators | EN | **RECOVERED_VERIFIED** | `5a58502555db4393` (`CueFX5.tpl`) | Exact BGR->RGB candle/grid/bg color tables and indicator configurations (`daily_high_low`, `MM_ADR`, `2x Moving Average`, `support_and_resistance_auto_cue_mod`, `candle_time_end_and_spread`) |

## 2. Explicit Missing-Source Blockers (Never Fabricated)

1. **Sami / Sam9y Forex Original Video Recordings & Transcripts** — *MISSING_UNRECOVERED*. Only Tony's spreadsheet cheat sheets were found in Drive (`Videos/` folder is empty). Sami directional mappings (`US30`, `USD/JPY`, `XAU/USD`) remain strictly tagged `HYPOTHESIS_USER_SUPPLIED` and are tested empirically via event-study regressions rather than hardcoded as laws.
2. **SCI Original Course** — *MISSING_UNRECOVERED*. No SCI course files exist in Drive. We do **not** invent what "SCI" stands for or fabricate SCI rules. The `SCI` namespace stays explicitly `UNVERIFIED` (0 executable rules).
3. **Cue Banks / Wall Street Academy (WSA Portal)** — *MISSING_UNRECOVERED (Portal Auth Required)*. Respecting portal access controls (`app.wsatraining.com`), no portal content was scraped or bypassed. Only authorized Drive notes, Fib settings, and MT4 templates were inventoried. Cue Banks confluence rules remain `UNVERIFIED` until the owner provides authorized lesson exports.
4. **Current 2026 TradingView Live Settings & Custom Pine Scripts** — *PARTIAL_HISTORICAL_ONLY*. Recovered historical Sep 2021 TradingView markup colors (`Markups.png`) and Fib settings (`Fibonacci_settings.png`) plus 6 MT4 `.tpl` themes, explicitly marked `provisional: true` until user confirms current 2026 TradingView preferences and exports any custom Pine scripts.
5. **Historical Trade Journals (`Trades/`, `Wins/`, `Losses/`)** — *EMPTY_IN_DRIVE*. Confirmed empty in Google Drive; replay & coaching modules run against deterministic synthetic/paper fixtures until user imports broker fills.

## 3. Cross-Instructor Separation & Contradiction Log

| Topic | ICC Manual (Verified) | CueFX Templates / Markups (Partial) | Sami Workbooks (Partial) | Resolution Status |
|---|---|---|---|---|
| Moving Averages | Section 1.1 explicitly rejects lagging indicators (*Pure Price Action*) | `Markups.png` plots `MA(18)` + `EMA(8)`; `CueFX4/5.tpl` include 2 MAs + `MM_ADR` | Not specified | **Recorded Contradiction** — kept strictly separated by namespace; ICC strategy uses zero lagging oscillators, CueFX overlay is toggleable independently |
| News Handling | No direct news-entry trigger; liquidity windows 08:00 & 09:30 EST | Not specified | Two-stage surprise analysis (*La Tempête* A−C vs *Le Calme* A−P) | **Complementary Pillar** — news supplies macro regime/context only; genuine confirmed wave required for paper setup |
| Stop-Loss Placement | Section 3.3 strictly anchors SL behind Local Creator (never fixed pips) | Fib `1.1`/`1.2` red sweep zones in `Fibonacci_settings.png` | Not specified | **Separate Namespace Rules** — ICC enforces structural Local Creator SL; Fib levels remain optional visualization overlay |
