# Vesper "Unfair Edge" Live Intelligence, Manipulation Detection, Google Drive News & Tony/Sin 8-Script Suite — Design Specification

- **Date:** 2026-12-29
- **Status:** Ready for Human Partner Approval (Builder-Checked)
- **Baseline Commit:** `3f068aa` (code `df1df7a`, branch `main`)
- **Selected Approach:** Approach B — Full "Unfair Edge" Live Trading Intelligence Suite + Native Compilation of Tony/Sin's 8-Script TradingView Arsenal

---

## 1. Intent & Why

Vesper has an audited 18-crate Rust core, 14 monochrome workspaces, PostgreSQL 16 `FORCE RLS`, 26-tool `traddy-mcp`, and native Apple Silicon `.dmg` packaging — **but during a real session it was still running on synthetic candles, static news fixtures, and generic ICC defaults without Tony's actual custom TradingView scripts or live Google Drive news feeds**.

This upgrade transforms Vesper into Tony's complete, unified, "almost unfair" live trading weapon by combining four pillars in native `O(N)` strictly-causal Rust + 60+ FPS WebGL2/Canvas2D:
1. **Native Rust Port & Pine Library Integration of Tony/Sin's Complete 8-Script TradingView Arsenal** (`7` Tony/Sin/`twalteur` scripts + `1` clean-room MIT SMC engine: synchronized **`Tony VFI [Apex Predator 3%]`** oscillator sub-pane, **`Sin NY Trading Plan [Gold Standard]`** `08:00–08:15 ET` Open Box & Asia/London Ghost Liquidity lines, **`Sin ICC Sniper Concepts`** Kill Zones & `ZLMA(15)`/`PPO`/`ADX`/`RVOL` God-Mode filters, **`Tony Market Structure & Fibonacci Toolkit`** `61.8%–70.5%` Golden Zone + `FVG + GZ` high-confluence detector, **`Sin Market Structure Crystal Ball`** 5-swing historical similarity `HL%/HH%/LL%/LH%` probability engine & FVG Fill-% quality tracker, **`Turk Order-Flow Imbalance`** (`© twalteur`, MPL-2.0) body/wick gap boxes, **`Support/Resistance Pro V6`** `284`-bar pivot-clustered MTF S/R zones, and clean-room MIT-compatible Smart Money Concepts internal/swing `BOS/CHoCH`, Order Blocks & Premium/Equilibrium/Discount zones).
2. **Deep, Strictly Causal Manipulation & Liquidity Trap Engine** (`EQH`/`EQL` stop pools, session liquidity sweeps, Judas Swings, Displacement FVGs, Breaker Blocks, and an Inducement/Trap Shield that warns before getting baited).
3. **Live Google Drive News, Calendar & Institutional Order-Flow Engine** connected directly to all **5 websites** in Tony's Google Drive sheet (`ForexFactory`, `Myfxbook Calendar`, `Myfxbook News`, `ForexLive / InvestingLive` Orders, Session Wraps & Technical Analysis) plus official Fed & ECB policy feeds — auto-computing Sami *La Tempête (`A-C`)* & *Le Calme (`A-P`)* scores, Red-Folder Blackout timers, and parsed institutional bids/offers/stops/NY-cut option expiries.
4. **Opt-In Live Public Multi-Timeframe OHLCV Sync + Unified "God-Mode" Setup Radar & Mistake Shield** ranking every instrument across all signals simultaneously with 1-click paper-order staging and zero real-money execution risk.

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
1. **Native Rust Execution + Strategy IDE Integration of Tony/Sin's 8-Script Arsenal (Resolving `BLOCKER-02`):**
   - Check in **7 Tony/Sin/`twalteur` Pine v5/v6 scripts** under `strategies/pine/tony_suite/` with authentic SHA-256 provenance in `evidence/SOURCE_MANIFEST.json` and expose all 7 as selectable presets inside Vesper's **Strategy IDE (`5`)**:
     1. `tony_vfi_apex_predator.pine` — *Tony VFI [Apex Predator 3%]* (`TONY APEX`, Pine v6, sub-pane oscillator; staged verbatim at `/home/antigravity/.traddy_private/pine_inbox/tony_vfi_apex_predator.pine`, SHA-256 `0453282b9404e043f646811e25e3291aa5feec9fda9e114935f930c79aad4937`, provenance `USER_VERBATIM_PINE`)
     2. `tony_ms_fibonacci_toolkit.pine` — *Tony - Market Structure & Fibonacci Toolkit* (Pine v6, `VESPER_CANONICAL_PINE_FROM_USER_SPEC`)
     3. `sin_ny_trading_plan_gold.pine` — *Sin NY Trading Plan [Gold Standard]* (`SIN PLAN GOLD`, Pine v5/v6, `VESPER_CANONICAL_PINE_FROM_USER_SPEC`)
     4. `sin_icc_sniper_concepts.pine` — *Sin ICC Sniper Concepts* (Pine v6, causal `lookahead_off` MTF upgrade, `VESPER_CANONICAL_PINE_FROM_USER_SPEC`)
     5. `sin_ms_crystal_ball.pine` — *Sin - Market Structure Crystal Ball* (`V2.0 DYNAMIC`, Pine v6, `VESPER_CANONICAL_PINE_FROM_USER_SPEC`)
     6. `turk_orderflow_imbalance.pine` — *Order Flow Imbalance Finder By Turk* (`© twalteur` [Tony Walteur], `MPL-2.0` file-level weak copyleft header preserved + attributed in `THIRD_PARTY_NOTICES.md`, `VESPER_CANONICAL_PINE_FROM_USER_SPEC`)
     7. `sr_pro_mtf_v6_sleek.pine` — *Support/Resistance Pro - Ultimate MTF V6 Sleek* (Pine v6, user-supplied chart script, `VESPER_CANONICAL_PINE_FROM_USER_SPEC`)
   - **Strict License Hygiene on Script #2 (`SMC © LuxAlgo`, `CC BY-NC-SA 4.0`):** Because `CC BY-NC-SA 4.0` is NonCommercial-ShareAlike, **never commit LuxAlgo's source code into the commercial MIT repository**. Implement clean-room MIT-licensed Rust algorithms for dual-tier (`len=5` internal, `len=50` swing) `BOS/CHoCH`, `Strong/Weak High & Low`, `Premium [95–100%] / Equilibrium [47.5–52.5%] / Discount [0–5%]`, ATR-filtered Order Blocks, and strictly causal `PDH/PDL` & `PWH/PWL`.
   - **Zero-Lookahead Upgrade Over Pine:** Two pasted Pine scripts (`Sin ICC Sniper` `get_mtf_trend` and `SMC` `pdh/pdl`) used `lookahead=barmerge.lookahead_on` in Pine. Vesper's native Rust port (and checked-in canonical `.pine` presets) enforces **100% strict causal closed-bar HTF alignment** so historical backtests and replays never leak future intrabar closes, while matching live right-edge values identically.
