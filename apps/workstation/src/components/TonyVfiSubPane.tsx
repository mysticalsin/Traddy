import React, { useEffect, useRef } from "react";
import type { ChartProfile, TonyVfiPoint, TonyVfiReport } from "../types";

export interface TonyVfiSubPaneProps {
  report: TonyVfiReport | null | undefined;
  profile: ChartProfile;
  visibleCount?: number;
  panOffset?: number;
  syncTimestampMs?: number | null;
  height?: number;
}

export const TonyVfiSubPane: React.FC<TonyVfiSubPaneProps> = ({
  report,
  profile,
  visibleCount = 60,
  panOffset = 0,
  syncTimestampMs = null,
  height = 148,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);

  const points = report?.points ?? [];
  const total = points.length;
  const clampedVis = Math.max(12, Math.min(Math.max(12, total), visibleCount));
  const clampedPan = Math.max(0, Math.min(Math.max(0, total - 12), panOffset));
  const endIdx = Math.max(0, total - clampedPan);
  const startIdx = Math.max(0, endIdx - clampedVis);
  const slice: TonyVfiPoint[] = points.slice(startIdx, endIdx);
  const latest = report?.latest ?? slice[slice.length - 1] ?? null;

  useEffect(() => {
    const canvas = canvasRef.current;
    const stage = stageRef.current;
    if (!canvas || !stage) return;

    const draw = () => {
      const rect = stage.getBoundingClientRect();
      const width = Math.max(320, Math.floor(rect.width || 720));
      const dpr = typeof window !== "undefined" ? Math.min(2, window.devicePixelRatio || 1) : 1;
      canvas.width = Math.floor(width * dpr);
      canvas.height = Math.floor(height * dpr);
      const ctx = canvas.getContext("2d");
      if (!ctx) return;

      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.fillStyle = profile.background || "#131722";
      ctx.fillRect(0, 0, width, height);

      const padLeft = 10;
      const padRight = 72;
      const padTop = 10;
      const padBottom = 14;
      const plotW = Math.max(80, width - padLeft - padRight);
      const plotH = Math.max(40, height - padTop - padBottom);

      const yFor = (val: number) => {
        const clamped = Math.max(-55, Math.min(55, val));
        return padTop + ((55 - clamped) / 110) * plotH;
      };
      const xFor = (i: number) =>
        padLeft + ((i + 0.5) / Math.max(1, slice.length)) * plotW;

      // 1. 4H Waterfall background tint
      if (slice.length > 0) {
        const step = plotW / slice.length;
        for (let i = 0; i < slice.length; i++) {
          const pt = slice[i]!;
          ctx.fillStyle = pt.macro_uptrend
            ? "rgba(0, 255, 0, 0.045)"
            : "rgba(255, 0, 0, 0.045)";
          ctx.fillRect(padLeft + i * step, padTop, step + 0.5, plotH);
        }
      }

      // 2. Reference levels (-30 Buy, 0 Zero, +30 Sell)
      const drawLevel = (lvl: number, color: string, dashed: boolean) => {
        const y = Math.round(yFor(lvl)) + 0.5;
        ctx.strokeStyle = color;
        ctx.lineWidth = lvl === 0 ? 1.4 : 1;
        if (dashed) ctx.setLineDash([3, 3]);
        ctx.beginPath();
        ctx.moveTo(padLeft, y);
        ctx.lineTo(padLeft + plotW, y);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.fillStyle = profile.text;
        ctx.font = "9.5px ui-monospace, SFMono-Regular, monospace";
        ctx.fillText(lvl > 0 ? `+${lvl}` : `${lvl}`, padLeft + plotW + 6, y + 3);
      };
      drawLevel(30, "rgba(255, 0, 0, 0.55)", true);
      drawLevel(0, "rgba(255, 152, 0, 0.72)", false);
      drawLevel(-30, "rgba(0, 255, 0, 0.55)", true);

      if (slice.length === 0) return;

      // 3. 4-state VFI Histogram (ltf_k - ltf_d)
      const yZero = yFor(0);
      const barW = Math.max(1.5, Math.min(8, (plotW / slice.length) * 0.62));
      for (let i = 0; i < slice.length; i++) {
        const pt = slice[i]!;
        const prev = i > 0 ? slice[i - 1]!.vfi_hist : pt.vfi_hist;
        if (pt.vfi_hist >= 0) {
          ctx.fillStyle =
            pt.vfi_hist >= prev ? "rgba(0, 255, 0, 0.48)" : "rgba(0, 255, 0, 0.22)";
        } else {
          ctx.fillStyle =
            pt.vfi_hist <= prev ? "rgba(255, 0, 0, 0.62)" : "rgba(255, 0, 0, 0.24)";
        }
        const x = xFor(i);
        const yVal = yFor(pt.vfi_hist);
        ctx.fillRect(x - barW / 2, Math.min(yZero, yVal), barW, Math.max(1, Math.abs(yVal - yZero)));
      }

      // 4. VFI D (#4985E7) & VFI K (momentum-colored) lines
      ctx.strokeStyle = "#4985E7";
      ctx.lineWidth = 1.25;
      ctx.beginPath();
      for (let i = 0; i < slice.length; i++) {
        const x = xFor(i);
        const y = yFor(slice[i]!.ltf_d);
        if (i === 0) ctx.moveTo(x, y);
        else ctx.lineTo(x, y);
      }
      ctx.stroke();

      for (let i = 1; i < slice.length; i++) {
        const prev = slice[i - 1]!;
        const cur = slice[i]!;
        ctx.strokeStyle =
          cur.ltf_k >= 0
            ? cur.ltf_k >= prev.ltf_k
              ? "#00FF00"
              : "rgba(0, 255, 0, 0.55)"
            : cur.ltf_k <= prev.ltf_k
              ? "rgba(255, 0, 0, 0.68)"
              : "#FF3B30";
        ctx.lineWidth = 1.8;
        ctx.beginPath();
        ctx.moveTo(xFor(i - 1), yFor(prev.ltf_k));
        ctx.lineTo(xFor(i), yFor(cur.ltf_k));
        ctx.stroke();
      }

      // 5. Cross circles, Adaptive Diamonds (◆), and TONY APEX BUY (▲) / SELL (▼)
      for (let i = 0; i < slice.length; i++) {
        const pt = slice[i]!;
        const x = xFor(i);
        if (pt.cross_up || pt.cross_dn) {
          ctx.fillStyle = pt.cross_up ? "#00FF00" : "#FF3B30";
          ctx.beginPath();
          ctx.arc(x, yFor(pt.ltf_d), 2.8, 0, Math.PI * 2);
          ctx.fill();
        }
        if (pt.diamond_up) {
          const dy = padTop + plotH - 5;
          ctx.fillStyle = "rgba(0, 255, 0, 0.85)";
          ctx.beginPath();
          ctx.moveTo(x, dy - 4);
          ctx.lineTo(x + 4, dy);
          ctx.lineTo(x, dy + 4);
          ctx.lineTo(x - 4, dy);
          ctx.closePath();
          ctx.fill();
        }
        if (pt.diamond_down) {
          const dy = padTop + 5;
          ctx.fillStyle = "rgba(255, 59, 48, 0.85)";
          ctx.beginPath();
          ctx.moveTo(x, dy - 4);
          ctx.lineTo(x + 4, dy);
          ctx.lineTo(x, dy + 4);
          ctx.lineTo(x - 4, dy);
          ctx.closePath();
          ctx.fill();
        }
        if (pt.tony_buy) {
          const ty = padTop + plotH - 2;
          ctx.fillStyle = "#00FF00";
          ctx.beginPath();
          ctx.moveTo(x, ty - 8);
          ctx.lineTo(x + 5.5, ty);
          ctx.lineTo(x - 5.5, ty);
          ctx.closePath();
          ctx.fill();
        }
        if (pt.tony_sell) {
          const ty = padTop + 2;
          ctx.fillStyle = "#FF3B30";
          ctx.beginPath();
          ctx.moveTo(x, ty + 8);
          ctx.lineTo(x + 5.5, ty);
          ctx.lineTo(x - 5.5, ty);
          ctx.closePath();
          ctx.fill();
        }
      }

      // 6. Synced vertical crosshair line when hovering main chart
      if (syncTimestampMs !== null && slice.length > 0) {
        let bestIdx = 0;
        let bestDist = Number.POSITIVE_INFINITY;
        for (let i = 0; i < slice.length; i++) {
          const d = Math.abs(slice[i]!.close_time_ms - syncTimestampMs);
          if (d < bestDist) {
            bestDist = d;
            bestIdx = i;
          }
        }
        const cx = Math.round(xFor(bestIdx)) + 0.5;
        ctx.strokeStyle = profile.crosshair || "#758696";
        ctx.lineWidth = 1;
        ctx.setLineDash([3, 3]);
        ctx.beginPath();
        ctx.moveTo(cx, padTop);
        ctx.lineTo(cx, padTop + plotH);
        ctx.stroke();
        ctx.setLineDash([]);
      }
    };

    draw();
    if (typeof ResizeObserver !== "undefined") {
      const ro = new ResizeObserver(() => draw());
      ro.observe(stage);
      return () => ro.disconnect();
    }
  }, [slice, profile, height, syncTimestampMs]);

  return (
    <div
      className="chart-box"
      data-testid="tony-vfi-subpane"
      style={{ marginTop: 4 }}
    >
      <div className="chart-hud mono" style={{ padding: "4px 8px", fontSize: 10.5 }}>
        <div className="row" style={{ gap: 6, flexWrap: "wrap" }}>
          <strong>TONY APEX [3%]</strong>
          {latest ? (
            <>
              <span className={`tag ${latest.macro_uptrend ? "ok" : "err"}`}>
                4H {latest.macro_uptrend ? "UPFLOW" : "DOWNFLOW"} ({latest.macro_k.toFixed(1)})
              </span>
              <span
                className={`tag ${latest.is_synced ? "ok" : "warn"}`}
                title="Surgical precision: StochRSI K and centered Williams %R within 3.0 points"
              >
                {latest.is_synced ? "SYNCED" : "DRIFT"} Δ{latest.sync_diff.toFixed(1)}pt
              </span>
              <span className="text-muted tnum">
                K {latest.ltf_k.toFixed(1)} · D {latest.ltf_d.toFixed(1)} · 1H {latest.mid_k.toFixed(1)} · ADX{" "}
                {latest.adx14 != null ? latest.adx14.toFixed(1) : "—"}
              </span>
              {latest.diamond_up && <span className="tag ok">◆ DIAMOND UP</span>}
              {latest.diamond_down && <span className="tag err">◆ DIAMOND DN</span>}
              {latest.tony_buy && <span className="tag ok">▲ APEX BUY</span>}
              {latest.tony_sell && <span className="tag err">▼ APEX SELL</span>}
            </>
          ) : (
            <span className="text-muted">Warming up causal StochRSI / Will%R / 4H Waterfall…</span>
          )}
        </div>
        <span className="text-muted" style={{ fontSize: 10 }}>
          {report?.recent_signals?.length ?? 0} recent signals
        </span>
      </div>
      <div
        ref={stageRef}
        style={{ position: "relative", width: "100%", height: `${height}px` }}
      >
        <canvas
          ref={canvasRef}
          aria-label="Tony VFI Apex Predator 3% Oscillator"
          style={{ width: "100%", height: `${height}px`, display: "block" }}
        />
      </div>
    </div>
  );
};
