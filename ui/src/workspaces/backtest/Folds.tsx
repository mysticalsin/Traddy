import type { ExperimentReport, SegmentResult } from "@/api";
import { cx } from "@/lib/cx";
import { formatDate, formatMoney, formatR, MISSING } from "@/lib/format";
import { IntervalBar, scaleOf } from "./IntervalBar";
import { span } from "./words";
import t from "./Tables.module.css";

/** Each fold on one time axis: the thin line is where it trained, the block is where it was tested. */
export function Folds({ report, zone }: { report: ExperimentReport; zone: string }) {
  const folds = new Map<string, { train?: SegmentResult; test?: SegmentResult }>();
  for (const x of report.walk_forward) {
    const [, n = "", part] = x.name.split(" ");
    folds.set(n, { ...folds.get(n), [part === "test" ? "test" : "train"]: x });
  }
  const rows = [...folds.entries()];
  const total = report.walk_forward_total;
  const from = Math.min(...report.walk_forward.map((x) => x.from), report.segments[0]?.from ?? Infinity);
  const to = Math.max(...report.walk_forward.map((x) => x.to));
  const scale = scaleOf([total?.expectancy_r, ...rows.map(([, f]) => f.test?.stats.expectancy_r)]);
  const at = (v: number) => `${((v - from) / (to - from || 1)) * 100}%`;
  const trained = rows.some(([, f]) => f.train);
  return (
    <div className={t.scroll} tabIndex={0} role="region" aria-label="Walk-forward folds">
      <table className={t.table}>
        <thead>
          <tr>
            <th scope="col">Fold</th>
            <th scope="col" className={t.wide}>
              {formatDate(from, zone)} to {formatDate(to, zone)}
            </th>
            {trained && (
              <th scope="col" className={t.right}>
                In training
              </th>
            )}
            <th scope="col" className={t.right}>
              In the test
            </th>
            <th scope="col" className={t.glyph}>
              95% interval
            </th>
            <th scope="col" className={t.right}>
              n
            </th>
            <th scope="col" className={t.right}>
              Net
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map(([n, f]) => {
            const r = f.test?.stats.expectancy_r;
            return (
              <tr key={n}>
                <th scope="row">{n}</th>
                <td>
                  <span className={t.lane}>
                    {f.train && <i className={t.trainLine} style={{ left: at(f.train.from), width: `calc(${at(f.train.to)} - ${at(f.train.from)})` }} />}
                    {f.test && (
                      <i
                        className={cx(t.testBlock, f.test.stats.net_micros < 0 && t.lossBlock)}
                        style={{ left: at(f.test.from), width: `calc(${at(f.test.to)} - ${at(f.test.from)})` }}
                        title={`Tested ${formatDate(f.test.from, zone)} to ${formatDate(f.test.to, zone)}`}
                      />
                    )}
                  </span>
                </td>
                {trained && <td className={cx(t.right, t.muted)}>{formatR(f.train?.stats.expectancy_r?.value)}</td>}
                <td className={cx(t.right, r && r.value < 0 && t.loss)}>{formatR(r?.value)}</td>
                <td>
                  <IntervalBar estimate={r} scale={scale} />
                </td>
                <td className={t.right}>{f.test?.stats.n ?? MISSING}</td>
                <td className={cx(t.right, (f.test?.stats.net_micros ?? 0) < 0 && t.loss)}>{formatMoney(f.test?.stats.net_micros, { decimals: 0 })}</td>
              </tr>
            );
          })}
        </tbody>
        {total && (
          <tfoot>
            <tr>
              <th scope="row">All</th>
              <td className={t.muted}>{total.expectancy_r ? `Joined tests: ${span(total.expectancy_r)}` : "Joined tests"}</td>
              {trained && <td />}
              <td className={cx(t.right, (total.expectancy_r?.value ?? 0) < 0 && t.loss)}>{formatR(total.expectancy_r?.value)}</td>
              <td>
                <IntervalBar estimate={total.expectancy_r} scale={scale} />
              </td>
              <td className={t.right}>{total.n}</td>
              <td className={cx(t.right, total.net_micros < 0 && t.loss)}>{formatMoney(total.net_micros, { decimals: 0 })}</td>
            </tr>
          </tfoot>
        )}
      </table>
    </div>
  );
}
