import React, { useEffect, useRef, useState } from "react";
import type { Candle, ChartProfile, FairValueGap, KeyLevel, RejectedSetup } from "../types";
import { priceDecimalsForSymbol } from "../utils/format";

export interface ChartLayerToggles {
  levels: boolean;
  fvg: boolean;
  waves: boolean;
  sessions: boolean;
  movingAverages: boolean;
  news: boolean;
  volume?: boolean;
}

export type DrawingToolKind = "pointer" | "hline" | "trendline" | "zone" | "fib" | "long_rr" | "short_rr";

export interface ChartDrawing {
  id: string;
  tool: Exclude<DrawingToolKind, "pointer">;
  p1: { timeMs: number; price: number };
  p2?: { timeMs: number; price: number };
}

export const DEFAULT_RECOVERED_FIB_LEVELS: Array<{ ratio: number; color: string; enabled: boolean }> = [
  { ratio: 0.0, color: "#9E9E9E", enabled: true },
  { ratio: 0.236, color: "#9E9E9E", enabled: true },
  { ratio: 0.382, color: "#C9AE5D", enabled: true },
  { ratio: 0.5, color: "#B0BEC5", enabled: true },
  { ratio: 0.618, color: "#B0BEC5", enabled: true },
  { ratio: 0.786, color: "#90A4AE", enabled: true },
  { ratio: 0.886, color: "#90A4AE", enabled: true },
  { ratio: 1.0, color: "#9E9E9E", enabled: true },
  { ratio: 1.1, color: "#B83B1D", enabled: true },
  { ratio: 1.2, color: "#B83B1D", enabled: true },
  { ratio: -0.27, color: "#2E5E24", enabled: true },
  { ratio: -0.618, color: "#2E5E24", enabled: true },
  { ratio: 1.618, color: "#9E9E9E", enabled: true },
];

export function computeFibPriceLevels(
  anchorPrice: number,
  targetPrice: number,
  profile: ChartProfile,
): Array<{ ratio: number; price: number; color: string }> {
  const levels = (profile.fib_levels && profile.fib_levels.length > 0
    ? profile.fib_levels
    : DEFAULT_RECOVERED_FIB_LEVELS
  ).filter((l) => l.enabled);
  const diff = anchorPrice - targetPrice;
  const darkBg = profile.background.toLowerCase().startsWith("#0") || profile.background.toLowerCase().startsWith("#1");
  return levels.map((l) => ({
    ratio: l.ratio,
    price: targetPrice + diff * l.ratio,
    color: darkBg && l.color.toLowerCase() === "#000000" ? "#D1D4DC" : l.color,
  }));
}

export interface ChartNewsMarker {
  event_id: string;
  title: string;
  release_time_ms: number;
  provider_color?: string;
}

export interface ChartTradeMarker {
  id: string;
  side: "BUY" | "SELL";
  entry_time_ms?: number;
  entry_price: number;
  exit_price?: number;
  stop_loss?: number;
  take_profit?: number;
  label?: string;
}

interface CanvasChartProps {
  title: string;
  bars: Candle[];
  profile: ChartProfile;
  levels?: KeyLevel[];
  fvgs?: FairValueGap[];
  rejections?: RejectedSetup[];
  newsEvents?: ChartNewsMarker[];
  tradeMarkers?: ChartTradeMarker[];
  revealedFutureBars?: Candle[];
  layers: ChartLayerToggles;
  height?: number;
  syncTimestampMs?: number | null;
  onHoverTimestamp?: (tsMs: number | null) => void;
  hideTimestamps?: boolean;
  showDrawingToolbar?: boolean;
  drawingStorageKey?: string;
  linkedVisibleCount?: number;
  linkedPanOffset?: number;
  onViewportChange?: (visibleCount: number, panOffset: number) => void;
  symbol?: string;
  priceDecimals?: number;
}

/** Exact US Eastern Daylight Saving Time check matching crates/domain/src/lib.rs::is_us_dst_utc. */
export function isUsDstUtc(utcMs: number): boolean {
  const d = new Date(utcMs);
  const year = d.getUTCFullYear();
  const month = d.getUTCMonth() + 1;
  if (month < 3 || month > 11) return false;
  if (month > 3 && month < 11) return true;
  const nthSundayUtc = (m: number, n: number, hourUtc: number) => {
    const firstDow = new Date(Date.UTC(year, m - 1, 1)).getUTCDay();
    const firstSun = firstDow === 0 ? 1 : 8 - firstDow;
    return Date.UTC(year, m - 1, firstSun + (n - 1) * 7, hourUtc, 0, 0);
  };
  const dstStart = nthSundayUtc(3, 2, 7); // 2nd Sunday in March 02:00 EST = 07:00 UTC
  const dstEnd = nthSundayUtc(11, 1, 6); // 1st Sunday in November 02:00 EDT = 06:00 UTC
  return utcMs >= dstStart && utcMs < dstEnd;
}