2. **Live Google Drive News & Institutional Order-Flow Fusion (`HTTP 200` Verified):**
   - Poll all 5 Drive sources (`nfs.faireconomy.media/ff_calendar_thisweek.json`, `myfxbook.com/rss/forex-economic-calendar-events`, `myfxbook.com/rss/latest-forex-news`, `forexlive.com/feed/{orders,sessionwraps,technicalanalysis,centralbank}` -> `investinglive.com`) + Federal Reserve & ECB RSS feeds.
   - Fuse ForexFactory schedule + Myfxbook live `Actual / Consensus / Previous` into append-only point-in-time `live_news_vintages`, computing Sami `La Tempête` (`A-C`), `Le Calme` (`A-P`), `1..=3` intensity, and Red-Folder Blackout windows (`T-15m` to `T+5m`).
   - Extract resting bank bids, offers, stop clusters, and NY 10:00 ET option expiries from ForexLive `/Orders` & `/TechnicalAnalysis`.
3. **Deep Causal Manipulation, Liquidity Trap & Confluence Engine:**
   - Unify `EQH`/`EQL` resting liquidity pools, `Sin NY Plan` Asia/London **Ghost Liquidity Lines** (auto-cut on sweep), **Judas Swing / Stop-Hunt Manipulation Zones (`0..=100`)**, Breaker Blocks, `Golden Zone (61.8%–70.5%) + FVG` overlaps, `Auto-OTE (62%–79%)`, `Turk Order-Flow Imbalances`, `S/R Pro` pivot clusters, `Crystal Ball` `HL%/HH%/LL%/LH%` sequence probabilities, and `Tony VFI` Waterfall signals.
4. **Dual-Layer Live Public OHLCV Sync + Unified Setup Radar & WebGL2 Sub-Pane/Overlays:**
   - Add opt-in live public OHLCV sync (`5m`, `1h`, `1d` Yahoo Finance v8 JSON) in a separate `live_twins` layer (preserving synthetic replay & backtest baselines intact), add a docked **`TONY APEX VFI`** oscillator sub-pane + clean HUD overlay toggles on `CanvasChart`, surface the ranked **Setup Radar** on Command Center (`1`) and **Live Google Drive News Hub** on Macro & News (`4`), and expand `traddy-mcp` from `26 → 32` tools.

### Non-Goals
- **No automated live real-money order submission** (`allow_automated_live_submission` permanently `false`; paper staging & copyable trade plans only).
- **No paid broker/tick credentials required** (cleanly abstracted behind `MarketFeedAdapter`).
- **No CAPTCHA bypass, browser scraping, or `CC BY-NC-SA` code in Git.**
- **No fabricated instructor teachings or fake SHA-256 digests** (Tony's 33 USD Sami mappings stay `HYPOTHESIS_USER_SUPPLIED`; SCI & CueBanks stay `executable: false`; Tony/Sin's 7 scripts are registered under `"TONY_SIN"` with authentic SHA-256 hashes of the checked-in `.pine` files and explicit `USER_VERBATIM_PINE` vs `VESPER_CANONICAL_PINE_FROM_USER_SPEC` provenance).

