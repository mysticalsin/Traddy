import { type KeyboardEvent, useState } from "react";
import css from "./CalendarHeat.module.css";
import { fmtCompact, fmtNum, fmtSigned } from "./format.ts";
import { type ChartProps, Frame } from "./Frame.tsx";
import { heatStyle } from "./heat.ts";

export interface CalendarDay {
  /** Trading day as "YYYY-MM-DD". */
  date: string;
  value: number;
  /** Number of trades that day. */
  count?: number;
}

export interface CalendarHeatProps extends ChartProps {
  /** Month as "YYYY-MM". */
  month: string;
  /** Days with results. Days outside the month are ignored; missing days stay empty. */
  days: CalendarDay[];
  /** Full figure for the tooltip and table. Default is signed with two decimals. */
  format?: (v: number) => string;
  /** Short figure inside the cell. */
  formatCell?: (v: number) => string;
  selected?: string;
  onDayClick?: (date: string) => void;
}

const WEEK = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

/** A month of daily results, with the figure in each day. */
export function CalendarHeat(p: CalendarHeatProps) {
  const { label, month, days, selected, onDayClick } = p;
  const fmt = p.format ?? ((v: number) => fmtSigned(v));
  const cell = p.formatCell ?? ((v: number) => (v > 0 ? "+" : "") + (Math.abs(v) < 10_000 ? fmtNum(v, 0) : fmtCompact(v)));
  const [y, m] = month.split("-").map(Number) as [number, number];
  const count = new Date(Date.UTC(y, m, 0)).getUTCDate();
  const lead = (new Date(Date.UTC(y, m - 1, 1)).getUTCDay() + 6) % 7;
  const by = new Map(days.filter((d) => d.date.startsWith(month)).map((d) => [d.date, d]));
  const list = [...by.values()].sort((a, b) => a.date.localeCompare(b.date));
  const gain = Math.max(0, ...list.map((d) => d.value));
  const loss = Math.max(0, ...list.map((d) => -d.value));
  const iso = (d: number) => `${month}-${String(d).padStart(2, "0")}`;
  const [focus, setFocus] = useState(1);
  const [hover, setHover] = useState<number | null>(null);
  const at = hover ? by.get(iso(hover)) : undefined;
  const long = (d: number) => new Date(Date.UTC(y, m - 1, d)).toLocaleDateString("en-GB", { weekday: "long", day: "numeric", month: "long", timeZone: "UTC" });

  const onKey = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -7, ArrowDown: 7 }[e.key];
    if (!step) return;
    e.preventDefault();
    const next = Math.max(1, Math.min(count, focus + step));
    setFocus(next);
    e.currentTarget.querySelector<HTMLElement>(`[data-day="${next}"]`)?.focus();
  };

  return (
    <Frame
      {...p}
      height={undefined}
      table={() => ({ columns: ["Day", "Result", "Trades"], rows: list.map((d) => [long(Number(d.date.slice(8))), fmt(d.value), d.count ?? ""]) })}
      tip={at && hover ? (w) => {
        const i = lead + hover - 1;
        return { x: ((i % 7) + 0.5) * (w / 7), y: (Math.floor(i / 7) + 1) * 58 + 18, title: long(hover), rows: [{ value: fmt(at.value), danger: at.value < 0 }, ...(at.count != null ? [{ value: String(at.count), name: at.count === 1 ? "trade" : "trades" }] : [])] };
      } : null}
    >
      {(w) => (
        <div className={css.grid} role="group" aria-label={`${label}. Arrow keys move between days.`} onKeyDown={onKey} onPointerLeave={() => setHover(null)}>
          {WEEK.map((d) => <div key={d} className={css.week}>{d}</div>)}
          {Array.from({ length: lead }, (_, i) => <div key={`x${i}`} />)}
          {Array.from({ length: count }, (_, i) => i + 1).map((d) => {
            const r = by.get(iso(d));
            const say = `${long(d)}: ${r ? `${fmt(r.value)}${r.count != null ? `, ${r.count} ${r.count === 1 ? "trade" : "trades"}` : ""}` : "no trades"}`;
            return (
              <button
                key={d} type="button" data-day={d} className={css.day} data-selected={selected === iso(d)} aria-label={say} aria-pressed={selected === iso(d)}
                tabIndex={d === focus ? 0 : -1} style={r && heatStyle(r.value, gain, loss)}
                onPointerEnter={() => setHover(d)} onFocus={() => { setFocus(d); setHover(d); }} onBlur={() => setHover(null)}
                onClick={() => onDayClick?.(iso(d))}
              >
                <span className={css.num}>{d}</span>
                {r && <span className={css.value}>{w / 7 < 52 ? (r.value < 0 ? "\u2212" : "+") : cell(r.value)}</span>}
              </button>
            );
          })}
        </div>
      )}
    </Frame>
  );
}
