import { useDeferredValue, useEffect, useRef, useState } from "react";
import { type AuditEvent, rpc, RpcError, useAction, useQuery } from "@/api";
import { Button, CodeBlock, type Column, DataTable, EmptyState, KeyValue, Panel, panelState, SearchInput, Select } from "@/kit";
import { formatDate, formatDateTime, formatQuantity, formatTime } from "@/lib/format";
import { useMedia } from "@/lib/hooks";
import { useDisplayZone } from "@/shell/status";
import { Failure, Lead, why } from "./parts";
import s from "./preferences.module.css";
import { SaveDialog } from "./SaveDialog";

const PAGE = 200;
const WHO = { person: "You", tool: "A tool" } as const;
const title = (kind: string) => kind.charAt(0).toUpperCase() + kind.slice(1).replaceAll("_", " ");

const columns = (zone: string): Column<AuditEvent>[] => [
  { key: "seq", header: "No.", numeric: true, width: 64, cell: (e) => formatQuantity(e.seq) },
  { key: "at", header: "Time", width: 176, grow: 0, cell: (e) => <span className="num">{formatDateTime(e.at, zone)}</span> },
  { key: "kind", header: "Kind", width: 92, grow: 0, cell: (e) => title(e.kind) },
  { key: "summary", header: "What happened", width: 260, grow: 1, cell: (e) => e.summary },
  { key: "actor", header: "By", width: 64, grow: 0, cell: (e) => WHO[e.actor] },
];
/** Without room for five columns, only what happened and when. The detail has the rest. */
const narrowColumns = (zone: string): Column<AuditEvent>[] => [
  { key: "seq", header: "No.", numeric: true, width: 48, cell: (e) => formatQuantity(e.seq) },
  { key: "summary", header: "What happened", width: 180, grow: 1, cell: (e) => e.summary },
  { key: "at", header: "Time", width: 132, grow: 0, cell: (e) => <span className="num">{`${formatDate(e.at, zone)} ${formatTime(e.at, zone)}`}</span> },
];

/** Entries of one filter, newest first. Pages are kept by number, so entries that arrive meanwhile leave no gap. */
function useEntries(kind: string | null, text: string) {
  const filter = { kind, text: text || null };
  const key = JSON.stringify(filter);
  const first = useQuery("system.audit", { ...filter, limit: PAGE });
  const [seen, setSeen] = useState<{ key: string; by: ReadonlyMap<number, AuditEvent>; done: boolean }>({ key, by: new Map(), done: false });
  const [older, setOlder] = useState<{ busy: boolean; error?: RpcError }>({ busy: false });

  useEffect(() => {
    if (!first.data) return;
    const { events } = first.data;
    setSeen((s) => {
      const low = events.at(-1)?.seq ?? 0;
      // The log starts again at 1 after an erase, so entries above the newest one are from before it.
      const kept = s.key === key ? [...s.by].filter(([seq]) => seq < low) : [];
      return { key, by: new Map([...kept, ...events.map((e) => [e.seq, e] as const)]), done: s.key === key && kept.length > 0 ? s.done : events.length < PAGE };
    });
  }, [first.data, key]);

  const events = seen.key === key ? [...seen.by.values()].sort((a, b) => b.seq - a.seq) : (first.data?.events ?? []);
  const loadOlder = async () => {
    setOlder({ busy: true });
    try {
      const page = await rpc("system.audit", { ...filter, before_seq: events.at(-1)?.seq ?? null, limit: PAGE });
      setSeen((s) => (s.key === key ? { ...s, by: new Map([...s.by, ...page.events.map((e) => [e.seq, e] as const)]), done: page.events.length < PAGE } : s));
      setOlder({ busy: false });
    } catch (e) {
      setOlder({ busy: false, error: e instanceof RpcError ? e : undefined });
    }
  };
  return { first, events, more: seen.key === key && !seen.done, loadOlder, older, filter };
}

function pretty(data: string): string {
  try {
    return JSON.stringify(JSON.parse(data), null, 2);
  } catch {
    return data;
  }
}

function Detail({ event, zone }: { event: AuditEvent; zone: string }) {
  return (
    <div className={s.auditDetail}>
      <p className={s.auditSummary}>{event.summary}</p>
      <KeyValue
        items={[
          { label: "Entry", value: formatQuantity(event.seq) },
          { label: "Time", value: formatDateTime(event.at, zone, true) },
          { label: "By", value: WHO[event.actor] },
          { label: "Kind", value: title(event.kind) },
          { label: "About", value: event.subject || "Nothing in particular" },
          { label: "Fingerprint", value: <span className={s.hash}>{event.hash}</span> },
          { label: "Follows", value: <span className={s.hash}>{event.prev_hash}</span> },
        ]}
      />
      {event.data && <CodeBlock title="Recorded detail" code={pretty(event.data)} />}
    </div>
  );
}