function computeSma(values: number[], period: number): Array<number | null> {
  const out: Array<number | null> = [];
  let sum = 0;
  for (let i = 0; i < values.length; i++) {
    sum += values[i]!;
    if (i >= period) sum -= values[i - period]!;
    out.push(i >= period - 1 ? sum / period : null);
  }
  return out;
}

function computeEma(values: number[], period: number): Array<number | null> {
  const out: Array<number | null> = [];
  const k = 2 / (period + 1);
  let ema: number | null = null;
  for (let i = 0; i < values.length; i++) {
    ema = ema === null ? values[i]! : values[i]! * k + ema * (1 - k);
    out.push(i >= period - 1 ? ema : null);
  }
  return out;
}

export const CanvasChart: React.FC<CanvasChartProps> = ({
  title,
  bars,
  profile,
  levels = [],
  fvgs = [],
  rejections = [],
  newsEvents = [],
  tradeMarkers = [],
  revealedFutureBars = [],
  layers,
  height = 360,
  syncTimestampMs = null,
  onHoverTimestamp,
  hideTimestamps = false,
  showDrawingToolbar = false,
  drawingStorageKey,
  linkedVisibleCount,
  linkedPanOffset,
  onViewportChange,
  symbol,
  priceDecimals,
}) => {
  const priceDp =
    priceDecimals ?? priceDecimalsForSymbol(symbol || bars[0]?.symbol || title.split(" ")[0]);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const perfHudRef = useRef<HTMLSpanElement | null>(null);
  const frameSamplesRef = useRef<number[]>([]);
  const scaleRef = useRef<{ minP: number; span: number; padTop: number; plotH: number; padLeft: number; plotW: number }>({
    minP: 0,
    span: 1,
    padTop: 14,
    plotH: 300,
    padLeft: 10,
    plotW: 600,
  });
  const dragStateRef = useRef<{ active: boolean; startX: number; startPan: number }>({
    active: false,
    startX: 0,
    startPan: 0,
  });

  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const [internalVisibleCount, setInternalVisibleCount] = useState<number>(96);
  const [internalPanOffset, setInternalPanOffset] = useState<number>(0);
  const [activeTool, setActiveTool] = useState<DrawingToolKind>("pointer");
  const [pendingAnchor, setPendingAnchor] = useState<{ timeMs: number; price: number } | null>(null);
  const [drawings, setDrawings] = useState<ChartDrawing[]>(() => {
    if (!drawingStorageKey || typeof window === "undefined") return [];
    try {
      const raw = window.localStorage.getItem(`traddy.drawings.${drawingStorageKey}`);
      return raw ? (JSON.parse(raw) as ChartDrawing[]) : [];
    } catch {
      return [];
    }
  });

  useEffect(() => {
    if (!drawingStorageKey || typeof window === "undefined") return;
    try {
      window.localStorage.setItem(`traddy.drawings.${drawingStorageKey}`, JSON.stringify(drawings));
    } catch {
      // ignore quota errors
    }
  }, [drawingStorageKey, drawings]);

  const visibleCount = linkedVisibleCount ?? internalVisibleCount;
  const panOffset = linkedPanOffset ?? internalPanOffset;
  const setViewport = (nextVis: number, nextPan: number) => {
    setInternalVisibleCount(nextVis);
    setInternalPanOffset(nextPan);
    onViewportChange?.(nextVis, nextPan);
  };

  // Merge revealed future bars cleanly at the tail when Blind Practice grades a submission
  const combinedBars = revealedFutureBars.length > 0 ? [...bars, ...revealedFutureBars] : bars;
  const revealSplitGlobalIdx = revealedFutureBars.length > 0 ? bars.length : -1;

  // Use native non-passive wheel listener so preventDefault() suppresses page scroll without React passive-listener warnings.
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const handleWheel = (e: WheelEvent) => {
      e.preventDefault();
      const factor = e.deltaY < 0 ? 0.85 : 1.18;
      const next = Math.max(24, Math.min(360, Math.round(visibleCount * factor)));
      setViewport(next, panOffset);
    };
    canvas.addEventListener("wheel", handleWheel, { passive: false });
    return () => canvas.removeEventListener("wheel", handleWheel);
  }, [visibleCount, panOffset]);

  const clampedPan = Math.max(0, Math.min(panOffset, Math.max(0, combinedBars.length - 12)));
  const endIdx = Math.max(0, combinedBars.length - clampedPan);
  const startIdx = Math.max(0, endIdx - visibleCount);
  const visibleSlice = combinedBars.slice(startIdx, endIdx);

  // Resolve synced hover index when another chart hovers a timestamp
  const effectiveHoverIdx = (() => {
    if (hoverIdx !== null && hoverIdx >= 0 && hoverIdx < visibleSlice.length) {
      return hoverIdx;
    }
    if (syncTimestampMs !== null && visibleSlice.length > 0) {
      let best = -1;
      let bestDiff = Infinity;
      for (let i = 0; i < visibleSlice.length; i++) {
        const diff = Math.abs(visibleSlice[i]!.close_time_ms - syncTimestampMs);
        if (diff < bestDiff) {
          bestDiff = diff;
          best = i;
        }
      }
      if (best >= 0 && bestDiff <= 3_600_000) return best;
    }
    return null;
  })();

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const t0 = performance.now();

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = canvas.clientWidth || 720;
    const targetW = Math.floor(width * dpr);
    const targetH = Math.floor(height * dpr);
    if (canvas.width !== targetW) canvas.width = targetW;
    if (canvas.height !== targetH) canvas.height = targetH;

    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    // Chart canvas uses its INDEPENDENT recovered/selected color profile!
    ctx.fillStyle = profile.background;
    ctx.fillRect(0, 0, width, height);

    const padLeft = 10;
    const padRight = 72;
    const padTop = 14;
    const padBottom = 24;
    const plotW = Math.max(100, width - padLeft - padRight);
    const plotH = Math.max(80, height - padTop - padBottom);

    if (visibleSlice.length === 0) {
      ctx.fillStyle = profile.text;
      ctx.font = "12px monospace";
      ctx.fillText("No closed bars visible at virtual clock", 20, height / 2);
      return;
    }

    const parsed = visibleSlice.map((b) => ({
      o: parseFloat(b.open),
      h: parseFloat(b.high),
      l: parseFloat(b.low),
      c: parseFloat(b.close),
      t: b.close_time_ms,
    }));

    let minP = Infinity;
    let maxP = -Infinity;
    for (const p of parsed) {
      if (p.l < minP) minP = p.l;
      if (p.h > maxP) maxP = p.h;
    }
    for (const tm of tradeMarkers) {
      if (tm.entry_price && tm.entry_price > 0) {
        minP = Math.min(minP, tm.entry_price);
        maxP = Math.max(maxP, tm.entry_price);
      }
      if (tm.stop_loss && tm.stop_loss > 0) {
        minP = Math.min(minP, tm.stop_loss);
        maxP = Math.max(maxP, tm.stop_loss);
      }
      if (tm.take_profit && tm.take_profit > 0) {
        minP = Math.min(minP, tm.take_profit);
        maxP = Math.max(maxP, tm.take_profit);
      }
    }
    const margin = Math.max((maxP - minP) * 0.08, 0.2);
    minP -= margin;
    maxP += margin;
    const span = Math.max(maxP - minP, 1e-6);

    const xFor = (i: number) => padLeft + ((i + 0.5) / parsed.length) * plotW;
    const yFor = (price: number) => padTop + (1 - (price - minP) / span) * plotH;
    scaleRef.current = { minP, span, padTop, plotH, padLeft, plotW };

    // Blind Practice post-decision revealed future shading + vertical decision divider
    if (revealSplitGlobalIdx >= 0) {
      const localSplit = revealSplitGlobalIdx - startIdx;
      if (localSplit >= 0 && localSplit < parsed.length) {
        const sx = Math.round(xFor(localSplit) - plotW / parsed.length / 2) + 0.5;
        ctx.fillStyle = "rgba(255, 255, 255, 0.05)";
        ctx.fillRect(sx, padTop, padLeft + plotW - sx, plotH);
        ctx.strokeStyle = "#FF9800";
        ctx.lineWidth = 1.4;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.moveTo(sx, padTop);
        ctx.lineTo(sx, padTop + plotH);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.fillStyle = "#FF9800";
        ctx.font = "9px ui-monospace, monospace";
        ctx.fillText("REVEALED FUTURE (+24)", Math.min(sx + 5, padLeft + plotW - 125), padTop + 11);
      }
    }

    // Optional Volume Histogram along lower 16% of plot
    if (layers.volume) {
      const vols = visibleSlice.map((b) => parseFloat(b.volume) || 0);
      const maxVol = Math.max(1, ...vols);
      const volH = plotH * 0.16;
      const bw = Math.max(2, Math.floor((plotW / parsed.length) * 0.65));
      for (let i = 0; i < parsed.length; i++) {
        const vRatio = (vols[i] || 0) / maxVol;
        const barH = Math.max(1, vRatio * volH);
        const bull = parsed[i]!.c >= parsed[i]!.o;
        ctx.fillStyle = bull ? "rgba(38, 166, 154, 0.28)" : "rgba(239, 83, 80, 0.28)";
        ctx.fillRect(Math.round(xFor(i)) - bw / 2, padTop + plotH - barH, bw, barH);
      }
    }

    // Subtle horizontal grid + right price scale
    ctx.strokeStyle = profile.grid;
    ctx.lineWidth = 1;
    ctx.fillStyle = profile.text;
    ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
    for (let g = 0; g <= 5; g++) {
      const y = padTop + (g / 5) * plotH;
      const priceVal = maxP - (g / 5) * span;
      ctx.beginPath();
      ctx.moveTo(padLeft, Math.round(y) + 0.5);
      ctx.lineTo(padLeft + plotW, Math.round(y) + 0.5);
      ctx.stroke();
      ctx.fillText(priceVal.toFixed(priceDp), padLeft + plotW + 6, y + 3);
    }

    // DST-aware NY Session Liquidity Window shading (ICC Sec 3.1: London ~07:30-08:45 & NY ~09:00-12:00 America/New_York)
    if (layers.sessions) {
      const step = plotW / parsed.length;
      ctx.fillStyle = "rgba(255, 255, 255, 0.04)";
      for (let i = 0; i < parsed.length; i++) {
        const ts = parsed[i]!.t;
        const d = new Date(ts);
        const utcMin = d.getUTCHours() * 60 + d.getUTCMinutes();
        const offsetMin = isUsDstUtc(ts) ? 240 : 300; // EDT = UTC-4, EST = UTC-5
        const nyMin = (((utcMin - offsetMin) % 1440) + 1440) % 1440;
        if ((nyMin >= 450 && nyMin <= 525) || (nyMin >= 540 && nyMin <= 720)) {
          const x = xFor(i);
          ctx.fillRect(x - step / 2, padTop, step, plotH);
        }
      }
    }

    // Active 3-Candle FVG Zones (ICC Sec 3.2)
    if (layers.fvg) {
      for (const f of fvgs) {
        const lo = parseFloat(f.zone_low);
        const hi = parseFloat(f.zone_high);
        if (hi < minP || lo > maxP) continue;
        const yTop = yFor(hi);
        const yBot = yFor(lo);
        ctx.fillStyle =
          f.direction === "BUY"
            ? profile.fvg_bull || "rgba(38,166,154,0.16)"
            : profile.fvg_bear || "rgba(239,83,80,0.16)";
        ctx.fillRect(padLeft, yTop, plotW, Math.max(2, yBot - yTop));
      }
    }

    // Macro News Event vertical markers with lane staggering & right-edge clamping (zero overlap/clipping!)
    if (layers.news && newsEvents.length > 0) {
      const firstT = parsed[0]!.t;
      const lastT = parsed[parsed.length - 1]!.t;
      const placedLabels: Array<{ x0: number; x1: number; lane: number }> = [];
      for (const ev of newsEvents) {
        if (ev.release_time_ms < firstT - 900_000 || ev.release_time_ms > lastT + 900_000) {
          continue;
        }
        let bestIdx = 0;
        let bestDiff = Infinity;
        for (let i = 0; i < parsed.length; i++) {
          const diff = Math.abs(parsed[i]!.t - ev.release_time_ms);
          if (diff < bestDiff) {
            bestDiff = diff;
            bestIdx = i;
          }
        }
        const x = Math.round(xFor(bestIdx)) + 0.5;
        ctx.strokeStyle =
          ev.provider_color === "RED"
            ? "rgba(239, 83, 80, 0.72)"
            : ev.provider_color === "GREEN"
              ? "rgba(38, 166, 154, 0.72)"
              : "rgba(255, 152, 0, 0.72)";
        ctx.lineWidth = 1;
        ctx.setLineDash([2, 3]);
        ctx.beginPath();
        ctx.moveTo(x, padTop);
        ctx.lineTo(x, padTop + plotH);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.font = "9px ui-monospace, SFMono-Regular, monospace";
        const label = ev.title.length > 16 ? `${ev.title.slice(0, 15)}…` : ev.title;
        const textW = ctx.measureText(label).width + 6;
        const clampedX = Math.max(padLeft + 3, Math.min(x + 3, padLeft + plotW - textW - 2));
        let lane = 0;
        while (
          lane < 4 &&
          placedLabels.some((p) => p.lane === lane && clampedX < p.x1 + 4 && clampedX + textW > p.x0 - 4)
        ) {
          lane++;
        }
        placedLabels.push({ x0: clampedX, x1: clampedX + textW, lane });
        const labelY = padTop + 10 + lane * 12;
        ctx.fillStyle = profile.background;
        ctx.fillRect(clampedX - 2, labelY - 8, textW, 10);
        ctx.fillStyle = ctx.strokeStyle;
        ctx.fillText(label, clampedX, labelY);
      }
    }

    // Key Levels ("Bosses" — Recovered TradingView Markup Red/Green/Orange convention)
    if (layers.levels) {
      for (const lvl of levels) {
        const px = parseFloat(lvl.price);
        if (px < minP || px > maxP) continue;
        const y = Math.round(yFor(px)) + 0.5;
        ctx.strokeStyle = lvl.kind.includes("HIGH")
          ? profile.level_resistance
          : lvl.kind.includes("LOW")
            ? profile.level_support
            : profile.level_key_intermediate;
        ctx.lineWidth = 1;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.moveTo(padLeft, y);
        ctx.lineTo(padLeft + plotW, y);
        ctx.stroke();
        ctx.setLineDash([]);
      }
    }

    // Candlesticks (exact independent chart colors)
    const candleW = Math.max(2, Math.floor((plotW / parsed.length) * 0.68));
    for (let i = 0; i < parsed.length; i++) {
      const p = parsed[i]!;
      const x = Math.round(xFor(i));
      const bull = p.c >= p.o;
      const yH = yFor(p.h);
      const yL = yFor(p.l);
      const yO = yFor(p.o);
      const yC = yFor(p.c);

      ctx.strokeStyle = bull ? profile.candle_bull_wick : profile.candle_bear_wick;
      ctx.lineWidth = 1;
      ctx.beginPath();
      ctx.moveTo(x + 0.5, yH);
      ctx.lineTo(x + 0.5, yL);
      ctx.stroke();

      const bodyTop = Math.min(yO, yC);
      const bodyH = Math.max(1.5, Math.abs(yC - yO));
      ctx.fillStyle = bull ? profile.candle_bull_body : profile.candle_bear_body;
      ctx.strokeStyle = bull ? profile.candle_bull_border : profile.candle_bear_border;
      ctx.fillRect(x - candleW / 2, bodyTop, candleW, bodyH);
      ctx.strokeRect(x - candleW / 2, bodyTop, candleW, bodyH);
    }

    // Active Paper Position / Journal Fill Entry, SL & TP Horizontal Overlays
    for (const tm of tradeMarkers) {
      const drawPriceLine = (px: number | undefined, col: string, lbl: string) => {
        if (px === undefined || px < minP || px > maxP) return;
        const y = Math.round(yFor(px)) + 0.5;
        ctx.strokeStyle = col;
        ctx.lineWidth = 1.25;
        ctx.setLineDash([5, 2]);
        ctx.beginPath();
        ctx.moveTo(padLeft, y);
        ctx.lineTo(padLeft + plotW, y);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.fillStyle = col;
        ctx.font = "9.5px ui-monospace, SFMono-Regular, monospace";
        ctx.fillText(`${lbl} ${px.toFixed(priceDp)}`, padLeft + 6, y - 3);
      };
      drawPriceLine(tm.entry_price, tm.side === "BUY" ? "#26A69A" : "#EF5350", tm.label || tm.side);
      drawPriceLine(tm.stop_loss, "#EF5350", "SL");
      drawPriceLine(tm.take_profit, "#4CAF50", "TP");
      if (tm.exit_price !== undefined) {
        drawPriceLine(tm.exit_price, "#90CAF9", "EXIT");
      }
    }

    // Optional Recovered CueFX / Markups.png MA(18) & EMA(8) overlay
    if (layers.movingAverages) {
      const closes = parsed.map((p) => p.c);
      const ma18 = computeSma(closes, 18);
      const ema8 = computeEma(closes, 8);
      const drawLine = (vals: Array<number | null>, color: string) => {
        ctx.strokeStyle = color;
        ctx.lineWidth = 1.25;
        ctx.beginPath();
        let started = false;
        for (let i = 0; i < vals.length; i++) {
          const v = vals[i];
          if (v === null) continue;
          const x = xFor(i);
          const y = yFor(v);
          if (!started) {
            ctx.moveTo(x, y);
            started = true;
          } else {
            ctx.lineTo(x, y);
          }
        }
        ctx.stroke();
      };
      drawLine(ma18, profile.ma_18 || "#2196F3");
      drawLine(ema8, profile.ema_8 || "#64B5F6");
    }

    // Rejected Wick-Only Sweeps markers (Orange X)
    if (layers.waves) {
      for (const r of rejections.filter((x) => x.rejection_code === "WICK_ONLY_BREAK")) {
        const idx = parsed.findIndex((p) => Math.abs(p.t - r.timestamp_ms) <= 900_000);
        if (idx >= 0) {
          const x = xFor(idx);
          const y = yFor(parsed[idx]!.h) - 8;
          ctx.strokeStyle = "#FF9800";
          ctx.lineWidth = 1.5;
          ctx.beginPath();
          ctx.moveTo(x - 4, y - 4);
          ctx.lineTo(x + 4, y + 4);
          ctx.moveTo(x + 4, y - 4);
          ctx.lineTo(x - 4, y + 4);
          ctx.stroke();
        }
      }
    }

    // User Interactive Drawings (H-Line, Trendline, Zone, 13-Level Recovered Fib, Long/Short R:R)
    const xForTime = (timeMs: number) => {
      if (parsed.length === 0) return padLeft;
      let best = 0;
      let bestD = Infinity;
      for (let i = 0; i < parsed.length; i++) {
        const d = Math.abs(parsed[i]!.t - timeMs);
        if (d < bestD) {
          bestD = d;
          best = i;
        }
      }
      return xFor(best);
    };

    for (const d of drawings) {
      const x1 = xForTime(d.p1.timeMs);
      const y1 = yFor(d.p1.price);
      if (d.tool === "hline") {
        ctx.strokeStyle = profile.level_pivot || "#2962FF";
        ctx.lineWidth = 1.3;
        ctx.beginPath();
        ctx.moveTo(padLeft, Math.round(y1) + 0.5);
        ctx.lineTo(padLeft + plotW, Math.round(y1) + 0.5);
        ctx.stroke();
        ctx.fillStyle = profile.level_pivot || "#2962FF";
        ctx.font = "9.5px ui-monospace, monospace";
        ctx.fillText(`H ${d.p1.price.toFixed(priceDp)}`, padLeft + 6, y1 - 3);
      } else if (d.p2) {
        const x2 = xForTime(d.p2.timeMs);
        const y2 = yFor(d.p2.price);
        if (d.tool === "trendline") {
          ctx.strokeStyle = "#F5F5F5";
          ctx.lineWidth = 1.5;
          ctx.beginPath();
          ctx.moveTo(x1, y1);
          ctx.lineTo(x2, y2);
          ctx.stroke();
        } else if (d.tool === "zone") {
          const rx = Math.min(x1, x2);
          const ry = Math.min(y1, y2);
          const rw = Math.max(12, Math.abs(x2 - x1));
          const rh = Math.max(6, Math.abs(y2 - y1));
          ctx.fillStyle = "rgba(41, 98, 255, 0.16)";
          ctx.strokeStyle = "#2962FF";
          ctx.lineWidth = 1;
          ctx.fillRect(rx, ry, rw, rh);
          ctx.strokeRect(rx, ry, rw, rh);
        } else if (d.tool === "fib") {
          const fibs = computeFibPriceLevels(d.p1.price, d.p2.price, profile);
          const rx0 = Math.min(x1, x2);
          const rx1 = Math.max(Math.max(x1, x2), rx0 + 120);
          ctx.font = "9px ui-monospace, monospace";
          for (const fl of fibs) {
            const fy = Math.round(yFor(fl.price)) + 0.5;
            if (fy < padTop - 4 || fy > padTop + plotH + 4) continue;
            ctx.strokeStyle = fl.color;
            ctx.lineWidth = fl.ratio === 0.382 || fl.ratio === 0.618 || fl.ratio === 1.1 || fl.ratio === -0.27 ? 1.4 : 0.9;
            ctx.beginPath();
            ctx.moveTo(rx0, fy);
            ctx.lineTo(Math.min(rx1, padLeft + plotW), fy);
            ctx.stroke();
            ctx.fillStyle = fl.color;
            ctx.fillText(`${fl.ratio} (${fl.price.toFixed(priceDp)})`, rx0 + 4, fy - 2);
          }
        } else if (d.tool === "long_rr" || d.tool === "short_rr") {
          const isLong = d.tool === "long_rr";
          const entry = d.p1.price;
          const risk = Math.max(Math.abs(d.p1.price - d.p2.price), 0.1);
          const sl = isLong ? entry - risk : entry + risk;
          const tp = isLong ? entry + risk * 3.0 : entry - risk * 3.0;
          const bx = Math.min(x1, x2);
          const bw = Math.max(70, Math.abs(x2 - x1));
          const yE = yFor(entry);
          const ySl = yFor(sl);
          const yTp = yFor(tp);
          ctx.fillStyle = "rgba(38, 166, 154, 0.18)";
          ctx.fillRect(bx, Math.min(yE, yTp), bw, Math.abs(yTp - yE));
          ctx.fillStyle = "rgba(239, 83, 80, 0.18)";
          ctx.fillRect(bx, Math.min(yE, ySl), bw, Math.abs(ySl - yE));
          ctx.strokeStyle = "#26A69A";
          ctx.strokeRect(bx, Math.min(yE, yTp), bw, Math.abs(yTp - yE));
          ctx.strokeStyle = "#EF5350";
          ctx.strokeRect(bx, Math.min(yE, ySl), bw, Math.abs(ySl - yE));
          ctx.fillStyle = "#F5F5F5";
          ctx.font = "9px ui-monospace, monospace";
          ctx.fillText(`${isLong ? "LONG" : "SHORT"} 3.0R · E ${entry.toFixed(priceDp)}`, bx + 4, yE - 3);
        }
      }
    }

    if (pendingAnchor) {
      const ax = xForTime(pendingAnchor.timeMs);
      const ay = yFor(pendingAnchor.price);
      ctx.fillStyle = "#FF9800";
      ctx.beginPath();
      ctx.arc(ax, ay, 4, 0, Math.PI * 2);
      ctx.fill();
    }

    // Synchronized Hover Crosshair
    if (effectiveHoverIdx !== null && effectiveHoverIdx >= 0 && effectiveHoverIdx < parsed.length) {
      const x = Math.round(xFor(effectiveHoverIdx)) + 0.5;
      const y = Math.round(yFor(parsed[effectiveHoverIdx]!.c)) + 0.5;
      ctx.strokeStyle = profile.crosshair;
      ctx.lineWidth = 1;
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      ctx.moveTo(x, padTop);
      ctx.lineTo(x, padTop + plotH);
      ctx.moveTo(padLeft, y);
      ctx.lineTo(padLeft + plotW, y);
      ctx.stroke();
      ctx.setLineDash([]);
    }

    // Time axis labels (masked during Blind Guided Practice)
    ctx.fillStyle = profile.text;
    ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
    const stepIdx = Math.max(1, Math.floor(parsed.length / 6));
    for (let i = 0; i < parsed.length; i += stepIdx) {
      const lbl = hideTimestamps
        ? `T-${String(parsed.length - 1 - i).padStart(2, "0")}`
        : (() => {
            const dt = new Date(parsed[i]!.t);
            return `${String(dt.getUTCHours()).padStart(2, "0")}:${String(dt.getUTCMinutes()).padStart(2, "0")}`;
          })();
      ctx.fillText(lbl, xFor(i) - 14, height - 7);
    }

    // Update rolling p50/p95 draw latency directly on DOM ref (ZERO extra React re-render per frame!)
    const drawMs = performance.now() - t0;
    const samples = frameSamplesRef.current;
    samples.push(drawMs);
    if (samples.length > 60) samples.shift();
    if (perfHudRef.current) {
      const sorted = [...samples].sort((a, b) => a - b);
      const p50 = sorted[Math.floor(sorted.length * 0.5)] ?? drawMs;
      const p95 = sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))] ?? drawMs;
      perfHudRef.current.textContent = `Draw ${drawMs.toFixed(1)}ms · p50 ${p50.toFixed(1)} · p95 ${p95.toFixed(1)}ms`;
      perfHudRef.current.className = p95 <= 4.167 ? "tag ok canvas-draw-hud" : "tag warn canvas-draw-hud";
    }
  }, [
    visibleSlice,
    profile,
    levels,
    fvgs,
    rejections,
    newsEvents,
    tradeMarkers,
    layers,
    height,
    effectiveHoverIdx,
    hideTimestamps,
    drawings,
    pendingAnchor,
    revealSplitGlobalIdx,
    startIdx,
    priceDp,
  ]);

  const activeBar =
    effectiveHoverIdx !== null && visibleSlice.length > 0
      ? visibleSlice[effectiveHoverIdx]
      : visibleSlice[visibleSlice.length - 1];

  const exportChartSnapshot = () => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const url = canvas.toDataURL("image/png");
    const a = document.createElement("a");
    a.href = url;
    a.download = `traddy-chart-${title.replace(/[^a-z0-9]/gi, "_").toLowerCase()}.png`;
    a.click();
  };

  return (
    <div className="chart-box">
      <div className="chart-hud mono">
        <div className="row" style={{ gap: 6, flexWrap: "wrap" }}>
          <strong>{title}</strong>
          {activeBar && (
            <>
              <span className={activeBar.is_synthetic ? "tag warn" : "tag ok"} title={`Bar source: ${activeBar.source}`}>
                {activeBar.is_synthetic ? "SYNTHETIC" : "REAL OHLCV"}
              </span>
              <span className="text-muted">
                O {Number(activeBar.open).toFixed(priceDp)} · H {Number(activeBar.high).toFixed(priceDp)} · L{" "}
                {Number(activeBar.low).toFixed(priceDp)} · C {Number(activeBar.close).toFixed(priceDp)}
              </span>
            </>
          )}
        </div>
        <div className="chart-hud-controls">
          <span
            ref={perfHudRef}
            className="tag ok canvas-draw-hud"
            title={`Chart Profile: ${profile.name}${profile.provisional ? " (Provisional)" : ""}`}
          >
            Draw 0.0ms / 4.17ms
          </span>
          {clampedPan > 0 && (
            <button
              className="btn small"
              onClick={() => setViewport(visibleCount, 0)}
              title="Snap back to live edge"
            >
              Live (-{clampedPan})
            </button>
          )}
          <button
            className="btn small"
            onClick={() => setViewport(Math.max(24, Math.floor(visibleCount * 0.75)), panOffset)}
            title="Zoom in (or scroll wheel up)"
          >
            +
          </button>
          <button
            className="btn small"
            onClick={() => setViewport(Math.min(360, Math.floor(visibleCount * 1.35)), panOffset)}
            title="Zoom out (or scroll wheel down)"
          >
            −
          </button>
          {showDrawingToolbar && (
            <button className="btn small" onClick={exportChartSnapshot} title="Export chart PNG snapshot">
              PNG
            </button>
          )}
        </div>
      </div>

      {showDrawingToolbar && (
        <div
          className="row mono"
          role="toolbar"
          aria-label="Chart Drawing Tools"
          style={{
            padding: "4px 8px",
            gap: 4,
            flexWrap: "wrap",
            borderBottom: "1px solid var(--border)",
            background: "var(--surface-subtle)",
            fontSize: 10.5,
          }}
        >
          {(
            [
              ["pointer", "Pan"],
              ["hline", "H-Line"],
              ["trendline", "Trend"],
              ["zone", "Zone/FVG"],
              ["fib", "TV Fib (13)"],
              ["long_rr", "Long R:R"],
              ["short_rr", "Short R:R"],
            ] as const
          ).map(([toolKey, label]) => (
            <button
              key={toolKey}
              type="button"
              className={`btn small ${activeTool === toolKey ? "primary" : ""}`}
              onClick={() => {
                setActiveTool(toolKey);
                setPendingAnchor(null);
              }}
            >
              {label}
            </button>
          ))}
          {pendingAnchor && (
            <span className="tag warn">Click 2nd point ({pendingAnchor.price.toFixed(priceDp)})</span>
          )}
          {drawings.length > 0 && (
            <>
              <button
                type="button"
                className="btn small"
                onClick={() => setDrawings((d) => d.slice(0, -1))}
              >
                Undo ({drawings.length})
              </button>
              <button
                type="button"
                className="btn small"
                onClick={() => {
                  setDrawings([]);
                  setPendingAnchor(null);
                }}
              >
                Clear
              </button>
            </>
          )}
        </div>
      )}

      <canvas
        ref={canvasRef}
        style={{
          width: "100%",
          height: `${height}px`,
          display: "block",
          cursor: activeTool === "pointer" ? "crosshair" : "cell",
        }}
        onMouseDown={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          const sc = scaleRef.current;
          const relX = e.clientX - rect.left - sc.padLeft;
          const relY = e.clientY - rect.top - sc.padTop;
          const idx = Math.max(
            0,
            Math.min(visibleSlice.length - 1, Math.floor((relX / Math.max(1, sc.plotW)) * visibleSlice.length)),
          );
          const clickedPrice = sc.minP + (1 - relY / Math.max(1, sc.plotH)) * sc.span;
          const clickedTime = visibleSlice[idx]?.close_time_ms ?? Date.now();

          if (activeTool === "pointer") {
            dragStateRef.current = { active: true, startX: e.clientX, startPan: clampedPan };
            e.currentTarget.style.cursor = "grabbing";
            return;
          }
          if (activeTool === "hline") {
            setDrawings((prev) => [
              ...prev,
              { id: `DRW-${Date.now()}`, tool: "hline", p1: { timeMs: clickedTime, price: clickedPrice } },
            ]);
            setActiveTool("pointer");
            return;
          }
          if (!pendingAnchor) {
            setPendingAnchor({ timeMs: clickedTime, price: clickedPrice });
          } else {
            setDrawings((prev) => [
              ...prev,
              {
                id: `DRW-${Date.now()}`,
                tool: activeTool,
                p1: pendingAnchor,
                p2: { timeMs: clickedTime, price: clickedPrice },
              },
            ]);
            setPendingAnchor(null);
            setActiveTool("pointer");
          }
        }}
        onMouseUp={(e) => {
          dragStateRef.current.active = false;
          e.currentTarget.style.cursor = activeTool === "pointer" ? "crosshair" : "cell";
        }}
        onMouseMove={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          const plotW = Math.max(100, rect.width - 82);
          if (dragStateRef.current.active) {
            const dx = e.clientX - dragStateRef.current.startX;
            const pxPerBar = plotW / Math.max(1, visibleSlice.length);
            const deltaBars = Math.round(dx / Math.max(2, pxPerBar));
            const maxPan = Math.max(0, combinedBars.length - 12);
            setViewport(visibleCount, Math.max(0, Math.min(maxPan, dragStateRef.current.startPan + deltaBars)));
            return;
          }
          const relX = e.clientX - rect.left - 10;
          const idx = Math.floor((relX / plotW) * visibleSlice.length);
          if (idx >= 0 && idx < visibleSlice.length) {
            setHoverIdx(idx);
            if (onHoverTimestamp) onHoverTimestamp(visibleSlice[idx]!.close_time_ms);
          }
        }}
        onMouseLeave={(e) => {
          dragStateRef.current.active = false;
          e.currentTarget.style.cursor = activeTool === "pointer" ? "crosshair" : "cell";
          setHoverIdx(null);
          if (onHoverTimestamp) onHoverTimestamp(null);
        }}
      />
    </div>
  );
};
