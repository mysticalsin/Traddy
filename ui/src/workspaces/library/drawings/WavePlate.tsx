import { useMemo } from "react";
import type { RuleCard } from "@/api";
import { ProvenanceTag } from "@/kit";
import { cx } from "@/lib/cx";
import { isApproved, numbers, plural } from "../model";
import { Candles, frame, range, Scale, useWidth } from "./Plate";
import { wholeWave } from "./scenes";
import plate from "./Plate.module.css";
import s from "./WavePlate.module.css";

const SHORT: Record<string, string> = {
  "icc.swing": "Swing",
  "icc.indication": "Indication",
  "icc.correction": "Correction",
  "icc.continuation": "Continuation",
  "icc.invalidation": "Invalidation",
  "icc.expiry": "Expiry",
};

/** One rising wave, inked as far as it has been approved. Each part belongs to one rule and carries its number. */
export function WavePlate({ rules, active, height }: { rules: readonly RuleCard[]; active: string | null; height: number }) {
  const [ref, width] = useWidth();
  const w = useMemo(() => wholeWave(numbers(rules)), [rules]);
  const n = w.bars.length;
  const narrow = width < 560;
  const f = frame(n, { left: 14, right: Math.max(60, width - 14), top: 34, bottom: height - 62 }, ...range(w.bars));
  const on = (id: string) => isApproved(rules.find((r) => r.id === id));
  const part = (id: string) => cx(s.part, active !== null && active !== id && s.dim);
  const y = (p: number) => Math.round(f.y(p)) + 0.5;
  const base = height - 40;
  const limit = Math.max(1, Math.round(numbers(rules).correction_expiry_bars ?? 16));

  const segments: [string, number, number][] = [
    ["icc.swing", 0, w.k + w.right],
    ["icc.indication", w.k + w.right + 1, w.broken],
    ["icc.correction", w.broken + 1, w.low],
    ["icc.continuation", w.low + 1, n - 1],
  ];
  const marks: { id: string; x: number; y: number; left?: boolean }[] = [
    { id: "icc.swing", x: f.x(w.k), y: y(w.swingTop) - 18 },
    { id: "icc.indication", x: f.x(w.broken), y: y(w.bars[w.broken]?.l ?? 0) + 20 },
    { id: "icc.correction", x: f.x(w.low), y: y(w.deep) + 20 },
    { id: "icc.continuation", x: f.x(w.close), y: y(w.bars[w.close]?.h ?? 0) - 18, left: true },
    { id: "icc.invalidation", x: f.x(w.origin) - 26, y: y(w.bottom), left: true },
    { id: "icc.expiry", x: f.x(w.broken) - 2, y: base + 18 },
  ];
  const signed = rules.filter(isApproved).map((r) => SHORT[r.id] ?? r.title);
  const says = `Drawing of a rising wave: a swing high, a close beyond it, a correction and a close that confirms the continuation. ${signed.length === 0 ? "No part of it is approved yet." : `Approved parts: ${signed.join(", ")}.`}`;

  return (
    <div ref={ref} className={s.canvas} style={{ height }}>
      <span className={s.from}>
        <ProvenanceTag kind="synthetic" />
      </span>
      {width > 0 && (
        <svg className={plate.svg} width={width} height={height} viewBox={`0 0 ${width} ${height}`} role="img" aria-label={says}>
          <g className={part("icc.invalidation")}>
            <line className={cx(s.line, !on("icc.invalidation") && s.ghostLine)} x1={f.x(w.origin)} x2={width - 14} y1={y(w.bottom)} y2={y(w.bottom)} />
          </g>
          <g className={part("icc.indication")}>
            <line className={cx(s.line, !on("icc.indication") && s.ghostLine)} x1={f.x(w.k)} x2={f.x(w.broken + 2)} y1={y(w.swingTop)} y2={y(w.swingTop)} />
          </g>
          <g className={part("icc.correction")}>
            <rect
              className={cx(s.zone, !on("icc.correction") && s.ghostZone)}
              x={f.x(w.extreme)}
              width={f.x(w.close) - f.x(w.extreme)}
              y={y(w.zone[0])}
              height={y(w.zone[1]) - y(w.zone[0])}
            />
          </g>
          <g className={part("icc.continuation")}>
            <line className={cx(s.line, !on("icc.continuation") && s.ghostLine)} x1={f.x(w.lower)} x2={f.x(w.close + 2)} y1={y(w.lowerHigh)} y2={y(w.lowerHigh)} />
          </g>
          {segments.map(([id, from, to]) => (
            <g key={id} className={part(id)}>
              <Candles bars={w.bars.slice(from, to + 1)} from={from} f={f} ghost={!on(id)} />
            </g>
          ))}
          <Scale count={n} f={f} y={base} />
          <g className={part("icc.expiry")}>
            <path
              className={cx(s.count, !on("icc.expiry") && s.ghostCount)}
              d={Array.from({ length: Math.min(limit, n - 1 - w.broken) + 1 }, (_, i) => `M${Math.round(f.x(w.broken + i)) + 0.5} ${base}v${i % 5 === 0 ? 9 : 6}`).join("")}
            />
          </g>
          {marks.map((m) => {
            const i = rules.findIndex((r) => r.id === m.id);
            if (i < 0) return null;
            return (
              <g key={m.id} className={cx(s.marker, on(m.id) && s.markerOn, part(m.id))} transform={`translate(${Math.round(m.x)} ${Math.round(m.y)})`}>
                <circle r="9" />
                <text y="4" textAnchor="middle" className={s.numeral}>
                  {i + 1}
                </text>
                {!narrow && (
                  <text x={m.left ? -14 : 14} y="4" textAnchor={m.left ? "end" : "start"} className={s.name}>
                    {m.id === "icc.expiry" ? `Expiry, ${plural(limit, "candle")} to correct` : SHORT[m.id]}
                  </text>
                )}
              </g>
            );
          })}
        </svg>
      )}
    </div>
  );
}