export function Audit({ startKind = "all" }: { startKind?: string }) {
  const zone = useDisplayZone();
  const [kind, setKind] = useState(startKind);
  const [text, setText] = useState("");
  const wanted = useDeferredValue(text.trim());
  const { first, events, more, loadOlder, older, filter } = useEntries(kind === "all" ? null : kind, wanted);
  const [picked, setPicked] = useState<number | null>(null);
  const status = useQuery("system.status", {});
  const verify = useAction("system.verify_audit", { quiet: true });
  const [check, setCheck] = useState<{ ok: boolean; message: string; at: number; broken: number | null }>();
  const [file, setFile] = useState<{ busy: boolean; text?: string; count?: number; error?: RpcError }>({ busy: false });
  const narrow = useMedia("(max-width: 1240px)");
  const detail = useRef<HTMLDivElement>(null);
  const page = first.data;
  const event = events.find((e) => e.seq === picked);
  const narrowed = kind !== "all" || wanted !== "";
  const broken = check ? !check.ok : status.data?.audit_ok === false;

  // Under the list the detail may be out of sight, so choosing an entry brings it up.
  useEffect(() => {
    const el = detail.current;
    if (picked !== null && el && el.getBoundingClientRect().top > window.innerHeight - 160) el.scrollIntoView({ block: "start" });
  }, [picked]);

  const runCheck = async () => {
    const r = await verify.run({});
    if (r) setCheck({ ok: r.ok, message: r.message, broken: r.broken_at ?? null, at: Date.now() });
  };

  const buildExport = async () => {
    setFile({ busy: true });
    try {
      const all: AuditEvent[] = [];
      for (;;) {
        const next = await rpc("system.audit", { ...filter, before_seq: all.at(-1)?.seq ?? null, limit: 1000 });
        all.push(...next.events);
        if (next.events.length === 0 || (all.at(-1)?.seq ?? 1) <= 1) break;
      }
      setFile({ busy: false, count: all.length, text: all.reverse().map((e) => JSON.stringify(e)).join("\n") });
    } catch (e) {
      setFile({ busy: false, error: e instanceof RpcError ? e : undefined });
    }
  };

  return (
    <>
      <Lead
        section="Audit log"
        word={broken ? (check?.broken ? `Broken at entry ${check.broken}` : "The log was altered") : check ? "The chain is intact" : status.data ? `${formatQuantity(status.data.audit_events)} entries` : "Audit log"}
        tone={broken ? "danger" : undefined}
        reason={
          check
            ? `${check.message} Checked ${formatDateTime(check.at, zone)}.`
            : "Each entry carries the fingerprint of the one before it, so a change made later would show. Entries can be added, never edited or removed one by one."
        }
      >
        <Button variant="primary" busy={verify.busy} onClick={() => void runCheck()}>
          {check ? "Check again" : "Check the whole chain"}
        </Button>
        <Button busy={file.busy} disabled={events.length === 0} onClick={() => void buildExport()}>
          {narrowed ? "Export what is filtered" : "Export the log"}
        </Button>
      </Lead>
      <div role="status">
        <Failure title="The chain could not be checked" error={verify.error} />
        <Failure title="The export could not be built" error={file.error} />
      </div>
      <div className={s.audit}>
        <Panel
          title="Entries"
          flush
          actions={
            <div className={s.auditFilter}>
              <Select
                label="Kind of entry"
                value={kind}
                onChange={setKind}
                options={[{ value: "all", label: "Every kind" }, ...[...new Set([...(page?.kinds ?? []), ...(kind === "all" ? [] : [kind])])].map((k) => ({ value: k, label: title(k) }))]}
              />
              <SearchInput label="Search the log" placeholder="Search" value={text} onChange={setText} />
            </div>
          }
          footer={
            <>
              <span className="num" role="status">
                {formatQuantity(events.length)}
                {page && page.total > events.length ? ` of ${formatQuantity(page.total)}` : ""} shown
              </span>
              {more && (
                <Button size="sm" busy={older.busy} onClick={() => void loadOlder()}>
                  Load older entries
                </Button>
              )}
              {older.error && (
                <span className={s.danger} role="alert">
                  {why(older.error)}
                </span>
              )}
            </>
          }
          state={
            panelState(first, { failed: "The audit log could not be read" }) ??
            (events.length === 0
              ? narrowed
                ? {
                    kind: "empty",
                    title: "No entry matches",
                    reason: "Try another word, or look at every kind.",
                    action: (
                      <Button
                        onClick={() => {
                          setText("");
                          setKind("all");
                        }}
                      >
                        Show every entry
                      </Button>
                    ),
                  }
                : { kind: "empty", title: "Nothing recorded yet", reason: "Every order, limit change, approval and import writes a line here." }
              : null)
          }
        >
          <DataTable label="Audit entries, newest first" columns={narrow ? narrowColumns(zone) : columns(zone)} rows={events} rowKey={(e) => e.seq} selected={picked} onSelect={(e) => setPicked(e.seq)} maxHeight={narrow ? 420 : 560} />
        </Panel>
        <div ref={detail} className={s.stretch}>
          <Panel title={event ? `Entry ${event.seq}` : "Detail"}>
            {event ? <Detail event={event} zone={zone} /> : <EmptyState title="Pick an entry" reason="Its full detail and its fingerprints appear here." />}
          </Panel>
        </div>
      </div>
      {file.text !== undefined && (
        <SaveDialog onClose={() => setFile({ busy: false })} title={`Export ${formatQuantity(file.count)} audit entries`} filename="traddy-audit.jsonl" mime="application/x-ndjson" text={file.text} />
      )}
    </>
  );
}
