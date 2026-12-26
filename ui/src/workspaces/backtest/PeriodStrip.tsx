import { LockSimple } from "@phosphor-icons/react/LockSimple";
import { type CSSProperties, type KeyboardEvent, type PointerEvent as ReactPointer, useRef } from "react";
import type { DatasetMeta, SplitConfig } from "@/api";
import { cx } from "@/lib/cx";
import { formatDate } from "@/lib/format";
import { barsAsTime, count } from "./words";
import s from "./PeriodStrip.module.css";

/** No part may get so thin that its handles sit on top of each other. */
const LEAST = 5;

type Data = Pick<DatasetMeta, "bars" | "from" | "to" | "base_tf">;

const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

/** Bars and dates of the three parts. Shares count bars, so the dates are close, not exact: the engine fixes them. */
export function partsOf(split: SplitConfig, data: Data) {
  const at = (pct: number) => data.from + ((data.to - data.from) * pct) / 100;
  const bars = (pct: number, gap: number) => Math.max(0, Math.round((data.bars * pct) / 100) - gap);
  const a = split.train_pct;
  const b = a + split.validation_pct;
  return [
    { id: "train", name: "Training", job: "Find settings here", from: at(0), to: at(a), bars: bars(split.train_pct, split.embargo_bars), pct: split.train_pct },
    { id: "validation", name: "Validation", job: "Check them here", from: at(a), to: at(b), bars: bars(split.validation_pct, split.embargo_bars), pct: split.validation_pct },
    { id: "holdout", name: "Sealed holdout", job: "One look, at the very end", from: at(b), to: at(100), bars: bars(split.holdout_pct, 0), pct: split.holdout_pct },
  ] as const;
}

/** The whole period on one ruler: training, validation and the sealed holdout, with the bars dropped between them.
 *  With `onChange` the boundaries and the gaps can be moved by hand or with the arrow keys. */
export function PeriodStrip({ split, data, zone, onChange }: { split: SplitConfig; data: Data; zone: string; onChange?: (next: SplitConfig) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const parts = partsOf(split, data);
  const first = split.train_pct;
  const second = split.train_pct + split.validation_pct;
  const mostGap = Math.floor((data.bars * Math.min(split.train_pct, split.validation_pct)) / 200);

  const move = (which: "first" | "second", pct: number) => {
    const v = Math.round(pct);
    const a = which === "first" ? clamp(v, LEAST, second - LEAST) : first;
    const b = which === "second" ? clamp(v, first + LEAST, 100 - LEAST) : second;
    onChange?.({ ...split, train_pct: a, validation_pct: b - a, holdout_pct: 100 - b });
  };
  const gap = (bars: number) => onChange?.({ ...split, embargo_bars: clamp(Math.round(bars), 0, mostGap) });
  const pctAt = (x: number) => {
    const r = box.current?.getBoundingClientRect();
    return r ? ((x - r.left) / r.width) * 100 : 0;
  };
  const drag = (to: (pct: number) => void) => ({
    onPointerDown: (e: ReactPointer<HTMLElement>) => {
      e.currentTarget.setPointerCapture(e.pointerId);
      e.currentTarget.focus();
    },
    onPointerMove: (e: ReactPointer<HTMLElement>) => e.currentTarget.hasPointerCapture(e.pointerId) && to(pctAt(e.clientX)),
  });
  const keys = (value: number, small: number, large: number, set: (v: number) => void, lo: number, hi: number) => (e: KeyboardEvent) => {
    const by = e.shiftKey ? large : small;
    const next = { ArrowRight: value + by, ArrowUp: value + by, ArrowLeft: value - by, ArrowDown: value - by, PageUp: value + large, PageDown: value - large, Home: lo, End: hi }[e.key];
    if (next === undefined) return;
    e.preventDefault();
    set(next);
  };
  const boundary = (which: "first" | "second") => {
    const at = which === "first" ? first : second;
    const [lo, hi] = which === "first" ? [LEAST, second - LEAST] : [first + LEAST, 100 - LEAST];
    const part = parts[which === "first" ? 0 : 1];
    return (
      <div
        className={s.handle}
        style={{ left: `${at}%` }}
        role="slider"
        tabIndex={0}
        aria-label={which === "first" ? "Where training ends and validation starts" : "Where validation ends and the holdout starts"}
        aria-valuemin={lo}
        aria-valuemax={hi}
        aria-valuenow={at}
        aria-valuetext={`${at} percent of the bars, about ${formatDate(part.to, zone)}`}
        onKeyDown={keys(at, 1, 5, (v) => move(which, v), lo, hi)}
        {...drag((p) => move(which, p))}
      />
    );
  };
  const gapWidth = (split.embargo_bars / Math.max(1, data.bars)) * 100;
  const grip = (at: number, main: boolean) => (
    <div
      className={s.grip}
      style={{ left: `calc(${at}% - max(6px, ${gapWidth}%))` }}
      role={main ? "slider" : undefined}
      tabIndex={main ? 0 : -1}
      aria-hidden={!main || undefined}
      aria-label={main ? "Bars dropped before each boundary" : undefined}
      aria-valuemin={main ? 0 : undefined}
      aria-valuemax={main ? mostGap : undefined}
      aria-valuenow={main ? split.embargo_bars : undefined}
      aria-valuetext={main ? `${count(split.embargo_bars, "bar")}, ${barsAsTime(split.embargo_bars, data.base_tf)}` : undefined}
      // Left makes the gap wider, as it does under the pointer.
      onKeyDown={main ? keys(-split.embargo_bars, 10, 100, (v) => gap(-v), -mostGap, 0) : undefined}
      {...drag((p) => gap(((at - p) / 100) * data.bars))}
    />
  );
  return (
    <div className={cx(s.root, onChange && s.editable)}>
      <div ref={box} className={s.strip}>
        {parts.map((p) => (
          <div key={p.id} className={cx(s.part, s[p.id])} style={{ "--share": p.pct } as CSSProperties}>
            <span className={s.name}>
              {p.id === "holdout" && <LockSimple weight="light" size={14} aria-hidden />}
              <span>{p.name}</span>
            </span>
            <span className={s.job}>{p.job}</span>
          </div>
        ))}
        {split.embargo_bars > 0 && [first, second].map((at, i) => <span key={i} className={s.gap} style={{ left: `calc(${at}% - max(6px, ${gapWidth}%))`, width: `max(6px, ${gapWidth}%)` }} aria-hidden />)}
        {onChange && (
          <>
            {boundary("first")}
            {boundary("second")}
            {grip(first, true)}
            {grip(second, false)}
          </>
        )}
      </div>
      <div className={cx(s.dates, "num")}>
        {parts.map((p) => (
          <div key={p.id} style={{ "--share": p.pct } as CSSProperties}>
            <span>{formatDate(p.from, zone)}</span>
            <b>{count(p.bars, "bar")}</b>
          </div>
        ))}
        <span className={s.end}>{formatDate(data.to, zone)}</span>
      </div>
    </div>
  );
}
