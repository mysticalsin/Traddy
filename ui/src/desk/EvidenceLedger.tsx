import type { EvidenceItem, EvidenceMatrix } from "@/api";
import { cx } from "@/lib/cx";
import s from "./EvidenceLedger.module.css";
import { GROUP } from "./words";

function Side({ item }: { item: EvidenceItem }) {
  return (
    <>
      {item.summary}
      <span className={s.gauge} aria-hidden>
        {[1, 2, 3, 4, 5].map((n) => (
          <i key={n} data-on={item.strength >= n / 5 - 0.1 || undefined} />
        ))}
      </span>
      <span className="visually-hidden">Strength {Math.round(item.strength * 100)} of 100.</span>
    </>
  );
}

/** For and against, one row per independent group, always all six. A group that says nothing either way spans both. */
export function EvidenceLedger({ evidence }: { evidence: EvidenceMatrix }) {
  const { items, supports, opposes, missing } = evidence;
  return (
    <table className={s.table} aria-label="Evidence for and against">
      <thead>
        <tr className="num">
          <th scope="col">{missing > 0 ? <span className={s.warn}>{missing} missing</span> : `${items.length} groups`}</th>
          <th scope="col">
            For <b>{supports}</b>
          </th>
          <th scope="col">
            Against <b>{opposes}</b>
          </th>
        </tr>
      </thead>
      <tbody>
        {items.map((e) => (
          <tr key={e.group}>
            <th scope="row">{GROUP[e.group]}</th>
            {e.verdict === "supports" || e.verdict === "opposes" ? (
              <>
                <td className={s.side}>{e.verdict === "supports" ? <Side item={e} /> : <span className="visually-hidden">Nothing</span>}</td>
                <td className={s.side}>{e.verdict === "opposes" ? <Side item={e} /> : <span className="visually-hidden">Nothing</span>}</td>
              </>
            ) : (
              <td colSpan={2} className={cx(s.none, e.verdict === "missing" && s.warn)}>
                {e.verdict === "missing" && <b>{e.mandatory ? "Missing, and required. " : "Missing. "}</b>}
                {e.summary}
              </td>
            )}
          </tr>
        ))}
      </tbody>
    </table>
  );
}
