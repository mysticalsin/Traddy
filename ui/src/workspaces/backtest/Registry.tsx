import { Plus } from "@phosphor-icons/react/Plus";
import { useMemo, useRef } from "react";
import { type ExperimentSummary, type Instrument, type Query } from "@/api";
import { Button, Checkbox, type Column, DataTable, EmptyState, Panel, panelState, ProvenanceTag, SearchInput, Segmented, Select, StatusWord, Toolbar } from "@/kit";
import { useDisplayZone } from "@/shell/status";
import { cx } from "@/lib/cx";
import { formatDate, formatDateTime, formatMoney, formatR, MISSING } from "@/lib/format";
import { useHotkeys } from "@/lib/hotkeys";
import { IntervalBar, scaleOf } from "./IntervalBar";
import { useRuns } from "./runner";
import { count, rowVerdict } from "./words";
import s from "./Registry.module.css";

export interface Filter {
  text: string;
  state: "all" | "open" | "done" | "stopped";
  strategy: string;
}
export const NO_FILTER: Filter = { text: "", state: "all", strategy: "" };

const inState = (x: ExperimentSummary, state: Filter["state"]) =>
  state === "all" || (state === "done" ? x.status === "done" : state === "stopped" ? x.status === "failed" || x.status === "canceled" : x.status === "queued" || x.status === "running");

/** The one thing to know before opening anything: is there proof of an edge yet? */
function summary(all: readonly ExperimentSummary[]): { word: string; reason: string } {
  const of = (f: (x: ExperimentSummary) => boolean) => all.filter(f).length;
  const promoted = of((x) => x.gate === "promoted");
  const ready = of((x) => x.gate === "eligible");
  const real = of((x) => x.status === "done" && x.provenance !== "synthetic");
  const made = of((x) => x.status === "done" && x.provenance === "synthetic");
  const stopped = of((x) => x.status === "failed" || x.status === "canceled");
  const parts = [
    real ? `${count(real, "finished experiment")} on market data` : "No finished experiment on market data yet",
    made ? `${made} on synthetic data, which can never count` : null,
    stopped ? `${stopped} failed or cancelled, kept here because they were tries too` : null,
  ].filter(Boolean);
  return { word: promoted ? `${count(promoted, "strategy", "strategies")} promoted` : ready ? `${count(ready, "experiment")} ready to promote` : "Nothing proven yet", reason: `${parts.join(". ")}.` };
}

