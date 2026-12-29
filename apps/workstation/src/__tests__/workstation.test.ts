import { describe, expect, it } from "vitest";
import fs from "node:fs";
import path from "node:path";
import {
  buildSampleTvOhlcvCsv,
  computeFilteredJournalMetrics,
  contrastRatio,
  defaultRiskOffsetsForSymbol,
  deriveUtcSession,
  formatPrice,
  formatUsdSigned,
  isSampleFixtureSourceLabel,
  parseRfc4180CsvRow,
  priceDecimalsForSymbol,
  resolveSupervisorEndpoints,
  validateOhlcvCsvPreview,
} from "../utils/format";
import {
  computeKnowledgeGraphLayout,
  wrapLabel,
  type KgEdge,
  type KgNode,
} from "../components/KnowledgeGraphSvg";
import { computeFibPriceLevels } from "../components/CanvasChart";
import { vibePaths } from "../api";
import { buildSafeCsv, buildSafeJson, sanitizeCsvCell } from "../utils/export";
import {
  corrCellStyle,
  fmtFinite,
  fmtPct,
  fmtSignedNum,
  fmtSignedPct,
  heatCellStyle,
} from "../workspaces/RiskOptionsWorkspace";

describe("Neon Swarm V8 Workstation Design, Layout & Behavioral Suite", () => {
  it("preserves exact luxury monochrome dark and light shell tokens", () => {
    const css = fs.readFileSync(path.resolve(__dirname, "../styles/theme.css"), "utf8");
    expect(css).toContain("#101010");
    expect(css).toContain("#191919");
    expect(css).toContain("#f5f5f5");
    expect(css).toContain("#fafafa");
    expect(css).toContain("#ffffff");
    expect(css).toContain("#151515");
    expect(css).toContain("prefers-reduced-motion");
  });

  it("enforces WCAG AAA (> 14:1) monochrome contrast ratios in both dark and light themes", () => {
    expect(contrastRatio("#f5f5f5", "#101010")).toBeGreaterThan(16);
    expect(contrastRatio("#f5f5f5", "#191919")).toBeGreaterThan(15);
    expect(contrastRatio("#151515", "#fafafa")).toBeGreaterThan(17);
    expect(contrastRatio("#151515", "#ffffff")).toBeGreaterThan(18);
  });

  it("includes all 12 mandated V8 workspaces and fail-closed safety banners", () => {
    const app = fs.readFileSync(path.resolve(__dirname, "../App.tsx"), "utf8");
    for (const ws of [
      "command-center",
      "terminal",
      "market",
      "news",
      "strategy-ide",
      "backtest",
      "replay",
      "journal",
      "funded-accounts",
      "library",
      "swarm",
      "memory",
    ]) {
      expect(app).toContain(`"${ws}"`);
    }
    expect(app).toContain("SYNTHETIC · PAPER ONLY");
    expect(app).toContain("REAL OHLCV CSV · PAPER ONLY");
    expect(app).toContain("API $0.00");
    expect(app).toContain("Kill Switch");
  });

  it("formats signed USD values cleanly without $-XX.XX glitches", () => {
    expect(formatUsdSigned(-28.24)).toBe("-$28.24");
    expect(formatUsdSigned("-31.24")).toBe("-$31.24");
    expect(formatUsdSigned(0)).toBe("$0.00");
    expect(formatUsdSigned(248.4)).toBe("$248.40");
    expect(formatUsdSigned(248.4, true)).toBe("+$248.40");
    expect(formatUsdSigned("not-a-number")).toBe("$0.00");
  });

  it("wraps long Knowledge Graph node labels at word boundaries without mid-word clipping", () => {
    expect(wrapLabel("ICC Wave", 25)).toEqual(["ICC Wave", null]);
    const [l1, l2] = wrapLabel("15m Body Close BOS Reject Wick-Only Sweeps", 25);
    expect(l1.length).toBeLessThanOrEqual(25);
    expect(l2).not.toBeNull();
    expect(l2!.length).toBeLessThanOrEqual(25);
    expect(l1).toBe("15m Body Close BOS Reject");
  });

  it("computes Knowledge Graph SVG layout with zero overlapping edge relation pills", () => {
    const nodes: KgNode[] = [
      { id: "I1", node_type: "Instructor", label: "ICC Manual FR", namespace: "ICC", verified: true },
      { id: "I2", node_type: "Instructor", label: "Sami Macro", namespace: "SAMI", verified: false },
      { id: "L1", node_type: "Lesson", label: "Sec 3.2 Three-Candle FVG", namespace: "ICC", verified: true },
      { id: "R1", node_type: "Rule", label: "ICC-R03 15m Body Close BOS", namespace: "ICC", verified: true },
      { id: "R2", node_type: "Rule", label: "ICC-R05 5m CHoCH Session", namespace: "ICC", verified: true },
      { id: "E1", node_type: "Exception", label: "Wick Sweep Rejected", namespace: "ICC", verified: true },
      { id: "S1", node_type: "StrategyVersion", label: "ICC Canonical v1.0", namespace: "ICC", verified: true },
      { id: "X1", node_type: "Experiment", label: "EXP-009 Cross Asset", namespace: "ICC", verified: true },
    ];
    const edges: KgEdge[] = [
      { from_id: "I1", to_id: "L1", relation: "DERIVED_FROM" },
      { from_id: "L1", to_id: "R1", relation: "SPECIFIES" },
      { from_id: "L1", to_id: "R2", relation: "SPECIFIES" },
      { from_id: "R1", to_id: "E1", relation: "INVALIDATED_BY" },
      { from_id: "R1", to_id: "S1", relation: "COMPILED_INTO" },
      { from_id: "R2", to_id: "S1", relation: "COMPILED_INTO" },
      { from_id: "I1", to_id: "S1", relation: "GROUNDED_IN" },
      { from_id: "S1", to_id: "X1", relation: "EVALUATED_BY" },
    ];

    const layout = computeKnowledgeGraphLayout(nodes, edges);
    expect(layout.edgeGeoms.length).toBe(edges.length);
    expect(layout.width).toBeGreaterThan(1000);

    // Pairwise bounding-box non-overlap invariant across ALL placed relation pills AND >=10 SVG unit clearance from every node border
    for (let i = 0; i < layout.edgeGeoms.length; i++) {
      const a = layout.edgeGeoms[i]!;
      for (let j = i + 1; j < layout.edgeGeoms.length; j++) {
        const b = layout.edgeGeoms[j]!;
        const xOverlap = Math.abs(a.lx - b.lx) < (a.pillW + b.pillW) / 2;
        const yOverlap = Math.abs(a.ly - b.ly) < (a.pillH + b.pillH) / 2;
        expect(xOverlap && yOverlap).toBe(false);
      }
      for (const n of Object.values(layout.pos)) {
        const xHit = a.lx + a.pillW / 2 + 10 > n.x && a.lx - a.pillW / 2 - 10 < n.x + layout.NODE_W;
        const yHit = a.ly + a.pillH / 2 + 4 > n.y && a.ly - a.pillH / 2 - 4 < n.y + layout.NODE_H;
        expect(xHit && yHit).toBe(false);
      }
    }
  });

  it("generates and validates 40 clean TradingView-format M5 OHLCV rows", () => {
    const csv = buildSampleTvOhlcvCsv("XAUUSD", 40);
    const stats = validateOhlcvCsvPreview(csv);
    expect(stats.headerDetected).toBe(true);
    expect(stats.validRows).toBe(40);
    expect(stats.malformedRows).toBe(0);
  });

  it("flags corrupt OHLCV rows (high < low or missing columns) before upload", () => {
    const badCsv = [
      "time,open,high,low,close,volume",
      "2026-12-23T14:30:00Z,2650,2655,2648,2652,120",
      "2026-12-23T14:35:00Z,2652,2640,2660,2651,100", // high < low
      "2026-12-23T14:40:00Z,2651,2654", // missing columns
    ].join("\n");
    const stats = validateOhlcvCsvPreview(badCsv);
    expect(stats.headerDetected).toBe(true);
    expect(stats.validRows).toBe(1);
    expect(stats.malformedRows).toBe(2);
  });

  it("supports all 5 canonical workstation instruments in TradingView CSV fixture builder", () => {
    for (const sym of ["XAUUSD", "XAGUSD", "MNQ", "US30", "USDJPY"]) {
      const stats = validateOhlcvCsvPreview(buildSampleTvOhlcvCsv(sym, 12));
      expect(stats.validRows).toBe(12);
      expect(stats.malformedRows).toBe(0);
    }
  });

  it("keeps format-test sample CSV labels synthetic while allowing real user export labels", () => {
    expect(isSampleFixtureSourceLabel("FORMAT_TEST_SAMPLE")).toBe(true);
    expect(isSampleFixtureSourceLabel("sample_fixture_tv")).toBe(true);
    expect(isSampleFixtureSourceLabel("TRADINGVIEW_OHLCV_EXPORT")).toBe(false);
    expect(isSampleFixtureSourceLabel("OANDA_XAUUSD_M5_REAL")).toBe(false);
  });

  it("verifies both MT4 and MT5 exporters contain zero live order submission calls", () => {
    const repoRoot = path.resolve(__dirname, "../../../..");
    for (const file of [
      "adapters/metatrader/TraddyReadOnlyExporter.mq4",
      "adapters/metatrader/TraddyReadOnlyExporter.mq5",
    ]) {
      const src = fs.readFileSync(path.join(repoRoot, file), "utf8");
      const codeLines = src
        .split(/\r?\n/)
        .filter((l) => !l.trim().startsWith("//"))
        .join("\n");
      expect(codeLines).toContain('\\"read_only\\":true');
      for (const forbidden of ["OrderSend(", "OrderModify(", "OrderClose(", "PositionOpen(", "CTrade"]) {
        expect(codeLines).not.toContain(forbidden);
      }
    }
  });

  it("routes Tauri desktop WebView origins to loopback 127.0.0.1:8787 while keeping relative web URLs", () => {
    expect(resolveSupervisorEndpoints({ protocol: "tauri:", host: "localhost" })).toEqual({
      apiBase: "http://127.0.0.1:8787",
      wsUrl: "ws://127.0.0.1:8787/ws/stream",
    });
    expect(resolveSupervisorEndpoints({ protocol: "http:", host: "tauri.localhost" })).toEqual({
      apiBase: "http://127.0.0.1:8787",
      wsUrl: "ws://127.0.0.1:8787/ws/stream",
    });
    expect(resolveSupervisorEndpoints({ protocol: "http:", host: "127.0.0.1:8787" }, false)).toEqual({
      apiBase: "",
      wsUrl: "ws://127.0.0.1:8787/ws/stream",
    });
    expect(resolveSupervisorEndpoints({ protocol: "https:", host: "traddy.local" }, false)).toEqual({
      apiBase: "",
      wsUrl: "wss://traddy.local/ws/stream",
    });
  });

  it("matches exact US Eastern DST transitions (2nd Sunday March 07:00 UTC to 1st Sunday Nov 06:00 UTC)", async () => {
    const { isUsDstUtc } = await import("../components/CanvasChart");
    // 2026: 2nd Sunday of March is Mar 8; 1st Sunday of Nov is Nov 1
    expect(isUsDstUtc(Date.UTC(2026, 2, 8, 6, 59, 59))).toBe(false);
    expect(isUsDstUtc(Date.UTC(2026, 2, 8, 7, 0, 0))).toBe(true);
    expect(isUsDstUtc(Date.UTC(2026, 6, 15, 13, 30, 0))).toBe(true);
    expect(isUsDstUtc(Date.UTC(2026, 10, 1, 5, 59, 59))).toBe(true);
    expect(isUsDstUtc(Date.UTC(2026, 10, 1, 6, 0, 0))).toBe(false);
    expect(isUsDstUtc(Date.UTC(2026, 11, 25, 14, 0, 0))).toBe(false);
  });

  it("wires all 12 workspace keyboard shortcuts, SettingsModal, Arrow/Parquet, Blind Practice, and TradeZella APIs", () => {
    const app = fs.readFileSync(path.resolve(__dirname, "../App.tsx"), "utf8");
    const api = fs.readFileSync(path.resolve(__dirname, "../api.ts"), "utf8");
    const chart = fs.readFileSync(path.resolve(__dirname, "../components/CanvasChart.tsx"), "utf8");
    const settings = fs.readFileSync(path.resolve(__dirname, "../components/SettingsModal.tsx"), "utf8");

    for (const k of ["1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "-", "="]) {
      expect(app).toContain(`keyHint: "${k}"`);
    }
    expect(app).toContain("SettingsModal");
    expect(app).toContain('e.key === ","');

    for (const endpoint of [
      "/api/market/export-arrow",
      "/api/market/export-parquet",
      "/api/market/data-quality",
      "/api/journal/annotations",
      "/api/journal/playbooks",
      "/api/coach/blind-practice",
      "/api/coach/blind-practice/submit",
      "/api/settings",
      "/api/memory/export",
      "/api/observation/verify",
      "/api/swarm/calibration",
    ]) {
      expect(api).toContain(endpoint);
    }

    expect(chart).toContain("panOffset");
    expect(chart).toContain("visibleCount");
    expect(chart).toContain("syncTimestampMs");
    expect(chart).toContain("hideTimestamps");
    expect(chart).toContain("tradeMarkers");
    expect(settings).toContain("AI_ULTRA_2000");
    expect(settings).toContain("Incremental API Budget");
  });

  it("computes all 13 recovered TradingView Fibonacci retracement and extension levels accurately", () => {
    const profile = {
      id: "tv_test",
      name: "Test",
      provenance: "test",
      provisional: false,
      background: "#131722",
      grid: "#1E222D",
      text: "#B2B5BE",
      crosshair: "#758696",
      candle_bull_body: "#26A69A",
      candle_bull_border: "#26A69A",
      candle_bull_wick: "#26A69A",
      candle_bear_body: "#EF5350",
      candle_bear_border: "#EF5350",
      candle_bear_wick: "#EF5350",
      level_resistance: "#EF5350",
      level_key_intermediate: "#FF9800",
      level_support: "#4CAF50",
      level_pivot: "#2962FF",
    };
    const levels = computeFibPriceLevels(2600, 2700, profile);
    expect(levels.length).toBe(13);
    const byRatio = Object.fromEntries(levels.map((l) => [l.ratio, l.price]));
    expect(byRatio[0]).toBeCloseTo(2700, 5);
    expect(byRatio[0.5]).toBeCloseTo(2650, 5);
    expect(byRatio[0.618]).toBeCloseTo(2638.2, 5);
    expect(byRatio[1]).toBeCloseTo(2600, 5);
    expect(byRatio[-0.27]).toBeCloseTo(2727, 5);
    expect(byRatio[-0.618]).toBeCloseTo(2761.8, 5);
    expect(byRatio[1.618]).toBeCloseTo(2538.2, 5);
  });

  it("parses RFC-4180 broker CSV rows with quoted commas and escaped double quotes", () => {
    const row =
      '2026-12-18T14:35:00Z,XAUUSD,BUY,0.20,2651.20,2664.80,1.60,270.40,"NY Open 15m BOS, ""clean"" FVG + 5m CHoCH"';
    const cols = parseRfc4180CsvRow(row);
    expect(cols.length).toBe(9);
    expect(cols[1]).toBe("XAUUSD");
    expect(cols[8]).toBe('NY Open 15m BOS, "clean" FVG + 5m CHoCH');
  });

  it("recomputes cross-filtered Journal KPIs, daily calendar, equity curve, and session splits", () => {
    const t0 = Date.UTC(2026, 11, 18, 14, 30);
    const t1 = Date.UTC(2026, 11, 18, 15, 15);
    const t2 = Date.UTC(2026, 11, 19, 14, 30);
    const metrics = computeFilteredJournalMetrics([
      {
        id: "T1",
        source: "SIMULATED",
        symbol: "XAUUSD",
        side: "BUY",
        session: "NEW_YORK_OPEN",
        entry_time_ms: t0,
        exit_time_ms: t0,
        entry_price: 2650,
        exit_price: 2665,
        net_pnl_usd: 300,
        commission_usd: 2.5,
        r_multiple: 2.0,
        mae_r: 0.3,
        mfe_r: 2.4,
      },
      {
        id: "T2",
        source: "SIMULATED",
        symbol: "XAUUSD",
        side: "SELL",
        session: "NEW_YORK_OPEN",
        entry_time_ms: t1,
        exit_time_ms: t1,
        entry_price: 2665,
        exit_price: 2670,
        net_pnl_usd: -100,
        commission_usd: 2.5,
        r_multiple: -1.0,
        mae_r: 1.0,
        mfe_r: 0.2,
      },
      {
        id: "T3",
        source: "SIMULATED",
        symbol: "XAUUSD",
        side: "BUY",
        session: "LONDON_OPEN",
        entry_time_ms: t2,
        exit_time_ms: t2,
        entry_price: 2660,
        exit_price: 2680,
        net_pnl_usd: 400,
        commission_usd: 2.5,
        r_multiple: 2.5,
        mae_r: 0.2,
        mfe_r: 2.7,
      },
    ]);
    expect(metrics.totalTrades).toBe(3);
    expect(metrics.wins).toBe(2);
    expect(metrics.losses).toBe(1);
    expect(metrics.netPnlUsd).toBe(600);
    expect(metrics.totalCommissionUsd).toBe(7.5);
    expect(metrics.profitFactor).toBe(7);
    expect(metrics.dailyCalendar.length).toBe(2);
    expect(metrics.sessionBreakdown.length).toBe(2);
    expect(metrics.equityCurve[metrics.equityCurve.length - 1]?.equity_usd).toBe(100600);
  });

  it("places all 11 canonical V8 Knowledge Graph entity types cleanly with zero pill overlap", () => {
    const nodes: KgNode[] = [
      { id: "N1", node_type: "Instructor", label: "ICC Instructor", namespace: "ICC", verified: true },
      { id: "N2", node_type: "Course", label: "ICC Core Curriculum", namespace: "ICC", verified: true },
      { id: "N3", node_type: "Lesson", label: "M15 Indication", namespace: "ICC", verified: true },
      { id: "N4", node_type: "NewsEvent", label: "US CPI Vintage", namespace: "SAMI", verified: false },
      { id: "N5", node_type: "Instrument", label: "XAUUSD Spot Gold", namespace: "SYSTEM", verified: true },
      { id: "N6", node_type: "Rule", label: "ICC-R03 Body BOS", namespace: "ICC", verified: true },
      { id: "N7", node_type: "Exception", label: "Wick Sweep Veto", namespace: "ICC", verified: true },
      { id: "N8", node_type: "StrategyVersion", label: "ICC v1.0.0", namespace: "ICC", verified: true },
      { id: "N9", node_type: "Experiment", label: "EXP-011 Parallel", namespace: "SYSTEM", verified: true },
      { id: "N10", node_type: "TradeExample", label: "NY Open Long +2.4R", namespace: "ICC", verified: true },
      { id: "N11", node_type: "FailureMode", label: "Off-Session Thin Sweep", namespace: "ICC", verified: true },
    ];
    const edges: KgEdge[] = [
      { from_id: "N1", to_id: "N3", relation: "AUTHORED" },
      { from_id: "N2", to_id: "N3", relation: "CONTAINS" },
      { from_id: "N3", to_id: "N6", relation: "SPECIFIES" },
      { from_id: "N6", to_id: "N8", relation: "COMPILED_INTO" },
      { from_id: "N8", to_id: "N10", relation: "PRODUCED" },
      { from_id: "N9", to_id: "N11", relation: "UNCOVERED" },
    ];
    const layout = computeKnowledgeGraphLayout(nodes, edges);
    expect(Object.keys(layout.pos).length).toBe(11);
    for (let i = 0; i < layout.edgeGeoms.length; i++) {
      for (let j = i + 1; j < layout.edgeGeoms.length; j++) {
        const a = layout.edgeGeoms[i]!;
        const b = layout.edgeGeoms[j]!;
        const xOv = Math.abs(a.lx - b.lx) < (a.pillW + b.pillW) / 2;
        const yOv = Math.abs(a.ly - b.ly) < (a.pillH + b.pillH) / 2;
        expect(xOv && yOv).toBe(false);
      }
    }
  });

  it("wires all Wave 11-17 API endpoints and Workstation UX capabilities", () => {
    const apiSrc = fs.readFileSync(path.resolve(__dirname, "../api.ts"), "utf8");
    const primary = fs.readFileSync(path.resolve(__dirname, "../workspaces/WorkspacesPrimary.tsx"), "utf8");
    const secondary = fs.readFileSync(path.resolve(__dirname, "../workspaces/WorkspacesSecondary.tsx"), "utf8");
    for (const ep of [
      "/api/supervisor/watchdog",
      "/api/active-account",
      "/api/paper/position/partial-close",
      "/api/paper/position/modify",
      "/api/journal/paper-trades",
      "/api/strategy-ide/nl-draft",
      "/api/backtest/sweep",
      "/api/news/import-vintages",
      "/api/wave/benchmark",
      "/api/funded-accounts/simulate",
      "/api/coach/report",
      "/api/coach/blind-practice/step",
      "/api/memory/delete",
      "/api/memory/rebuild",
      "/api/memory/graph/query",
      "/api/market/query",
      "/api/library/ingest",
      "/api/library/rules/review",
      "/api/ops/security-status",
      "/api/ops/backup",
      "/api/ops/restore-verify",
      "/api/ops/prune-audit",
      "/api/ops/reconcile",
    ]) {
      expect(apiSrc).toContain(ep);
    }
    expect(primary).toContain("4-quad");
    expect(primary).toContain("Pine Indicator");
    expect(primary).toContain("Run Parallel Sweep");
    expect(secondary).toContain("revealedFutureBars");
    expect(secondary).toContain("Simulate Path");
    expect(secondary).toContain("Public-Only ACL");
  });

  it("enforces ONT-14 dynamic instrument precision, UTC session derivation, and zero cross-symbol multi-chart bleed", () => {
    expect(priceDecimalsForSymbol("XAUUSD")).toBe(2);
    expect(priceDecimalsForSymbol("USDJPY")).toBe(3);
    expect(priceDecimalsForSymbol("XAGUSD")).toBe(3);
    expect(priceDecimalsForSymbol("EURUSD")).toBe(5);
    expect(priceDecimalsForSymbol("6J")).toBe(6);
    expect(priceDecimalsForSymbol("CUSTOM", "0.0001")).toBe(4);

    expect(formatPrice(156.425, "USDJPY")).toBe("156.425");
    expect(formatPrice(0.006543, "6J")).toBe("0.006543");
    expect(formatPrice(2652.5, "XAUUSD")).toBe("2652.50");

    // ONT-14: symbol-aware SL/TP offsets prevent negative stops on FX/6J
    expect(defaultRiskOffsetsForSymbol("EURUSD").stopNum).toBeLessThan(0.01);
    expect(defaultRiskOffsetsForSymbol("EURUSD").stopOffset).toBe("0.00200");
    expect(defaultRiskOffsetsForSymbol("USDJPY").stopOffset).toBe("0.450");
    expect(defaultRiskOffsetsForSymbol("6J").stopOffset).toBe("0.000040");
    expect(defaultRiskOffsetsForSymbol("XAUUSD").stopOffset).toBe("4.50");

    expect(deriveUtcSession(Date.UTC(2026, 0, 15, 3, 0))).toBe("ASIA");
    expect(deriveUtcSession(Date.UTC(2026, 0, 15, 9, 30))).toBe("LONDON");
    expect(deriveUtcSession(Date.UTC(2026, 0, 15, 15, 0))).toBe("NEW_YORK");
    expect(deriveUtcSession(Date.UTC(2026, 0, 15, 22, 30))).toBe("OFF_HOURS");

    const primary = fs.readFileSync(path.resolve(__dirname, "../workspaces/WorkspacesPrimary.tsx"), "utf8");
    const secondary = fs.readFileSync(path.resolve(__dirname, "../workspaces/WorkspacesSecondary.tsx"), "utf8");
    expect(primary).not.toContain("siblingMarkets[spec.symbol] || market");
    expect(primary).toContain("skeleton-block");
    expect(primary).toContain("defaultRiskOffsetsForSymbol");
    expect(secondary).toContain("use_synthetic_demo_fixture: true");
    expect(secondary).toContain("res.synthetic_fixture");
    expect(secondary).toContain("TREND_EXPANSION");
    expect(secondary).toContain("RANGE_COMPRESSION");
    expect(secondary).toContain("HIGH_VOL_NEWS_SHOCK");
    expect(secondary).toContain("LIQUIDITY_SWEEP");
    expect(secondary).toContain("SESSION_OPEN_IMPULSE");
    expect(secondary).toContain("MEAN_REVERSION");
    expect(secondary).not.toContain("TRENDING_CLEAN");
    expect(secondary).not.toContain("CHOPPY_RANGE");
    expect(secondary).not.toContain("LOW_LIQUIDITY_DEAD_ZONE");
  });

  it("wires all Enterprise Governance v1 endpoints, Poka-Yoke Four-Eyes guard, accurate JSON fields, and Emil Design Eng CSS tokens", () => {
    const apiSrc = fs.readFileSync(path.resolve(__dirname, "../api.ts"), "utf8");
    const entSrc = fs.readFileSync(
      path.resolve(__dirname, "../workspaces/EnterpriseGovernanceWorkspace.tsx"),
      "utf8",
    );
    const appSrc = fs.readFileSync(path.resolve(__dirname, "../App.tsx"), "utf8");
    const cssSrc = fs.readFileSync(path.resolve(__dirname, "../styles/theme.css"), "utf8");

    for (const ep of [
      "/api/livez",
      "/api/readyz",
      "/metrics",
      "/api/v1/tenants/me",
      "/api/v1/auth/api-keys",
      "/api/v1/auth/revoke",
      "/api/v1/auth/ws-ticket",
      "/api/v1/governance/proposals",
      "/api/v1/governance/legal-holds",
      "/api/v1/compliance/audit/verify",
      "/api/v1/compliance/siem/export",
      "/api/v1/compliance/attestation-pack",
      "/api/v1/flags",
    ]) {
      expect(apiSrc).toContain(ep);
    }
    expect(appSrc).toContain("EnterpriseGovernanceWorkspace");
    expect(appSrc).toContain('aria-label="14 Workspaces"');
    expect(appSrc).toContain("api.issueWsTicket()");
    expect(appSrc).toContain("ticket=${encodeURIComponent(grant.ticket)}");
    expect(appSrc).toContain("}, [authTokenVersion]);");
    expect(appSrc).toContain("}, [workspace, symbol, newsRegime, newsSurprise, authTokenVersion]);");
    expect(appSrc).toContain('if (keyLower === "t") {\n        toggleTheme();');
    expect(appSrc).toContain("}, [toggleTheme]);");
    expect(appSrc).toContain(".catch(() => setTenantInfo(null))");
    expect(appSrc).toContain("onAuthTokenChanged={handleAuthTokenChanged}");
    expect(appSrc).toContain("onResetPreferences={resetUiPreferences}");
    expect(appSrc).toContain("key={`auth-${authTokenVersion}`}");
    expect(appSrc).toContain("key={`term-${uiResetVersion}`}");
    const primarySrc = fs.readFileSync(
      path.resolve(__dirname, "../workspaces/WorkspacesPrimary.tsx"),
      "utf8",
    );
    expect(primarySrc).not.toContain('useEffect(() => {\n    localStorage.setItem("traddy_terminal_layout"');
    const settingsSrc = fs.readFileSync(
      path.resolve(__dirname, "../components/SettingsModal.tsx"),
      "utf8",
    );
    expect(settingsSrc).toContain("Reset UI Preferences");
    expect(settingsSrc).toContain("onAuthTokenChanged()");
    expect(entSrc).toContain("disabled={isSelfMaker}");
    expect(entSrc).toContain("Four-Eyes Separation of Duties");
    expect(entSrc).toContain("res?.legal_hold?.hold_id");
    expect(entSrc).toContain("res?.verified_entries");
    expect(entSrc).toContain("res?.secret_once");
    expect(entSrc).toContain("tenantMe?.kms_keys");
    expect(entSrc).toContain("title={rawKeyId}");
    expect(cssSrc).toContain("--ease-out:");
    expect(cssSrc).toContain("--frame:");
    expect(cssSrc).toContain("--sheet:");
    expect(cssSrc).toContain("--hi:");
    expect(cssSrc).toContain("--float:");
    expect(cssSrc).toContain("Inter Variable");
    expect(cssSrc).toContain(".ag-bento-grid");
    expect(cssSrc).toContain("transform: scale(0.97)");
    expect(cssSrc).toContain("@media (hover: hover) and (pointer: fine)");
    const mainSrc = fs.readFileSync(path.resolve(__dirname, "../main.tsx"), "utf8");
    expect(mainSrc).toContain("@fontsource-variable/inter/opsz.css");
  });

  it("mounts the read-only Copilot drawer, ⌘J shortcut, Decision Notch and enterprise identity panels", () => {
    const read = (p: string) => fs.readFileSync(path.resolve(__dirname, p), "utf8");
    const appSrc = read("../App.tsx");
    expect(appSrc).toContain("<TraddyCopilotDrawer");
    expect(appSrc).toContain("<DecisionNotch");
    expect(appSrc).toContain('e.key.toLowerCase() === "j"');
    expect(appSrc).toContain("setCopilotOpen(false)");
    const drawerSrc = read("../components/TraddyCopilotDrawer.tsx");
    expect(drawerSrc).not.toContain("dangerouslySetInnerHTML");
    expect(drawerSrc).toContain("api.copilotAsk");
    const notchSrc = read("../components/DecisionNotch.tsx");
    expect(notchSrc).toContain("Diagnostic, not a probability");
    expect(notchSrc).not.toContain("valueLabel=");
    const entSrc = read("../workspaces/EnterpriseGovernanceWorkspace.tsx");
    expect(entSrc).toContain("<IdentityOpsPanels");
    const idSrc = read("../components/IdentityOpsPanels.tsx");
    expect(idSrc).toContain("api.rotateJwks");
    expect(idSrc).toContain("api.scimSetActive");
    expect(idSrc).toContain("ag-trace-span-bar");
    const microSrc = read("../components/MicrostructurePanel.tsx");
    expect(microSrc).toContain("RESEARCH HYPOTHESIS");
    const primSrc = read("../workspaces/WorkspacesPrimary.tsx");
    expect(primSrc).toContain("<OverfitDiagnosticsPanel");
    expect(primSrc).toContain("<MicrostructurePanel");
  });

  it("enforces pooled WebGL2, zero-rerender crosshair sync bus, tenant-safe SWR cache, and crisp theme switch", () => {
    const read = (p: string) => fs.readFileSync(path.resolve(__dirname, p), "utf8");
    const chartSrc = read("../components/CanvasChart.tsx");
    expect(chartSrc).toContain("WEBGL2_CANVAS_POOL");
    expect(chartSrc).toContain("prewarmWebGl2Pool");
    expect(chartSrc).toContain("SYNC_GROUP_BUS");
    expect(chartSrc).toContain("ResizeObserver");
    const primSrc = read("../workspaces/WorkspacesPrimary.tsx");
    expect(primSrc).toContain('syncGroup="terminal"');
    const secSrc = read("../workspaces/WorkspacesSecondary.tsx");
    expect(secSrc).toContain('syncGroup="replay"');
    const apiSrc = read("../api.ts");
    expect(apiSrc).toContain("swrGetCache");
    expect(apiSrc).toContain("inflightGetMap");
    expect(apiSrc).toContain("clearApiCache");
    expect(apiSrc).toContain("getAuthScopeKey");
    const appSrc = read("../App.tsx");
    expect(appSrc).toContain("clearApiCache()");
    expect(appSrc).toContain("theme-switching");
    expect(appSrc).toContain("resizing-col");
    const cssSrc = read("../styles/theme.css");
    expect(cssSrc).toContain("html.theme-switching *");
    expect(cssSrc).toContain("transform-origin: bottom center");
    expect(cssSrc).toContain("body.resizing-col");
    expect(cssSrc).not.toContain("flex-wrap: nowrap;\n  flex-shrink: 0;");
    const viteSrc = read("../../vite.config.ts");
    expect(viteSrc).toContain("vendor-react");
  });

  it("wires the Risk & Options workspace (shortcut R), all Vibe-Trading API endpoints, and modular panels", () => {
    const read = (p: string) => fs.readFileSync(path.resolve(__dirname, p), "utf8");
    const appSrc = read("../App.tsx");
    const typesSrc = read("../types.ts");
    const apiSrc = read("../api.ts");
    const primSrc = read("../workspaces/WorkspacesPrimary.tsx");
    const secSrc = read("../workspaces/WorkspacesSecondary.tsx");
    const riskOptSrc = read("../workspaces/RiskOptionsWorkspace.tsx");
    const panelsSrc = read("../components/VibeUpgradePanels.tsx");

    expect(typesSrc).toContain('"risk-options"');
    expect(appSrc).toContain('id: "risk-options"');
    expect(appSrc).toContain('keyHint: "R"');
    expect(appSrc).toContain("<RiskOptionsWorkspace");
    expect(appSrc).toContain('id === "risk-options"');
    expect(appSrc).toContain("api.riskXray(symbol, 0.95)");
    expect(appSrc).toContain('api.optionsLab(symbol, "iron_condor", "")');

    for (const ep of [
      "/api/risk/xray",
      "/api/options/lab",
      "/api/options/payoff",
      "/api/options/iv-diagnostics",
      "/api/alpha/zoo",
      "/api/alpha/bench",
      "/api/strategy/compare",
      "/api/journal/shadow",
      "/api/desk/presets",
      "/api/desk/runs",
      "/api/desk/run",
      "/api/schedule/state",
      "/api/schedule/playbooks/run",
      "/api/schedule/alerts",
      "/api/schedule/alerts/evaluate",
      "/api/mcp/manifest",
    ]) {
      expect(apiSrc).toContain(ep);
    }

    expect(vibePaths.riskXray("XAUUSD", 0.99)).toBe("/api/risk/xray?symbol=XAUUSD&confidence=0.99");
    expect(vibePaths.optionsLab("XAUUSD")).toBe(
      "/api/options/lab?symbol=XAUUSD&preset=iron_condor&alt_preset=none",
    );
    expect(vibePaths.optionsLab("XAUUSD", "iron_condor", "long_straddle")).toBe(
      "/api/options/lab?symbol=XAUUSD&preset=iron_condor&alt_preset=long_straddle",
    );
    expect(vibePaths.alphaZoo("XAUUSD", 5, 0.1, 0.03)).toBe(
      "/api/alpha/zoo?symbol=XAUUSD&slippage_bps=5&impact_coefficient=0.1&borrow_rate=0.03",
    );
    expect(vibePaths.strategyCompare("XAUUSD", { a: "icc", b: "ema", start_idx: 10, end_idx: 90 })).toBe(
      "/api/strategy/compare?symbol=XAUUSD&a=icc&b=ema&start_idx=10&end_idx=90",
    );
    expect(vibePaths.journalShadow("XAUUSD", "ACTUAL_BROKER")).toBe(
      "/api/journal/shadow?symbol=XAUUSD&stream=actual",
    );

    expect(primSrc).toContain("<AlphaZooAndComparePanel");
    expect(secSrc).toContain("<ShadowAccountPanel");
    expect(secSrc).toContain("<DeskScheduleMcpPanel");
    expect(riskOptSrc).toContain("Test Arbitrage Injection");
    expect(riskOptSrc).toContain("Basel VaR Traffic Light");
    expect(panelsSrc).toContain("LOOKAHEAD BANNED · CAUSAL PREFIX");
    expect(panelsSrc).toContain("LIVE ORDERS BARRED OFF MCP");
    expect(panelsSrc).toContain("DRY_RUN_OUTBOX · $0.00");
  });

  it("guarantees zero-NaN / zero-Infinity formatting across all Risk & Options helpers", () => {
    for (const bad of [Number.NaN, Number.POSITIVE_INFINITY, Number.NEGATIVE_INFINITY, null, undefined, ""]) {
      expect(fmtFinite(bad)).toBe("—");
      expect(fmtPct(bad)).toBe("—");
      expect(fmtSignedPct(bad)).toBe("—");
      expect(fmtSignedNum(bad)).toBe("—");
    }
    expect(fmtFinite(-0, 2)).toBe("0.00");
    expect(fmtPct(0.1845, 2, true)).toBe("18.45%");
    expect(fmtSignedPct(12.345, 1, false)).toBe("+12.3%");
    expect(fmtSignedPct(-4.2, 2, false)).toBe("-4.20%");
    expect(fmtSignedNum(0.0, 2)).toBe("0.00");
    expect(fmtSignedNum(-0.0, 2)).toBe("0.00");
    expect(fmtSignedNum(1.234, 2)).toBe("+1.23");

    expect(corrCellStyle(null, "recent").background).toBe("var(--fill)");
    expect(corrCellStyle(Number.NaN, "delta").background).toBe("var(--fill)");
    expect(String(corrCellStyle(0.85, "recent").background)).toContain("rgba(238, 120, 103");
    expect(String(corrCellStyle(-0.72, "recent").background)).toContain("rgba(124, 196, 154");

    expect(heatCellStyle(Number.NaN, 10).background).toBe("var(--fill)");
    expect(String(heatCellStyle(15, 30).background)).toContain("rgba(124, 196, 154");
    expect(String(heatCellStyle(-15, 30).background)).toContain("rgba(238, 120, 103");
  });

  it("neutralizes OWASP CSV formula injection and non-finite values in safe CSV/JSON exports", () => {
    expect(sanitizeCsvCell("=SUM(A1:A10)")).toBe("'=SUM(A1:A10)");
    expect(sanitizeCsvCell("+cmd|' /C calc'!A0")).toBe("'+cmd|' /C calc'!A0");
    expect(sanitizeCsvCell("-2+3+cmd|' /C calc'!A0")).toBe("'-2+3+cmd|' /C calc'!A0");
    expect(sanitizeCsvCell("@SUM(1+1)")).toBe("'@SUM(1+1)");
    expect(sanitizeCsvCell("\t=1+1")).toBe("'\t=1+1");
    expect(sanitizeCsvCell("\r=1+1")).toBe('"\'\r=1+1"');
    expect(sanitizeCsvCell("  =HYPERLINK(\"http://evil\")")).toBe(
      '"\'  =HYPERLINK(""http://evil"")"',
    );
    // Finite negative JS numbers remain numeric literals; NaN/Infinity become empty
    expect(sanitizeCsvCell(-125.45)).toBe("-125.45");
    expect(sanitizeCsvCell(-0)).toBe("0");
    expect(sanitizeCsvCell(Number.NaN)).toBe("");
    expect(sanitizeCsvCell(Number.POSITIVE_INFINITY)).toBe("");
    expect(sanitizeCsvCell('quote, "comma"')).toBe('"quote, ""comma"""');

    const csv = buildSafeCsv(
      ["symbol", "delta_usd", "note"],
      [
        ["XAUUSD", -500.25, "=1+1"],
        ["CASH", 500.25, "Clean, safe"],
      ],
    );
    expect(csv).toBe('symbol,delta_usd,note\nXAUUSD,-500.25,\'=1+1\nCASH,500.25,"Clean, safe"\n');

    const safeJson = buildSafeJson({ ok: 1.5, bad: Number.NaN, inf: Number.POSITIVE_INFINITY });
    expect(JSON.parse(safeJson)).toEqual({ ok: 1.5, bad: null, inf: null });
  });

  it("wires Brinson-Fachler/Carino attribution, value-only rebalance planner, OpenAPI 3.1.0, and Backtest fill filters", () => {
    const read = (p: string) => fs.readFileSync(path.resolve(__dirname, p), "utf8");
    const apiSrc = read("../api.ts");
    const appSrc = read("../App.tsx");
    const riskOptSrc = read("../workspaces/RiskOptionsWorkspace.tsx");
    const attrPanelSrc = read("../components/AttributionRebalancePanel.tsx");
    const primSrc = read("../workspaces/WorkspacesPrimary.tsx");
    const panelsSrc = read("../components/VibeUpgradePanels.tsx");

    expect(apiSrc).toContain("/api/risk/attribution");
    expect(apiSrc).toContain("/api/portfolio/rebalance");
    expect(apiSrc).toContain("/api/openapi.json");
    expect(vibePaths.riskAttribution(6)).toBe("/api/risk/attribution?periods=6");
    expect(appSrc).toContain("api.riskAttribution(4)");

    expect(riskOptSrc).toContain("<AttributionRebalancePanel");
    expect(riskOptSrc).toContain("Risk JSON");
    expect(riskOptSrc).toContain("Payoff CSV");
    expect(attrPanelSrc).toContain("Brinson–Fachler & Carino Multi-Period Attribution");
    expect(attrPanelSrc).toContain("VALUE-ONLY PROPOSAL · ZERO ORDERS");
    expect(attrPanelSrc).toContain("downloadSafeCsv");

    expect(primSrc).toContain("fillSideFilter");
    expect(primSrc).toContain("fillOutcomeFilter");
    expect(primSrc).toContain("Export Fills CSV");
    expect(panelsSrc).not.toContain("mcp?.tool_count ?? 24");
    expect(panelsSrc).toContain("mcp?.tool_count ?? 26");
  });

  it("enforces Vesper branding, monochrome SVG/PNG icons, and macOS DMG bundle configuration", () => {
    const read = (p: string) => fs.readFileSync(path.resolve(__dirname, p), "utf8");
    const html = read("../../index.html");
    const appSrc = read("../App.tsx");
    const copilotSrc = read("../components/TraddyCopilotDrawer.tsx");
    const tauriConf = JSON.parse(read("../../../../src-tauri/tauri.conf.json"));

    expect(html).toContain("<title>Vesper — Trading Intelligence Workstation</title>");
    expect(html).toContain("/vesper-icon.svg");
    expect(appSrc).toContain("<VesperLogo");
    expect(appSrc).toContain("Vesper");
    expect(copilotSrc).toContain("Vesper Copilot");

    expect(tauriConf.productName).toBe("Vesper");
    expect(tauriConf.identifier).toBe("com.vesper.workstation");
    expect(tauriConf.bundle.targets).toContain("dmg");
    expect(tauriConf.bundle.icon).toContain("icons/icon.icns");
    expect(tauriConf.bundle.macOS.dmg.background).toBe("icons/dmg-background.png");

    for (const rel of [
      "../../public/vesper-icon.svg",
      "../../public/vesper-icon.png",
      "../../../../src-tauri/icons/icon.png",
      "../../../../src-tauri/icons/icon.icns",
      "../../../../src-tauri/icons/icon.ico",
      "../../../../src-tauri/icons/32x32.png",
      "../../../../src-tauri/icons/128x128.png",
      "../../../../src-tauri/icons/128x128@2x.png",
      "../../../../src-tauri/icons/dmg-background.png",
    ]) {
      const full = path.resolve(__dirname, rel);
      expect(fs.existsSync(full)).toBe(true);
      expect(fs.statSync(full).size).toBeGreaterThan(200);
    }
  });

  it("locks in E2E QA remediations: race-free Tauri CSP/Cargo.lock, MCP port 9200, WKWebView-safe exports, and WS reconnect", () => {
    const read = (p: string) => fs.readFileSync(path.resolve(__dirname, p), "utf8");
    const tauriConf = JSON.parse(read("../../../../src-tauri/tauri.conf.json"));
    const tauriLockPath = path.resolve(__dirname, "../../../../src-tauri/Cargo.lock");
    const panelsSrc = read("../components/VibeUpgradePanels.tsx");
    const settingsSrc = read("../components/SettingsModal.tsx");
    const secondarySrc = read("../workspaces/WorkspacesSecondary.tsx");
    const appSrc = read("../App.tsx");

    expect(Array.isArray(tauriConf.app.windows)).toBe(true);
    expect(tauriConf.app.windows.length).toBe(0);
    expect(tauriConf.app.security.csp).toContain("script-src 'self'");
    expect(fs.existsSync(tauriLockPath)).toBe(true);
    expect(fs.statSync(tauriLockPath).size).toBeGreaterThan(10000);

    expect(panelsSrc).toContain("http://127.0.0.1:9200/mcp");
    expect(panelsSrc).not.toContain("http://127.0.0.1:8787/mcp");

    expect(settingsSrc).toContain("downloadSafeJson");
    expect(settingsSrc).not.toContain("URL.revokeObjectURL");
    expect(secondarySrc).toContain("downloadSafeJson");
    expect(secondarySrc).not.toContain("URL.revokeObjectURL");

    expect(appSrc).toContain("scheduleReconnect");
    expect(appSrc).toContain("__VESPER_BOOT_ERROR__");
  });
});



