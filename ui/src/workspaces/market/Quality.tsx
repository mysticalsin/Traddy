import type { BarGap } from "@/api/types/BarGap";
import type { DatasetMeta } from "@/api/types/DatasetMeta";
import type { QualityReport } from "@/api/types/QualityReport";
import { TF_LONG } from "@/desk/words";
import { type Column, DataTable } from "@/kit";
import { formatDateTime, formatDuration } from "@/lib/format";
import s from "./market.module.css";
import { count } from "./words";

const SAYS = {
  usable: "This data is good enough to test on.",
  degraded: "Usable with care. Results that fall into the holes below mean less.",
  rejected: "Too damaged to draw conclusions from. Import a better file.",
} as const;

function gapColumns(zone: string): ReadonlyArray<Column<BarGap>> {
  return [
    { key: "from", header: "Last bar before", width: 148, cell: (g) => formatDateTime(g.from, zone), value: (g) => g.from },
    { key: "long", header: "Hole", numeric: true, width: 76, cell: (g) => formatDuration(g.to - g.from), value: (g) => g.to - g.from },
    { key: "missing", header: "Missing", numeric: true, width: 76, cell: (g) => g.missing.toLocaleString("en-US"), value: (g) => g.missing },
  ];
}

/** The quality report in words, then the holes and spikes themselves. */
export function Quality({ report: q, meta, zone }: { report: QualityReport; meta: DatasetMeta; zone: string }) {
  const repaired = [
    q.duplicates_dropped > 0 && `${count(q.duplicates_dropped, "repeated row")} dropped`,
    q.out_of_order_fixed > 0 && `${count(q.out_of_order_fixed, "row")} put back in order`,
    q.invalid_dropped > 0 && `${count(q.invalid_dropped, "impossible row")} left out`,
  ].filter(Boolean);
  return (
    <div className={s.quality}>
      <p className={s.lead}>{SAYS[q.verdict]}</p>
      <p className="num">
        {q.bars.toLocaleString("en-US")} bars of {TF_LONG[meta.base_tf]}, {q.coverage_pct.toFixed(1)}% of the {q.expected_bars.toLocaleString("en-US")} the trading hours allow.
        {repaired.length > 0 && ` On import: ${repaired.join(", ")}.`}
      </p>
      {q.notes.length > 0 && (
        <ul className={s.plain}>
          {q.notes.map((n) => (
            <li key={n}>{n}</li>
          ))}
        </ul>
      )}
      {q.gaps.length > 0 && (
        <div>
          <h3 className={s.small}>{q.gaps.length === 1 ? "One unexpected hole" : `${q.gaps.length} unexpected holes, largest first`}</h3>
          <DataTable label="Unexpected holes" columns={gapColumns(zone)} rows={q.gaps} rowKey={(g) => String(g.from)} maxHeight={246} />
        </div>
      )}
      {q.spikes.length > 0 && (
        <div>
          <h3 className={s.small}>{q.spikes.length === 1 ? "One bar stands out" : `${q.spikes.length} bars stand out`}</h3>
          <ul className={`${s.plain} num`}>
            {q.spikes.slice(0, 8).map((x) => (
              <li key={x.at}>
                {formatDateTime(x.at, zone)}: {x.times_average.toFixed(1)} times the usual height of the bars around it.
              </li>
            ))}
            {q.spikes.length > 8 && <li>And {q.spikes.length - 8} more.</li>}
          </ul>
        </div>
      )}
    </div>
  );
}
