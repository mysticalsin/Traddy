import { type KeyboardEvent, type ReactNode, useEffect, useId, useRef, useState } from "react";
import css from "./Frame.module.css";

export interface ChartTable {
  columns: string[];
  rows: (string | number)[][];
}

/** Props every analytics chart takes. */
export interface ChartProps {
  /** What the chart shows. It is the accessible name and the table caption, so make it a full phrase. */
  label: string;
  /** Height of the plot in pixels. */
  height?: number;
  /** Hide the "Show as table" button, for tiny charts whose numbers already stand beside them. */
  hideTableButton?: boolean;
}

/** What the tooltip says. The value leads, its name follows. */
export interface Tip {
  x: number;
  y: number;
  title?: string;
  rows: { value: string; name?: string; key?: ReactNode; danger?: boolean }[];
}

interface FrameProps extends ChartProps {
  /** Built only when the table is open, because long series make thousands of rows. */
  table: () => ChartTable;
  legend?: ReactNode;
  /** Gets the measured width, so it can use the same geometry as the plot. */
  tip?: ((width: number) => Tip) | null;
  /** Shown in place of the plot when there is nothing to draw. */
  empty?: string | false;
  /** Sentence spoken when the keyboard moves the active mark. */
  spoken?: string;
  children: (width: number) => ReactNode;
}

/** Shared shell: measures the width and adds the legend row, tooltip, table view and empty state. */
export function Frame({ label, table, legend, tip, empty, spoken, height, hideTableButton, children }: FrameProps) {
  const box = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  const [asTable, setAsTable] = useState(false);
  const id = useId();
  const rows = asTable ? table() : null;
  useEffect(() => {
    const el = box.current!;
    const o = new ResizeObserver(([e]) => setWidth(Math.floor(e!.contentRect.width)));
    o.observe(el);
    return () => o.disconnect();
  }, []);
  return (
    <div className={css.root} role="group" aria-label={label}>
      {(legend || !hideTableButton) && (
        <div className={css.head}>
          <div className={css.legend}>{legend}</div>
          {!hideTableButton && (
            <button type="button" className={css.button} aria-pressed={asTable} aria-controls={id} onClick={() => setAsTable(!asTable)}>
              {asTable ? "Show chart" : "Show as table"}
            </button>
          )}
        </div>
      )}
      <div ref={box} id={id} className={css.box} style={{ minHeight: asTable ? undefined : height }}>
        {rows ? (
          <div className={css.table} style={{ maxHeight: Math.max(height ?? 0, 200) }} tabIndex={0} role="region" aria-label={`${label}, as a table`}>
            <table>
              <caption className={css.sr}>{label}</caption>
              <thead><tr>{rows.columns.map((c, i) => <th key={i} scope="col">{c}</th>)}</tr></thead>
              <tbody>{rows.rows.map((r, i) => <tr key={i}>{r.map((v, j) => <td key={j}>{v}</td>)}</tr>)}</tbody>
            </table>
          </div>
        ) : empty ? (
          <p className={css.empty} style={{ height }}>{empty}</p>
        ) : (
          width > 0 && children(width)
        )}
        {tip && !asTable && !empty && width > 0 && <Tooltip tip={tip(width)} width={width} />}
      </div>
      <div className={css.sr} aria-live="polite">{spoken}</div>
    </div>
  );
}

function Tooltip({ tip, width }: { tip: Tip; width: number }) {
  const flip = tip.x > width * 0.6;
  return (
    <div className={css.tip} data-flip={flip} style={{ left: tip.x + (flip ? -12 : 12), top: Math.max(0, tip.y) }}>
      {tip.title && <div className={css.tipTitle}>{tip.title}</div>}
      {tip.rows.map((r, i) => (
        <div key={i} className={css.tipRow}>
          {r.key}
          <strong data-danger={r.danger}>{r.value}</strong>
          {r.name && <span>{r.name}</span>}
        </div>
      ))}
    </div>
  );
}

/** One active mark at a time, moved by pointer or arrow keys. Spread `keys` on the focusable element. */
export function useActive(count: number, step = 1) {
  const [active, setActive] = useState<number | null>(null);
  const [byKey, setByKey] = useState(false);
  const onKeyDown = (e: KeyboardEvent) => {
    if (count === 0) return;
    const cur = active ?? -1;
    const k = e.shiftKey ? 10 : 1;
    const next =
      e.key === "ArrowRight" ? (active == null ? 0 : cur + k)
      : e.key === "ArrowLeft" ? (active == null ? count - 1 : cur - k)
      : e.key === "ArrowDown" ? (active == null ? 0 : cur + step * k)
      : e.key === "ArrowUp" ? (active == null ? count - 1 : cur - step * k)
      : e.key === "Home" ? 0
      : e.key === "End" ? count - 1
      : e.key === "Escape" ? null
      : undefined;
    if (next === undefined) return;
    e.preventDefault();
    setByKey(true);
    setActive(next === null ? null : Math.max(0, Math.min(count - 1, next)));
  };
  const index = active != null && active < count ? active : null;
  return {
    active: index,
    /** True when the keyboard moved last, so the change should be spoken. */
    spoken: byKey && index != null,
    point: (i: number | null) => {
      setByKey(false);
      setActive(i);
    },
    keys: { tabIndex: 0, onKeyDown, onBlur: () => setActive(null) },
  };
}

/** Diagonal hatch in the danger token, for losses. Refer to it with `fill={`url(#${id})`}`. */
export function LossHatch({ id }: { id: string }) {
  return (
    <pattern id={id} width="5" height="5" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
      <rect width="5" height="5" fill="var(--danger)" opacity="0.22" />
      <line x1="0" y1="0" x2="0" y2="5" stroke="var(--danger)" strokeWidth="3" />
    </pattern>
  );
}

/** Ids from useId carry characters that break url(#...). */
export const useSvgId = () => `c${useId().replace(/[^a-zA-Z0-9]/g, "")}`;

export { css as frame };
