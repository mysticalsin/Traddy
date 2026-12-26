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

/**
 * Returns authoritative display decimal precision for an instrument symbol or tick size.
 * Fixes ONT-14 hardcoded .toFixed(2) precision truncation across FX, metals, and futures.
 */
export function priceDecimalsForSymbol(symbol?: string, tickSize?: number | string): number {
  if (tickSize !== undefined && tickSize !== null) {
    const raw = String(tickSize).trim();
    const num = Number(raw);
    if (Number.isFinite(num) && num > 0 && num < 1) {
      if (raw.includes(".")) {
        const frac = raw.split(".")[1]!.replace(/0+$/, "");
        if (frac.length > 0 && frac.length <= 6) return frac.length;
      }
      const inferred = Math.ceil(-Math.log10(num));
      if (inferred >= 1 && inferred <= 6) return inferred;
    }
  }
  const sym = (symbol || "").trim().toUpperCase();
  if (sym === "6J" || sym.startsWith("6J")) return 6;
  if (sym === "EURUSD" || sym === "GBPUSD" || sym === "AUDUSD" || sym === "NZDUSD" || sym === "USDCAD") return 5;
  if (sym.endsWith("JPY") || sym === "XAGUSD") return 3;
  return 2;
}

/** Formats an instrument price using its exact dynamic decimal precision. */
export function formatPrice(
  value: number | string | null | undefined,
  symbol?: string,
  tickSize?: number | string,
): string {
  const num = typeof value === "number" ? value : Number(value);
  const dp = priceDecimalsForSymbol(symbol, tickSize);
  if (!Number.isFinite(num)) return (0).toFixed(dp);
  return num.toFixed(dp);
}

/**
 * Returns symbol-appropriate default SL/TP offsets (1:3 R:R) scaled to instrument price/tick regime.
 * Prevents negative or mis-scaled SL/TP values when switching between Gold, FX (USDJPY/EURUSD/6J), Silver, and Index Futures.
 */
export function defaultRiskOffsetsForSymbol(
  symbol?: string,
  tickSize?: number | string,
): { stopNum: number; tpNum: number; stopOffset: string; tpOffset: string } {
  const sym = (symbol || "").trim().toUpperCase();
  const dp = priceDecimalsForSymbol(sym, tickSize);
  let stopNum = 4.5;
  if (sym === "XAUUSD") stopNum = 4.5;
  else if (sym === "XAGUSD") stopNum = 0.35;
  else if (sym === "MNQ") stopNum = 25.0;
  else if (sym === "US30") stopNum = 45.0;
  else if (sym === "6J" || sym.startsWith("6J")) stopNum = 0.00004;
  else if (sym.endsWith("JPY")) stopNum = 0.45;
  else if (sym === "EURUSD" || sym === "GBPUSD" || sym === "AUDUSD" || sym === "NZDUSD" || sym === "USDCAD") stopNum = 0.002;
  else {
    const t = Number(tickSize);
    if (Number.isFinite(t) && t > 0) stopNum = t * 40;
  }
  const tpNum = stopNum * 3;
  return {
    stopNum,
    tpNum,
    stopOffset: stopNum.toFixed(dp),
    tpOffset: tpNum.toFixed(dp),
  };
}

