import { useEffect, useRef, useState } from "react";
import css from "./WaveRail.module.css";
import { fmtDay, fmtTime, zoneName } from "./format.ts";
import type { Side } from "./types.ts";

export const WAVE_STATES = [
  "UNKNOWN", "RANGE_OR_NOISE", "INDICATION_CANDIDATE", "INDICATION_CONFIRMED", "CORRECTION_PENDING",
  "CORRECTION_OBSERVED", "CONTINUATION_PENDING", "WAVE_CONFIRMED", "PAPER_PROPOSAL",
] as const;
export type WaveStep = (typeof WAVE_STATES)[number];
export type WaveState = WaveStep | "ABSTAIN";

export const WAVE_LABELS: Record<WaveState, string> = {
  UNKNOWN: "Unknown",
  RANGE_OR_NOISE: "Range or noise",
  INDICATION_CANDIDATE: "Indication candidate",
  INDICATION_CONFIRMED: "Indication confirmed",
  CORRECTION_PENDING: "Correction pending",
  CORRECTION_OBSERVED: "Correction observed",
  CONTINUATION_PENDING: "Continuation pending",
  WAVE_CONFIRMED: "Wave confirmed",
  PAPER_PROPOSAL: "Paper proposal",
  ABSTAIN: "Abstain",
};

export interface WaveRailProps {
  /** Accessible name, such as "EURUSD 15 minute wave". */
  label: string;
  state: WaveState;
  direction?: Side | null;
  /** When each state was reached, epoch ms. */
  reached?: Partial<Record<WaveState, number>>;
  /** Why the wave was given up. Shown with ABSTAIN. */
  reason?: string;
  timezone?: string;
  /** "compact" is one row. "full" names every state and turns upright in a narrow container. Default "full". */
  size?: "full" | "compact";
}

