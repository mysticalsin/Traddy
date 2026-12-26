import { CaretLeft } from "@phosphor-icons/react/CaretLeft";
import { CaretRight } from "@phosphor-icons/react/CaretRight";
import type { CSSProperties } from "react";
import type { DatasetMeta } from "@/api/types/DatasetMeta";
import type { RuleTrace } from "@/api/types/RuleTrace";
import type { SideFilter } from "@/api/types/SideFilter";
import type { TraceReport } from "@/api/types/TraceReport";
import { Button, DateTimeInput, EmptyState, ErrorState, errorText, IconButton, SkeletonLines, StatusWord } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDateTime, formatPrice } from "@/lib/format";
import type { Held } from "./live";
import s from "./Why.module.css";
import { Empty } from "./States";

/** Every rule at one bar: whether it held and the numbers behind the answer, long beside short. */
export function Why({
  held,
  side,
  at,
  step,
  zone,
  dataset,
  decimals,
  blocked,
  onAsk,
}: {
  held: Held<TraceReport[]>;
  side: SideFilter;
  at: number | null;
  step: number;
  zone: string;
  dataset: DatasetMeta;
  decimals: number;
  blocked: boolean;
  onAsk: (at: number) => void;
}) {
  if (at === null)
    return (
      <Empty
        title="Pick a bar"
        reason="Click any bar on the chart, or move along it with the arrow keys and press Enter. Each rule then says whether it held, and why."
        action={<Button onClick={() => onAsk(dataset.to)}>Ask about the last bar</Button>}
      />
    );
  const reports = held.data?.filter((r) => side === "both" || r.direction === side);
  const fired = reports?.find((r) => r.fired);
  const seen = reports?.[0]?.at ?? at;
  return (
    <div className={s.root}>
      <div className={s.head}>
        <div className={cx(s.verdict, held.updating && s.old)} role="status">
          {reports && (
            <StatusWord
              size="sm"
              word={fired ? (fired.direction === "long" ? "Long fired" : "Short fired") : "No trade"}
              reason={
                fired?.signal
                  ? `Entry ${formatPrice(fired.signal.entry, decimals)}, stop ${formatPrice(fired.signal.stop, decimals)}, target ${formatPrice(fired.signal.target, decimals)}.`
                  : missed(reports)
              }
            />
          )}
        </div>
        <div className={s.when}>
          <IconButton size="sm" label="Bar before" icon={<CaretLeft size={14} />} disabled={at - step < dataset.from + step} onClick={() => onAsk(at - step)} />
          <DateTimeInput label="Close time of the bar" value={at} zone={zone} onChange={(ms) => ms !== null && ms > dataset.from && ms <= dataset.to && onAsk(ms)} />
          <IconButton size="sm" label="Bar after" icon={<CaretRight size={14} />} disabled={at + step > dataset.to} onClick={() => onAsk(at + step)} />
        </div>
      </div>
      {held.error ? (
        <ErrorState title="This bar could not be explained" detail={errorText(held.error)} onRetry={held.refetch} />
      ) : blocked && !reports ? (
        <EmptyState title="Nothing to explain yet" reason="Fix the problem in the rules first. The answer for this bar appears here by itself." />
      ) : !reports ? (
        <SkeletonLines lines={5} />
      ) : (
        <>
          <table className={cx(s.table, held.updating && s.old)} aria-busy={held.updating}>
            <caption className="visually-hidden">Rules at the close of {formatDateTime(seen, zone)}</caption>
            <thead>
              <tr>
                {reports.map((r) => (
                  <th key={r.direction} scope="col">
                    {r.direction === "long" ? "Long" : "Short"}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {(reports[0]?.rules ?? []).map((row, i, all) =>
                // A group of one rule reads like that rule and says nothing more.
                all[i + 1]?.label === row.label && all[i + 1]!.depth > row.depth ? null : (
                  <tr key={row.rule_id}>
                    {reports.map((r) => (
                      <td key={r.direction}>{r.rules[i] && <Cell rule={r.rules[i]} />}</td>
                    ))}
                  </tr>
                ),
              )}
            </tbody>
          </table>
          {seen !== at && !held.updating && <p className={s.note}>The last bar closed by then ended at {formatDateTime(seen, zone)}.</p>}
        </>
      )}
    </div>
  );
}

function Cell({ rule }: { rule: RuleTrace }) {
  return (
    <div className={cx(s.cell, rule.pass && s.held)} style={{ "--depth": rule.depth } as CSSProperties}>
      <span className={s.mark}>{rule.pass ? "held" : "no"}</span>
      <div>
        <p className={s.label}>{rule.label}</p>
        <p className={cx(s.observed, "num")}>{rule.observed}</p>
      </div>
    </div>
  );
}

/** The direction that came closest, and what it lacked. Read off the engine's answers, not worked out again. */
function missed(reports: readonly TraceReport[]): string {
  const lacks = reports.map((r) => ({ r, not: r.rules.filter((x) => x.depth === 1 && !x.pass) }));
  if (reports.some((r) => r.rules[0]?.pass)) return "The rules held, yet no signal came of it: either both directions held at once, or a stop or target could not be placed.";
  const near = lacks.sort((a, b) => a.not.length - b.not.length)[0];
  if (!near || near.not.length === 0) return "The rules did not hold.";
  const side = near.r.direction === "long" ? "long" : "short";
  return near.not.length === 1 ? `Closest was ${side}: only one condition did not hold.` : `Closest was ${side}: ${near.not.length} conditions did not hold.`;
}
