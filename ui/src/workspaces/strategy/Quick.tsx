import type { Provenance } from "@/api/types/Provenance";
import type { QuickResult } from "@/api/types/QuickResult";
import { EquityChart, IntervalPlot } from "@/charts";
import { errorText, KeyValue, SkeletonLines, Stat } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDuration, formatMoney, formatPercent, formatR } from "@/lib/format";
import type { Held } from "./live";
import s from "./Quick.module.css";
import { Empty, Failed } from "./States";

const pct = (v: number | null | undefined) => formatPercent(v == null ? null : v / 100);

/** One fast run over the chosen data. Good for finding mistakes, worthless as proof. */
export function Quick({ held, provenance, blocked, blank, zone }: { held: Held<QuickResult>; provenance: Provenance; blocked: boolean; blank: boolean; zone: string }) {
  const q = held.data;
  if (blocked && !q) return <Empty title="Nothing to run yet" reason={blank ? "Once there is a condition, its trades, expectancy and equity line appear here after every edit." : "The rules have a problem that has to be fixed first. The result appears here by itself."} />;
  if (held.error) return <Failed title="The quick run failed" detail={errorText(held.error)} onRetry={held.refetch} />;
  if (!q)
    return (
      <div className={s.wait}>
        <SkeletonLines lines={5} />
      </div>
    );
  const { stats } = q;
  if (stats.n === 0)
    return <Empty title="No trades" reason={q.signals === 0 ? "The rules never held on this data. Loosen one, or click a bar to see which rule stopped it." : `${q.signals} signals, but none became a closed trade. Check the order type and its expiry.`} />;
  const e = stats.expectancy_r;
  return (
    <div className={cx(s.root, (held.updating || blocked) && s.old)} aria-busy={held.updating}>
      <div className={s.figures}>
        <Stat
          label="Expectancy per trade"
          size="lg"
          value={e ? formatR(e.value) : "–"}
          loss={e ? e.value < 0 : false}
          sampleSize={stats.n}
          provenance={provenance}
          note={e ? <span>95% interval {formatR(e.low)} to {formatR(e.high)}</span> : <span>Too few trades for an interval</span>}
        />
        <KeyValue
          columns={2}
          items={[
            { label: "Traded", value: `${stats.n} of ${q.signals}` },
            { label: "Won", value: pct(stats.win_rate_pct) },
            { label: "Net", value: formatMoney(stats.net_micros, { decimals: 0 }) },
            { label: "Drawdown", value: pct(stats.max_drawdown_pct) },
            { label: "Profit factor", value: stats.profit_factor == null ? "–" : stats.profit_factor.toFixed(2) },
            { label: "Costs", value: formatMoney(stats.costs_micros, { decimals: 0 }) },
            { label: "Losses in a row", value: String(stats.max_consecutive_losses) },
            { label: "Average hold", value: formatDuration(stats.avg_hold_ms) },
          ]}
        />
      </div>
      <div className={s.curve}>
        <EquityChart label="Equity of the quick run" t={q.equity.map((p) => p.t)} equity={q.equity.map((p) => p.equity_micros / 1e6)} height={208} timezone={zone} />
        {e && <IntervalPlot label="Expectancy with its interval, R per trade" rows={[{ label: "All trades", estimate: e.value, low: e.low, high: e.high, n: e.n }]} unit="R per trade" />}
        {q.warnings.map((w) => (
          <p key={w} className={s.warning}>
            {w}
          </p>
        ))}
        {stats.assumptions.length > 0 && (
          <details className={s.assumed}>
            <summary>What this run assumes</summary>
            <ul>
              {stats.assumptions.map((a) => (
                <li key={a}>{a}</li>
              ))}
            </ul>
          </details>
        )}
      </div>
    </div>
  );
}