### Anti-Goals
- **Zero repainting / zero future leakage** across every indicator and zone detector.
- **Zero chart clutter:** overlays are grouped into clean, toggleable HUD presets (`SMC & Manipulation`, `Golden Fib & S/R`, `NY Box & Sessions`, `Inst. Orders`, `Crystal Ball`, `Tony VFI Sub-Pane`) with strict top-K bounding so the chart remains razor-sharp at 60+ FPS.
- **Zero Tokio / global-mutex stalls** during network polling or MTF evaluation.
- **Zero regressions** across all 18 crates, `check_architecture_boundaries.py`, PostgreSQL 16 `FORCE RLS`, SQLite `EXPLAIN QUERY PLAN`, Z3 (`6/6`), Tier-1 mutation testing (`20/20`), and OpenAPI 3.1.0 `100%` live route-mount parity.

---

## 3. Approaches Considered

| Approach | Summary | Trade-Offs | Decision |
|---|---|---|---|
| **A. Live Drive News Engine Only** | Connect the 5 Google Drive news/calendar feeds into Macro & News (`4`). | Leaves charts synthetic and omits Tony's 8 TradingView scripts, manipulation zones, and unified Setup Radar. | Rejected |
| **B. Full "Unfair Edge" Live Intelligence + Native 8-Script Rust/WebGL2 Suite** | Native Rust compilation of all 8 scripts (`7` Tony/Sin/`twalteur` + `1` clean-room SMC) + Manipulation/Trap Engine + Live Drive News & ForexLive `/Orders` + Opt-In Live OHLCV + Docked `Tony VFI` Sub-Pane & Overlays + Setup Radar + `32`-tool `traddy-mcp`. | Multi-crate engineering effort requiring disciplined modular design, *but* delivers 100% of Tony's actual trading workflow in one sub-millisecond Rust workstation with zero paid API keys. | **Selected** |
| **C. Approach B + Paid Tick/Broker Sockets** | Approach B plus live OANDA/IBKR/MT5 authenticated sockets. | Blocked on external paid credentials (`BLOCKER-04`); deferred behind `MarketFeedAdapter`. | Deferred |

---

## 4. Architectural Decisions & Resolved Builder-Check Specifications

### 4.1 Workspace Crate Placement (18-Crate Acyclic DAG Preserved, `0` Tier Violations)
- **`traddy-domain` (Tier 0):**
  - Add canonical `EURUSD` (`tick_size = 0.00001`, `lot_size = 100_000`) and `GBPUSD` (`tick_size = 0.00001`, `lot_size = 100_000`) to `InstrumentRegistry` (15 canonical instruments total, preserving strict `XAUUSD ≠ GC`, `XAGUSD ≠ SI`, `MNQ ≠ NQ ≠ NAS100 ≠ QQQ`, `NASDAQ_UNRESOLVED` fail-closed).
  - Include `EURUSD`, `GBPUSD`, `GC`, `SI`, `NQ`, `YM`, `NAS100` in `RiskLimitsConfig::icc_paper_sandbox().allowed_instruments`.
