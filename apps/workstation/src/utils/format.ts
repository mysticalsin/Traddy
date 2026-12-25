/**
 * Pure formatting, WCAG contrast, and OHLCV CSV helper utilities for the Traddy V8 Workstation.
 * Exported cleanly so both production workspaces and Vitest behavioral tests execute identical code.
 */

export function formatUsdSigned(value: number | string, forcePlus = false): string {
  const num = typeof value === "number" ? value : Number(value);
  if (!Number.isFinite(num)) return "$0.00";
  const abs = Math.abs(num).toFixed(2);
  if (num < 0) return `-$${abs}`;
  if (forcePlus && num > 0) return `+$${abs}`;
  return `$${abs}`;
}

function hexToRgb(hex: string): [number, number, number] {
  const clean = hex.replace(/^#/, "").trim();
  const full =
    clean.length === 3
      ? clean
          .split("")
          .map((c) => c + c)
          .join("")
      : clean;
  const int = parseInt(full, 16);
  return [(int >> 16) & 255, (int >> 8) & 255, int & 255];
}

function relativeLuminance(hex: string): number {
  const [r, g, b] = hexToRgb(hex).map((c) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
  });
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
}

/** WCAG 2.1 contrast ratio between two hex colors (range 1.0 to 21.0). */
export function contrastRatio(hexA: string, hexB: string): number {
  const l1 = relativeLuminance(hexA);
  const l2 = relativeLuminance(hexB);
  const lighter = Math.max(l1, l2);
  const darker = Math.min(l1, l2);
  return Number(((lighter + 0.05) / (darker + 0.05)).toFixed(2));
}

export interface CsvPreviewStats {
  headerDetected: boolean;
  validRows: number;
  malformedRows: number;
}

/** Validates TradingView / MT4 OHLCV CSV rows before submission. */
export function validateOhlcvCsvPreview(csvText: string): CsvPreviewStats {
  const lines = csvText
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => l.length > 0);
  if (lines.length === 0) {
    return { headerDetected: false, validRows: 0, malformedRows: 0 };
  }
  const firstLower = lines[0]!.toLowerCase();
  const headerDetected =
    firstLower.includes("open") && firstLower.includes("high") && firstLower.includes("close");
  const dataLines = headerDetected ? lines.slice(1) : lines;

  let validRows = 0;
  let malformedRows = 0;
  for (const line of dataLines) {
    const cols = line.split(",").map((c) => c.trim());
    if (cols.length < 5) {
      malformedRows += 1;
      continue;
    }
    const o = Number(cols[1]);
    const h = Number(cols[2]);
    const l = Number(cols[3]);
    const c = Number(cols[4]);
    if (
      !Number.isFinite(o) ||
      !Number.isFinite(h) ||
      !Number.isFinite(l) ||
      !Number.isFinite(c) ||
      h < l ||
      h < Math.max(o, c) ||
      l > Math.min(o, c)
    ) {
      malformedRows += 1;
    } else {
      validRows += 1;
    }
  }
  return { headerDetected, validRows, malformedRows };
}

/** Generates a clean 40-bar real-format TradingView M5 OHLCV CSV fixture for interactive import verification. */
export function buildSampleTvOhlcvCsv(symbol: string, barCount = 40): string {
  const basePx: Record<string, number> = {
    XAUUSD: 2652.0,
    XAGUSD: 30.8,
    MNQ: 21180.0,
    US30: 43250.0,
    USDJPY: 156.4,
  };
  const step: Record<string, number> = {
    XAUUSD: 0.45,
    XAGUSD: 0.03,
    MNQ: 3.5,
    US30: 6.0,
    USDJPY: 0.04,
  };
  let px = basePx[symbol.toUpperCase()] ?? 2652.0;
  const st = step[symbol.toUpperCase()] ?? 0.45;
  const startUnix = 1766500200; // 2025-12-23T14:30:00Z (NY Open)
  const rows = ["time,open,high,low,close,volume"];
  for (let i = 0; i < barCount; i++) {
    const ts = startUnix + i * 300;
    const wave = Math.sin(i / 4.2) * st * 2.2 + (i % 5 === 0 ? -st * 0.8 : st * 0.7);
    const open = px;
    const close = open + wave;
    const high = Math.max(open, close) + st * 1.1;
    const low = Math.min(open, close) - st * 0.9;
    const vol = 160 + (i % 7) * 28;
    const dp = symbol.toUpperCase() === "USDJPY" ? 3 : 2;
    rows.push(
      `${ts},${open.toFixed(dp)},${high.toFixed(dp)},${low.toFixed(dp)},${close.toFixed(dp)},${vol}`,
    );
    px = close;
  }
  return rows.join("\n");
}

/** Matches Rust parse_ohlcv_csv provenance honesty rule: format-test samples stay explicitly synthetic. */
export function isSampleFixtureSourceLabel(label: string): boolean {
  const upper = label.trim().toUpperCase();
  return upper.includes("SAMPLE_FIXTURE") || upper.includes("FORMAT_TEST");
}

/**
 * Resolves HTTP API base URL and WebSocket stream URL for both browser/Vite mode and native
 * macOS Tauri v2 WebView (`tauri://localhost` / `http://tauri.localhost` -> `127.0.0.1:8787`).
 */
export function resolveSupervisorEndpoints(
  loc: { protocol: string; host: string },
  hasTauriInternals = false,
): { apiBase: string; wsUrl: string } {
  const isTauri =
    hasTauriInternals ||
    loc.protocol === "tauri:" ||
    loc.host === "tauri.localhost" ||
    loc.protocol === "file:";
  if (isTauri) {
    return {
      apiBase: "http://127.0.0.1:8787",
      wsUrl: "ws://127.0.0.1:8787/ws/stream",
    };
  }
  const wsProto = loc.protocol === "https:" ? "wss:" : "ws:";
  return {
    apiBase: "",
    wsUrl: `${wsProto}//${loc.host}/ws/stream`,
  };
}


