# Vesper "Unfair Edge" Live Intelligence, Manipulation Engine, Google Drive News & 8-Script Suite Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Compile Tony/Sin's 8-script TradingView arsenal (`Tony VFI Apex Predator`, clean-room `SMC`, `Tony MS & Fib Toolkit`, `Sin NY Trading Plan Gold`, `Sin ICC Sniper`, `Sin Crystal Ball`, `Turk Imbalance`, `S/R Pro MTF V6`), deep causal manipulation/trap detection, live Google Drive 5-source news & ForexLive institutional order-flow fusion, opt-in live public multi-timeframe OHLCV sync, docked WebGL2/Canvas2D `TONY APEX VFI` sub-pane + overlays, Unified Setup Radar, and `32`-tool `traddy-mcp` natively into Vesper.

**Architecture:** Preserve the acyclic 18-crate DAG (`0` tier violations) by placing `EURUSD`/`GBPUSD` and `America/New_York` Sin session clocks in Tier-0 `traddy-domain`, pure-math strictly causal `O(N)` indicator/manipulation/session engines in Tier-1 `traddy-indicators`, SSRF-hardened host-allowlisted public feed adapters in Tier-1 `traddy-market-data`, `"TONY_SIN"` rule/IDE integration and Unified `SetupRadarEngine` in Tier-2 `traddy-strategy`, dual-layer `live_twins` + 4 tenant-scoped SQLite WAL / PostgreSQL 16 `FORCE RLS` `live_*` tables + `/api/intel/*` + `32`-tool `traddy-mcp` in Tier-4 `traddy-supervisor`, and synchronized `TonyVfiSubPane` + clean HUD overlays + Radar + Live Drive News Hub in `apps/workstation`.

**Tech Stack:** Rust 2021 (`axum 0.7`, `rusqlite 0.32` WAL, `postgres 0.19` PG16 `FORCE RLS`, `reqwest 0.12` `rustls-tls`, `quick-xml`, `rust_decimal`, `proptest`), React 18 + TypeScript 5 + Vite + Vitest + WebGL2/Canvas2D (`SYNC_GROUP_BUS`), Playwright, Z3, CycloneDX SBOM.

**Spec:** `docs/superpowers/specs/2026-12-29-vesper-unfair-edge-live-intelligence-design.md`

## Global Constraints

- **Paper-Only Permanent Enforcement:** `allow_automated_live_submission` MUST remain `false`; `POST /api/paper/order` rejects `mode: "live"` or `is_live_order_attempt: true` with `HTTP 403`; `traddy-mcp` rejects any live-order tool name with JSON-RPC `-32601`.
- **License Hygiene:** Never commit LuxAlgo `SMC` (`CC BY-NC-SA 4.0`) source text into Git; implement clean-room MIT Rust algorithms only. Check in the 7 Tony/Sin/`twalteur` scripts under `strategies/pine/tony_suite/` (`tony_vfi_apex_predator.pine` verbatim `USER_VERBATIM_PINE` SHA-256 `0453282b9404e043f646811e25e3291aa5feec9fda9e114935f930c79aad4937`; 6 canonical zero-lookahead presets `VESPER_CANONICAL_PINE_FROM_USER_SPEC`, preserving `© twalteur` `MPL-2.0` header + `THIRD_PARTY_NOTICES.md` entry on `turk_orderflow_imbalance.pine`).
- **Strict Point-in-Time Causality (Zero Repainting / Zero Lookahead):** No indicator, HTF filter, daily/weekly high-low, session line, or manipulation zone may read bars with `close_time_ms > as_of_ms` or unclosed bars (`!candle.is_closed`); Pine `lookahead_on` calls are upgraded to causal closed-bar HTF lookups.
- **18-Crate Acyclic Architecture & Zero `.unwrap()` in Production Safety/Indicator Paths:** `python3 scripts/check_architecture_boundaries.py` must pass with `0` violations and `cargo clippy --workspace --all-targets -- -D warnings` must pass with `0` warnings.
- **Enterprise Egress & Multi-Tenant RLS Parity:** `OnPremAirGapped` blocks all outbound sync (`403 AIRGAP_EGRESS_BLOCKED`) before socket creation; `SaasPooled`/`SaasSilo` require `TRADDY_EXTERNAL_EGRESS_ENABLED=true` (`403 EXTERNAL_EGRESS_DISABLED_BY_POLICY` otherwise); all 4 new `live_*` tables enforce tenant composite indexes in SQLite WAL (`0` unindexed `SCAN`) and `ENABLE` + `FORCE ROW LEVEL SECURITY` in `deploy/postgres/0005_live_intel_rls.sql` (`31/31` RLS tables).
- **Instructor Honesty:** Keep `ICC` at `6` executable verified rules, `Sami` (`HYPOTHESIS_USER_SUPPLIED`), `CueBanks` (`UNVERIFIED_MISSING_SOURCE`), and `SCI` (`0` rules) non-executable, and isolate user scripts under `InstructorNamespace::TonySin`.

## Review Focus

1. **Degenerate flat-price / zero-range / zero-volume bars (`high == low`, `rsi_max == rsi_min`, `volume == 0`):** `TonyApexVfiEngine`, `ManipulationAndStructureEngine`, `CrystalBallEngine`, and `SinSessionStrategies` must return finite deterministic neutral values (`0.0` / `None`) with zero `NaN`, `±Inf`, or division-by-zero panics (pinned in Task 2).
2. **US EST/EDT Daylight Saving Time boundary transitions (2nd Sunday March & 1st Sunday November):** `classify_sin_sessions_et` must shift UTC offsets (`-5h` vs `-4h`) accurately so `08:00–08:15 ET` NY Open Box, Kill Zones, and `17:00 ET` `PDH/PDL` rollovers never drift by 1 hour across DST switches (pinned in Task 1).
3. **SSRF redirect hop from an allowlisted domain to a disallowed or loopback/private host:** `LivePublicFeedClient` must re-validate scheme (`https`) and host allowlist on every HTTP redirect hop — permitting `www.forexlive.com -> investinglive.com` while failing closed (`FeedError::DisallowedHost`) on redirects to `127.0.0.1`, `localhost`, RFC1918 IPs, or non-allowlisted hosts (pinned in Task 3).
4. **Unreleased empty/entity-escaped calendar actuals (`""`, `"&nbsp;"`) & suffixed values (`"254K"`, `"-0.3%"`) across ForexFactory + Myfxbook:** Empty actuals must parse as `None` (never `0.0`, which would fabricate a massive negative `La Tempête` surprise), suffixes must parse cleanly without corrupting units, and duplicate FF/Myfxbook rows for the same release must fuse into one event (pinned in Task 3 & Task 4).
5. **Spot vs Futures basis separation & stale weekend quotes in `LIVE_PUBLIC_DELAYED` mode:** Selecting `XAUUSD`, `XAGUSD`, or `MNQ` in live mode must never silently use `GC`/`SI`/`NQ` futures prices (returning `NO_DIRECT_PUBLIC_SPOT_FEED` + `proxy_symbol`), and live bars older than `30` minutes must evaluate `RiskGate` at wall-clock `now_ms` so paper orders fail closed with `QUOTE_STALE` (pinned in Task 5).

