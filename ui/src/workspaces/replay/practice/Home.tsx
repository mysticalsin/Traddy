import { useState } from "react";
import { type Drill, useQuery } from "@/api";
import { LineChart } from "@/charts";
import { Button, type Column, DataTable, errorText, Field, Panel, Panels, panelState, ProvenanceTag, Segmented, Select } from "@/kit";
import { formatDateTime, formatPercent } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useDisplayZone } from "@/shell/status";
import { Scale } from "../Scale";
import { count } from "../words";
import { KINDS, type KindId, LENGTHS, waitsOf } from "./kinds";
import { WaitLine } from "./Score";
import { useStart } from "./useStart";
import s from "./Practice.module.css";

const LENGTH_OPTIONS = LENGTHS.map((n) => ({ value: String(n), label: String(n) }));

/** Choose a set, or go on with one, and see whether waiting is getting better. */
export function Home({ kind, onKind, onOpen }: { kind: KindId; onKind: (k: KindId) => void; onOpen: (drillId: string) => void }) {
  const zone = useDisplayZone();
  const drills = useQuery("coach.drills", {});
  const scores = useQuery("coach.scores", {});
  const datasets = useQuery("data.list", {});
  const [length, setLength] = useState("10");
  const [dataset, setDataset] = useState("");
  const start = useStart(onOpen);

  const all = drills.data ?? [];
  const sets = [...all].sort((a, b) => b.created_at - a.created_at);
  const unfinished = sets.find((d) => d.finished_at == null);
  const waits = waitsOf(all);
  const scoreOf = new Map(scores.data?.map((x) => [x.drill_id, x]));
  const noData = datasets.data?.length === 0;

  const columns: Column<Drill>[] = [
    { key: "at", header: "Started", width: 168, grow: 0, cell: (d) => formatDateTime(d.created_at, zone), value: (d) => d.created_at },
    { key: "kind", header: "Practice", width: 168, cell: (d) => d.title, value: (d) => d.title },
    { key: "n", header: "Answered", numeric: true, width: 100, cell: (d) => `${d.answered} of ${d.items.length}`, value: (d) => d.answered },
    { key: "score", header: "Score", numeric: true, width: 72, cell: (d) => pct(scoreOf.get(d.id)?.score_pct), value: (d) => scoreOf.get(d.id)?.score_pct ?? null },
    { key: "wait", header: "Waited when right", numeric: true, width: 138, cell: (d) => waitCell(d), value: (d) => scoreOf.get(d.id)?.waited_right_pct ?? null },
    { key: "data", header: "Data", width: 96, grow: 0, cell: (d) => <ProvenanceTag kind={d.provenance} /> },
  ];

  return (
    <>
      {all.length > 0 && (
        <div className={s.lead}>
          {waits.of > 0 ? <WaitLine right={waits.right} of={waits.of} span={`across ${count(all.length, "set")}`} /> : <WaitIntro />}
          {unfinished && (
            <div className={s.resume}>
              <p>
                {unfinished.title}: {unfinished.answered} of {unfinished.items.length} answered
              </p>
              <Scale label="Open set" value={unfinished.answered / unfinished.items.length} text={`${unfinished.answered} of ${unfinished.items.length} answered`} />
              <Button variant="primary" onClick={() => onOpen(unfinished.id)}>
                Continue this set
              </Button>
            </div>
          )}
        </div>
      )}
      <Panels columns="minmax(300px, 2fr) minmax(0, 3fr)">
        <Panel title="Start a set">
          <fieldset className={s.kinds}>
            <legend className="visually-hidden">What to practise</legend>
            {KINDS.map((k) => (
              <label key={k.id} className={s.kind}>
                <input type="radio" name="drill-kind" checked={k.id === kind} onChange={() => onKind(k.id)} />
                <i aria-hidden />
                <span>{k.title}</span>
                <small>{k.trains}</small>
              </label>
            ))}
          </fieldset>
          <div className={s.options}>
            <Field label="Questions">
              <Segmented value={length} onChange={setLength} options={LENGTH_OPTIONS} />
            </Field>
            <Field label="Data" hint={dataset ? "You will know which market it is." : "Traddy picks a market and does not say which."}>
              <Select value={dataset} onChange={setDataset} options={[{ value: "", label: "Any market" }, ...(datasets.data ?? []).map((d) => ({ value: d.id, label: d.name }))]} />
            </Field>
          </div>
          {start.error && (
            <p className={s.failed} role="alert">
              The set could not be built. {errorText(start.error)}
            </p>
          )}
          <div className={s.startRow}>
            {noData ? (
              <>
                <Button variant="primary" onClick={() => openWith("market", { tab: "data" })}>
                  Load price data
                </Button>
                <span className={s.note}>Practice is built from stored bars, and there are none yet.</span>
              </>
            ) : (
              <Button variant={unfinished ? "secondary" : "primary"} busy={start.busy} onClick={() => void start.run(kind, Number(length), dataset || null)}>
                Start {count(Number(length), "question")}
              </Button>
            )}
            {start.busy && <span className={s.note}>Reading the whole market to find clear moments.</span>}
          </div>
        </Panel>
        <div className={s.after}>
          {(scores.data?.length ?? 0) > 1 && (
            <Panel title="Progress">
              <LineChart
                label="Score and waiting, by set"
                height={200}
                x={scores.data!.map((_, i) => i + 1)}
                formatX={(i) => `Set ${i}`}
                format={(v) => `${Math.round(v)}%`}
                series={[
                  { name: "Waited when right", values: scores.data!.map((x) => x.waited_right_pct ?? null) },
                  { name: "Score", values: scores.data!.map((x) => x.score_pct) },
                ]}
              />
            </Panel>
          )}
          <Panel
            title="Past sets"
            count={all.length || undefined}
            flush
            state={panelState(drills, {
              failed: "Past sets could not be read",
              isEmpty: (d) => d.length === 0,
              empty: {
                title: "No practice yet",
                reason: "A set shows a chart up to one moment, with the market and the date hidden. You say buy, sell or wait, then see what the rules said and what price did. Your results collect here.",
              },
            })}
          >
            <DataTable label="Past sets" columns={columns} rows={sets} rowKey={(d) => d.id} onSelect={(d) => onOpen(d.id)} maxHeight={520} />
          </Panel>
        </div>
      </Panels>
    </>
  );
}

const pct = (v: number | null | undefined) => (v == null ? "–" : formatPercent(v / 100, 0));

function waitCell(d: Drill): string {
  const w = waitsOf([d]);
  return w.of === 0 ? "–" : `${w.right} of ${w.of}`;
}

function WaitIntro() {
  return (
    <div className={s.waitLine}>
      <strong className={s.wait}>Wait</strong>
      <p className={s.waited}>is an answer here, and often the right one.</p>
    </div>
  );
}
