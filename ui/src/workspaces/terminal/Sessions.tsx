import type { Query, SessionMeta } from "@/api";
import { type Column, DataTable, EmptyState, ErrorState, errorText, SkeletonLines } from "@/kit";
import { formatDateTime, formatTime } from "@/lib/format";
import { isHidden } from "@/lib/session";
import { useDisplayZone } from "@/shell/status";
import s from "./Terminal.module.css";

const STATE = { active: "Open", finished: "Finished", halted: "Halted" };

/** Sessions to pick up again, newest first. */
export function Sessions({ query, onOpen }: { query: Query<SessionMeta[]>; onOpen: (id: string) => void }) {
  const zone = useDisplayZone();
  if (query.error) return <div className={s.pad}><ErrorState title="The sessions could not be read" detail={errorText(query.error)} onRetry={query.refetch} /></div>;
  if (!query.data) return <div className={s.pad}><SkeletonLines lines={5} /></div>;
  const columns: Column<SessionMeta>[] = [
    { key: "name", header: "Session", cell: (m) => m.name || "Unnamed session", value: (m) => m.name },
    { key: "clock", header: "Clock", width: 180, grow: 0, cell: (m) => (isHidden(m) ? formatTime(m.clock, zone) : formatDateTime(m.clock, zone)), value: (m) => m.clock },
    { key: "status", header: "State", width: 80, grow: 0, cell: (m) => STATE[m.status] },
  ];
  return (
    <DataTable
      label="Your sessions"
      columns={columns}
      rows={query.data}
      rowKey={(m) => m.id}
      onSelect={(m) => onOpen(m.id)}
      maxHeight={560}
      empty={<EmptyState title="No session yet" reason="Sessions you start are kept here, so you can pick one up again." />}
    />
  );
}
