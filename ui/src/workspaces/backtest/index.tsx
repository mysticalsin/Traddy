import { useEffect, useState } from "react";
import { type Experiment, useQuery } from "@/api";
import { Tabs, Workspace } from "@/kit";
import { useCommands } from "@/shell/commands";
import { useHandoff } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { useStored } from "@/lib/storage";
import { Compare } from "./Compare";
import { type AxisDraft, type Draft, EMPTY } from "./draft";
import { Forward } from "./Forward";
import { NewExperiment } from "./NewExperiment";
import { type Filter, NewButton, NO_FILTER, Registry } from "./Registry";
import { Report } from "./Report";
import { drive, resumeRuns } from "./runner";

type View = { at: "list" } | { at: "forward" } | { at: "new" } | { at: "report"; id: string } | { at: "compare"; ids: [string, string] };

/** The form filled in like an earlier experiment. The hypothesis stays empty: a new run needs its own. */
function draftFrom({ config: c }: Experiment): Draft {
  return {
    ...EMPTY,
    strategyId: c.strategy.id,
    version: c.strategy.version,
    datasetId: c.dataset_id,
    split: c.split,
    balance: c.starting_balance_micros / 1e6,
    spread: c.costs.spread_ticks ?? null,
    slippage: c.costs.slippage_ticks,
    latency: c.costs.latency_bars,
    commission: c.costs.commission_factor,
    volumePct: c.costs.volume_share ? c.costs.volume_share * 100 : null,
    ambiguous: c.costs.ambiguous_bar,
    folds: Boolean(c.walk_forward),
    foldCount: c.walk_forward?.folds ?? EMPTY.foldCount,
    foldRatio: c.walk_forward?.train_ratio ?? EMPTY.foldRatio,
    anchored: c.walk_forward?.anchored ?? false,
    sweep: c.sweep.map((a): AxisDraft => {
      const v = [...a.values].sort((x, y) => x - y);
      return { path: a.path, label: a.label, from: v[0] ?? null, to: v[v.length - 1] ?? null, step: v.length > 1 ? Number(((v[1] ?? 0) - (v[0] ?? 0)).toPrecision(10)) : 1 };
    }),
    ablation: c.ablation,
    stress: c.cost_stress,
    baselines: c.baselines,
    shuffle: Boolean(c.monte_carlo),
    runs: c.monte_carlo?.runs ?? EMPTY.runs,
    block: c.monte_carlo?.block ?? EMPTY.block,
    seed: c.seed,
  };
}

/** The backtest lab. Its job is to stop the trader from fooling themselves. */
export default function Backtest() {
  const [view, setView] = useStored<View>("backtest.view", { at: "list" });
  const [draft, setDraft] = useStored<Draft>("backtest.draft", EMPTY);
  const [filter, setFilter] = useState<Filter>(NO_FILTER);
  const [picked, setPicked] = useState<string[]>([]);
  const list = useQuery("research.list", {});
  const instruments = useQuery("instruments.list", {});

  useEffect(resumeRuns, []);
  useHandoff("backtest", (note) => {
    if (note.experimentId) setView({ at: "report", id: note.experimentId });
    else if (note.strategyId || note.datasetId) {
      setDraft({ ...draft, ...(note.strategyId && { strategyId: note.strategyId, version: null, sweep: [] }), ...(note.datasetId && { datasetId: note.datasetId }) });
      setView({ at: "new" });
    } else if (note.tab) setView({ at: note.tab === "forward" ? "forward" : "list" });
  });

  const home = () => setView({ at: "list" });
  const plan = () => setView({ at: "new" });
  const compare = () => picked[0] && picked[1] && setView({ at: "compare", ids: [picked[0], picked[1]] });
  const front = view.at === "list" || view.at === "forward";
  useHotkeys(
    front
      ? [
          { combo: "n", label: "Plan a new experiment", group: "Backtest", run: plan },
          { combo: "c", label: "Compare the two ticked experiments", group: "Backtest", run: () => void compare() },
        ]
      : [],
  );
  useCommands("Backtest", [
    { id: "new", label: "Plan a new experiment", combo: front ? "n" : undefined, run: plan },
    { id: "list", label: "Show all experiments", run: home },
    { id: "forward", label: "Show the forward test", keywords: "tradingview alert webhook", run: () => setView({ at: "forward" }) },
    ...(list.data ?? []).slice(0, 20).map((x) => ({ id: `open-${x.id}`, label: `Open ${x.name}`, keywords: "experiment report", hint: x.strategy_name, run: () => setView({ at: "report", id: x.id }) })),
  ]);

  if (view.at === "new")
    return (
      <NewExperiment
        draft={draft}
        setDraft={setDraft}
        onBack={home}
        onCreated={(id, name) => {
          void drive(id, name);
          setView({ at: "report", id });
        }}
      />
    );
  if (view.at === "report")
    return (
      <Report
        key={view.id}
        id={view.id}
        onBack={home}
        onCompare={() => {
          setPicked([view.id]);
          home();
        }}
        onRepeat={(e) => {
          setDraft(draftFrom(e));
          plan();
        }}
      />
    );
  if (view.at === "compare") return <Compare ids={view.ids} instruments={instruments.data ?? []} onBack={home} onOpen={(id) => setView({ at: "report", id })} />;
  return (
    <Workspace
      title="Backtest"
      subtitle="Test with costs and a sealed holdout"
      actions={view.at === "list" && !list.data?.length ? undefined : <NewButton onNew={plan} />}
      toolbar={
        <Tabs
          label="Backtest"
          value={view.at === "forward" ? "forward" : "list"}
          onChange={(at) => setView({ at })}
          items={[
            { key: "list", label: "Experiments", count: list.data?.length },
            { key: "forward", label: "Forward test" },
          ]}
        />
      }
    >
      {view.at === "forward" ? (
        <Forward instruments={instruments.data ?? []} />
      ) : (
        <Registry
          list={list}
          instruments={instruments.data ?? []}
          filter={filter}
          setFilter={setFilter}
          picked={picked}
          setPicked={setPicked}
          onOpen={(id) => setView({ at: "report", id })}
          onNew={plan}
          onCompare={() => void compare()}
        />
      )}
    </Workspace>
  );
}
