import { useMemo } from "react";
import type { Bucket } from "@/api/types/Bucket";
import type { JournalReport } from "@/api/types/JournalReport";
import type { SessionName } from "@/api/types/SessionName";
import type { TradeSource } from "@/api/types/TradeSource";
import { type Column, DataTable, EmptyState, Panel, Select, type Sort } from "@/kit";
import { formatPercent } from "@/lib/format";
import { useStored } from "@/lib/storage";
import type { View } from "../model";
import { domain, Interval, Money, R, useJournal } from "../shared";
import { whole } from "../words";
import s from "./Overview.module.css";

type By = "session" | "setup" | "weekday" | "hour" | "instrument" | "tag" | "mistake" | "playbook" | "source";
interface Cut {
  label: string;
  head: string;
  rows: (r: JournalReport) => Bucket[];
  /** The filter that shows the same trades. The engine has none for clock times. */
  narrow?: (key: string) => Partial<View>;
  sort?: Sort;
}
const best: Sort = { key: "net", dir: "desc" };
const CUTS: Record<By, Cut> = {
  session: { label: "Session", head: "Session", rows: (r) => r.by_market_session, narrow: (k) => ({ sessions: [k as SessionName] }), sort: best },
  setup: { label: "Setup", head: "Setup", rows: (r) => r.by_setup, narrow: (k) => ({ setups: [k] }), sort: best },
  weekday: { label: "Weekday", head: "Weekday of entry", rows: (r) => r.by_weekday },
  hour: { label: "Hour", head: "Hour of entry", rows: (r) => r.by_hour },
  instrument: { label: "Market", head: "Market", rows: (r) => r.by_instrument, narrow: (k) => ({ instruments: [k] }), sort: best },
  tag: { label: "Tag", head: "Tag", rows: (r) => r.by_tag, narrow: (k) => ({ tags: [k] }), sort: best },
  mistake: { label: "Mistake", head: "Mistake", rows: (r) => r.by_mistake, narrow: (k) => ({ mistakes: [k] }), sort: { key: "net", dir: "asc" } },
  playbook: { label: "Playbook", head: "Playbook", rows: (r) => r.by_playbook, narrow: (k) => ({ playbooks: [k] }), sort: best },
  source: { label: "Source", head: "Source", rows: (r) => r.sources, narrow: (k) => ({ sources: [k as TradeSource] }), sort: best },
};

/** One way of cutting the trades at a time, so no accidental pattern is found by looking at all of them at once. */
export function Breakdown({ report }: { report: JournalReport }) {
  const { showTrades } = useJournal();
  const [by, setBy] = useStored<By>("journal:breakdown", "session");
  const cut = CUTS[by] ?? CUTS.session;
  const rows = cut.rows(report);
  const columns = useMemo((): Column<Bucket>[] => {
    const [from, to] = domain(rows.map((r) => r.expectancy_r));
    return [
      { key: "label", header: cut.head, width: 132, cell: (b) => <span className={s.name}>{b.label}</span>, value: (b) => (cut.sort ? b.label : b.key) },
      { key: "n", header: "Trades", numeric: true, width: 74, cell: (b) => whole(b.n), value: (b) => b.n },
      { key: "win", header: "Win rate", numeric: true, width: 84, cell: (b) => (b.win_rate_pct === null || b.win_rate_pct === undefined ? "–" : formatPercent(b.win_rate_pct / 100, 0)), value: (b) => b.win_rate_pct ?? null },
      { key: "net", header: "Net", numeric: true, width: 104, cell: (b) => <Money micros={b.net_micros} decimals={0} />, value: (b) => b.net_micros },
      { key: "r", header: "Average R", numeric: true, width: 92, cell: (b) => <R value={b.expectancy_r?.value} />, value: (b) => b.expectancy_r?.value ?? null },
      {
        key: "range",
        header: "95% interval, zero marked",
        width: 150,
        cell: (b) =>
          b.expectancy_r ? (
            <span className={s.gauge} title={`${b.expectancy_r.low.toFixed(2)}R to ${b.expectancy_r.high.toFixed(2)}R, n = ${b.expectancy_r.n}`}>
              <span className="visually-hidden">
                {b.expectancy_r.low.toFixed(2)} to {b.expectancy_r.high.toFixed(2)} R
              </span>
              <Interval {...b.expectancy_r} from={from} to={to} />
            </span>
          ) : (
            <span className={s.dim}>No R</span>
          ),
      },
    ];
  }, [rows, cut]);

  return (
    <Panel
      title="Where it comes from"
      flush
      actions={<Select label="Break down by" value={by} onChange={setBy} options={Object.entries(CUTS).map(([value, c]) => ({ value: value as By, label: `By ${c.label.toLowerCase()}` }))} />}
      footer={
        cut.narrow
          ? "Choose a row to see its trades. A hollow mark means the interval includes zero."
          : "Hours and weekdays are New York time. A hollow mark means the interval includes zero."
      }
    >
      <DataTable
        key={by}
        label={`Results by ${cut.label.toLowerCase()}`}
        columns={columns}
        rows={rows}
        rowKey={(b) => b.key}
        initialSort={cut.sort}
        onSelect={cut.narrow && ((b) => showTrades(cut.narrow?.(b.key)))}
        maxHeight={352}
        empty={<EmptyState title={`No ${cut.label.toLowerCase()} on these trades`} reason={`Add one in a trade's review, and its results appear here.`} />}
      />
    </Panel>
  );
}
