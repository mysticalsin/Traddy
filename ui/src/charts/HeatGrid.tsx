import { fmtNum } from "./format.ts";
import { type ChartProps, Frame, frame, useActive } from "./Frame.tsx";
import { heatStyle } from "./heat.ts";

export interface HeatGridProps extends ChartProps {
  xLabel: string;
  yLabel: string;
  x: (number | string)[];
  y: (number | string)[];
  /** values[row][column], rows follow `y` from top to bottom. null means not tested. */
  values: (number | null)[][];
  /** What a cell measures, such as "Expectancy, R". */
  valueLabel: string;
  format?: (v: number) => string;
  /** Outline one cell, such as the chosen parameters. */
  marked?: { x: number; y: number; label: string };
  onSelect?: (column: number, row: number) => void;
}

/** A parameter sweep: one cell per pair of settings. Look for wide calm areas, not single bright cells. */
export function HeatGrid(p: HeatGridProps) {
  const { label, x, y, values, xLabel, yLabel, valueLabel, marked, onSelect } = p;
  const fmt = p.format ?? ((v: number) => fmtNum(v));
  const cols = x.length;
  const { active, keys, point, spoken } = useActive(cols * y.length, cols);
  const all = values.flat().filter((v): v is number => v != null);
  const gain = Math.max(0, ...all);
  const loss = Math.max(0, ...all.map((v) => -v));
  const rowH = Math.max(18, Math.min(34, p.height ? (p.height - 40) / Math.max(1, y.length) : 28));
  const height = y.length * rowH + 58;
  const left = 12 + Math.max(0, ...y.map((v) => String(v).length)) * 6.4;
  const val = (i: number) => values[Math.floor(i / cols)]?.[i % cols] ?? null;
  const say = (i: number) => `${xLabel}: ${x[i % cols]}. ${yLabel}: ${y[Math.floor(i / cols)]}`;
  const text = (i: number) => (val(i) == null ? "Not tested" : fmt(val(i)!));
  return (
    <Frame
      {...p}
      height={height}
      empty={all.length === 0 && "Run a sweep to see how the settings compare."}
      spoken={spoken && active != null ? `${say(active)}: ${text(active)}` : ""}
      legend={
        <>
          <span>{valueLabel}</span>
          {loss > 0 && <span><Scale values={[-1, -0.6, -0.3]} />{`${fmt(-loss)} to 0`}</span>}
          {gain > 0 && <span><Scale values={[0.1, 0.3, 0.5, 0.7, 1]} />{`0 to ${fmt(gain)}`}</span>}
          {marked && <span><i style={{ width: 11, height: 11, boxShadow: "inset 0 0 0 2px var(--ink)" }} />{marked.label}</span>}
        </>
      }
      table={() => ({ columns: [`${yLabel} / ${xLabel}`, ...x.map(String)], rows: y.map((r, j) => [r, ...x.map((_, i) => text(j * cols + i))]) })}
      tip={active == null ? null : (w) => ({ x: left + ((active % cols) + 0.5) * ((w - left) / cols), y: 18 + (Math.floor(active / cols) + 1) * rowH + 4, title: say(active), rows: [{ value: text(active), name: valueLabel, danger: (val(active) ?? 0) < 0 }] })}
    >
      {(w) => {
        const cw = (w - left) / cols;
        const fits = cw > Math.max(...all.map((v) => fmt(v).length)) * 6.4 + 6;
        const every = Math.ceil((Math.max(...x.map((v) => String(v).length)) * 6.4 + 8) / cw);
        return (
          <svg
            width={w} height={height} role="application" aria-label={`${label}. Arrow keys move between cells.`} {...keys} onPointerLeave={() => point(null)}
            onKeyDown={(e) => {
              if (e.key === "Enter" && active != null) onSelect?.(active % cols, Math.floor(active / cols));
              else keys.onKeyDown(e);
            }}
          >
            <text x={0} y={11}>{yLabel}</text>
            {y.map((v, j) => <text key={j} x={left - 8} y={18 + (j + 0.5) * rowH} dy="0.35em" textAnchor="end">{v}</text>)}
            {values.map((row, j) => row.map((v, i) => {
              const s = heatStyle(v ?? 0, gain, loss);
              const k = j * cols + i;
              return (
                <g key={k} onPointerEnter={() => point(k)} onClick={() => onSelect?.(i, j)} style={{ cursor: onSelect && "pointer" }}>
                  <rect x={left + i * cw + 1} y={18 + j * rowH + 1} width={cw - 2} height={rowH - 2} rx="2" style={{ fill: s.background === "transparent" ? "var(--surface)" : String(s.background), stroke: v == null ? "var(--line)" : active === k ? "var(--ink)" : "none", strokeWidth: active === k ? 2 : 1 }} />
                  {fits && v != null && <text x={left + (i + 0.5) * cw} y={18 + (j + 0.5) * rowH} dy="0.35em" textAnchor="middle" style={{ fill: s.color }}>{fmt(v)}</text>}
                </g>
              );
            }))}
            {marked && <rect x={left + marked.x * cw} y={18 + marked.y * rowH} width={cw} height={rowH} rx="3" fill="none" stroke="var(--surface)" strokeWidth="5" />}
            {marked && <rect x={left + marked.x * cw} y={18 + marked.y * rowH} width={cw} height={rowH} rx="3" fill="none" stroke="var(--ink)" strokeWidth="2" />}
            {x.map((v, i) => i % every === 0 && <text key={i} x={left + (i + 0.5) * cw} y={18 + y.length * rowH + 14} textAnchor="middle">{v}</text>)}
            <text className={frame.strong} x={w} y={height - 6} textAnchor="end" style={{ fontWeight: 400, fill: "var(--ink-2)" }}>{xLabel}</text>
          </svg>
        );
      }}
    </Frame>
  );
}

function Scale({ values }: { values: number[] }) {
  return <i style={{ display: "inline-flex", gap: 1 }} aria-hidden="true">{values.map((v) => <i key={v} style={{ width: 12, height: 10, ...heatStyle(v, 1, 1) }} />)}</i>;
}