/** Deterministically derives canonical UTC session label from an epoch millisecond timestamp. */
export function deriveUtcSession(timestampMs: number): "ASIA" | "LONDON" | "NEW_YORK" | "OFF_HOURS" {
  if (!Number.isFinite(timestampMs) || timestampMs <= 0) return "OFF_HOURS";
  const hour = new Date(timestampMs).getUTCHours();
  if (hour >= 0 && hour < 7) return "ASIA";
  if (hour >= 7 && hour < 13) return "LONDON";
  if (hour >= 13 && hour < 21) return "NEW_YORK";
  return "OFF_HOURS";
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

/** RFC-4180 compliant single CSV row parser supporting quoted commas and escaped double quotes. */
export function parseRfc4180CsvRow(line: string): string[] {
  const out: string[] = [];
  let cur = "";
  let inQuotes = false;
  for (let i = 0; i < line.length; i++) {
    const ch = line[i]!;
    if (inQuotes) {
      if (ch === '"') {
        if (line[i + 1] === '"') {
          cur += '"';
          i += 1;
        } else {
          inQuotes = false;
        }
      } else {
        cur += ch;
      }
    } else if (ch === '"') {
      inQuotes = true;
    } else if (ch === ",") {
      out.push(cur.trim());
      cur = "";
    } else {
      cur += ch;
    }
  }
  out.push(cur.trim());
  return out;
}

export interface NormalizedJournalTrade {
  id: string;
  source: "SIMULATED" | "PAPER_BROKER" | "ACTUAL_BROKER";
  symbol: string;
  side: string;
  session: string;
  entry_time_ms: number;
  exit_time_ms: number;
  entry_price: number;
  exit_price: number;
  net_pnl_usd: number;
  commission_usd: number;
  r_multiple: number | null;
  mae_r: number | null;
  mfe_r: number | null;
  notes?: string;
}

/** Dynamically recomputes KPIs, daily P&L calendar, equity curve, and session breakdowns for any filtered trade set. */
export function computeFilteredJournalMetrics(
  trades: NormalizedJournalTrade[],
  startingEquity = 100000,
) {
  const sorted = [...trades].sort((a, b) => a.exit_time_ms - b.exit_time_ms);
  let netPnl = 0;
  let totalCommission = 0;
  let wins = 0;
  let losses = 0;
  let grossProfit = 0;
  let grossLoss = 0;
  let winR = 0;
  let winRCount = 0;
  let lossR = 0;
  let lossRCount = 0;
  let mfeSum = 0;
  let maeSum = 0;
  let excursionCount = 0;
  let curWinStreak = 0;
  let curLossStreak = 0;
  let maxWinStreak = 0;
  let maxLossStreak = 0;
  const rSeries: number[] = [];

  const byDay = new Map<string, { date_utc: string; net_pnl_usd: number; trade_count: number; win_count: number }>();
  const bySession = new Map<string, { session: string; count: number; wins: number; net_pnl_usd: number }>();
  let eq = startingEquity;
  let peak = eq;
  let maxDdPct = 0;
  const equityCurve: Array<{ timestamp_ms: number; equity_usd: number; drawdown_pct: number }> = [];

  for (const t of sorted) {
    netPnl += t.net_pnl_usd;
    totalCommission += t.commission_usd;
    if (t.net_pnl_usd > 0) {
      wins += 1;
      grossProfit += t.net_pnl_usd;
      curWinStreak += 1;
      curLossStreak = 0;
      if (curWinStreak > maxWinStreak) maxWinStreak = curWinStreak;
    } else if (t.net_pnl_usd < 0) {
      losses += 1;
      grossLoss += Math.abs(t.net_pnl_usd);
      curLossStreak += 1;
      curWinStreak = 0;
      if (curLossStreak > maxLossStreak) maxLossStreak = curLossStreak;
    }
    if (t.r_multiple !== null && Number.isFinite(t.r_multiple)) {
      rSeries.push(t.r_multiple);
      if (t.r_multiple >= 0) {
        winR += t.r_multiple;
        winRCount += 1;
      } else {
        lossR += t.r_multiple;
        lossRCount += 1;
      }
    }
    if (t.mfe_r !== null && t.mae_r !== null) {
      mfeSum += t.mfe_r;
      maeSum += t.mae_r;
      excursionCount += 1;
    }
    eq += t.net_pnl_usd;
    if (eq > peak) peak = eq;
    const ddPct = peak > 0 ? ((peak - eq) / peak) * 100 : 0;
    if (ddPct > maxDdPct) maxDdPct = ddPct;
    equityCurve.push({
      timestamp_ms: t.exit_time_ms,
      equity_usd: Number(eq.toFixed(2)),
      drawdown_pct: Number(ddPct.toFixed(2)),
    });

    const day = new Date(t.exit_time_ms || t.entry_time_ms || Date.now()).toISOString().slice(0, 10);
    const cell = byDay.get(day) || { date_utc: day, net_pnl_usd: 0, trade_count: 0, win_count: 0 };
    cell.net_pnl_usd = Number((cell.net_pnl_usd + t.net_pnl_usd).toFixed(2));
    cell.trade_count += 1;
    if (t.net_pnl_usd > 0) cell.win_count += 1;
    byDay.set(day, cell);

    const sc = bySession.get(t.session) || { session: t.session, count: 0, wins: 0, net_pnl_usd: 0 };
    sc.count += 1;
    if (t.net_pnl_usd > 0) sc.wins += 1;
    sc.net_pnl_usd = Number((sc.net_pnl_usd + t.net_pnl_usd).toFixed(2));
    bySession.set(t.session, sc);
  }

  const meanR = rSeries.length > 0 ? rSeries.reduce((a, b) => a + b, 0) / rSeries.length : 0;
  const stdR =
    rSeries.length > 1
      ? Math.sqrt(rSeries.reduce((acc, x) => acc + Math.pow(x - meanR, 2), 0) / (rSeries.length - 1))
      : 0;
  const negR = rSeries.filter((x) => x < 0);
  const downStdR =
    negR.length > 1
      ? Math.sqrt(negR.reduce((acc, x) => acc + x * x, 0) / negR.length)
      : 0;

  return {
    totalTrades: sorted.length,
    wins,
    losses,
    winRatePct: sorted.length > 0 ? Number(((wins / sorted.length) * 100).toFixed(1)) : 0,
    netPnlUsd: Number(netPnl.toFixed(2)),
    totalCommissionUsd: Number(totalCommission.toFixed(2)),
    profitFactor:
      grossLoss > 0 ? Number((grossProfit / grossLoss).toFixed(2)) : grossProfit > 0 ? 99.0 : 0,
    avgWinR: winRCount > 0 ? Number((winR / winRCount).toFixed(2)) : 0,
    avgLossR: lossRCount > 0 ? Number((lossR / lossRCount).toFixed(2)) : 0,
    avgMfeR: excursionCount > 0 ? Number((mfeSum / excursionCount).toFixed(2)) : 0,
    avgMaeR: excursionCount > 0 ? Number((maeSum / excursionCount).toFixed(2)) : 0,
    expectancyR: Number(meanR.toFixed(2)),
    sharpePerTrade: stdR > 1e-6 ? Number((meanR / stdR).toFixed(2)) : 0,
    sortinoPerTrade: downStdR > 1e-6 ? Number((meanR / downStdR).toFixed(2)) : 0,
    maxDrawdownPct: Number(maxDdPct.toFixed(2)),
    longestWinStreak: maxWinStreak,
    longestLossStreak: maxLossStreak,
    dailyCalendar: Array.from(byDay.values()).sort((a, b) => a.date_utc.localeCompare(b.date_utc)),
    sessionBreakdown: Array.from(bySession.values()),
    equityCurve,
  };
}

const CANONICAL_ENUM_TOKENS: Record<string, string> = {
  TF: "TF",
  BOS: "BOS",
  FVG: "FVG",
  CHOCH: "CHoCH",
  ICC: "ICC",
  SCI: "SCI",
  CVD: "CVD",
  POC: "POC",
  VAH: "VAH",
  VAL: "VAL",
  WORM: "WORM",
  SIEM: "SIEM",
  JWKS: "JWKS",
  SCIM: "SCIM",
  RLS: "RLS",
  PBO: "PBO",
  DSR: "DSR",
  USD: "USD",
  NY: "NY",
  UTC: "UTC",
  M1: "M1",
  M5: "M5",
  M15: "M15",
  M30: "M30",
  H1: "H1",
  H4: "H4",
  D1: "D1",
  HTF: "HTF",
  LTF: "LTF",
  SL: "SL",
  TP: "TP",
  ATR: "ATR",
  OHLCV: "OHLCV",
  OHLC: "OHLC",
  CSV: "CSV",
  SQL: "SQL",
  API: "API",
  AI: "AI",
  UI: "UI",
  ACL: "ACL",
  WAL: "WAL",
  KMS: "KMS",
  AEAD: "AEAD",
  IS: "IS",
  OOS: "OOS",
  MAE: "MAE",
  MFE: "MFE",
};

/**
 * Converts SCREAMING_SNAKE_CASE, kebab-case, or camelCase enum identifiers into
 * editorial human-readable labels while preserving canonical quant/security acronyms.
 */
export function humanizeEnum(raw: string): string {
  if (!raw) return "";
  const trimmed = String(raw).trim();
  if (!trimmed) return "";

  const directHit = CANONICAL_ENUM_TOKENS[trimmed.toUpperCase()];
  if (directHit) return directHit;

  const normalized =
    trimmed.includes("_") || trimmed.includes("-") || trimmed.includes(" ")
      ? trimmed
      : trimmed.replace(/([a-z0-9])([A-Z])/g, "$1 $2");

  return normalized
    .split(/[\s_-]+/)
    .filter((part) => part.length > 0)
    .map((part) => {
      const upper = part.toUpperCase();
      if (CANONICAL_ENUM_TOKENS[upper]) {
        return CANONICAL_ENUM_TOKENS[upper]!;
      }
      return part.charAt(0).toUpperCase() + part.slice(1).toLowerCase();
    })
    .join(" ");
}

/**
 * Maps arbitrary domain status, gate, posture, or provenance strings onto
 * restrained Agently status dot tones ("ok" | "warn" | "danger" | "").
 */
export function statusDotTone(raw: string): "ok" | "warn" | "danger" | "" {
  if (!raw) return "";
  const s = String(raw).trim().toUpperCase();
  if (!s) return "";

  if (
    s.includes("FAIL") ||
    s.includes("ERR") ||
    s.includes("REJECT") ||
    s.includes("VETO") ||
    s.includes("BREACH") ||
    s.includes("HALT") ||
    s.includes("KILL") ||
    s.includes("CRITICAL") ||
    s.includes("CORRUPT") ||
    s.includes("INVALID") ||
    s.includes("DENIED") ||
    s.includes("BLOCK") ||
    s.includes("LOCKED") ||
    s.includes("OPPOSE") ||
    s.includes("DANGER")
  ) {
    return "danger";
  }

  if (
    s.includes("WARN") ||
    s.includes("SYNTHETIC") ||
    s.includes("UNVERIFIED") ||
    s.includes("INACTIVE") ||
    s.includes("PENDING") ||
    s.includes("ABSTAIN") ||
    s.includes("PARTIAL") ||
    s.includes("DEGRADED") ||
    s.includes("PROVISIONAL") ||
    s.includes("STALE") ||
    s.includes("WAIT") ||
    s.includes("HOLD") ||
    s.includes("HYPOTHESIS") ||
    s.includes("MISSING") ||
    s.includes("DEMO") ||
    s.includes("REVIEW") ||
    s.includes("PAUSE")
  ) {
    return "warn";
  }

  if (
    s === "OK" ||
    s.includes("PASS") ||
    s.includes("VERIFIED") ||
    s.includes("APPROV") ||
    s.includes("READY") ||
    s.includes("LIVE") ||
    s.includes("ACTIVE") ||
    s.includes("HEALTHY") ||
    s.includes("CLEAN") ||
    s.includes("SUPPORT") ||
    s.includes("VALID") ||
    s.includes("INTACT") ||
    s.includes("REAL") ||
    s.includes("ELIGIBLE") ||
    s.includes("CONNECTED") ||
    s.includes("OPEN") ||
    s.includes("COMPLETE") ||
    s.includes("MATCH") ||
    s.includes("SYNC")
  ) {
    return "ok";
  }

  return "";
}

/**
 * Formats large or fractional numbers into compact tabular metric strings (e.g. 84.2k, 1.25M, 3.4B).
 */
export function formatCompactMetric(n: number, decimals?: number): string {
  if (!Number.isFinite(n)) return "0";
  const sign = n < 0 ? "-" : "";
  const abs = Math.abs(n);
  const dp = decimals ?? 1;
  const trim = (formatted: string) =>
    decimals !== undefined
      ? formatted
      : formatted.replace(/\.0+$/, "").replace(/(\.\d*[1-9])0+$/, "$1");

  if (abs >= 1_000_000_000) return `${sign}${trim((abs / 1_000_000_000).toFixed(dp))}B`;
  if (abs >= 1_000_000) return `${sign}${trim((abs / 1_000_000).toFixed(dp))}M`;
  if (abs >= 1_000) return `${sign}${trim((abs / 1_000).toFixed(dp))}k`;
  if (decimals !== undefined) return n.toFixed(decimals);
  return Number.isInteger(n) ? String(n) : trim(n.toFixed(2));
}