---

### Task 1: Domain FX Symbols (`EURUSD`, `GBPUSD`), `America/New_York` Sin Session Clocks & 7 Tony/Sin Pine Scripts

**Files:**
- Modify: `crates/domain/src/lib.rs`
- Create: `strategies/pine/tony_suite/tony_vfi_apex_predator.pine`
- Create: `strategies/pine/tony_suite/tony_ms_fibonacci_toolkit.pine`
- Create: `strategies/pine/tony_suite/sin_ny_trading_plan_gold.pine`
- Create: `strategies/pine/tony_suite/sin_icc_sniper_concepts.pine`
- Create: `strategies/pine/tony_suite/sin_ms_crystal_ball.pine`
- Create: `strategies/pine/tony_suite/turk_orderflow_imbalance.pine`
- Create: `strategies/pine/tony_suite/sr_pro_mtf_v6_sleek.pine`
- Modify: `evidence/SOURCE_MANIFEST.json`
- Modify: `THIRD_PARTY_NOTICES.md`

**Interfaces:**
- Produces in `traddy_domain`:
  - `InstrumentRegistry::canonical()` extended with `"EURUSD"` (`AssetClass::Spot`, `tick_size = dec!(0.00001)`, `tick_value_usd = dec!(1.00)`, `contract_multiplier = dec!(100000)`, `min_quantity = dec!(0.01)`, `quantity_step = dec!(0.01)`, `quote_currency = "USD"`) and `"GBPUSD"` (same FX spot spec), plus both added to `RiskLimitsConfig::icc_paper_sandbox().allowed_instruments`.
  - `pub struct SinSessionSnapshot { pub ny_trading_day_key: i32, pub ny_minutes_from_midnight: u16, pub is_ny_open_box_window: bool, pub is_ny_box_active_session: bool, pub ghost_session: Option<GhostSessionKind>, pub sniper_killzone: Option<SniperKillZone>, pub toolkit_session: Option<ToolkitSessionKind> }`
  - `pub enum GhostSessionKind { Asia, London }` (`Asia`: `18:00..02:00 ET`, `London`: `03:00..08:00 ET`)
  - `pub enum SniperKillZone { Asia, London, NewYork }` (`Asia`: `19:00..00:00 ET`, `London`: `02:00..05:00 ET`, `NewYork`: `07:00..10:00 ET`)
  - `pub enum ToolkitSessionKind { Asia, London, NewYork }` (`Asia`: `18:00..03:00 ET`, `London`: `03:00..12:00 ET`, `NewYork`: `08:00..17:00 ET`)
  - `pub fn classify_sin_sessions_et(timestamp_ms: i64) -> SinSessionSnapshot` (where `ny_trading_day_key` rolls over at `17:00 ET` FX/CME daily close, `is_ny_open_box_window` is `08:00..08:15 ET` `[480..495)`, and `is_ny_box_active_session` is `08:15..17:00 ET` `[495..1020)`).
  - `pub fn instrument_pip_size(symbol: &str) -> Decimal` (`EURUSD`/`GBPUSD` → `0.0001`, `USDJPY` → `0.01`, `XAUUSD`/`GC`/`MGC` → `0.10`, `XAGUSD`/`SI` → `0.01`, indices `NQ`/`MNQ`/`NAS100`/`US30`/`YM`/`QQQ` → `1.0`).

- [ ] **Step 1: Write failing unit tests in `crates/domain/src/lib.rs`**
  Add tests `eurusd_and_gbpusd_resolve_in_canonical_registry_and_sandbox` and `sin_sessions_et_tracks_est_and_edt_dst_boundaries` verifying `EURUSD` & `GBPUSD` tick/dollar-risk math, `08:00–08:15 ET` NY box classification across January (EST `13:05 UTC`) and July (EDT `12:05 UTC`), `17:00 ET` `ny_trading_day_key` rollover, and `instrument_pip_size`.

- [ ] **Step 2: Run `cargo test -p traddy-domain` to verify RED**
  Run: `cargo test -p traddy-domain sin_sessions_et`
  Expected: FAIL to compile (`classify_sin_sessions_et` and `SinSessionSnapshot` missing).

