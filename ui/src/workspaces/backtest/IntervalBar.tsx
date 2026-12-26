import type { Estimate } from "@/api";
import { cx } from "@/lib/cx";
import { spansZero } from "./words";
import s from "./IntervalBar.module.css";

/** One scale for a column of intervals. Zero is always inside it. */
export function scaleOf(all: ReadonlyArray<Estimate | null | undefined>): [number, number] {
  const known = all.filter((e): e is Estimate => Boolean(e));
  const lo = Math.min(0, ...known.map((e) => e.low));
  const hi = Math.max(0, ...known.map((e) => e.high));
  const room = (hi - lo || 1) * 0.04;
  return [lo - room, hi + room];
}

/** An estimate and its interval against zero, small enough for a table cell. The figures stand beside it, so it is
 *  hidden from screen readers. A hollow dot means the interval includes zero. */
export function IntervalBar({ estimate: e, scale: [lo, hi] }: { estimate: Estimate | null | undefined; scale: [number, number] }) {
  const at = (v: number) => `${((v - lo) / (hi - lo)) * 100}%`;
  return (
    <span className={cx(s.bar, e && e.high < 0 && s.loss)} aria-hidden>
      <i className={s.zero} style={{ left: at(0) }} />
      {e && (
        <>
          <i className={s.line} style={{ left: at(e.low), width: `calc(${at(e.high)} - ${at(e.low)})` }} />
          <i className={cx(s.dot, spansZero(e) && s.open)} style={{ left: at(e.value) }} />
        </>
      )}
    </span>
  );
}
