import { Plus } from "@phosphor-icons/react/Plus";
import { useState } from "react";
import { type SessionMeta, useQuery } from "@/api";
import { Button, type Column, DataTable, errorText, Panel, panelState, ProvenanceTag, Tag } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatDateTime, formatMoney, formatPercent, formatR } from "@/lib/format";
import { useHotkeys } from "@/lib/hotkeys";
import { useDisplayZone } from "@/shell/status";
import { useNames } from "../lookups";
import { isHidden, STATUS_WORDS } from "../words";
import { Lead } from "./Lead";
import { useResults } from "./results";
import s from "./Sessions.module.css";

/** Every paper session. The chosen one is set out above the table with everything that can be done to it. */
export function Sessions({ onOpen, onNew }: { onOpen: (id: string) => void; onNew: () => void }) {
  const zone = useDisplayZone();
  const sessions = useQuery("session.list", {});
  const results = useResults();
  const names = useNames();
  const [chosen, setChosen] = useState<string>();
  useHotkeys([{ combo: "n", label: "Start a replay", group: "Replay", run: onNew }]);

  const all = sessions.data ?? [];
  const current = all.find((x) => x.id === chosen) ?? all.find((x) => x.status === "active" && x.kind === "replay") ?? all[0];
  const share = (m: SessionMeta) => (m.bars_total ? m.bars_done / m.bars_total : null);

  const columns: Column<SessionMeta>[] = [
    { key: "name", header: "Session", width: 160, grow: 2, cell: (m) => m.name, value: (m) => m.name },
    { key: "market", header: "Market", width: 80, cell: (m) => (isHidden(m) ? "Hidden" : names.market(m.instrument_id)), value: (m) => (isHidden(m) ? null : names.market(m.instrument_id)) },
    { key: "data", header: "Data", width: 88, grow: 0, cell: (m) => <ProvenanceTag kind={m.provenance} /> },
    { key: "period", header: "Period", width: 184, cell: (m) => period(m, zone), value: (m) => (isHidden(m) ? null : m.start_at) },
    { key: "status", header: "State", width: 80, grow: 0, cell: (m) => (m.status === "halted" ? <Tag tone="danger">Halted</Tag> : STATUS_WORDS[m.status]), value: (m) => m.status },
    { key: "done", header: "Replayed", numeric: true, width: 84, cell: (m) => (m.kind === "live" ? "Live" : share(m) === null ? `${m.bars_done.toLocaleString("en-US")} bars` : formatPercent(share(m), 0)), value: share },
    { key: "trades", header: "Trades", numeric: true, width: 72, cell: (m) => (results.ready ? results.of(m.id).trades : "–"), value: (m) => results.of(m.id).trades },
    { key: "net", header: "Result", numeric: true, width: 112, cell: (m) => <Net ready={results.ready} result={results.of(m.id)} />, value: (m) => (results.of(m.id).trades ? results.of(m.id).netMicros : null) },
    { key: "r", header: "R", numeric: true, width: 72, cell: (m) => <span className={cx((results.of(m.id).r ?? 0) < 0 && s.bad)}>{formatR(results.of(m.id).r)}</span>, value: (m) => results.of(m.id).r },
    { key: "created", header: "Started", width: 168, grow: 0, cell: (m) => formatDateTime(m.created_at, zone), value: (m) => m.created_at },
  ];

  const start = (
    <Button variant="primary" onClick={onNew}>
      Start a replay
    </Button>
  );
  return (
    <>
      {current && <Lead key={current.id} meta={current} result={results.ready ? results.of(current.id) : undefined} names={names} onOpen={onOpen} />}
      <Panel
        title="Paper sessions"
        count={all.length || undefined}
        flush
        actions={
          all.length > 0 && (
            <Button icon={<Plus />} onClick={onNew}>
              Start a replay
            </Button>
          )
        }
        footer={results.error && <span className={s.bad}>Trades and results could not be read. {errorText(results.error)}</span>}
        state={panelState(sessions, {
          failed: "The sessions could not be read",
          lines: 8,
          isEmpty: (d) => d.length === 0,
          empty: {
            title: "No replay yet",
            reason: "A replay walks stored prices bar by bar with everything after the clock hidden. You trade it on paper, and each session is kept here with its trades.",
            action: start,
          },
        })}
      >
        <DataTable label="Paper sessions" columns={columns} rows={all} rowKey={(m) => m.id} selected={current?.id} onSelect={(m) => setChosen(m.id)} maxHeight={640} />
      </Panel>
    </>
  );
}

export function period(m: SessionMeta, zone: string): string {
  if (isHidden(m)) return "Hidden";
  const to = m.kind === "live" ? m.clock : (m.end_at ?? m.clock);
  const [a, b] = [formatDate(m.start_at, zone), formatDate(to, zone)];
  return a === b ? a : `${a} to ${b}`;
}

function Net({ ready, result }: { ready: boolean; result: { trades: number; netMicros: number } }) {
  if (!ready || result.trades === 0) return "–";
  return <span className={cx(result.netMicros < 0 && s.bad)}>{formatMoney(result.netMicros, { plus: true })}</span>;
}