- [ ] **Step 3: Implement domain extensions & archive the 7 Tony/Sin/`twalteur` Pine scripts**
  - Implement `EURUSD`, `GBPUSD`, `SinSessionSnapshot`, `classify_sin_sessions_et`, and `instrument_pip_size` in `crates/domain/src/lib.rs` (update any existing `InstrumentRegistry` count assertion from `13` to `15`).
  - Copy `/home/antigravity/.traddy_private/pine_inbox/tony_vfi_apex_predator.pine` verbatim to `strategies/pine/tony_suite/tony_vfi_apex_predator.pine` (verify SHA-256 `0453282b9404e043f646811e25e3291aa5feec9fda9e114935f930c79aad4937`).
  - Author clean, compilable, zero-lookahead (`lookahead=barmerge.lookahead_off`) Pine v6/v5 files for the remaining 6 Tony/Sin/`twalteur` scripts in `strategies/pine/tony_suite/` matching Section 5.3 of the Spec (`turk_orderflow_imbalance.pine` carrying its `MPL-2.0` `© twalteur` license header). Never place any LuxAlgo `CC BY-NC-SA` text in Git.
  - Record all 7 files with authentic SHA-256 digests and honest provenance (`USER_VERBATIM_PINE` for #1, `VESPER_CANONICAL_PINE_FROM_USER_SPEC` for #2–#7) in `evidence/SOURCE_MANIFEST.json`, and add the `MPL-2.0` file-level notice for `strategies/pine/tony_suite/turk_orderflow_imbalance.pine` to `THIRD_PARTY_NOTICES.md`.

- [ ] **Step 4: Run `traddy-domain` and workspace affected tests to verify GREEN**
  Run: `cargo test -p traddy-domain`
  Expected: PASS (all existing + new domain tests green).

- [ ] **Step 5: Commit Task 1**
  Commit `crates/domain/src/lib.rs`, `strategies/pine/tony_suite/`, `evidence/SOURCE_MANIFEST.json`, and `THIRD_PARTY_NOTICES.md`.

---

### Task 2: Native Causal Rust 8-Script & Deep Manipulation Engines (`traddy-indicators`)

**Files:**
- Modify: `crates/indicators/src/lib.rs`
- Create: `crates/indicators/src/tony_vfi.rs`
- Create: `crates/indicators/src/manipulation.rs`
- Create: `crates/indicators/src/crystal_ball.rs`

**Interfaces:**
- Consumes: `traddy_domain::{Candle, Side, Timeframe, classify_sin_sessions_et, instrument_pip_size, GhostSessionKind, SniperKillZone, ToolkitSessionKind}`.
- Produces in `traddy_indicators`:
  - `tony_vfi.rs`:
    - `TonyVfiConfig` (defaults matching Pine: `rsi_len: 14, stoch_len: 14, smooth_k: 3, smooth_d: 3, will_len: 14, sync_thresh: 3.0, use_ema200: true, use_adx20: true, use_adaptive_diamonds: true, use_sync: true`)
    - `TonyVfiPoint { open_time_ms: i64, close_time_ms: i64, ltf_k: f64, ltf_d: f64, vfi_hist: f64, mid_k: f64, macro_k: f64, will_centered: f64, sync_diff: f64, is_synced: bool, ema200: Option<f64>, adx14: Option<f64>, macro_uptrend: bool, diamond_up: bool, diamond_down: bool, cross_up: bool, cross_dn: bool, waterfall_buy: bool, waterfall_sell: bool, tony_buy: bool, tony_sell: bool }`
    - `TonyVfiReport { symbol: String, timeframe: Timeframe, latest: Option<TonyVfiPoint>, points: Vec<TonyVfiPoint>, recent_signals: Vec<TonyVfiSignal> }`
    - `pub fn evaluate_tony_apex_vfi(ltf_bars: &[Candle], mid_h1_bars: &[Candle], macro_h4_bars: &[Candle], cfg: &TonyVfiConfig) -> TonyVfiReport`
    - `pub fn evaluate_tony_apex_vfi_as_of(ltf_bars: &[Candle], mid_h1_bars: &[Candle], macro_h4_bars: &[Candle], as_of_ms: i64, cfg: &TonyVfiConfig) -> TonyVfiReport`
  - `manipulation.rs`:
    - Clean-room dual-tier SMC (`Internal` `5/5`, `Swing` `50/50` `BOS`/`CHoCH`, `Strong/Weak High & Low`, `Premium [95..100%] / Equilibrium [47.5..52.5%] / Discount [0..5%]`, ATR(200) `< 2*ATR` Order Blocks invalidated on close break, causal `17:00 ET` `PDH/PDL` & weekly `PWH/PWL`)
    - `LiquidityPool` (`EQH`/`EQL` `3/3` pivots within `0.10 * ATR`, touch count, `UNSWEPT`/`SWEPT`)
    - `GhostLiquidityLine` (`Asia 18:00–02:00 ET` & `London 03:00–08:00 ET` session High/Low lines emitted at session close and cut at exact `swept_at_ms` bar)
    - `ManipulationZone` (`id`, `kind`: `BullishJudasSweep` | `BearishJudasSweep` | `StopHuntReversal`, `formed_bar_idx`, `formed_at_ms`, `confirmed_at_ms`, `zone_low`, `zone_high`, `swept_pool_price`, `initial_score: u8` `0..=90`, `has_displacement_fvg: bool`, `has_choch_reclaim: bool`, `in_killzone: bool`, `status`: `Active` | `Mitigated` | `Invalidated`)
    - `BreakerBlock`, `InducementWarning` (`MID_RANGE_NO_TRADE_ZONE`, `UNCONFIRMED_WICK_TRAP`), `GoldenFibSnapshot` (`5/5` pivots `>= 30 pips`, `0..100%` Fib levels, `golden_zone: (f64, f64)` `[61.8%, 70.5%]`, `auto_ote: (f64, f64)` `[62%, 79%]`, `fvg_gz_overlaps`, `golden_zone_touched`, `trend_score_pct: u8`), `FvgQualityBox` (`fill_pct`, `quality_score: u8`, `state`: `Fresh` | `Partial` | `EffectivelyFilled` | `Filled`), `TurkImbalanceBox` (max `50` unpierced boxes), `SrProClusterZone` (`10/10` pivots, `284`-bar `10%` cluster width, `strength >= 2`, top `20` zones + `range_284_high`/`low`), and `OverlayLineSeries` (`ema50`, `ema100`, `ema200`, `zlma15`, `daily_vwap`, `session_levels`).
    - `pub fn evaluate_manipulation_and_toolkit(ltf_bars: &[Candle], h1_bars: &[Candle], h4_bars: &[Candle], d1_bars: &[Candle]) -> ManipulationToolkitReport`
    - `pub fn evaluate_manipulation_and_toolkit_as_of(ltf_bars: &[Candle], h1_bars: &[Candle], h4_bars: &[Candle], d1_bars: &[Candle], as_of_ms: i64) -> ManipulationToolkitReport`
  - `crystal_ball.rs`:
    - `CrystalBallReport` (`trail: Vec<SwingLabel>`, `market_phase: String`, `hl_prob_pct: f64`, `hh_prob_pct: f64`, `ll_prob_pct: f64`, `lh_prob_pct: f64` summing to `100.0` when `>= 5` swings exist, `matched_windows: usize`, `top_similarity_score: f64`, `ha_streak: i32`, `target_zone: Option<(f64, f64)>`)
    - `SinNyBoxPlan` (`trading_day_key: i32`, `box_high: Option<f64>`, `box_low: Option<f64>`, `box_mid: Option<f64>`, `ema50_1h: Option<f64>`, `daily_vwap: Option<f64>`, `status`: `BuildingBox` | `Armed` | `TriggeredLong` | `TriggeredShort` | `BlockedTrendVwapLong` | `BlockedTrendVwapShort` | `SessionClosed`, `entry: Option<f64>`, `stop_loss: Option<f64>`, `take_profit_3r: Option<f64>`)
    - `SinIccSniperMode { Sniper, Balanced, Aggressive }` & `SinIccSniperReport` (`mode`, `active_killzone`, `mtf_ema200_bull: [bool; 4]`, `zlma15`, `ppo_slope`, `rvol20`, `adx14`, `latest_signal: Option<SniperSignalPlan>`)
    - `pub fn evaluate_crystal_ball_and_sin_plans(ltf_bars: &[Candle], m15_bars: &[Candle], h1_bars: &[Candle], h4_bars: &[Candle], mode: SinIccSniperMode) -> CrystalBallSinReport`
    - `pub fn evaluate_crystal_ball_and_sin_plans_as_of(ltf_bars: &[Candle], m15_bars: &[Candle], h1_bars: &[Candle], h4_bars: &[Candle], as_of_ms: i64, mode: SinIccSniperMode) -> CrystalBallSinReport`

- [ ] **Step 1: Write failing tests across `tony_vfi.rs`, `manipulation.rs`, and `crystal_ball.rs`**
  Include:
  1. `tony_vfi_emits_diamond_and_waterfall_synced_buy_and_sell_signals`
  2. `manipulation_detects_eqh_sweep_judas_zone_ghost_line_cut_fvg_gz_and_turk_imbalance`
  3. `sin_ny_box_triggers_3r_breakout_and_blocks_counter_vwap_chop`
  4. `crystal_ball_probabilities_normalize_to_100_and_project_target_zone`
  5. `flat_zero_range_and_zero_volume_bars_never_produce_nan_or_panic` (Review Focus #1)
  6. `proptest` `tony_and_manipulation_engines_are_point_in_time_causal`: for arbitrary closed candle series `bars[0..N]` (`N in 40..90`) and prefixes `k in 25..N`, `evaluate_*(&bars[..k], ...)` equals `evaluate_*_as_of(&bars, ..., bars[k-1].close_time_ms)` bit-for-bit.

- [ ] **Step 2: Run `cargo test -p traddy-indicators` to verify RED**
  Run: `cargo test -p traddy-indicators`
  Expected: FAIL until engine implementations are completed.

- [ ] **Step 3: Implement `tony_vfi.rs`, `manipulation.rs`, and `crystal_ball.rs` and re-export in `crates/indicators/src/lib.rs`**
  Follow Section 5.3 of the Spec exactly, filtering out `!c.is_closed` or `c.close_time_ms > as_of_ms`, using causal binary-search lookup `htf.close_time_ms <= ltf.close_time_ms` for all HTF series (zero `lookahead_on`), bounding active boxes (`<= 50` Turk imbalances, `<= 20` S/R Pro zones, `<= 12` active Order/Breaker/Manipulation zones), and using zero `.unwrap()` in production code.

- [ ] **Step 4: Run `cargo test -p traddy-indicators` & `clippy` to verify GREEN**
  Run: `cargo test -p traddy-indicators && cargo clippy -p traddy-indicators --all-targets -- -D warnings`
  Expected: PASS with `0` warnings.

- [ ] **Step 5: Commit Task 2**
  Commit `crates/indicators/`.

---

### Task 3: SSRF-Proof Live Google Drive 5-Source News, ForexLive `/Orders` Extractor & Multi-TF Public OHLCV Client (`traddy-market-data`)

**Files:**
- Modify: `Cargo.toml`
- Modify: `crates/market-data/Cargo.toml`
- Modify: `crates/market-data/src/lib.rs`
- Create: `crates/market-data/src/live_feeds.rs`

**Interfaces:**
- Consumes: `traddy_domain::{Candle, DeploymentMode, InstrumentRegistry, Timeframe}`.
- Produces in `traddy_market_data::live_feeds`:
  - `ALLOWED_PUBLIC_FEED_HOSTS: &[&str]` = `["nfs.faireconomy.media", "www.myfxbook.com", "myfxbook.com", "www.forexlive.com", "forexlive.com", "www.investinglive.com", "investinglive.com", "www.federalreserve.gov", "www.ecb.europa.eu", "query1.finance.yahoo.com"]`
  - `pub fn validate_public_feed_url(url: &url::Url) -> Result<(), FeedError>` (enforces `https` scheme, exact host in `ALLOWED_PUBLIC_FEED_HOSTS`, no userinfo/non-443 port, and rejects literal loopback/private IPs; invoked on initial request AND inside `reqwest::redirect::Policy::custom` for every redirect hop!).
  - `pub fn enforce_egress_policy(mode: DeploymentMode, env_opt_in: Option<bool>) -> Result<(), FeedError>` (`OnPremAirGapped` → `Err(FeedError::AirgapBlocked)`; `SaasPooled | SaasSilo` without `Some(true)` → `Err(FeedError::EnterprisePolicyDisabled)`; `DesktopLocal` with `Some(false)` → `Err(FeedError::EnterprisePolicyDisabled)`, else `Ok(())`).
  - Pure deterministic parsers (offline-testable without network):
    - `parse_forexfactory_calendar_json(body: &str, fetched_at_ms: i64) -> Result<Vec<RawCalendarItem>, FeedError>`
    - `parse_myfxbook_calendar_rss(xml: &str, fetched_at_ms: i64) -> Result<Vec<RawCalendarItem>, FeedError>`
    - `parse_rss_headlines(xml: &str, source_id: &str, category: &str, fetched_at_ms: i64) -> Result<Vec<LiveNewsHeadline>, FeedError>`
    - `extract_institutional_orderflow_levels(headlines: &[LiveNewsHeadline]) -> Vec<InstitutionalOrderLevel>` (extracting `RestingBid`, `RestingOffer`, `StopCluster`, `NyCutOptionExpiry` with exact price, size text, and strict symbol mapping: `"EUR/USD"|"EURUSD"` → `EURUSD`, `"GBP/USD"|"GBPUSD"` → `GBPUSD`, `"USD/JPY"|"USDJPY"` → `USDJPY`, `"XAU/USD"|"spot gold"` → `XAUUSD`, `"GC"|"gold futures"` → `GC`, `"NQ"` → `NQ`, `"Nasdaq"|"NDX"|"NAS100"` → `NAS100`, `"YM"` → `YM`, `"US30"|"Dow"` → `US30`)
    - `parse_yahoo_v8_chart_json(body: &str, canonical_symbol: &str, timeframe: Timeframe, now_ms: i64) -> Result<ParsedLiveSeries, FeedError>` (drops incomplete bars where `close_time_ms > now_ms` or null OHLC, flags `rollover_jump_warning: true` on `> 8%` bar-to-bar futures gap without panicking).
  - `LivePublicFeedClient` async methods:
    - `fetch_all_drive_news(&self, mode: DeploymentMode, egress_opt_in: Option<bool>) -> Result<DriveNewsBundle, FeedError>`
    - `fetch_live_mtf_bars(&self, symbol: &str, mode: DeploymentMode, egress_opt_in: Option<bool>) -> Result<LiveSymbolMtfBundle, FeedError>` (`EURUSD`→`EURUSD=X`, `GBPUSD`→`GBPUSD=X`, `USDJPY`→`USDJPY=X`, `GC`→`GC=F`, `SI`→`SI=F`, `NQ`→`NQ=F`, `YM`→`YM=F`, `US30`→`^DJI`, `NAS100`→`^NDX`; returns `Err(FeedError::NoDirectPublicSpotFeed { symbol, proxy_symbol })` for `XAUUSD`→`GC`, `XAGUSD`→`SI`, `MNQ`→`NQ`).

- [ ] **Step 1: Add `reqwest` (`0.12`, `rustls-tls`, `json`) & `quick-xml` (`0.37`) to workspace `Cargo.toml` / `crates/market-data/Cargo.toml` and write failing tests in `crates/market-data/src/live_feeds.rs`**
  Include offline golden-fixture tests for all 5 Drive sources + Fed/ECB + Yahoo v8 `5m/60m/1d`, Review Focus #3 (`redirect_to_disallowed_or_loopback_host_is_blocked_while_investinglive_is_allowed`), Review Focus #4 (`unreleased_actual_never_coerces_to_zero_surprise_and_suffixed_numbers_parse`), `OnPremAirGapped`/`SaasPooled` policy blocks, and `OrderFlowExtractor` (`NQ` ≠ `NAS100`, `GC` ≠ `XAUUSD`).

- [ ] **Step 2: Run `cargo test -p traddy-market-data live_feeds` to verify RED**
  Run: `cargo test -p traddy-market-data live_feeds`
  Expected: FAIL until parsers, redirect validator, and client methods are implemented.

- [ ] **Step 3: Implement `crates/market-data/src/live_feeds.rs` and export from `crates/market-data/src/lib.rs`**
  Ensure `python3 scripts/check_architecture_boundaries.py` passes (`traddy-market-data` remains Tier 1 depending only on `traddy-domain`).

- [ ] **Step 4: Run `cargo test -p traddy-market-data`, `clippy`, and boundary gate to verify GREEN**
  Run: `cargo test -p traddy-market-data && cargo clippy -p traddy-market-data --all-targets -- -D warnings && python3 scripts/check_architecture_boundaries.py`
  Expected: PASS (`0` violations, `0` warnings).

- [ ] **Step 5: Commit Task 3**
  Commit `Cargo.toml`, `Cargo.lock`, and `crates/market-data/`.

---

### Task 4: `"TONY_SIN"` 7-Script `RuleRegistry` & `StrategyIdeCatalog` + Unified "God-Mode" `SetupRadarEngine` (`traddy-strategy`)

**Files:**
- Modify: `crates/strategy/src/lib.rs`
- Modify: `crates/strategy/src/rules.rs`
- Modify: `crates/strategy/src/ide.rs`
- Create: `crates/strategy/src/radar.rs`

**Interfaces:**
- Consumes: Task 1 Pine scripts & domain clocks, Task 2 indicator/manipulation/CrystalBall engines, Task 3 `RawCalendarItem`, `LiveNewsHeadline`, `InstitutionalOrderLevel`.
- Produces in `traddy_strategy`:
  - `InstructorNamespace::TonySin` added to `crates/strategy/src/rules.rs` with 7 `RuleCard`s (`TONY-S01-APEX-VFI` .. `TONY-S07-SR-PRO-V6`) linked to `strategies/pine/tony_suite/*.pine` and their exact SHA-256 digests (`RuleApprovalStatus::ApprovedVerified`, `executable: true`), while preserving all existing `ICC` (`6` executable), `Sami` (`0` executable), `CueBanks` (`0` executable), and `Sci` (`0` executable) counts per namespace.
  - `PineScriptPreset { id: String, title: String, short_title: String, filename: String, sha256: String, provenance: String, pine_version: u8, overlay: bool, source_code: String }` + `pub fn load_tony_suite_presets(workspace_root: &std::path::Path) -> Vec<PineScriptPreset>` exposed via `ide.rs`.
  - `radar.rs`:
    - `fuse_live_calendar_with_sami(ff_items: &[RawCalendarItem], mfx_items: &[RawCalendarItem], now_ms: i64, blackout_pre_mins: i64, blackout_post_mins: i64) -> LiveMacroCalendarReport` (deduplicating `(country, slug, hour_bucket)`, attaching `HYPOTHESIS_USER_SUPPLIED` Sami directional mappings for `US30`/`USDJPY`/`XAUUSD` + `STANDARD_MACRO_SURPRISE_MODEL` for `EURUSD`/`GBPUSD`/`NAS100`/`NQ`/`GC`/`SI`, computing `La Tempête` `A-C`, `Le Calme` `A-P`, `1..=3` intensity, active `is_red_folder_blackout`, and `next_red_event_countdown_secs`).
    - `SetupRadarRow` (`symbol`, `feed_mode`, `composite_edge_score: u8` `0..=100`, `direction: Option<Side>`, `conviction_tier`: `APlusGodMode` | `HighConfluence` | `Watchlist` | `BlockedOrWait`, `tony_vfi_badge`, `ny_box_badge`, `sniper_badge`, `manipulation_badge`, `golden_zone_fvg_badge`, `crystal_ball_summary`, `orderflow_proximity_note`, `sami_macro_badge`, `mistake_shield_warnings: Vec<String>`, `blackout_capped: bool`, `blueprint: Option<ExecutionBlueprint>`)
    - `ExecutionBlueprint` (`entry`, `structural_sl`, `tp1_price`, `tp2_price`, `rr_ratio`, `standard_qty`, `funded_headroom_clamped_qty`, `risk_usd`, `rationale`)
    - `pub fn evaluate_unified_setup_radar(inputs: &SetupRadarInputs<'_>) -> SetupRadarReport`

- [ ] **Step 1: Write failing tests in `crates/strategy/src/rules.rs`, `ide.rs`, and `radar.rs`**
  Include tests verifying:
  - `ICC` still has `6` executable rules while `TonySin` has `7` SHA-256-verified rules and `Sami`/`CueBanks`/`Sci` remain `executable == false`.
  - `load_tony_suite_presets` loads all 7 `.pine` scripts from `strategies/pine/tony_suite/` with non-empty source and matching SHA-256s.
  - `unreleased_actual_never_coerces_to_zero_surprise_and_ff_myfxbook_deduplicate` (Review Focus #4).
  - `setup_radar_boosts_aligned_apex_vfi_judas_gz_and_caps_during_red_folder_blackout`.

- [ ] **Step 2: Run `cargo test -p traddy-strategy` to verify RED**
  Run: `cargo test -p traddy-strategy radar`
  Expected: FAIL until `TonySin`, `load_tony_suite_presets`, and `radar.rs` are implemented.

- [ ] **Step 3: Implement `TonySin` rules, IDE presets loader, and `crates/strategy/src/radar.rs`**
  Update any total rule-count assertion in `crates/strategy` or `crates/supervisor` cleanly so namespace-specific invariants (`ICC == 6`, `TonySin == 7`, `Sami/CueBanks/Sci == 0 executable`) are asserted explicitly.

- [ ] **Step 4: Run `cargo test -p traddy-strategy` & `clippy` to verify GREEN**
  Run: `cargo test -p traddy-strategy && cargo clippy -p traddy-strategy --all-targets -- -D warnings`
  Expected: PASS with `0` warnings.

- [ ] **Step 5: Commit Task 4**
  Commit `crates/strategy/`.

---

### Task 5: Tenant-Scoped Live Intel WAL + PG16 `0005_live_intel_rls.sql` (`31` RLS Tables), `/api/intel/*` (`51` OpenAPI Paths) & `32`-Tool `traddy-mcp`

**Files:**
- Create: `deploy/postgres/0005_live_intel_rls.sql`
- Create: `crates/supervisor/src/live_intel.rs`
- Modify: `crates/supervisor/src/lib.rs`
- Modify: `crates/supervisor/src/vibe_api.rs`
- Modify: `docs/openapi.json`
- Modify: `crates/supervisor/tests/vibe_upgrade_gate.rs`
- Modify: `crates/supervisor/tests/db_query_plan_gate.rs`
- Modify: `crates/supervisor/tests/pg16_live_rls_worm_gate.rs`

**Interfaces:**
- Consumes: Tasks 1–4 engines, `EnterpriseRuntime`, `SupervisorStateStore`, `PgTenantPool`, `Permission`.
- Produces:
  - SQLite WAL + PostgreSQL 16 `0005_live_intel_rls.sql` tables (`ENABLE` + `FORCE ROW LEVEL SECURITY` + `tenant_isolation_*` policies + composite B-tree indexes):
    1. `live_news_vintages (tenant_id, event_key, vintage_time_ms, release_time_ms, country, title, impact, actual_raw, forecast_raw, previous_raw, payload_json, PRIMARY KEY (tenant_id, event_key, vintage_time_ms))` + index `(tenant_id, release_time_ms DESC)`
    2. `live_news_headlines (tenant_id, headline_id, published_at_ms, source_id, category, title, link, payload_json, PRIMARY KEY (tenant_id, headline_id))` + index `(tenant_id, category, published_at_ms DESC)`
    3. `live_orderflow_levels (tenant_id, level_id, symbol, published_at_ms, kind, price, note, source_url, PRIMARY KEY (tenant_id, level_id))` + index `(tenant_id, symbol, published_at_ms DESC)`
    4. `live_market_bars (tenant_id, symbol, timeframe, open_time_ms, close_time_ms, open, high, low, close, volume, source, PRIMARY KEY (tenant_id, symbol, timeframe, open_time_ms))` + index `(tenant_id, symbol, timeframe, close_time_ms DESC)`
  - Dual-layer `live_twins` & `TenantLiveIntelSettings` (`feed_mode`: `"SYNTHETIC_SANDBOX"` | `"LIVE_PUBLIC_DELAYED"`, `blackout_pre_mins: 15`, `blackout_post_mins: 5`, `strict_prop_blackout_lock: false`) + process-wide `Arc<PublicFeedCache>`.
  - Delayed-quote freshness & Prop-Lock wiring in `SupervisorEngine`:
    - In `LIVE_PUBLIC_DELAYED`, if `XAUUSD`/`XAGUSD`/`MNQ` has no direct live bar, return `NO_DIRECT_PUBLIC_SPOT_FEED` + `proxy_symbol`; if latest closed live bar is `< 30m` old, evaluate `RiskGate` at `bar.close_time_ms + 10`; if `>= 30m` old, evaluate at wall-clock `now_ms` triggering `QUOTE_STALE`.
    - When `is_red_folder_blackout` is active AND (`strict_prop_blackout_lock` is `true` OR the target funded account has `news_trading_restricted`), set `AccountState::is_news_blackout_active = true` so `RiskGate` hard-vetoes order submission.
  - 6 new authenticated REST routes mounted in `vibe_api::routes()` and documented identically in `docs/openapi.json` (`45 → 51` paths) + `/api/strategy-ide` updated to include `tony_suite_presets` + `/ws/stream` & Copilot context enriched with `live_intel_summary`:
    1. `GET /api/intel/suite`
    2. `GET /api/intel/manipulation`
    3. `GET /api/intel/radar`
    4. `GET /api/intel/live-news`
    5. `POST /api/intel/sync` (requires `Permission::SubmitPaperOrder`)
    6. `POST /api/intel/feed-mode` (requires `Permission::SubmitPaperOrder`, plus `Permission::MutateRiskOrPolicy` when disabling `strict_prop_blackout_lock`)
  - 6 new offline-WAL deterministic MCP tools in `vibe_api::mcp_tool_catalog` / `execute_mcp_tool` (`26 → 32` tools, zero outbound HTTP sockets from `traddy-mcp`, `-32601` live-order bar preserved):
    `get_manipulation_zones`, `get_tony_apex_vfi`, `get_crystal_ball_prediction`, `get_sin_session_plans`, `get_setup_radar`, `get_live_drive_news`.

- [ ] **Step 1: Write failing integration tests in `vibe_upgrade_gate.rs`, `db_query_plan_gate.rs`, and `pg16_live_rls_worm_gate.rs`**
  Include:
  - OpenAPI `51`-path live router-mount parity (`0` `404`/`405`) + `32`-tool `traddy-mcp` execution & `-32601` live-order rejection.
  - Review Focus #5: `live_mode_preserves_spot_futures_basis_separation_and_vetoes_stale_weekend_bars` + `strict_prop_blackout_lock` hard veto + `OnPremAirGapped` (`403`) & `SaasPooled` (`403`) egress denial.
  - SQLite `EXPLAIN QUERY PLAN` zero-`SCAN` assertions on all 4 `live_*` tables in `db_query_plan_gate.rs`.
  - PG16 `0005_live_intel_rls.sql` `31`-table `FORCE RLS` + cross-tenant isolation in `pg16_live_rls_worm_gate.rs`.

- [ ] **Step 2: Run targeted supervisor tests to verify RED**
  Run: `cargo test -p traddy-supervisor --test vibe_upgrade_gate`
  Expected: FAIL until `live_intel.rs`, `0005_live_intel_rls.sql`, routes, OpenAPI, and 32 MCP tools are wired.

- [ ] **Step 3: Implement `0005_live_intel_rls.sql`, `crates/supervisor/src/live_intel.rs`, `lib.rs`, `vibe_api.rs`, and `docs/openapi.json`**
  Offload heavy multi-symbol `SetupRadar` and `/api/intel/suite` evaluations via `tokio::task::spawn_blocking` on cloned bar/WAL snapshots so `lock_state` is never held across indicator math or network sync.

- [ ] **Step 4: Run full Rust workspace tests (including live Docker PG16 `FORCE RLS` & SQLite query-plan gates) + `clippy` to verify GREEN**
  Run: `cargo test --workspace && cargo clippy --workspace --all-targets -- -D warnings && python3 scripts/check_architecture_boundaries.py`
  Expected: PASS (`0` failures, `0` warnings, `31/31` PG16 `FORCE RLS` tables, `51/51` OpenAPI paths, `32/32` MCP tools).

- [ ] **Step 5: Commit Task 5**
  Commit `deploy/postgres/0005_live_intel_rls.sql`, `crates/supervisor/`, and `docs/openapi.json`.

---

### Task 6: Workstation UI — Topbar Blackout & `LIVE/SANDBOX` Toggle, Docked `TONY APEX VFI` Sub-Pane, Chart Overlays, Setup Radar, Live Drive News Hub & Strategy IDE 7-Script Loader

**Files:**
- Modify: `apps/workstation/src/types.ts`
- Modify: `apps/workstation/src/api.ts`
- Modify: `apps/workstation/src/App.tsx`
- Create: `apps/workstation/src/components/TonyVfiSubPane.tsx`
- Modify: `apps/workstation/src/components/CanvasChart.tsx`
- Create: `apps/workstation/src/components/SetupRadarPanel.tsx`
- Create: `apps/workstation/src/components/LiveDriveNewsHub.tsx`
- Modify: `apps/workstation/src/workspaces/WorkspacesPrimary.tsx`
- Modify: `apps/workstation/src/workspaces/WorkspacesSecondary.tsx`
- Create: `apps/workstation/src/__tests__/unfair_edge_suite.test.tsx`

**Interfaces:**
- Consumes: Task 5 `/api/intel/{suite,manipulation,radar,live-news,sync,feed-mode}` and `/api/strategy-ide` `tony_suite_presets`.
- Produces:
  - Topbar in `App.tsx`: live Red-Folder countdown / Blackout pill + `PROP-LOCK` indicator + 1-click `LIVE PUBLIC` / `SANDBOX` feed-mode toggle with basis-proxy switcher banner when `NO_DIRECT_PUBLIC_SPOT_FEED` is active.
  - Trading Terminal (`2`) in `CanvasChart.tsx` + `TonyVfiSubPane.tsx`:
    - Clean HUD preset toggles (`Manipulation & Ghost Liq`, `Golden Fib & S/R`, `NY 8:00 Box & Sniper`, `Inst. Orders`, `Crystal Ball`, `Tony VFI`)
    - Canvas2D overlay rendering for `EQH/EQL` pools, Asia/London Ghost Liquidity lines (cut on sweep), Judas/Manipulation Zones (`0..100`), Breaker/Order Blocks, `61.8%–70.5%` Golden Zone + `FVG + GZ` badge, `Fill-%` FVG boxes, `Turk Imbalance` boxes, `S/R Pro` zones, `08:00–08:15 ET` NY Open Box (`1:3R` rails & `BLOCKED` badge), ForexLive resting Bids/Offers/Stops/Expiries, `EMA 50/100/200` + `ZLMA(15)` + `Daily VWAP`, and `Crystal Ball` Target Zone + compact non-overlapping `HL%/HH%/LL%/LH%` HUD card with 1-click `Stage Paper Order` / `Copy Plan`.
    - Docked `TonyVfiSubPane` synced horizontally to `CanvasChart` viewport & crosshair via `SYNC_GROUP_BUS` at 60+ FPS, rendering 4H Waterfall background, 4-color Histogram, `VFI K`/`D`, `-30/0/+30` rails, Surgical Sync badge, Adaptive Diamonds, Cross Circles, and `APEX BUY ▲` / `APEX SELL ▼` markers.
  - Command Center (`1`) in `WorkspacesPrimary.tsx` + `SetupRadarPanel.tsx`: ranked multi-symbol "Unfair Edge" Setup Radar with signal badges, Mistake Shield warnings, and 1-click jump to Terminal or Paper Staging.
  - Macro & News (`4`) in `WorkspacesSecondary.tsx` + `LiveDriveNewsHub.tsx`: 5-source Google Drive + Fed/ECB sync bar, fused Sami `La Tempête`/`Le Calme` live calendar, clickable ForexLive Institutional Orders book, and Session Wraps feed.
  - Strategy IDE (`5`) in `WorkspacesPrimary.tsx`: dropdown preset loader for all 7 checked-in Tony/Sin/`twalteur` Pine scripts alongside `ICC Canonical v6`.

- [ ] **Step 1: Write failing Vitest suite `apps/workstation/src/__tests__/unfair_edge_suite.test.tsx`**
  Test rendering and interactions for `TonyVfiSubPane`, `SetupRadarPanel` (ranking badges + Blackout warning + 1-click stage callback), `LiveDriveNewsHub` (5 Drive sources + ForexLive `/Orders` symbol jump + sync trigger), and Topbar Red-Folder countdown / `LIVE PUBLIC` vs `SANDBOX` toggle.

- [ ] **Step 2: Run `npm --prefix apps/workstation test -- --run unfair_edge_suite` to verify RED**
  Run: `npm --prefix apps/workstation test -- --run unfair_edge_suite`
  Expected: FAIL (missing new components and API client bindings).

- [ ] **Step 3: Implement `types.ts`, `api.ts`, `TonyVfiSubPane.tsx`, `CanvasChart.tsx`, `SetupRadarPanel.tsx`, `LiveDriveNewsHub.tsx`, `App.tsx`, and workspace integrations**
  Follow Vesper's luxury monochrome obsidian/ivory token system (`tabular-nums`, crisp hairline borders, zero horizontal overflow at `1440×900` Dark and `1024×768` Light).

- [ ] **Step 4: Run full Vitest suite, `tsc --noEmit`, and `vite build` to verify GREEN**
  Run: `npm --prefix apps/workstation test -- --run && npm --prefix apps/workstation exec tsc -- --noEmit && npm --prefix apps/workstation run build`
  Expected: PASS (`0` test failures, `0` TypeScript errors, clean production bundle).

- [ ] **Step 5: Commit Task 6**
  Commit `apps/workstation/`.

---

### Task 7: Live Google Drive Feed Sync Smoke Proof, Full E2E Playwright (`14/14`), Z3/Mutation/PG16 Gates, Supply-Chain Refresh & Independent Final Review

**Files:**
- Modify: `src-tauri/Cargo.lock`
- Modify: `evidence/SBOM.cdx.json`
- Modify: `PROGRESS.md`
- Modify: `REQUIREMENTS_MATRIX.json`
- Modify: `BLOCKERS.md`

**Interfaces:**
- Consumes: Complete integrated workspace from Tasks 1–6.
- Produces: Fresh empirical verification receipts + independent whole-branch code review approval.

- [ ] **Step 1: Build release `traddy-supervisor` & `traddy-mcp`, start daemon, and execute live `POST /api/intel/sync` against the real Google Drive public feeds**
  Run: `cargo build --release -p traddy-supervisor` and invoke `POST /api/intel/sync` + `GET /api/intel/live-news` + `GET /api/intel/suite?symbol=GC&tf=M5` + `GET /api/intel/radar`.
  Expected: `HTTP 200` across all endpoints; real ForexFactory, Myfxbook, ForexLive/InvestingLive (`/orders`, `/sessionwraps`, `/technicalanalysis`), Fed/ECB, and live MTF OHLCV bars ingested into WAL; `HEALTHY_PAPER_ONLY` enforced (`POST /api/paper/order` with `mode: "live"` returns `HTTP 403`).

- [ ] **Step 2: Run Playwright E2E visual & interactive gate across Dark (`1440×900`) & Light (`1024×768`) themes**
  Verify all 14 workspaces + new `TonyVfiSubPane`, `CanvasChart` overlays, `SetupRadarPanel`, `LiveDriveNewsHub`, and Strategy IDE 7-script preset switcher with `0` console/page errors, `0 px` horizontal overflow, and `60+ FPS` pan/zoom.

- [ ] **Step 3: Refresh `src-tauri/Cargo.lock` & CycloneDX SBOM and run all automated verification gates**
  Run:
  - `python3 scripts/check_architecture_boundaries.py`
  - `cargo clippy --workspace --all-targets --locked -- -D warnings`
  - `cargo test --workspace --locked`
  - `npm --prefix apps/workstation test -- --run`
  - `npm --prefix deploy/cloudflare-mcp test`
  - `python3 scripts/verify_enterprise_invariants.py` (`6/6` Z3 `PROVED_UNSAT`)
  - `python3 scripts/run_mutation_gate.py` (`20/20` Tier-1 safety mutations `KILLED`)
  - `python3 scripts/traddy_checkpoint_gate.py --mode quick --verify-claims --check-live-daemon`
  Expected: 100% PASS across every gate (`BLOCKER-02` updated to reflect Tony/Sin's 7 checked-in TradingView scripts).

- [ ] **Step 4: Dispatch fresh independent whole-branch code-reviewer subagent and resolve any Critical/Important findings via RED→GREEN TDD**
  Generate diff package from baseline `3f068aa..HEAD`, dispatch a fresh `research` subagent (`Model: "inherit"`, `Workspace: "inherit"`), remediate any Critical/Important finding with a failing-then-passing test, and re-verify the full suite green.
