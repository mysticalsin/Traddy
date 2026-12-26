import type { ReactNode } from "react";
import type { Estimate } from "@/api";
import { formatQuantity } from "@/lib/format";
import s from "./swarm.module.css";

/** Shares in a scorecard are percentages, 0 to 100. */
export const formatShare = (v: number) => `${Math.round(v)}%`;

export interface RateRow {
  name: ReactNode;
  key: string;
  estimate: Estimate | null | undefined;
  /** Shown in place of the figures when there is no estimate. */
  missing: string;
  extra?: string;
}

/** Shares from 0 to 100 percent with their intervals. The figures are the table; the scale beside them repeats them as a picture. */
export function Rates({ label, first, rows, extra }: { label: string; first: string; rows: readonly RateRow[]; extra?: string }) {
  return (
    <table className={`${s.rates} num`} aria-label={label}>
      <thead>
        <tr>
          <th scope="col">{first}</th>
          <th scope="col" className={s.scaleHead}>
            <span className="visually-hidden">Scale from 0 to 100 percent</span>
            <span aria-hidden>0</span>
            <span aria-hidden>50</span>
            <span aria-hidden>100%</span>
          </th>
          <th scope="col">Share</th>
          <th scope="col">95% interval</th>
          <th scope="col">n</th>
          {extra && <th scope="col">{extra}</th>}
        </tr>
      </thead>
      <tbody>
        {rows.map(({ key, name, estimate: e, missing, extra: more }) => (
          <tr key={key}>
            <th scope="row">{name}</th>
            {e ? (
              <>
                <td className={s.scaleCell} aria-hidden>
                  <div className={s.scale}>
                    <span className={s.interval} style={{ left: `${e.low}%`, width: `${Math.max(0, e.high - e.low)}%` }} />
                    <span className={s.point} style={{ left: `${e.value}%` }} />
                  </div>
                </td>
                <td className={s.share}>{formatShare(e.value)}</td>
                <td>
                  {formatShare(e.low)} to {formatShare(e.high)}
                </td>
                <td>{formatQuantity(e.n)}</td>
              </>
            ) : (
              <td colSpan={4} className={s.missing}>
                {missing}
              </td>
            )}
            {extra && <td>{more}</td>}
          </tr>
        ))}
      </tbody>
    </table>
  );
}