- **`traddy-indicators` (Tier 1 — Zero Network I/O, Zero `.unwrap()`):**
  - `src/tony_vfi.rs` (new): **`TonyApexVfiEngine`** implementing exact centered Stoch RSI (`-50..+50`, `RSI 14, Stoch 14, K=3, D=3`), `vfi_hist = k - d`, centered Williams `%R(14)` (`raw + 50`), Surgical Sync (`|ltf_k - will_centered| <= 3`), `EMA(200)`, `Wilder DMI/ADX(14)` (`> 20`), `20`-bar sample `StDev` Adaptive Volatility Diamonds (`1.5 × stdev` when `ltf_k < -20` or `> +20`), `K/D` Cross Circles, MTF (`1H` `mid_k`, `4H` `macro_k`) Waterfall gates (`macro_k < 40` / `> -40`, `mid_k < 30` / `> -30`), and `Tony Buy` / `Tony Sell` signal emission.
  - `src/manipulation.rs` (new): **`ManipulationAndStructureEngine`** combining:
    - Dual-tier causal structure (`len=5` Internal & `len=50` Swing `BOS` / `CHoCH`, `HH/HL/LL/LH`, `Strong/Weak High & Low`, `Premium [95–100%] / Equilibrium [47.5–52.5%] / Discount [0–5%]`).
    - Resting liquidity pools (`EQH`/`EQL` within `0.10..0.15 × ATR`, touch count, `UNSWEPT`/`SWEPT`) + **`Sin NY Plan` Session Liquidity Ghost Lines** (`Asia 18:00–02:00 ET`, `London 03:00–08:00 ET`, cut at exact sweep bar) + causal `PDH/PDL` (`17:00 ET` FX/CME rollover) & `PWH/PWL`.
    - **Manipulation / Stop-Hunt / Judas Swing Zones (`0..=90` pure-OHLCV base score; `+0..10` live order-flow bonus applied in `traddy-strategy`):** wick sweep beyond unswept pool/ghost line + body close inside + causal `1..=3` bar displacement FVG / volume absorption / `CHoCH` / Kill-Zone (`02:00–05:00 ET` London, `07:00–10:00 ET` NY) scoring + **Breaker Blocks** & **Rejection Order Blocks (`OB+`/`OB-`)** + **Inducement/Trap Warnings** (`MID_RANGE_NO_TRADE_ZONE`, `UNCONFIRMED_WICK_TRAP`).
    - **`Tony Fibonacci & Golden Zone` (`61.8%–70.5%`) + `Auto-OTE` (`62%–79%`) + `FVG + GZ` High-Confluence overlap + `Crystal Ball` FVG Fill-% Quality (`FRESH ○`, `PARTIAL ◐`, `EFFECTIVELY_FILLED ◉ >= 90%`, `FILLED ●`, `0..100` score) + `Turk Order-Flow Imbalance` (`low[2] <= open[1] && high >= close[1]` / `high[2] >= open[1] && low <= close[1]`) + `S/R Pro` (`pivot 10/10`, `284`-bar `10%` cluster width, `strength >= 2`, `EMA 20/50` stack)**.
  - `src/crystal_ball.rs` (new): **`CrystalBallEngine` & `SinSessionStrategies`**:
    - 5-swing ZigZag (`5/5`) sequence history with velocity (`pips_or_pts / bar`), retracement `%`, `40/25/20/15` similarity matcher, FVG proximity boost, causal Heikin-Ashi streak count, Market Phase label, normalized `HL% / HH% / LL% / LH%` probabilities, and projected Target Zone (`[zone_low, zone_high]`).
    - **`Sin NY Trading Plan [Gold Standard]`** (`08:00–08:15 ET` NY Open Box `[ny_l, ny_h, ny_mid]`, `1H EMA-50` + `Daily VWAP` filters, strict body close validation, 1-trade/session chop lock, `1:3.0 R:R` plan, and `BLOCKED (Trend/VWAP)` filter-save warnings).
    - **`Sin ICC Sniper Concepts`** (`ZLMA(15)`, `EMA 50/100/200`, `StochRSI(14) < 30 / > 70`, `Will%R(14)`, `PPO(60, 130)`, `RVOL(20) > 0.8`, `ADX(14) > 15`, `Sniper / Balanced / Aggressive` modes, `1:2.0 R:R` plan).
- **`traddy-market-data` (Tier 1):**
  - `src/live_feeds.rs` (new): `MarketFeedAdapter` trait; SSRF-proof host-allowlisted `LivePublicFeedClient` (`reqwest` `0.12` with `rustls-tls`, zero OpenSSL, redirect hop host re-verification, `3s` connect / `6s` total timeout, `2 MiB` body cap); parsers for ForexFactory JSON, Myfxbook Calendar & News RSS, ForexLive/InvestingLive RSS (`/orders`, `/sessionwraps`, `/technicalanalysis`, `/centralbank`), Fed & ECB RSS; `OrderFlowExtractor` (separating `"NQ"` → `NQ` from `"Nasdaq"/"NDX"` → `NAS100`, keeping spot `XAUUSD`/`XAGUSD` basis separate from `GC`/`SI` futures); and `PublicChartFeedAdapter` fetching **3 compact native Yahoo v8 series per live symbol** (`5m/5d`, `60m/60d`, `1d/1y`) so `H1`, `H4`, and `D1` (including `16:00 ET` cash-close `^DJI`/`^NDX`) always have rich closed history, accepting futures rollover jumps with an explicit `rollover_jump_warning` flag rather than failing closed.
- **`traddy-strategy` (Tier 2):**
  - Register `"TONY_SIN"` namespace in `RuleRegistry` (`crates/strategy/src/rules.rs`) for Tony/Sin's **7** SHA-256-verified checked-in Pine scripts (keeping `ICC` at 6 verified rules, and `Sami`/`SCI`/`CueBanks` `executable: false`).
  - `src/ide.rs` (extended): Expose all **7** Tony/Sin/`twalteur` Pine scripts in `StrategyIdeCatalog` (`GET /api/strategy-ide`) so users can browse, load, inspect, and validate Tony's scripts in Workspace `5`.
  - `src/radar.rs` (new): Cross-source ForexFactory + Myfxbook calendar fusion; `STANDARD_MACRO_SURPRISE_MODEL` for non-Sami symbols alongside `HYPOTHESIS_USER_SUPPLIED` for Tony's 33 USD Sami workbook specs; **Unified "God-Mode" `SetupRadarEngine`** combining MTF ICC + **`Tony Apex VFI`** + **`Sin NY Box`** + **`Sin ICC Sniper`** + **Manipulation/Breaker** + **`Golden Zone (FVG+GZ)`** + **`Crystal Ball` Probability** + **ForexLive `/Orders` proximity** + **Macro/Blackout Shield** + **Journal/Coach Mistake Shield** + **ICC §4.1 / NY-Box Execution Blueprint** (reporting both standard risk sizing and Funded Account daily-loss-headroom-clamped sizing without mutating `crates/risk::RiskGate`).
