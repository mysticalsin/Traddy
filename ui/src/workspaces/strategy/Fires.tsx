import { CaretLeft } from "@phosphor-icons/react/CaretLeft";
import { CaretRight } from "@phosphor-icons/react/CaretRight";
import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@/api";
import type { DatasetMeta } from "@/api/types/DatasetMeta";
import type { Instrument } from "@/api/types/Instrument";
import type { StrategySpec } from "@/api/types/StrategySpec";
import { type CrosshairInfo, type Overlays, PriceChart, type PriceChartHandle } from "@/charts";
import { Button, EmptyState, ErrorState, errorText, IconButton, ProvenanceTag, Select, SkeletonLines, StatusWord, Tabs } from "@/kit";
import { openWith } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import s from "./Fires.module.css";
import { Quick } from "./Quick";
import type { Runs } from "./runs";
import { TF_LABEL, TF_MS, TFS } from "./vocabulary";
import { Why } from "./Why";

/** Bars asked for at once. Enough to scroll through, small enough to answer at once. */
const WINDOW = 3000;
const DAY = 86_400_000;
export type Lower = "result" | "why";

export function Fires({
  spec,
  runs,
  errors,
  datasets,
  instruments,
  dataset,
  onDataset,
  at,
  onAt,
  zone,
  lower,
  onLower,
  onFirstProblem,
}: {
  spec: StrategySpec;
  runs: Runs;
  /** How many problems stop the strategy from running. */
  errors: number;
  datasets: readonly DatasetMeta[];
  instruments: readonly Instrument[] | undefined;
  dataset: DatasetMeta;
  onDataset: (id: string) => void;
  /** Close time of the bar being asked about. */
  at: number | null;
  onAt: (at: number | null) => void;
  zone: string;
  lower: Lower;
  onLower: (tab: Lower) => void;
  onFirstProblem: () => void;
}) {
  const inst = instruments?.find((i) => i.id === dataset.instrument_id);
  // Longer bars can be built from the stored ones, shorter ones cannot.
  const tf = TFS.indexOf(spec.base_tf) < TFS.indexOf(dataset.base_tf) ? dataset.base_tf : spec.base_tf;
  const step = TF_MS[tf];
  const [before, setBefore] = useState<number | null>(null);
  useEffect(() => setBefore(null), [dataset.id, tf]);
  const bars = useQuery("data.bars", { dataset_id: dataset.id, tf, before, limit: WINDOW }, { live: false });
  // The last bars stay up while the next window loads.
  const last = useRef<{ key: string; data: NonNullable<typeof bars.data> } | null>(null);
  const key = `${dataset.id}:${tf}`;
  if (bars.data) last.current = { key, data: bars.data };
  const shown = bars.data ?? (last.current?.key === key ? last.current.data : undefined);

  const chart = useRef<PriceChartHandle>(null);
  const goTo = useRef<number | null>(null);
  const list = runs.signals.data;
  const current = list?.findIndex((x) => x.at === at) ?? -1;
  const signal = current >= 0 ? list?.[current] : undefined;

  const show = (time: number) => {
    const t = shown?.t;
    if (t && t.length > 0 && time - step >= t[0]! && time <= t[t.length - 1]! + step) {
      chart.current?.showRange(time - 70 * step, time + 40 * step);
      goTo.current = null;
    } else {
      goTo.current = time;
      setBefore(time + (WINDOW / 4) * step);
    }
  };
  useEffect(() => {
    const t = goTo.current;
    if (t === null || !bars.data) return;
    goTo.current = null;
    chart.current?.showRange(t - 70 * step, t + 40 * step);
  }, [bars.data, step]);

  const ask = (time: number, move = true) => {
    onAt(time);
    onLower("why");
    if (move) show(time);
  };
  const stepSignal = (by: -1 | 1) => {
    if (!list || list.length === 0) return;
    const from = at ?? (shown ? shown.t[shown.t.length - 1]! + step : dataset.to);
    const next = current >= 0 ? list[current + by] : by > 0 ? list.find((x) => x.at > from) : list.findLast((x) => x.at < from);
    if (next) ask(next.at);
  };
  useHotkeys([
    { combo: "[", label: "Previous signal", group: "Strategy", run: () => stepSignal(-1) },
    { combo: "]", label: "Next signal", group: "Strategy", run: () => stepSignal(1) },
  ]);

  const overlays = useMemo<Overlays>(() => {
    const close = at !== null && shown ? shown.c[shown.t.indexOf(at - step)] : undefined;
    return {
      // A signal is drawn on the bar whose close fired it.
      trades: (list ?? []).map((x, i) => ({ id: String(i), time: x.at - step, price: x.entry, type: "entry", side: x.direction })),
      levels: close !== undefined && at !== null ? [{ price: close, kind: "Close of the bar in question", label: "This bar", strength: 1, from: at - step, touched: 0 }] : [],
      orders: signal
        ? [
            { kind: "entry", price: signal.entry, locked: true },
            { kind: "stop", price: signal.stop, locked: true },
            { kind: "target", price: signal.target, locked: true },
          ]
        : [],
    };
  }, [list, at, shown, step, signal]);

  const cross = useRef<CrosshairInfo | null>(null);
  const onKeyDown = (e: KeyboardEvent) => {
    if (e.key !== "Enter" || !cross.current || e.target instanceof HTMLButtonElement) return;
    e.preventDefault();
    ask(cross.current.time + step, false);
  };

  const long = list?.filter((x) => x.direction === "long").length ?? 0;
  const days = Math.round((dataset.to - dataset.from) / DAY);
  const n = list?.length ?? 0;
  const title = `${inst?.symbol ?? dataset.instrument_id}, ${TF_LABEL[tf]}`;
  const verdict =
    errors > 0 ? (
      <StatusWord
        size="md"
        tone="danger"
        word="Cannot run"
        reason={
          <button type="button" className={s.link} onClick={onFirstProblem}>
            {errors === 1 ? "One problem in the rules" : `${errors} problems in the rules`}. Go to the first
          </button>
        }
      />
    ) : runs.signals.error ? (
      <StatusWord size="md" tone="danger" word="Did not run" reason={errorText(runs.signals.error)} />
    ) : list === undefined ? (
      <StatusWord size="md" word="Running" reason={`Looking for signals in ${dataset.name}`} />
    ) : n === 0 ? (
      <StatusWord size="md" word="Never fires" reason={`Not once in ${days} days. Click a bar where you expected a trade to see what stopped it.`} />
    ) : (
      <StatusWord size="md" word={n === 1 ? "Fires once" : `Fires ${n.toLocaleString("en-US")} times`} reason={`In ${days} days: ${long} long, ${n - long} short.`} />
    );

  return (
    <div className={s.root}>
      <header className={s.head}>
        <div className={s.verdict} role="status" aria-busy={runs.signals.updating}>
          {verdict}
        </div>
        <div className={s.data}>
          <Select label="Price data" value={dataset.id} onChange={onDataset} options={datasets.map((d) => ({ value: d.id, label: d.name }))} />
          <ProvenanceTag kind={dataset.provenance} />
        </div>
      </header>
      <div className={s.chart} onKeyDown={onKeyDown} data-dim={errors > 0 || undefined}>
        {bars.error && !shown ? (
          <ErrorState title="The bars could not be read" detail={errorText(bars.error)} onRetry={bars.refetch} />
        ) : !shown ? (
          <div className={s.wait}>
            <SkeletonLines lines={6} />
          </div>
        ) : shown.t.length === 0 ? (
          <EmptyState title="No bars here" reason={`${dataset.name} holds no ${TF_LABEL[tf]} bars.`} action={<Button onClick={() => openWith("market", { tab: "data", datasetId: dataset.id })}>Look at the data</Button>} />
        ) : (
          <PriceChart
            ref={chart}
            fill
            label={title}
            bars={shown}
            decimals={inst?.price_decimals ?? 2}
            timezone={zone}
            overlays={overlays}
            initialBars={180}
            onCrosshair={(c) => void (cross.current = c)}
            onPriceClick={(_, time) => time !== null && ask(time + step, false)}
          />
        )}
      </div>
      <div className={s.tools}>
        <Tabs
          label="Results"
          value={lower}
          onChange={onLower}
          items={[
            { key: "result", label: "Quick result" },
            { key: "why", label: "Why this bar" },
          ]}
        />
        <span className={s.signalNav}>
          <IconButton size="sm" label="Previous signal" shortcut="[" icon={<CaretLeft size={14} />} disabled={n === 0 || current === 0} onClick={() => stepSignal(-1)} />
          <span className="num">{n === 0 ? "No signals" : current >= 0 ? `${current + 1} of ${n}` : n === 1 ? "1 signal" : `${n.toLocaleString("en-US")} signals`}</span>
          <IconButton size="sm" label="Next signal" shortcut="]" icon={<CaretRight size={14} />} disabled={n === 0 || current === n - 1} onClick={() => stepSignal(1)} />
        </span>
        <span className={s.caveat}>Not evidence: this data has been looked at</span>
      </div>
      <div className={s.lower}>
        {lower === "result" ? (
          <Quick held={runs.quick} provenance={dataset.provenance} blocked={errors > 0} zone={zone} />
        ) : (
          <Why held={runs.trace} side={spec.side} at={at} step={step} zone={zone} dataset={dataset} decimals={inst?.price_decimals ?? 2} blocked={errors > 0} onAsk={ask} />
        )}
      </div>
    </div>
  );
}
