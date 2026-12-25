import React, { useEffect, useRef, useState } from "react";
import type { Candle, ChartProfile, FairValueGap, KeyLevel, RejectedSetup } from "../types";

export interface ChartLayerToggles {
  levels: boolean;
  fvg: boolean;
  waves: boolean;
  sessions: boolean;
  movingAverages: boolean;
  news: boolean;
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
  layers: ChartLayerToggles;
  height?: number;
  syncTimestampMs?: number | null;
  onHoverTimestamp?: (tsMs: number | null) => void;
  hideTimestamps?: boolean;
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
  layers,
  height = 360,
  syncTimestampMs = null,
  onHoverTimestamp,
  hideTimestamps = false,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const perfHudRef = useRef<HTMLSpanElement | null>(null);
  const frameSamplesRef = useRef<number[]>([]);
  const dragStateRef = useRef<{ active: boolean; startX: number; startPan: number }>({
    active: false,
    startX: 0,
    startPan: 0,
  });

  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const [visibleCount, setVisibleCount] = useState<number>(96);
  const [panOffset, setPanOffset] = useState<number>(0);

  // Use native non-passive wheel listener so preventDefault() suppresses page scroll without React passive-listener warnings.
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const handleWheel = (e: WheelEvent) => {
      e.preventDefault();
      const factor = e.deltaY < 0 ? 0.85 : 1.18;
      setVisibleCount((v) => Math.max(24, Math.min(360, Math.round(v * factor))));
    };
    canvas.addEventListener("wheel", handleWheel, { passive: false });
    return () => canvas.removeEventListener("wheel", handleWheel);
  }, []);

  const clampedPan = Math.max(0, Math.min(panOffset, Math.max(0, bars.length - 12)));
  const endIdx = Math.max(0, bars.length - clampedPan);
  const startIdx = Math.max(0, endIdx - visibleCount);
  const visibleSlice = bars.slice(startIdx, endIdx);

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
      ctx.fillText(priceVal.toFixed(2), padLeft + plotW + 6, y + 3);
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
        ctx.fillText(`${lbl} ${px.toFixed(2)}`, padLeft + 6, y - 3);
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
  ]);

  const activeBar =
    effectiveHoverIdx !== null && visibleSlice.length > 0
      ? visibleSlice[effectiveHoverIdx]
      : visibleSlice[visibleSlice.length - 1];

  return (
    <div className="chart-box">
      <div className="chart-hud mono">
        <div className="row" style={{ gap: 6 }}>
          <strong>{title}</strong>
          {activeBar && (
            <span className="text-muted">
              O {Number(activeBar.open).toFixed(2)} · H {Number(activeBar.high).toFixed(2)} · L{" "}
              {Number(activeBar.low).toFixed(2)} · C {Number(activeBar.close).toFixed(2)}
            </span>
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
              onClick={() => setPanOffset(0)}
              title="Snap back to live edge"
            >
              Live (-{clampedPan})
            </button>
          )}
          <button
            className="btn small"
            onClick={() => setVisibleCount((v) => Math.max(24, Math.floor(v * 0.75)))}
            title="Zoom in (or scroll wheel up)"
          >
            +
          </button>
          <button
            className="btn small"
            onClick={() => setVisibleCount((v) => Math.min(360, Math.floor(v * 1.35)))}
            title="Zoom out (or scroll wheel down)"
          >
            −
          </button>
        </div>
      </div>
      <canvas
        ref={canvasRef}
        style={{
          width: "100%",
          height: `${height}px`,
          display: "block",
          cursor: "crosshair",
        }}
        onMouseDown={(e) => {
          dragStateRef.current = { active: true, startX: e.clientX, startPan: clampedPan };
          e.currentTarget.style.cursor = "grabbing";
        }}
        onMouseUp={(e) => {
          dragStateRef.current.active = false;
          e.currentTarget.style.cursor = "crosshair";
        }}
        onMouseMove={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          const plotW = Math.max(100, rect.width - 82);
          if (dragStateRef.current.active) {
            const dx = e.clientX - dragStateRef.current.startX;
            const pxPerBar = plotW / Math.max(1, visibleSlice.length);
            const deltaBars = Math.round(dx / Math.max(2, pxPerBar));
            const maxPan = Math.max(0, bars.length - 12);
            setPanOffset(Math.max(0, Math.min(maxPan, dragStateRef.current.startPan + deltaBars)));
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
          e.currentTarget.style.cursor = "crosshair";
          setHoverIdx(null);
          if (onHoverTimestamp) onHoverTimestamp(null);
        }}
      />
    </div>
  );
};