- **`traddy-tenancy` (Tier 1) & `deploy/postgres/0005_live_intel_rls.sql` + `traddy-supervisor` (Tier 4):**
  - **Dual-Layer Market Store:** `SupervisorEngine::twins` holds deterministic synthetic/CSV twins (keeping all existing offline vertical-slice, backtest, and Nov-2026 `/api/news` event-study tests 100% untouched); `live_twins` holds synced `LIVE_PUBLIC_DELAYED` multi-timeframe bars (`EURUSD, GBPUSD, USDJPY, GC, SI, NQ, YM, US30, NAS100`). Selecting `XAUUSD`/`XAGUSD`/`MNQ` in live mode returns `feed_status: "NO_DIRECT_PUBLIC_SPOT_FEED"` with an explicit `proxy_symbol` (`GC` / `SI` / `NQ`) switcher CTA — never conflating spot and futures prices.
  - **Delayed-Quote Freshness:** In `LIVE_PUBLIC_DELAYED` mode, quotes derived from a live closed M5 bar `< 30m` old evaluate `RiskGate` at `bar.close_time_ms + 10`; quotes `> 30m` old (weekend/stale feed) evaluate against wall-clock `now_ms`, triggering `RiskGate`'s existing `QUOTE_STALE` veto without changing a single line of `crates/risk`!
  - **Red-Folder Blackout Policy:** Default `T-15m..T+5m` caps Setup Radar score (`<= 35`) and raises `RED_FOLDER_BLACKOUT_WARNING`; turning on `strict_prop_blackout_lock: true` (or trading on any `news_trading_restricted` account like Topstep/FTMO) wires directly into `AccountState::is_news_blackout_active` for a hard `RiskGate` order veto.
  - **Enterprise Egress, Deduplicated Poller & Full PG16 `FORCE RLS` Parity:**
    - `OnPremAirGapped` always returns `403 AIRGAP_EGRESS_BLOCKED` before any socket creation.
    - `SaasPooled` / `SaasSilo` require `TRADDY_EXTERNAL_EGRESS_ENABLED=true` (default `false` → `403 EXTERNAL_EGRESS_DISABLED_BY_POLICY`); `DesktopLocal` defaults `true` (opt-out via `TRADDY_EXTERNAL_EGRESS_ENABLED=false`).
    - Process-wide `Arc<PublicFeedCache>` deduplicates upstream public HTTP fetches once per process and writes into tenant-scoped append-only SQLite WAL (`live_news_vintages` keyed by `(tenant_id, event_key, vintage_time_ms)`, `live_news_headlines`, `live_orderflow_levels`, `live_market_bars`).
    - `deploy/postgres/0005_live_intel_rls.sql` mirrors all 4 `live_*` tables in PostgreSQL 16 with `ENABLE` + `FORCE ROW LEVEL SECURITY` and composite B-tree indexes (`27 → 31` `FORCE RLS` tables verified in `pg16_live_rls_worm_gate.rs`, plus SQLite `EXPLAIN QUERY PLAN` zero-`SCAN` verification in `db_query_plan_gate.rs`).
    - `POST /api/intel/sync` and `POST /api/intel/feed-mode` require `Permission::SubmitPaperOrder` (and `MutateRiskOrPolicy` when relaxing `strict_prop_blackout_lock`).
  - **Standalone `traddy-mcp` (`26 → 32` Tools, Zero Outbound Sockets):** Reads shared SQLite WAL / in-memory engines deterministically (zero HTTP egress from `traddy-mcp`, live orders permanently barred `-32601`):
    1. `get_manipulation_zones`
    2. `get_tony_apex_vfi`
    3. `get_crystal_ball_prediction`
    4. `get_sin_session_plans` (`Sin NY 08:00-08:15 Box` + `Sin ICC Sniper` + `Ghost Liquidity`)
    5. `get_setup_radar`
    6. `get_live_drive_news` (includes parsed ForexLive institutional order levels)

---

## 5. Mathematical & Causal Invariant Specifications

1. **Strict Point-in-Time Causal Equivalence (Zero Repainting Proof):**
   - All zone/level structs use **Immutable-Birth + Point-in-Time Causal Lifecycle** fields (`formed_bar_idx`, `formed_at_ms`, `initial_score` never mutate; lifecycle fields `confirmed_at_ms`, `status`, `fill_pct`, `swept_at_ms` update causally on later closed bars).
   - Property test `tony_and_manipulation_engines_are_point_in_time_causal`: for any bar series `bars[0..N]` and every prefix `k in 25..N`, `evaluate(&bars[0..k])` equals `evaluate_as_of(&bars[0..N], bars[k-1].close_time_ms)` bit-for-bit across `TonyApexVfiEngine`, `ManipulationAndStructureEngine`, and `CrystalBallEngine`.
