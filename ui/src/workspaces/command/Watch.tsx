import type { Query } from "@/api";
import type { WatchRow } from "@/api/types/WatchRow";
import type { WaveState } from "@/api/types/WaveState";
import { Sparkline, WAVE_LABELS, WaveRail } from "@/charts";
import { Button, type Column, DataTable, Panel, panelState, ProvenanceTag } from "@/kit";
import { formatDateTime, formatPercent, formatPrice, MISSING } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useMedia } from "@/lib/hooks";
import s from "./command.module.css";

const WORD = { wait: "Wait", watch: "Watch", candidate: "Candidate", blocked: "Blocked" } as const;
const quiet = (text: string) => <span className={s.dim}>{text}</span>;

const NAME: Column<WatchRow> = {
  key: "name",
  header: "Market",
  width: 148,
  cell: (r) => (
    <span className={s.market} title={r.name}>
      <strong>{r.instrument_id}</strong>
      <ProvenanceTag kind={r.provenance} />
    </span>
  ),
  value: (r) => r.instrument_id,
};
const PRICE: Column<WatchRow> = { key: "price", header: "Price", numeric: true, width: 84, cell: (r) => formatPrice(r.price, r.price_decimals) };
const DAY: Column<WatchRow> = {
  key: "day",
  header: "Day",
  numeric: true,
  width: 72,
  cell: (r) => (r.change_day_pct == null ? MISSING : <span className={r.change_day_pct < 0 ? s.loss : undefined}>{formatPercent(r.change_day_pct / 100, 2, true)}</span>),
  value: (r) => r.change_day_pct ?? null,
};
const LINE: Column<WatchRow> = {
  key: "line",
  header: "Last 48 bars",
  width: 104,
  grow: 0,
  cell: (r) => (r.spark.length < 2 ? quiet(MISSING) : <Sparkline values={r.spark} width={86} height={22} label={`Last ${r.spark.length} closes, now ${formatPrice(r.price, r.price_decimals)}`} />),
};
const WAVE: Column<WatchRow> = {
  key: "wave",
  header: "Wave",
  // The rail, and beside it the longest state with its direction: "Continuation pending, Down".
  width: 312,
  cell: (r) => (
    <div className={s.wave}>
      <WaveRail size="compact" label={`Wave state of ${r.instrument_id}`} state={r.state} direction={r.direction ?? null} />
    </div>
  ),
};
const WAVE_SHORT: Column<WatchRow> = {
  key: "wave",
  header: "Wave",
  width: 168,
  cell: (r) => waveWords(r.state, r.direction),
};
const DECISION: Column<WatchRow> = {
  key: "decision",
  header: "Decision",
  width: 88,
  grow: 0,
  cell: (r) => <strong className={r.decision.word === "wait" ? s.calm : r.decision.word === "blocked" ? s.loss : undefined} title={r.decision.headline}>{WORD[r.decision.word]}</strong>,
  value: (r) => ["candidate", "watch", "wait", "blocked"].indexOf(r.decision.word),
};
const waveWords = (state: WaveState, way?: "long" | "short" | null) => `${WAVE_LABELS[state]}${way ? `, ${way === "long" ? "up" : "down"}` : ""}`;

const WIDE = [NAME, PRICE, DAY, LINE, WAVE, DECISION];
const MIDDLE = [NAME, PRICE, DAY, WAVE_SHORT, DECISION];
const NARROW = [{ ...NAME, width: 88, cell: (r: WatchRow) => <strong>{r.instrument_id}</strong> }, PRICE, DAY, { ...DECISION, width: 84 }];

interface WatchProps {
  query: Query<WatchRow[]>;
  /** The dataset a running replay is on. */
  replayed?: string;
  zone: string;
}

export function Watch({ query, replayed, zone }: WatchProps) {
  const phone = useMedia("(max-width: 720px)");
  const roomy = useMedia("(min-width: 1360px)");
  const rows = query.data ?? [];
  const held = rows.find((r) => r.dataset_id === replayed);
  const ends = rows.filter((r) => r !== held).map((r) => r.at);
  const newest = ends.length > 0 ? Math.max(...ends) : null;
  const made = phone && rows.length > 0 && rows.every((r) => r.provenance === "synthetic");
  return (
    <Panel
      title="Watch list"
      count={query.data?.length}
      tag={made ? <ProvenanceTag kind="synthetic" /> : undefined}
      flush
      actions={
        <Button size="sm" variant="quiet" onClick={() => openWith("market", { tab: "data" })}>
          All market data
        </Button>
      }
      footer={
        rows.length > 0 && (
          <span className="num">
            {held && `${held.instrument_id} stands at the clock of the replay. `}
            {newest !== null && `${held ? "The newest of the others is" : "Newest price"} from ${formatDateTime(newest, zone)}.`}
          </span>
        )
      }
      state={panelState(query, {
        failed: "The watch list could not be read",
        lines: 5,
        isEmpty: (d) => d.length === 0,
        empty: { title: "No markets yet", reason: "Each stored market gets a line here with its price, wave and decision.", action: <Button onClick={() => openWith("market", { tab: "data", action: "import" })}>Import a price file</Button> },
      })}
    >
      <DataTable label="Watch list" columns={phone ? NARROW : roomy ? WIDE : MIDDLE} rows={rows} rowKey={(r) => r.dataset_id} onSelect={(r) => openWith("market", { tab: "data", datasetId: r.dataset_id })} />
    </Panel>
  );
}
