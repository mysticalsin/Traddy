import { ArrowDown } from "@phosphor-icons/react/ArrowDown";
import { ArrowUp } from "@phosphor-icons/react/ArrowUp";
import { type CSSProperties, type KeyboardEvent, type ReactNode, memo, useCallback, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { cx } from "@/lib/cx";
import { useMedia } from "@/lib/hooks";
import s from "./DataTable.module.css";

export interface Column<T> {
  key: string;
  header: string;
  cell: (row: T) => ReactNode;
  /** What to sort by. A column without it cannot be sorted. Null always sorts last. */
  value?: (row: T) => string | number | null;
  /** Right-aligned figures. */
  numeric?: boolean;
  /** Smallest width in pixels. Default 88 for figures, 120 for text. */
  width?: number;
  /** Share of spare width. Default 0 for figures, 1 for text. */
  grow?: number;
}

export interface Sort {
  key: string;
  dir: "asc" | "desc";
}

export interface DataTableProps<T> {
  /** Names the table for screen readers. */
  label: string;
  columns: ReadonlyArray<Column<T>>;
  rows: readonly T[];
  rowKey: (row: T) => string | number;
  /** Runs on click, Enter and Space. */
  onSelect?: (row: T) => void;
  selected?: string | number | null;
  initialSort?: Sort;
  /** Column key to content for one summary row that stays in view. */
  footer?: Record<string, ReactNode>;
  /** Fill the parent's height. Otherwise the table grows up to `maxHeight` and then scrolls. */
  fill?: boolean;
  maxHeight?: number;
  /** Shown instead of rows when there are none, usually an EmptyState. */
  empty?: ReactNode;
}

const OVERSCAN = 12;
/** Rows are swapped in blocks of this many, so most scroll events change nothing. */
const BLOCK = 6;

function compare(a: string | number | null, b: string | number | null, dir: 1 | -1): number {
  if (a === null || b === null) return a === b ? 0 : a === null ? 1 : -1;
  return (typeof a === "number" && typeof b === "number" ? a - b : String(a).localeCompare(String(b), "en", { numeric: true })) * dir;
}

const cellClass = (c: { numeric?: boolean }) => cx(s.cell, c.numeric && s.numeric);

function Cells<C extends { key: string; numeric?: boolean }>({ columns, content }: { columns: readonly C[]; content: (c: C) => ReactNode }) {
  return columns.map((c) => {
    const node = content(c);
    return (
      <div key={c.key} role="gridcell" className={cellClass(c)}>
        {typeof node === "string" || typeof node === "number" ? <span className={s.text}>{node}</span> : node}
      </div>
    );
  });
}

/** Memoised, so scrolling only draws the rows that come into view. */
const TableRow = memo(function TableRow({
  id,
  index,
  row,
  columns,
  pick,
  selected,
  active,
}: {
  id: string;
  index: number;
  row: unknown;
  columns: ReadonlyArray<Column<unknown>>;
  pick?: (index: number) => void;
  selected: boolean;
  active: boolean;
}) {
  return (
    <div
      id={id}
      role="row"
      aria-rowindex={index + 2}
      aria-selected={pick ? selected : undefined}
      className={cx(s.row, pick && s.clickable, selected && s.selected, active && s.active)}
      onClick={
        pick &&
        ((e) => {
          // A button inside a cell does its own thing.
          if (!(e.target as HTMLElement).closest("button, a, input, label")) pick(index);
        })
      }
    >
      <Cells columns={columns} content={(c) => c.cell(row)} />
    </div>
  );
});

/** Rows and figures. Draws only what is in view, so 10,000 rows scroll like ten. */
export function DataTable<T>({ label, columns, rows, rowKey, onSelect, selected, initialSort, footer, fill, maxHeight = 420, empty }: DataTableProps<T>) {
  const [sort, setSort] = useState<Sort | null>(initialSort ?? null);
  const [active, setActive] = useState(-1);
  const [scrollTop, setScrollTop] = useState(0);
  const [viewport, setViewport] = useState(600);
  const grid = useRef<HTMLDivElement>(null);
  const id = useId();
  // Matches --row in tokens.css, which is taller for fingers.
  const rowHeight = useMedia("(pointer: coarse)") ? 40 : 30;

  const sorted = useMemo(() => {
    const value = columns.find((c) => c.key === sort?.key)?.value;
    if (!sort || !value) return rows;
    const dir = sort.dir === "asc" ? 1 : -1;
    return rows
      .map((row) => [value(row), row] as const)
      .sort((a, b) => compare(a[0], b[0], dir))
      .map((x) => x[1]);
  }, [rows, columns, sort]);

  useLayoutEffect(() => {
    const el = grid.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setViewport(el.clientHeight));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const from = Math.max(0, Math.floor(scrollTop / rowHeight) - OVERSCAN);
  const to = Math.min(sorted.length, Math.ceil((scrollTop + viewport) / rowHeight) + BLOCK + OVERSCAN);
  const cursor = Math.min(active, sorted.length - 1);

  const template = columns.map((c) => `minmax(${c.width ?? (c.numeric ? 88 : 120)}px, ${c.grow ?? (c.numeric ? 0 : 1)}fr)`).join(" ");
  const min = columns.reduce((sum, c) => sum + (c.width ?? (c.numeric ? 88 : 120)), 16);
  // With only fixed columns the spare width goes to the last gap, not between figures.
  const flexible = columns.some((c) => (c.grow ?? (c.numeric ? 0 : 1)) > 0);

  const move = (to_: number) => {
    const next = Math.max(0, Math.min(sorted.length - 1, to_));
    setActive(next);
    const el = grid.current;
    if (!el) return;
    const top = next * rowHeight;
    const room = el.clientHeight - rowHeight * (footer ? 2 : 1);
    if (top < el.scrollTop) el.scrollTop = top;
    else if (top + rowHeight > el.scrollTop + room) el.scrollTop = top + rowHeight - room;
  };
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.target !== e.currentTarget || sorted.length === 0) return;
    const page = Math.max(1, Math.floor(viewport / rowHeight) - 2);
    const next = { ArrowDown: cursor + 1, ArrowUp: cursor - 1, PageDown: cursor + page, PageUp: cursor - page, Home: 0, End: sorted.length - 1 }[e.key];
    if (next !== undefined) {
      e.preventDefault();
      move(next);
    } else if ((e.key === "Enter" || e.key === " ") && onSelect) {
      const row = sorted[cursor];
      if (!row) return;
      e.preventDefault();
      onSelect(row);
    }
  };
  const toggleSort = (key: string, numeric?: boolean) => {
    // Figures are most often wanted largest first.
    const first = numeric ? "desc" : "asc";
    setSort((now) => (now?.key !== key ? { key, dir: first } : now.dir === first ? { key, dir: first === "asc" ? "desc" : "asc" } : null));
    if (grid.current) grid.current.scrollTop = 0;
  };

  const latest = useRef({ sorted, onSelect });
  latest.current = { sorted, onSelect };
  const pick = useCallback((index: number) => {
    const row = latest.current.sorted[index];
    if (!row) return;
    setActive(index);
    latest.current.onSelect?.(row);
  }, []);

  return (
    <div className={cx(s.frame, fill && s.fill)} style={{ "--template": flexible ? template : `${template} 1fr`, "--min": `${min}px`, "--row": `${rowHeight}px` } as CSSProperties}>
      <div
        ref={grid}
        className={s.grid}
        style={fill ? undefined : { maxHeight }}
        role="grid"
        aria-label={label}
        aria-rowcount={sorted.length + 1}
        aria-colcount={columns.length}
        aria-activedescendant={cursor >= from && cursor < to ? `${id}-${cursor}` : undefined}
        tabIndex={sorted.length > 0 ? 0 : -1}
        onScroll={(e) => setScrollTop(Math.floor(e.currentTarget.scrollTop / (rowHeight * BLOCK)) * rowHeight * BLOCK)}
        onKeyDown={onKeyDown}
        onFocus={(e) => {
          if (e.target !== e.currentTarget || cursor >= 0 || !e.currentTarget.matches(":focus-visible")) return;
          const at = sorted.findIndex((r) => rowKey(r) === selected);
          move(at === -1 ? Math.ceil(scrollTop / rowHeight) : at);
        }}
      >
        <div role="row" aria-rowindex={1} className={cx(s.row, s.head)}>
          {columns.map((c) => {
            const dir = sort?.key === c.key ? sort.dir : null;
            const Arrow = (dir ?? (c.numeric ? "desc" : "asc")) === "asc" ? ArrowUp : ArrowDown;
            return (
              <div key={c.key} role="columnheader" className={cellClass(c)} aria-sort={dir ? (dir === "asc" ? "ascending" : "descending") : c.value ? "none" : undefined}>
                {c.value ? (
                  <button type="button" className={cx(s.sort, dir && s.sorted)} onClick={() => toggleSort(c.key, c.numeric)}>
                    <span className={s.text}>{c.header}</span>
                    <Arrow className={s.arrow} weight="light" size={12} aria-hidden />
                  </button>
                ) : (
                  <span className={s.text}>{c.header}</span>
                )}
              </div>
            );
          })}
        </div>
        {sorted.length === 0 ? (
          // A grid may hold rows and nothing else, so the note about having none is one.
          empty && (
            <div role="row">
              <div role="gridcell" aria-colspan={columns.length} className={s.empty}>
                {empty}
              </div>
            </div>
          )
        ) : (
          <>
            <div style={{ height: from * rowHeight }} aria-hidden />
            {sorted.slice(from, to).map((row, i) => {
              const index = from + i;
              const key = rowKey(row);
              const isSelected = selected !== undefined && selected !== null && key === selected;
              return (
                <TableRow
                  key={key}
                  id={`${id}-${index}`}
                  index={index}
                  row={row}
                  columns={columns as ReadonlyArray<Column<unknown>>}
                  pick={onSelect ? pick : undefined}
                  selected={isSelected}
                  active={index === cursor}
                />
              );
            })}
            <div style={{ height: (sorted.length - to) * rowHeight }} aria-hidden />
            {footer && (
              <div role="row" className={cx(s.row, s.foot)}>
                <Cells columns={columns} content={(c) => footer[c.key] ?? ""} />
              </div>
            )}
          </>
        )}
      </div>
    </div>
  );
}