2. **Authoritative `America/New_York` (US-ET) Session Clocks (From Tony's Scripts):**
   - DST transitions follow US Energy Policy Act 2005 (2nd Sunday March `02:00` → 1st Sunday Nov `02:00`), keeping `traddy_domain::classify_session` untouched for backward compatibility while providing dedicated `classify_sin_sessions_et(ts_ms)`:
     - `NY Open Box`: `08:00–08:15 ET` (active until `17:00 ET` daily close, max 1 signal/day)
     - `Ghost Liquidity Sessions`: `Asia 18:00–02:00 ET`, `London 03:00–08:00 ET`
     - `ICC Sniper Kill Zones`: `Asia 19:00–00:00 ET`, `London 02:00–05:00 ET`, `NY 07:00–10:00 ET`
     - `Full Sessions (Toolkit/Crystal Ball)`: `Asia 18:00–03:00 ET`, `London 03:00–12:00 ET`, `NY 08:00–17:00 ET`
     - `PDH / PDL Rollover`: `17:00 ET` daily FX/CME close.
3. **Exact Per-Script Formula & Threshold Reference (Builder Specification):**
   - **#1 `Tony VFI [Apex Predator 3%]` (Verbatim `/home/antigravity/.traddy_private/pine_inbox/tony_vfi_apex_predator.pine`):** `rsi = WilderRSI(close, 14)`, `st = 100*(rsi - min14(rsi))/max(eps, max14(rsi)-min14(rsi))`, `k = SMA(st, 3)`, `d = SMA(k, 3)`, `ltf_k = k - 50`, `ltf_d = d - 50`, `vfi_hist = ltf_k - ltf_d`; causal closed-bar HTF `mid_k` (`60m`) & `macro_k` (`240m`); `will_centered = 100*(close - max14(high))/max(eps, max14(high)-min14(low)) + 50`; `is_synced = |ltf_k - will_centered| <= 3.0`; `EMA(200)` + `Wilder ADX(14) > 20.0`; `macro_ok_buy = macro_k < 40`, `macro_ok_sell = macro_k > -40`, `macro_uptrend = macro_k > macro_k_prev`; `mid_ok_buy = mid_k < 30`, `mid_ok_sell = mid_k > -30`; `ltf_mom = ltf_k - ltf_k_prev`, `mom_thresh = 1.5 * SampleStDev(ltf_mom, 20)` (or `5.0`); `big_swing_up = ltf_mom > mom_thresh && ltf_k < -20`, `big_swing_dn = ltf_mom < -mom_thresh && ltf_k > 20`; `tony_buy = crossover(ltf_k, ltf_d) && (big_swing_up || prev_big_swing_up) && ltf_k < -20 && waterfall_buy`; `tony_sell = crossunder(ltf_k, ltf_d) && ltf_k > 20 && waterfall_sell`.
   - **#2 Clean-Room MIT `SMC`:** Dual-tier causal `swings(5)` (internal) and `swings(50)` (swing) `BOS`/`CHoCH`, trailing `Strong/Weak High & Low`, `Premium [95–100%] / Equilibrium [47.5–52.5%] / Discount [0–5%]`, ATR(200)-filtered (`(high-low) < 2*ATR`) Internal/Swing Order Blocks invalidated when `close` breaks boundary, `EQH`/`EQL` (`3`-bar confirmation within `0.10 * ATR`), and causal `PDH/PDL` & `PWH/PWL`.
   - **#3 `Tony Market Structure & Fibonacci Toolkit`:** Confirmed `5/5` pivots + live developing swings (`minFibRangePips = 30.0`, `equalPivotTicks = 10`), Auto-Fib (`0, 23.6, 38.2, 50, 61.8, 70.5, 78.6, 100%`, invalidated on close beyond `100%`), Golden Zone `[61.8%, 70.5%]`, `FVG + GZ` interval intersection badge, `✕` Golden Zone touch marker, 5-TF Trend Score (`0..100%`, High Conviction `>= 75%`: `40%` HTF trend + `30%` current TF structure + `20%` momentum + `10%` Fib/FVG confluence), and `ASIA/LDN/NY` High/Low/Mid lines.
   - **#4 `Sin NY Trading Plan [Gold Standard]`:** `Asia 18:00–02:00 ET` & `London 03:00–08:00 ET` Ghost Liquidity High/Low lines cut on exact sweep bar; `08:00–08:15 ET` NY Open Box `[ny_l, ny_h]` (`ny_mid = 0.5*(ny_h+ny_l)`, active `08:15–17:00 ET`, max 1 trade/session); `1H EMA(50)` + `Daily VWAP` (`17:00 ET` session anchor) filters; Bull break on closed bar `close > ny_h`: `entry = close`, `sl = ny_l`, `tp = entry + 3.0 * (entry - ny_l)` when `close > ema50_1h && close > daily_vwap`, else `LONG_BLOCKED_TREND_VWAP`; Bear break on closed bar `close < ny_l`: `entry = close`, `sl = ny_h`, `tp = entry - 3.0 * (ny_h - entry)` when `close < ema50_1h && close < daily_vwap`, else `SHORT_BLOCKED_TREND_VWAP`.
   - **#5 `Sin ICC Sniper Concepts`:** Kill Zones (`Asia 19:00–00:00`, `London 02:00–05:00`, `NY 07:00–10:00 ET`); `EMA 50/100/200`, `ZLMA(15) = EMA(2*close - EMA(close, 15), 15)`, `StochRSI(14,14,3)` (`<30` / `>70`), `Will%R(14)` (`<-70` / `>-30`), `PPO(60,130) = 100*(EMA60-EMA130)/EMA130` slope, `RVOL(20) > 0.8`, `ADX(14) > 15`; modes: `Sniper` (all gates: Kill Zone + `EMA200` + `ZLMA15`/EMA stack + sweep or `2x`-wick/engulfing rejection + `StochRSI` & `Will%R` extreme + `PPO` slope + `RVOL > 0.8` + `ADX > 15`), `Balanced` (Kill Zone + `EMA200` + sweep/rejection + `StochRSI`-or-`Will%R` extreme + `RVOL > 0.8` + `ADX > 15`), `Aggressive` (`EMA200` + sweep/rejection + `ZLMA15`-or-`PPO` slope); `Auto-OTE [62%..79%]` retracement, `OB+`/`OB-` box, and `1:2.0 R:R` plan (`SL` beyond sweep/rejection extreme `± 0.15*ATR(14)`).
   - **#6 `Sin Market Structure Crystal Ball` (`V2.0 DYNAMIC`):** Alternating `5/5` ZigZag (`20` swings, `500`-bar lookback) recording `HH/HL/LL/LH`, `velocity` (`pips_or_pts / bar`), `retracement_pct`, `broke_structure`; 5-swing historical similarity matcher (`score = 40*seq_match + 25*vel_sim + 20*size_sim + 15*bos_match`, threshold `> 40`, recency weights `1.0 / 0.85 / 0.70`), adjusted by live structure breach, `<= 20 pips` proximity to FVG (`Fill-%` quality `0..100`: size `30` + freshness `30` + retests `20` + age `20`, `FRESH ○`, `PARTIAL ◐`, `EFFECTIVELY_FILLED ◉ >= 90%`, `FILLED ●`), and causal Heikin-Ashi `>= 3` streak -> normalized `HL% / HH% / LL% / LH%` + p25..p75 Target Zone `[zone_low, zone_high]`.
   - **#7 `Turk Order-Flow Imbalance` (`© twalteur`, `MPL-2.0`):** `top_imbalance` when `low[2] <= open[1] && high[0] >= close[1] && low[2] > high[0]` (`[high[0], low[2]]`); `bottom_imbalance` when `high[2] >= open[1] && low[0] <= close[1] && low[0] > high[2]` (`[high[2], low[0]]`), extending right (max `50`) until pierced by a subsequent bar.
   - **#8 `Support/Resistance Pro V6 Sleek`:** `10/10` pivot highs/lows (up to `100`), `284`-bar range, `10%` cluster tolerance, `strength >= 2` touches, `zone_width = 2%` of `300`-bar range, top `20` S/R zones + `284`-bar High/Low rails + causal `5m/15m/1H/4H EMA(20) > EMA(50)` matrix.

---

## 6. REST API, OpenAPI 3.1.0 (`51` Paths), Copilot & Frontend UX

### New REST Endpoints (All Mounted & Verified Live Against `docs/openapi.json`)
1. `GET /api/intel/suite?symbol=XAUUSD&tf=M5` — Returns full unified chart intelligence payload in one compressed response: `tony_vfi` series + signals, `manipulation` (EQH/EQL, Ghost Lines, Manipulation Zones, Breaker/Order Blocks, Inducement warnings), `toolkit` (`Golden Zone 61.8–70.5%`, `Auto-OTE`, `FVG + GZ` & `Fill-%` FVGs, `Turk Imbalances`, `S/R Pro` clusters, `EMA 50/100/200` + `ZLMA 15` + `Daily VWAP`), `crystal_ball` (`HL%/HH%/LL%/LH%`, trail, phase, velocity, target zone), `sin_plans` (`NY 08:00–08:15 Box` + `ICC Sniper` signal & R:R lines), and `orderflow_levels`.
2. `GET /api/intel/manipulation?symbol=XAUUSD&tf=M5` — Focused manipulation, liquidity pools, ghost lines & breaker report.
3. `GET /api/intel/radar?risk_pct=0.5&sniper_mode=balanced` — Ranked multi-symbol "God-Mode" Setup Radar + Execution Blueprints + Mistake Shield.
4. `GET /api/intel/live-news?currency=ALL&category=ALL` — Fused Google Drive 5-source calendar + Sami `La Tempête`/`Le Calme` + Red-Folder Blackout + ForexLive institutional order book + source health.
5. `POST /api/intel/sync` — Bounded async live sync of Drive news feeds and/or public MTF OHLCV bars (`403` in `OnPremAirGapped` or when enterprise egress is disabled).
6. `POST /api/intel/feed-mode` — Toggle `LIVE_PUBLIC_DELAYED` vs `SYNTHETIC_SANDBOX` and configure `blackout_pre_mins`, `blackout_post_mins`, and `strict_prop_blackout_lock`.

### Workstation UI Upgrades (`apps/workstation/` — Dark `1440×900` & Light `1024×768`, `0 px` Overflow)
1. **Topbar Live Macro Blackout Pill & `LIVE / SANDBOX` Switch (`App.tsx`):** Live ticking Red-Folder countdown (`NEXT RED: US CPI T-12m` / `BLACKOUT LOCK`), Prop-Lock indicator, and 1-click `LIVE PUBLIC` / `SANDBOX` switch with honest provenance badge.
2. **Trading Terminal (`2`) — Tony's Full Chart Suite + Docked `TONY APEX VFI` Sub-Pane (`CanvasChart.tsx` + `TonyVfiSubPane.tsx`):**
   - Clean HUD preset toggles: **`Manipulation & Ghost Liq`**, **`Golden Fib & S/R`**, **`NY 8:00 Box & Sniper`**, **`Inst. Orders`**, **`Crystal Ball`**, and **`Tony VFI`**.
   - **Docked Synchronized `TONY APEX VFI` Sub-Pane** underneath the main chart (sharing exact horizontal bar viewport/crosshair sync via `SYNC_GROUP_BUS` at 60+ FPS!): renders 4H Waterfall flow background, 4-state Histogram, `VFI K` & `VFI D` lines, `-30 / 0 / +30` levels, Surgical Sync badge, Adaptive Momentum Diamonds, Cross Circles, and `APEX BUY ▲` / `APEX SELL ▼` markers!
   - **Compact Non-Overlapping "Crystal Ball & Sin Plan" HUD Card / Drawer:** Shows `Trail (HL→HH→...)`, `Phase`, `HL% / HH% / LL% / LH%` bars, `Trend Score %`, `NY 8:00 Box Status (1H EMA + VWAP)`, `Tony VFI Waterfall Status`, and 1-click **`Stage Paper Order`** / **`Copy Plan`**.
3. **Command Center (`1`) — Unified "Unfair Edge" Setup Radar (`SetupRadarPanel.tsx`):**
   - Ranks all tracked symbols by `Composite Edge Score (0..100)` with instant badges for `TONY APEX ▲/▼`, `NY BOX BREAK`, `JUDAS SWEEP`, `FVG + GOLDEN ZONE`, `CRYSTAL BALL %`, `FOREXLIVE ORDERS`, `SAMI MACRO`, and `MISTAKE SHIELD`, with 1-click jump to Terminal or Paper Staging.
4. **Macro & News (`4`) — Live Google Drive News & Institutional Order-Flow Hub (`LiveDriveNewsHub.tsx`):**
   - Live status & `Sync Live Feeds` control for all 5 Google Drive sources + Fed/ECB, fused Sami `La Tempête`/`Le Calme` calendar, parsed ForexLive resting Bids/Offers/Stops/Option Expiries table (click to jump to symbol chart), and Session Wraps wire above the existing Historical Event Study.
5. **Strategy IDE (`5`) — Tony/Sin 7-Script Arsenal Browser:**
   - Instant dropdown to load & inspect all 7 checked-in Tony/Sin/`twalteur` Pine scripts (`Tony VFI Apex Predator`, `Tony MS & Fib Toolkit`, `Sin NY Trading Plan Gold`, `Sin ICC Sniper`, `Sin Crystal Ball`, `Turk Imbalance`, `S/R Pro MTF V6`) alongside `ICC Canonical v6`.

---

## 7. Verification Gate Checklist
- Property-based point-in-time causality tests proving **zero repainting / zero future leakage** across `TonyApexVfiEngine`, `ManipulationAndStructureEngine`, and `CrystalBallEngine`.
- Golden-fixture offline unit tests for all 8 script engines (`7` Tony/Sin/`twalteur` + `1` clean-room SMC) + all 5 Google Drive live feed parsers + SSRF redirect hop blocker + `OnPremAirGapped` / `SaasPooled` egress blocks.
- Live PostgreSQL 16 `FORCE RLS` gate (`31/31` tables, `0` violations, `0` Seq Scans) + SQLite `EXPLAIN QUERY PLAN` gate (`0` unindexed `SCAN`) + OpenAPI 3.1.0 `51/51` live route-mount parity + `32/32` `traddy-mcp` tools (`-32601` live-order bar) + `6/6` Z3 proofs + `20/20` Tier-1 safety mutations + `14/14` Playwright Dark/Light E2E (`0` errors, `0 px` overflow, `60+ FPS` pan/zoom) + live `POST /api/intel/sync` smoke proof against real public Drive feeds.
