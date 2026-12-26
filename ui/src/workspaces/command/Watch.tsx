import type { Query } from "@/api";
import type { SessionMeta } from "@/api/types/SessionMeta";
import type { SessionView } from "@/api/types/SessionView";
import type { WatchRow } from "@/api/types/WatchRow";
import type { WaveState } from "@/api/types/WaveState";
import { Sparkline, WAVE_LABELS, WaveRail } from "@/charts";
import { Button, type Column, DataTable, Panel, panelState, ProvenanceTag } from "@/kit";
import { formatDateTime, formatPercent, formatPrice, MISSING } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useMedia } from "@/lib/hooks";
import s from "./command.module.css";

interface Line extends WatchRow {
  /** Prices later than the replay clock must not be seen. */
  hidden: boolean;
}

/** Rows as they may be shown: nothing later than the clock of a running replay, even before the session is read. */
function lines(rows: readonly WatchRow[], open: SessionMeta | undefined, session: SessionView | undefined): Line[] {
  if (open?.kind !== "replay" || open.status !== "active") return rows.map((r) => ({ ...r, hidden: false }));
  return rows.map((r) => {
    if (r.at <= open.clock) return { ...r, hidden: false };
    const m = session?.market;
    if (!m || r.dataset_id !== m.dataset_id) return { ...r, hidden: true };
    return { ...r, hidden: false, at: m.event_time, price: m.price, change_day_pct: m.change_day_pct, state: m.wave.state, direction: m.wave.direction, decision: m.decision, session: m.session.name, regime: m.volatility.regime, spark: [] };
  });
}

const WORD = { wait: "Wait", watch: "Watch", candidate: "Candidate", blocked: "Blocked" } as const;
const quiet = (text: string) => <span className={s.dim}>{text}</span>;

const NAME: Column<Line> = {
  key: "name",
  header: "Market",
  width: 160,
  cell: (r) => (
    <span className={s.market} title={r.name}>
      <strong>{r.instrument_id}</strong>
      <ProvenanceTag kind={r.provenance} />
    </span>
  ),
  value: (r) => r.instrument_id,
};
const PRICE: Column<Line> = { key: "price", header: "Price", numeric: true, width: 84, cell: (r) => (r.hidden ? MISSING : formatPrice(r.price, r.price_decimals)) };
const DAY: Column<Line> = {
  key: "day",
  header: "Day",
  numeric: true,
  width: 72,
  cell: (r) => (r.hidden || r.change_day_pct == null ? MISSING : <span className={r.change_day_pct < 0 ? s.loss : undefined}>{formatPercent(r.change_day_pct / 100, 2, true)}</span>),
  value: (r) => (r.hidden ? null : (r.change_day_pct ?? null)),
};
const LINE: Column<Line> = {
  key: "line",
  header: "Last 48 bars",
  width: 104,
  grow: 0,
  cell: (r) => (r.hidden || r.spark.length < 2 ? quiet(MISSING) : <Sparkline values={r.spark} width={86} height={22} label={`Last ${r.spark.length} closes, now ${formatPrice(r.price, r.price_decimals)}`} />),
};
const WAVE: Column<Line> = {
  key: "wave",
  header: "Wave",
  width: 300,
  cell: (r) =>
    r.hidden ? (
      quiet("Hidden until the replay gets there")
    ) : (
      <div className={s.wave}>
        <WaveRail size="compact" label={`Wave state of ${r.instrument_id}`} state={r.state} direction={r.direction ?? null} />
      </div>
    ),
};
const WAVE_SHORT: Column<Line> = {
  key: "wave",
  header: "Wave",
  width: 168,
  cell: (r) => (r.hidden ? quiet("Hidden in replay") : waveWords(r.state, r.direction)),
};
const DECISION: Column<Line> = {
  key: "decision",
  header: "Decision",
  width: 88,
  grow: 0,
  cell: (r) => (r.hidden ? quiet(MISSING) : <strong className={r.decision.word === "wait" ? s.calm : r.decision.word === "blocked" ? s.loss : undefined} title={r.decision.headline}>{WORD[r.decision.word]}</strong>),
  value: (r) => (r.hidden ? null : ["candidate", "watch", "wait", "blocked"].indexOf(r.decision.word)),
};
const waveWords = (state: WaveState, way?: "long" | "short" | null) => `${WAVE_LABELS[state]}${way ? `, ${way === "long" ? "up" : "down"}` : ""}`;

const WIDE = [NAME, PRICE, DAY, LINE, WAVE, DECISION];
const MIDDLE = [NAME, PRICE, DAY, WAVE_SHORT, DECISION];
const NARROW = [{ ...NAME, width: 88, cell: (r: Line) => <strong>{r.instrument_id}</strong> }, PRICE, DAY, { ...DECISION, width: 84 }];

export function Watch({ query, open, session, zone }: { query: Query<WatchRow[]>; open?: SessionMeta; session?: SessionView; zone: string }) {
  const phone = useMedia("(max-width: 720px)");
  const roomy = useMedia("(min-width: 1360px)");
  const rows = query.data ? lines(query.data, open, session) : [];
  const seen = rows.filter((r) => !r.hidden);
  const newest = seen.length > 0 ? Math.max(...seen.map((r) => r.at)) : null;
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
      footer={newest !== null && <span className="num">Newest price from {formatDateTime(newest, zone)}</span>}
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
