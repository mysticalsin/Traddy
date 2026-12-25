import React, { useEffect, useRef } from "react";

interface EquityPoint {
  timestamp_ms: number;
  equity_usd: number;
  drawdown_pct: number;
}

export const EquityChart: React.FC<{
  points: EquityPoint[];
  theme: "dark" | "light";
  height?: number;
}> = ({ points, theme, height = 210 }) => {
  const ref = useRef<HTMLCanvasElement | null>(null);

  useEffect(() => {
    const canvas = ref.current;
    if (!canvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = canvas.clientWidth || 600;
    canvas.width = Math.floor(width * dpr);
    canvas.height = Math.floor(height * dpr);
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.scale(dpr, dpr);

    const bg = theme === "dark" ? "#141414" : "#FAFAFA";
    const grid = theme === "dark" ? "#262626" : "#E5E5E5";
    const ink = theme === "dark" ? "#F5F5F5" : "#151515";
    const muted = theme === "dark" ? "#8E8E8E" : "#626262";

    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, width, height);

    if (points.length < 2) {
      ctx.fillStyle = muted;
      ctx.font = "12px monospace";
      ctx.fillText("Insufficient equity points", 16, height / 2);
      return;
    }

    const padL = 12;
    const padR = 68;
    const padT = 14;
    const padB = 20;
    const plotW = width - padL - padR;
    const plotH = height - padT - padB;

    const eqs = points.map((p) => p.equity_usd);
    const minE = Math.min(...eqs) * 0.998;
    const maxE = Math.max(...eqs) * 1.002;
    const span = Math.max(maxE - minE, 1);

    ctx.strokeStyle = grid;
    ctx.fillStyle = muted;
    ctx.font = "10px ui-monospace, monospace";
    for (let i = 0; i <= 4; i++) {
      const y = padT + (i / 4) * plotH;
      const v = maxE - (i / 4) * span;
      ctx.beginPath();
      ctx.moveTo(padL, Math.round(y) + 0.5);
      ctx.lineTo(padL + plotW, Math.round(y) + 0.5);
      ctx.stroke();
      ctx.fillText(`$${v.toFixed(0)}`, padL + plotW + 6, y + 3);
    }

    // Drawdown shading
    ctx.fillStyle = "rgba(217, 64, 64, 0.16)";
    for (let i = 0; i < points.length; i++) {
      const dd = points[i]!.drawdown_pct;
      if (dd > 0) {
        const x = padL + (i / (points.length - 1)) * plotW;
        const h = Math.min(plotH, (dd / 10) * plotH);
        ctx.fillRect(x, padT, Math.max(2, plotW / points.length), h);
      }
    }

    // Equity line
    ctx.strokeStyle = ink;
    ctx.lineWidth = 1.75;
    ctx.beginPath();
    for (let i = 0; i < points.length; i++) {
      const x = padL + (i / (points.length - 1)) * plotW;
      const y = padT + (1 - (points[i]!.equity_usd - minE) / span) * plotH;
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  }, [points, theme, height]);

  return (
    <canvas
      ref={ref}
      style={{ width: "100%", height: `${height}px`, display: "block", border: "1px solid var(--border)" }}
    />
  );
};