/** Graduated scale of the wave states with a pointer on the current one. ABSTAIN breaks the rail where it stopped. */
export function WaveRail({ label, state, direction, reached = {}, reason, timezone = "UTC", size = "full" }: WaveRailProps) {
  const box = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(0);
  const [upright, setUpright] = useState(false);
  useEffect(() => {
    const o = new ResizeObserver(() => {
      if (!box.current) return;
      setW(box.current.clientWidth);
      // Judged by the outer width, because the upright scale limits its own.
      setUpright(size === "full" && box.current.parentElement!.clientWidth < 700);
    });
    o.observe(box.current!);
    o.observe(box.current!.parentElement!);
    return () => o.disconnect();
  }, [size]);
  const abstain = state === "ABSTAIN";
  // With ABSTAIN the pointer rests on the last state that has a time.
  const at = abstain ? Math.max(0, ...WAVE_STATES.map((s, i) => (reached[s] != null ? i : 0))) : WAVE_STATES.indexOf(state);
  const way = direction === "long" ? "Up" : direction === "short" ? "Down" : "";
  const days = new Set(Object.values(reached).map((t) => fmtDay(t!, timezone)));
  const when = (s: WaveState) => (reached[s] == null ? "" : `${days.size > 1 ? `${fmtDay(reached[s]!, timezone)} ` : ""}${fmtTime(reached[s]!, timezone)}`);
  const n = WAVE_STATES.length;

  const head = (
    <div className={css.head}>
      <strong>{WAVE_LABELS[state]}</strong>
      {way && (
        <span className={css.way}>
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true"><path d={direction === "long" ? "M5 1L9.5 9H.5Z" : "M5 9L9.5 1H.5Z"} fill="currentColor" /></svg>
          {way}
        </span>
      )}
      {when(state) && <span>{size === "full" ? `since ${when(state)} ${zoneName(timezone)}` : when(state)}</span>}
      {abstain && reason && size === "full" && <span className={css.reason}>{reason}</span>}
    </div>
  );

  /** Ticks and rail along one axis of `len` pixels. The upright version swaps the axes. */
  const scale = (len: number, base: number, major: number) => {
    const step = len / n;
    const X = (i: number) => (i + 0.5) * step;
    const line = (a: number, b: number, c: number, d: number, stroke: string, width: number, key: string) =>
      upright ? <line key={key} x1={b} y1={a} x2={d} y2={c} stroke={stroke} strokeWidth={width} /> : <line key={key} x1={a} y1={b} x2={c} y2={d} stroke={stroke} strokeWidth={width} />;
    const cut = X(at) + step * 0.5;
    const out = [line(X(0), base, X(at), base, "var(--ink)", 2, "done")];
    if (abstain) {
      const g = Math.min(10, step * 0.16);
      out.push(line(X(at), base, cut - g, base, "var(--ink)", 2, "last"));
      out.push(line(cut - g - 3, base + 7, cut - g + 3, base - 7, "var(--ink)", 2, "b1"), line(cut + g - 3, base + 7, cut + g + 3, base - 7, "var(--ink-3)", 1, "b2"));
      if (at < n - 1) out.push(line(cut + g, base, X(n - 1), base, "var(--line)", 1, "rest"));
    } else out.push(line(X(at), base, X(n - 1), base, "var(--line-strong)", 1, "rest"));
    for (let i = 0; i < (n - 1) * 5 + 1; i++) {
      const s = i / 5;
      const x = X(s);
      if (abstain && Math.abs(x - cut) < 14) continue;
      const big = i % 5 === 0;
      const done = s <= at;
      out.push(line(x, base, x, base - (big ? (s === at ? major + 5 : major) : major * 0.4), done ? "var(--ink)" : abstain ? "var(--line)" : "var(--line-strong)", big && done ? 2 : 1, `t${i}`));
    }
    const px = X(at);
    const top = base - major - 7;
    out.push(<path key="hand" d={upright ? `M${top} ${px}l-9 -5v10Z` : `M${px} ${top}l-5 -9h10Z`} fill={abstain ? "var(--surface)" : "var(--ink)"} stroke="var(--ink)" strokeWidth="1.5" strokeLinejoin="round" />);
    return out;
  };

  return (
    <div className={css.root} data-size={size} role="group" aria-label={label}>
      <ol className={css.sr}>
        {WAVE_STATES.map((s, i) => <li key={s} aria-current={!abstain && i === at ? "step" : undefined}>{`${WAVE_LABELS[s]}${reached[s] != null ? `, reached ${when(s)}` : i > at ? ", not reached" : ""}`}</li>)}
        {abstain && <li aria-current="step">{`Abstain${reason ? `: ${reason}` : ""}`}</li>}
      </ol>
      {size === "full" && head}
      <div ref={box} className={css.box} data-upright={upright}>
        {w > 0 && size === "compact" && <svg width={w} height={26} aria-hidden="true">{scale(w, 23, 7)}</svg>}
        {w > 0 && size === "full" && !upright && (
          <svg width={w} height={90} aria-hidden="true">
            {scale(w, 40, 14)}
            {WAVE_STATES.map((s, i) => {
              const x = ((i + 0.5) * w) / n;
              const [a, ...b] = WAVE_LABELS[s].split(" ");
              return (
                <text key={s} x={x} y={57} textAnchor="middle" data-on={i === at} data-off={i > at}>
                  <tspan x={x}>{a}</tspan>
                  <tspan x={x} dy="13">{b.join(" ")}</tspan>
                  <tspan className={css.time} x={x} y={b.length ? 86 : 73}>{when(s)}</tspan>
                </text>
              );
            })}
          </svg>
        )}
        {w > 0 && upright && (
          <svg width={w} height={n * 28} aria-hidden="true">
            {scale(n * 28, 34, 11)}
            {WAVE_STATES.map((s, i) => (
              <text key={s} x={46} y={(i + 0.5) * 28} dy="0.35em" data-on={i === at} data-off={i > at}>
                {WAVE_LABELS[s]}
                <tspan className={css.time} x={w} textAnchor="end">{when(s)}</tspan>
              </text>
            ))}
          </svg>
        )}
      </div>
      {size === "compact" && head}
    </div>
  );
}
