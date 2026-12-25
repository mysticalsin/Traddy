import { describe, expect, it } from "vitest";
import fs from "node:fs";
import path from "node:path";
import {
  buildSampleTvOhlcvCsv,
  contrastRatio,
  formatUsdSigned,
  isSampleFixtureSourceLabel,
  resolveSupervisorEndpoints,
  validateOhlcvCsvPreview,
} from "../utils/format";
import {
  computeKnowledgeGraphLayout,
  wrapLabel,
  type KgEdge,
  type KgNode,
} from "../components/KnowledgeGraphSvg";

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
});