/** Every run ever started. Nothing can be removed, because the tries that failed are part of the evidence. */
export function Registry({
  list,
  instruments,
  filter,
  setFilter,
  picked,
  setPicked,
  onOpen,
  onNew,
  onCompare,
}: {
  list: Query<ExperimentSummary[]>;
  instruments: readonly Instrument[];
  filter: Filter;
  setFilter: (f: Filter) => void;
  picked: readonly string[];
  setPicked: (ids: string[]) => void;
  onOpen: (id: string) => void;
  onNew: () => void;
  onCompare: () => void;
}) {
  const zone = useDisplayZone();
  const runs = useRuns();
  const search = useRef<HTMLInputElement>(null);
  const all = list.data ?? [];
  const symbol = (id: string) => instruments.find((i) => i.id === id)?.symbol ?? id;
  const words = filter.text.toLowerCase().split(/\s+/).filter(Boolean);
  const strategies = [...new Set(all.map((x) => x.strategy_name))].sort();
  const rows = all.filter(
    (x) =>
      inState(x, filter.state) &&
      (!filter.strategy || x.strategy_name === filter.strategy) &&
      words.every((w) => `${x.name} ${x.strategy_name} ${symbol(x.instrument_id)} ${rowVerdict(x).word}`.toLowerCase().includes(w)),
  );
  useHotkeys([{ combo: "/", label: "Search experiments", group: "Backtest", run: () => search.current?.focus() }]);

  const scale = scaleOf(rows.map((x) => x.expectancy_r));
  const columns = useMemo<Column<ExperimentSummary>[]>(() => {
    const toggle = (id: string, on: boolean) => setPicked(on ? [...picked, id].slice(-2) : picked.filter((x) => x !== id));
    return [
      { key: "pick", header: "Pick", width: 52, grow: 0, cell: (x) => <Checkbox label={<span className="visually-hidden">{`Compare ${x.name}`}</span>} checked={picked.includes(x.id)} onChange={(on) => toggle(x.id, on)} /> },
      { key: "name", header: "Experiment", width: 192, grow: 3, cell: (x) => x.name, value: (x) => x.name },
      { key: "strategy", header: "Strategy", width: 140, grow: 2, cell: (x) => x.strategy_name, value: (x) => x.strategy_name },
      {
        key: "market",
        header: "Market",
        width: 142,
        grow: 0,
        cell: (x) => (
          <>
            <span className={s.symbol}>{symbol(x.instrument_id)}</span>
            <ProvenanceTag kind={x.provenance} />
          </>
        ),
        value: (x) => symbol(x.instrument_id),
      },
      {
        key: "verdict",
        header: "Verdict",
        width: 108,
        grow: 0,
        cell: (x) => {
          const p = runs.get(x.id)?.experiment?.progress;
          const v = rowVerdict(x);
          return (
            <span className={cx(s.clip, v.tone === "danger" && s.loss, v.tone === "warn" && s.warn)} title={v.sentence}>
              {p && x.status !== "done" && runs.get(x.id)?.driving ? `Running ${p.done}/${p.total}` : v.word}
            </span>
          );
        },
        value: (x) => rowVerdict(x).word,
      },
      { key: "interval", header: "Out of sample, 95%", width: 132, grow: 1, cell: (x) => <IntervalBar estimate={x.status === "done" ? x.expectancy_r : null} scale={scale} /> },
      { key: "r", header: "R", numeric: true, width: 68, cell: (x) => <span className={cx((x.expectancy_r?.value ?? 0) < 0 && s.loss)}>{formatR(x.expectancy_r?.value)}</span>, value: (x) => x.expectancy_r?.value ?? null },
      { key: "n", header: "n", numeric: true, width: 52, cell: (x) => (x.status === "done" ? x.n.toLocaleString("en-US") : MISSING), value: (x) => x.n },
      { key: "net", header: "Net", numeric: true, width: 80, cell: (x) => (x.status === "done" ? <span className={cx(x.net_micros < 0 && s.loss)}>{formatMoney(x.net_micros, { decimals: 0 })}</span> : MISSING), value: (x) => x.net_micros },
      { key: "trials", header: "Tries", numeric: true, width: 64, cell: (x) => x.trials?.toLocaleString("en-US") ?? MISSING, value: (x) => x.trials ?? null },
      { key: "holdout", header: "Holdout", width: 76, grow: 0, cell: (x) => (x.holdout_sealed ? "Sealed" : "Opened"), value: (x) => (x.holdout_sealed ? 0 : 1) },
      { key: "at", header: "Registered", width: 108, grow: 0, cell: (x) => <span title={formatDateTime(x.created_at, zone)}>{formatDate(x.created_at, zone)}</span>, value: (x) => x.created_at },
    ];
    // `symbol` and `scale` follow the rows and instruments.
  }, [picked, setPicked, zone, runs, instruments, scale[0], scale[1]]);

  const state = panelState(list, {
    failed: "The list of experiments could not be read",
    lines: 8,
    isEmpty: (x) => x.length === 0,
    empty: {
      title: "No experiment yet",
      reason:
        "An experiment tests one strategy on one stretch of history, after costs, with part of the data sealed away until the end. You write down what you expect first. Every run stays listed here, the failures too.",
      action: (
        <Button variant="primary" onClick={onNew}>
          Plan an experiment
        </Button>
      ),
    },
  });
  if (state) return <Panel title="Experiments" state={state} />;
  const head = summary(all);
  const set = (part: Partial<Filter>) => setFilter({ ...filter, ...part });
  return (
    <div className={s.root}>
      <div className={s.head}>
        <StatusWord size="md" word={head.word} reason={head.reason} />
      </div>
      <Toolbar label="Filter experiments">
        <div className={s.search}>
          <SearchInput ref={search} label="Search experiments" placeholder="Name, strategy or market" value={filter.text} onChange={(text) => set({ text })} />
        </div>
        <Segmented
          label="State"
          value={filter.state}
          onChange={(v) => set({ state: v })}
          options={[
            { value: "all", label: `All ${all.length}` },
            { value: "done", label: "Finished" },
            { value: "open", label: "Unfinished" },
            { value: "stopped", label: "Failed or cancelled" },
          ]}
        />
        {strategies.length > 1 && (
          <div className={s.select}>
            <Select label="Strategy" value={filter.strategy} onChange={(strategy) => set({ strategy })} options={[{ value: "", label: "Every strategy" }, ...strategies.map((x) => ({ value: x, label: x }))]} />
          </div>
        )}
        <div className={s.compare}>
          <span className={s.hint} role="status">
            {picked.length === 0 ? "Tick two to compare" : picked.length === 1 ? "Tick one more to compare" : ""}
          </span>
          <Button disabled={picked.length !== 2} onClick={onCompare}>
            Compare
          </Button>
        </div>
      </Toolbar>
      <div className={s.table}>
        <DataTable
          fill
          label="Experiments"
          columns={columns}
          rows={rows}
          rowKey={(x) => x.id}
          onSelect={(x) => onOpen(x.id)}
          initialSort={{ key: "at", dir: "desc" }}
          empty={<EmptyState title="No experiment matches" reason="Nothing in the list fits this search and filter." action={<Button onClick={() => setFilter(NO_FILTER)}>Clear the filter</Button>} />}
        />
      </div>
    </div>
  );
}

export const NewButton = ({ onNew }: { onNew: () => void }) => (
  <Button variant="primary" icon={<Plus weight="light" size={16} />} onClick={onNew}>
    New experiment
  </Button>
);
