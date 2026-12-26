import type { Bucket, Estimate, PerfStats, VariantResult } from "@/api";
import { cx } from "@/lib/cx";
import { formatMoney, formatR } from "@/lib/format";
import { IntervalBar, scaleOf } from "./IntervalBar";
import { pct, span } from "./words";
import t from "./Tables.module.css";

const Loss = ({ v, children }: { v: number | null | undefined; children: string }) => <span className={cx(v !== null && v !== undefined && v < 0 && t.loss)}>{children}</span>;

/** Other versions of the same run next to the one that was registered. `read` puts the difference into words. */
export function Variants({ label, head, base, rows, read }: { label: string; head: string; base: PerfStats | null; rows: readonly VariantResult[]; read: (v: VariantResult) => { text: string; bad?: boolean } }) {
  const scale = scaleOf(rows.map((r) => r.delta_r));
  return (
    <div className={t.scroll} tabIndex={0} role="region" aria-label={label}>
      <table className={t.table}>
        <thead>
          <tr>
            <th scope="col" className={t.what}>
              {head}
            </th>
            <th scope="col" className={t.right}>
              Per trade
            </th>
            <th scope="col" className={cx(t.right, t.optional)}>
              n
            </th>
            <th scope="col" className={cx(t.right, t.optional)}>
              Net
            </th>
            <th scope="col" className={t.glyph}>
              Difference, R
            </th>
            <th scope="col">What it says</th>
          </tr>
        </thead>
        <tbody>
          {base && (
            <tr className={t.baseRow}>
              <th scope="row">The strategy as registered</th>
              <td className={t.right}>
                <Loss v={base.expectancy_r?.value}>{formatR(base.expectancy_r?.value)}</Loss>
              </td>
              <td className={cx(t.right, t.optional)}>{base.n.toLocaleString("en-US")}</td>
              <td className={cx(t.right, t.optional)}>
                <Loss v={base.net_micros}>{formatMoney(base.net_micros, { decimals: 0 })}</Loss>
              </td>
              <td>
                <IntervalBar estimate={null} scale={scale} />
              </td>
              <td className={t.muted}>Training and validation together</td>
            </tr>
          )}
          {rows.map((r) => {
            const says = read(r);
            return (
              <tr key={r.name}>
                <th scope="row">
                  {r.name}
                  <small>{r.detail}</small>
                </th>
                <td className={t.right}>
                  <Loss v={r.stats.expectancy_r?.value}>{formatR(r.stats.expectancy_r?.value)}</Loss>
                </td>
                <td className={cx(t.right, t.optional)}>{r.stats.n.toLocaleString("en-US")}</td>
                <td className={cx(t.right, t.optional)}>
                  <Loss v={r.stats.net_micros}>{formatMoney(r.stats.net_micros, { decimals: 0 })}</Loss>
                </td>
                <td title={r.delta_r ? `${formatR(r.delta_r.value)}, 95 percent interval ${span(r.delta_r)}` : undefined}>
                  <IntervalBar estimate={r.delta_r} scale={scale} />
                  {r.delta_r && <span className="visually-hidden">{`${formatR(r.delta_r.value)}, interval ${span(r.delta_r)}`}</span>}
                </td>
                <td className={says.bad ? t.loss : undefined}>{says.text}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

const against = (d: Estimate | null | undefined, words: { below: string; above: string; same: string }) =>
  !d ? "Too few trades to compare" : d.high < 0 ? words.below : d.low > 0 ? words.above : words.same;

export const readAblation = (v: VariantResult) => ({
  text: against(v.delta_r, { below: "Worse without it. The rule earns its place.", above: "Better without it. The rule costs money.", same: "No measurable difference" }),
  bad: Boolean(v.delta_r && v.delta_r.low > 0),
});
export const readBaseline = (v: VariantResult) => ({
  text: v.stats.n === 0 ? (v.name === "No trades" ? "What doing nothing earns" : "It made no trades") : against(v.delta_r, { below: "The strategy beats it", above: "It beats the strategy", same: "Cannot be told apart from the strategy" }),
  bad: Boolean(v.stats.n && v.delta_r && v.delta_r.low > 0),
});
export const readStress = (v: VariantResult) => {
  const r = v.stats.expectancy_r?.value;
  if (r === undefined) return { text: "No trades left" };
  return r > 0 && v.stats.net_micros > 0 ? { text: "Still makes money" } : { text: "Loses money", bad: true };
};

/** One way of cutting the trades, with an interval for each group. */
export function Buckets({ label, head, rows, short }: { label: string; head: string; rows: readonly Bucket[]; short?: boolean }) {
  const scale = scaleOf(rows.map((r) => r.expectancy_r));
  return (
    <div className={cx(t.scroll, short && t.tall)} tabIndex={0} role="region" aria-label={label}>
      <table className={t.table}>
        <thead>
          <tr>
            <th scope="col">{head}</th>
            <th scope="col" className={t.glyph}>
              Per trade, 95% interval
            </th>
            <th scope="col" className={t.right}>
              R
            </th>
            <th scope="col" className={t.right}>
              Won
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
          {rows.map((r) => (
            <tr key={r.key}>
              <th scope="row">{r.label}</th>
              <td title={r.expectancy_r ? span(r.expectancy_r) : undefined}>
                <IntervalBar estimate={r.expectancy_r} scale={scale} />
                {r.expectancy_r && <span className="visually-hidden">{span(r.expectancy_r)}</span>}
              </td>
              <td className={t.right}>
                <Loss v={r.expectancy_r?.value}>{formatR(r.expectancy_r?.value)}</Loss>
              </td>
              <td className={t.right}>{pct(r.win_rate_pct)}</td>
              <td className={t.right}>{r.n.toLocaleString("en-US")}</td>
              <td className={t.right}>
                <Loss v={r.net_micros}>{formatMoney(r.net_micros, { decimals: 0 })}</Loss>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
