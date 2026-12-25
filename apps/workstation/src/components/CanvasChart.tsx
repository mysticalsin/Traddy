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

interface CanvasChartProps {
  title: string;
  bars: Candle[];
  profile: ChartProfile;
  levels?: KeyLevel[];
  fvgs?: FairValueGap[];
  rejections?: RejectedSetup[];
  layers: ChartLayerToggles;
  height?: number;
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
  layers,
  height = 360,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);
  const [renderMs, setRenderMs] = useState<number>(0);
  const [visibleCount, setVisibleCount] = useState<number>(96);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const t0 = performance.now();

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = canvas.clientWidth || 720;
    canvas.width = Math.floor(width * dpr);
    canvas.height = Math.floor(height * dpr);
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.scale(dpr, dpr);

    // Chart canvas uses its INDEPENDENT recovered/selected color profile!
    ctx.fillStyle = profile.background;
    ctx.fillRect(0, 0, width, height);

    const padLeft = 10;
    const padRight = 68;
    const padTop = 14;
    const padBottom = 24;
    const plotW = Math.max(100, width - padLeft - padRight);
    const plotH = Math.max(80, height - padTop - padBottom);

    const slice = bars.slice(-Math.min(bars.length, visibleCount));
    if (slice.length === 0) {
      ctx.fillStyle = profile.text;
      ctx.font = "12px monospace";
      ctx.fillText("No closed bars visible at virtual clock", 20, height / 2);
      return;
    }

    const parsed = slice.map((b) => ({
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

    // Session Liquidity Window shading (ICC Sec 3.1: London ~08:00 EST / NY ~09:30 EST)
    if (layers.sessions) {
      for (let i = 0; i < parsed.length; i++) {
        const d = new Date(parsed[i]!.t);
        const utcMin = d.getUTCHours() * 60 + d.getUTCMinutes();
        const nyMin = ((utcMin - 300) % 1440 + 1440) % 1440; // EST
        if (nyMin >= 450 && nyMin <= 660) {
          const x = xFor(i);
          const step = plotW / parsed.length;
          ctx.fillStyle = "rgba(255, 255, 255, 0.035)";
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

    // Hover crosshair
    if (hoverIdx !== null && hoverIdx >= 0 && hoverIdx < parsed.length) {
      const x = Math.round(xFor(hoverIdx)) + 0.5;
      const y = Math.round(yFor(parsed[hoverIdx]!.c)) + 0.5;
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

    // Time axis labels
    ctx.fillStyle = profile.text;
    ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
    const stepIdx = Math.max(1, Math.floor(parsed.length / 6));
    for (let i = 0; i < parsed.length; i += stepIdx) {
      const dt = new Date(parsed[i]!.t);
      const lbl = `${String(dt.getUTCHours()).padStart(2, "0")}:${String(dt.getUTCMinutes()).padStart(2, "0")}`;
      ctx.fillText(lbl, xFor(i) - 14, height - 7);
    }

    setRenderMs(Math.round((performance.now() - t0) * 100) / 100);
  }, [bars, profile, levels, fvgs, rejections, layers, height, hoverIdx, visibleCount]);

  const activeBar =
    hoverIdx !== null && bars.length > 0
      ? bars.slice(-Math.min(bars.length, visibleCount))[hoverIdx]
      : bars[bars.length - 1];

  return (
    <div className="chart-box">
      <div className="chart-hud mono">
        <div className="row">
          <strong>{title}</strong>
          {activeBar && (
            <span className="text-muted">
              O {Number(activeBar.open).toFixed(2)} · H {Number(activeBar.high).toFixed(2)} · L {Number(activeBar.low).toFixed(2)} · C {Number(activeBar.close).toFixed(2)}
            </span>
          )}
        </div>
        <div className="row">
          <span className="tag">
            {profile.name}
            {profile.provisional ? " · PROVISIONAL" : ""}
          </span>
          <span className={renderMs <= 4.167 ? "tag ok" : "tag warn"}>
            Draw {renderMs.toFixed(2)} ms / 4.17 ms
          </span>
          <button
            className="btn small"
            onClick={() => setVisibleCount((v) => Math.max(30, Math.floor(v * 0.75)))}
            title="Zoom in"
          >
            +
          </button>
          <button
            className="btn small"
            onClick={() => setVisibleCount((v) => Math.min(360, Math.floor(v * 1.35)))}
            title="Zoom out"
          >
            −
          </button>
        </div>
      </div>
      <canvas
        ref={canvasRef}
        style={{ width: "100%", height: `${height}px`, display: "block", cursor: "crosshair" }}
        onMouseMove={(e) => {
          const rect = e.currentTarget.getBoundingClientRect();
          const relX = e.clientX - rect.left - 10;
          const plotW = Math.max(100, rect.width - 78);
          const count = Math.min(bars.length, visibleCount);
          const idx = Math.floor((relX / plotW) * count);
          if (idx >= 0 && idx < count) setHoverIdx(idx);
        }}
        onMouseLeave={() => setHoverIdx(null)}
      />
    </div>
  );
};
