import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { formatCompactMetric, formatUsdSigned } from "../utils/format";

export interface EquityPoint {
  timestamp_ms: number;
  equity_usd: number;
  drawdown_pct: number;
}

export const EquityChart: React.FC<{
  points: EquityPoint[];
  theme: "dark" | "light";
  height?: number;
}> = ({ points, theme, height = 210 }) => {
  const wrapRef = useRef<HTMLDivElement | null>(null);
  const baseCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const overlayCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const tooltipRef = useRef<HTMLDivElement | null>(null);
  const hoverIdxRef = useRef<number | null>(null);
  const rafRef = useRef<number | null>(null);
  const [measuredWidth, setMeasuredWidth] = useState<number>(0);

  useEffect(() => {
    const el = wrapRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver((entries) => {
      const w = entries[0]?.contentRect?.width;
      if (w && w > 0) {
        setMeasuredWidth(Math.floor(w));
      }
    });
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const derived = useMemo(() => {
    if (points.length === 0) {
      return { hwm: [] as number[], minE: 0, maxE: 1, maxDd: 1, netGain: true };
    }
    const hwm: number[] = new Array(points.length);
    let peak = points[0]!.equity_usd;
    let minVal = Infinity;
    let maxVal = -Infinity;
    let maxDd = 0.5;
    for (let i = 0; i < points.length; i++) {
      const eq = points[i]!.equity_usd;
      const dd = Math.max(0, points[i]!.drawdown_pct);
      if (eq > peak) peak = eq;
      hwm[i] = peak;
      if (eq < minVal) minVal = eq;
      if (peak > maxVal) maxVal = peak;
      if (dd > maxDd) maxDd = dd;
    }
    const rawSpan = Math.max(maxVal - minVal, Math.abs(maxVal) * 0.004, 1);
    const pad = rawSpan * 0.1;
    return {
      hwm,
      minE: minVal - pad,
      maxE: maxVal + pad,
      maxDd: Math.max(maxDd * 1.12, 0.5),
      netGain: points[points.length - 1]!.equity_usd >= points[0]!.equity_usd,
    };
  }, [points]);

  const layoutGeom = useCallback(
    (width: number) => {
      const padL = 12;
      const padR = 72;
      const padT = 12;
      const padB = 18;
      const gapH = 10;
      const usableH = Math.max(80, height - padT - padB - gapH);
      const eqH = Math.round(usableH * 0.74);
      const ddTop = padT + eqH + gapH;
      const ddH = Math.max(24, usableH - eqH);
      const plotW = Math.max(80, width - padL - padR);
      return { padL, padR, padT, padB, plotW, eqH, ddTop, ddH };
    },
    [height],
  );

  const drawOverlay = useCallback(() => {
    rafRef.current = null;
    const overlay = overlayCanvasRef.current;
    const base = baseCanvasRef.current;
    if (!overlay || !base) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = measuredWidth || base.clientWidth || 600;
    const tw = Math.floor(width * dpr);
    const th = Math.floor(height * dpr);
    if (overlay.width !== tw) overlay.width = tw;
    if (overlay.height !== th) overlay.height = th;
    const ctx = overlay.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, width, height);

    const idx = hoverIdxRef.current;
    const tip = tooltipRef.current;
    if (idx === null || idx < 0 || idx >= points.length || points.length < 2) {
      if (tip) tip.style.opacity = "0";
      return;
    }

    const { padL, padT, plotW, eqH, ddTop, ddH } = layoutGeom(width);
    const pt = points[idx]!;
    const hwmVal = derived.hwm[idx] ?? pt.equity_usd;
    const spanE = Math.max(derived.maxE - derived.minE, 1e-6);

    const x = padL + (idx / (points.length - 1)) * plotW;
    const yEq = padT + (1 - (pt.equity_usd - derived.minE) / spanE) * eqH;
    const yDd = ddTop + (Math.max(0, pt.drawdown_pct) / derived.maxDd) * ddH;

    const ink = theme === "dark" ? "#F5F5F5" : "#151515";
    const coral = theme === "dark" ? "#ee7867" : "#be3a2b";
    const crosshair = theme === "dark" ? "rgba(245, 245, 245, 0.36)" : "rgba(21, 21, 20, 0.32)";

    ctx.strokeStyle = crosshair;
    ctx.lineWidth = 1;
    ctx.setLineDash([3, 3]);
    ctx.beginPath();
    ctx.moveTo(Math.round(x) + 0.5, padT);
    ctx.lineTo(Math.round(x) + 0.5, ddTop + ddH);
    ctx.stroke();
    ctx.setLineDash([]);

    // Equity point marker
    ctx.fillStyle = ink;
    ctx.beginPath();
    ctx.arc(x, yEq, 3.5, 0, Math.PI * 2);
    ctx.fill();

    // Underwater drawdown point marker
    ctx.fillStyle = coral;
    ctx.beginPath();
    ctx.arc(x, yDd, 3, 0, Math.PI * 2);
    ctx.fill();

    if (tip) {
      const dateStr =
        pt.timestamp_ms > 0
          ? new Date(pt.timestamp_ms).toISOString().slice(0, 16).replace("T", " ")
          : "T0";
      const ddStr = pt.drawdown_pct > 0 ? `-${pt.drawdown_pct.toFixed(2)}%` : "0.00%";
      tip.textContent = `Trade #${idx + 1} · ${dateStr} · Equity ${formatUsdSigned(pt.equity_usd)} · HWM ${formatUsdSigned(hwmVal)} · DD ${ddStr}`;
      tip.style.opacity = "1";
      if (x < 280) {
        tip.classList.add("dodge-right");
      } else {
        tip.classList.remove("dodge-right");
      }
    }
  }, [derived, height, layoutGeom, measuredWidth, points, theme]);

  const scheduleOverlay = useCallback(() => {
    if (rafRef.current !== null) return;
    if (typeof window !== "undefined" && typeof window.requestAnimationFrame === "function") {
      rafRef.current = window.requestAnimationFrame(drawOverlay);
    } else {
      drawOverlay();
    }
  }, [drawOverlay]);

  useEffect(() => {
    return () => {
      if (rafRef.current !== null && typeof window !== "undefined") {
        window.cancelAnimationFrame(rafRef.current);
      }
    };
  }, []);

  useEffect(() => {
    const canvas = baseCanvasRef.current;
    if (!canvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = measuredWidth || canvas.clientWidth || 600;
    const tw = Math.floor(width * dpr);
    const th = Math.floor(height * dpr);
    if (canvas.width !== tw) canvas.width = tw;
    if (canvas.height !== th) canvas.height = th;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const bg = theme === "dark" ? "#161616" : "#FAFAFA";
    const grid = theme === "dark" ? "rgba(255, 255, 255, 0.06)" : "rgba(21, 21, 20, 0.07)";
    const ink = theme === "dark" ? "#F5F5F5" : "#151515";
    const muted = theme === "dark" ? "#9F9F9C" : "#696964";
    const hwmStroke = theme === "dark" ? "rgba(124, 196, 154, 0.55)" : "rgba(24, 122, 82, 0.5)";
    const areaTop = derived.netGain
      ? theme === "dark"
        ? "rgba(124, 196, 154, 0.18)"
        : "rgba(24, 122, 82, 0.13)"
      : theme === "dark"
        ? "rgba(238, 120, 103, 0.18)"
        : "rgba(190, 58, 43, 0.13)";
    const ddFill = theme === "dark" ? "rgba(238, 120, 103, 0.2)" : "rgba(190, 58, 43, 0.14)";
    const ddStroke = theme === "dark" ? "#ee7867" : "#be3a2b";

    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, width, height);

    if (points.length < 2) {
      ctx.fillStyle = muted;
      ctx.font = "12px ui-monospace, monospace";
      ctx.fillText("Insufficient equity points", 16, height / 2);
      return;
    }

    const { padL, padT, plotW, eqH, ddTop, ddH } = layoutGeom(width);
    const spanE = Math.max(derived.maxE - derived.minE, 1e-6);
    const xFor = (i: number) => padL + (i / (points.length - 1)) * plotW;
    const yEqFor = (eq: number) => padT + (1 - (eq - derived.minE) / spanE) * eqH;
    const yDdFor = (dd: number) => ddTop + (Math.max(0, dd) / derived.maxDd) * ddH;

    // Horizontal grid + right equity scale
    ctx.strokeStyle = grid;
    ctx.lineWidth = 1;
    ctx.fillStyle = muted;
    ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
    for (let i = 0; i <= 3; i++) {
      const y = padT + (i / 3) * eqH;
      const v = derived.maxE - (i / 3) * spanE;
      ctx.beginPath();
      ctx.moveTo(padL, Math.round(y) + 0.5);
      ctx.lineTo(padL + plotW, Math.round(y) + 0.5);
      ctx.stroke();
      const lbl = Math.abs(v) >= 100_000 ? `$${formatCompactMetric(v, 1)}` : `$${v.toFixed(0)}`;
      ctx.fillText(lbl, padL + plotW + 6, y + 3);
    }

    // Subtle gradient area fill under Equity curve
    const grad = ctx.createLinearGradient(0, padT, 0, padT + eqH);
    grad.addColorStop(0, areaTop);
    grad.addColorStop(1, "rgba(0, 0, 0, 0)");
    ctx.fillStyle = grad;
    ctx.beginPath();
    ctx.moveTo(xFor(0), padT + eqH);
    for (let i = 0; i < points.length; i++) {
      ctx.lineTo(xFor(i), yEqFor(points[i]!.equity_usd));
    }
    ctx.lineTo(xFor(points.length - 1), padT + eqH);
    ctx.closePath();
    ctx.fill();

    // Dashed High-Water-Mark (HWM) curve
    ctx.strokeStyle = hwmStroke;
    ctx.lineWidth = 1.1;
    ctx.setLineDash([4, 3]);
    ctx.beginPath();
    for (let i = 0; i < points.length; i++) {
      const x = xFor(i);
      const y = yEqFor(derived.hwm[i]!);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
    ctx.setLineDash([]);

    // Crisp Equity polyline
    ctx.strokeStyle = ink;
    ctx.lineWidth = 1.75;
    ctx.beginPath();
    for (let i = 0; i < points.length; i++) {
      const x = xFor(i);
      const y = yEqFor(points[i]!.equity_usd);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Underwater Drawdown % sub-strip baseline & bottom border
    ctx.strokeStyle = grid;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(padL, Math.round(ddTop) + 0.5);
    ctx.lineTo(padL + plotW, Math.round(ddTop) + 0.5);
    ctx.moveTo(padL, Math.round(ddTop + ddH) + 0.5);
    ctx.lineTo(padL + plotW, Math.round(ddTop + ddH) + 0.5);
    ctx.stroke();

    ctx.fillStyle = muted;
    ctx.fillText("0.0%", padL + plotW + 6, ddTop + 6);
    ctx.fillStyle = ddStroke;
    ctx.fillText(`-${derived.maxDd.toFixed(1)}%`, padL + plotW + 6, ddTop + ddH + 2);

    // Underwater Drawdown filled area + hairline
    ctx.fillStyle = ddFill;
    ctx.beginPath();
    ctx.moveTo(xFor(0), ddTop);
    for (let i = 0; i < points.length; i++) {
      ctx.lineTo(xFor(i), yDdFor(points[i]!.drawdown_pct));
    }
    ctx.lineTo(xFor(points.length - 1), ddTop);
    ctx.closePath();
    ctx.fill();

    ctx.strokeStyle = ddStroke;
    ctx.lineWidth = 1.15;
    ctx.beginPath();
    for (let i = 0; i < points.length; i++) {
      const x = xFor(i);
      const y = yDdFor(points[i]!.drawdown_pct);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();

    // Bottom corner legend labels
    ctx.fillStyle = muted;
    ctx.font = "9.5px ui-monospace, SFMono-Regular, monospace";
    ctx.fillText("EQUITY + DASHED HWM", padL + 2, padT + eqH - 4);
    ctx.fillText("UNDERWATER DD %", padL + 2, ddTop + ddH - 3);

    drawOverlay();
  }, [derived, drawOverlay, height, layoutGeom, measuredWidth, points, theme]);

  return (
    <div
      ref={wrapRef}
      style={{
        position: "relative",
        width: "100%",
        height: `${height}px`,
        borderRadius: "var(--radius-inner)",
        overflow: "hidden",
        border: "1px solid var(--border)",
      }}
    >
      <canvas
        ref={baseCanvasRef}
        style={{ width: "100%", height: `${height}px`, display: "block" }}
        onMouseMove={(e) => {
          if (points.length < 2) return;
          const rect = e.currentTarget.getBoundingClientRect();
          const { padL, plotW } = layoutGeom(rect.width);
          const relX = e.clientX - rect.left - padL;
          const norm = Math.max(0, Math.min(1, relX / Math.max(1, plotW)));
          hoverIdxRef.current = Math.round(norm * (points.length - 1));
          scheduleOverlay();
        }}
        onMouseLeave={() => {
          hoverIdxRef.current = null;
          scheduleOverlay();
        }}
      />
      <canvas
        ref={overlayCanvasRef}
        aria-hidden="true"
        style={{
          position: "absolute",
          inset: 0,
          width: "100%",
          height: `${height}px`,
          display: "block",
          pointerEvents: "none",
        }}
      />
      <div
        ref={tooltipRef}
        className="ag-chart-float-pill mono"
        aria-hidden="true"
        style={{ opacity: 0 }}
      />
    </div>
  );
};
