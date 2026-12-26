import { useState } from "react";
import type { SweepResult } from "@/api";
import { HeatGrid } from "@/charts";
import { KeyValue, Segmented, Select, Stat } from "@/kit";
import { cx } from "@/lib/cx";
import { formatMoney, formatPercent, formatQuantity, formatR } from "@/lib/format";
import { pct } from "./words";
import s from "./Report.module.css";

type Measure = "expectancy_r" | "net" | "n" | "validation_r";
const MEASURES = [
  { value: "expectancy_r", label: "R per trade" },
  { value: "net", label: "Net" },
  { value: "n", label: "Trades" },
  { value: "validation_r", label: "In validation" },
] as const;

const num = (v: number | undefined) => formatQuantity(v, 6);

/** Every combination that was tried on the training part. A good setting sits in a wide calm area; a lone bright cell
 *  is luck. Cells arrive with the last axis running fastest. */
export function SweepMap({ sweep }: { sweep: SweepResult }) {
  const { axes, cells } = sweep;
  const best = sweep.best ?? null;
  const [measure, setMeasure] = useState<Measure>("expectancy_r");
  const [picked, setPicked] = useState<number | null>(null);
  const place = (cell: number) => axes.map((_, k) => Math.floor(cell / axes.slice(k + 1).reduce((n, a) => n * a.values.length, 1)) % (axes[k]?.values.length ?? 1));
  const [slice, setSlice] = useState(() => (best !== null && axes.length === 3 ? (place(best)[2] ?? 0) : 0));

  // One axis lies along the top; two make the grid; a third is stepped through.
  const xAxis = axes.length === 1 ? axes[0] : axes[1];
  const yAxis = axes.length === 1 ? undefined : axes[0];
  const third = axes[2];
  if (!xAxis) return null;
  // Neighbours on screen must be neighbours in value, whatever order the values were listed in.
  const order = (v: readonly number[]) => v.map((_, i) => i).sort((a, b) => (v[a] ?? 0) - (v[b] ?? 0));
  const xs = order(xAxis.values);
  const ys = yAxis ? order(yAxis.values) : [0];
  const indexOf = (y: number, x: number) => (yAxis ? (y * xAxis.values.length + x) * (third?.values.length ?? 1) + (third ? slice : 0) : x);
  const value = (i: number): number | null => {
    const c = cells[i];
    if (!c) return null;
    return measure === "n" ? c.n : measure === "net" ? c.net_micros / 1e6 : (c[measure] ?? null);
  };
  const bestAt = best === null ? null : place(best);
  const marked =
    bestAt && (!third || bestAt[2] === slice)
      ? { x: xs.indexOf((axes.length === 1 ? bestAt[0] : bestAt[1]) ?? 0), y: yAxis ? ys.indexOf(bestAt[0] ?? 0) : 0, label: "Chosen on training data" }
      : undefined;
  const shown = picked ?? best;
  const cell = shown === null ? undefined : cells[shown];
  const support = sweep.neighbour_support_pct;
  return (
    <div className={s.sweep}>
      <div className={s.sweepMap}>
        <div className={s.sweepBar}>
          <Segmented size="sm" label="What the cells show" value={measure} onChange={setMeasure} options={MEASURES} />
          {third && (
            <label className={s.slice}>
              {third.label}
              <Select label={third.label} value={String(slice)} onChange={(v) => setSlice(Number(v))} options={order(third.values).map((i) => ({ value: String(i), label: num(third.values[i]) }))} />
            </label>
          )}
        </div>
        <HeatGrid
          label={`Sweep of ${axes.map((a) => a.label.toLowerCase()).join(" and ")} on the training part`}
          xLabel={xAxis.label}
          yLabel={yAxis?.label ?? ""}
          x={xs.map((i) => num(xAxis.values[i]))}
          y={yAxis ? ys.map((i) => num(yAxis.values[i])) : ["Result"]}
          values={ys.map((y) => xs.map((x) => value(indexOf(y, x))))}
          valueLabel={measure === "n" ? "Trades" : measure === "net" ? "Net after costs" : measure === "validation_r" ? "R per trade in validation, best ten only" : "R per trade in training"}
          format={measure === "n" ? (v) => String(v) : measure === "net" ? (v) => formatMoney(v * 1e6, { decimals: 0 }) : (v) => formatR(v).replace("R", "")}
          marked={marked}
          onSelect={(x, y) => setPicked(indexOf(ys[y] ?? 0, xs[x] ?? 0))}
          height={yAxis ? 340 : 110}
        />
        <p className={s.note}>{sweep.note}</p>
      </div>
      <div className={s.sweepSide}>
        <div className={s.sweepFigures}>
          <Stat
            size="sm"
            label={`Luck alone does this well, in ${sweep.trials.toLocaleString("en-US")} tries`}
            value={sweep.adjusted_p === null || sweep.adjusted_p === undefined ? "Not measured" : formatPercent(sweep.adjusted_p)}
            loss={(sweep.adjusted_p ?? 0) >= 0.05}
            note={"Of the time. Under 5% is needed (adjusted p)."}
          />
          <Stat
            size="sm"
            label="Neighbours that also make money"
            value={pct(support)}
            note={support === null || support === undefined ? "No neighbours to compare" : support < 50 ? "A lone peak. Treat it as luck." : "The result does not hang on one exact setting."}
          />
          <Stat size="sm" label="Sharpe ratio is more than luck" value={sweep.deflated_sharpe === null || sweep.deflated_sharpe === undefined ? "Not measured" : formatPercent(sweep.deflated_sharpe)} note="Probability after counting every try (deflated Sharpe)" />
        </div>
        {cell && (
          <div>
            <h3 className={s.sub}>{shown === best ? "Chosen combination" : "Selected combination"}</h3>
            <KeyValue
              items={[
                ...axes.map((a, k) => ({ label: a.label, value: num(cell.values[k]) })),
                { label: "Training", value: <span className={cx((cell.expectancy_r ?? 0) < 0 && s.loss)}>{`${formatR(cell.expectancy_r)}, n = ${cell.n}`}</span> },
                { label: "Validation", value: cell.validation_r === null || cell.validation_r === undefined ? "Best ten only" : <span className={cx(cell.validation_r < 0 && s.loss)}>{`${formatR(cell.validation_r)}${cell.validation_n ? `, n = ${cell.validation_n}` : ""}`}</span> },
                { label: "Net after costs", value: <span className={cx(cell.net_micros < 0 && s.loss)}>{formatMoney(cell.net_micros, { decimals: 0 })}</span> },
                { label: "Profit factor", value: formatQuantity(cell.profit_factor) },
                { label: "Deepest drawdown", value: pct(cell.max_drawdown_pct, 1) },
              ]}
            />
          </div>
        )}
      </div>
    </div>
  );
}
