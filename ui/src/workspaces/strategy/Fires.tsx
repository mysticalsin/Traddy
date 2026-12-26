import { CaretLeft } from "@phosphor-icons/react/CaretLeft";
import { CaretRight } from "@phosphor-icons/react/CaretRight";
import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import { useQuery } from "@/api";
import type { DatasetMeta } from "@/api/types/DatasetMeta";
import type { Instrument } from "@/api/types/Instrument";
import type { StrategySpec } from "@/api/types/StrategySpec";
import { type CrosshairInfo, type Overlays, PriceChart, type PriceChartHandle } from "@/charts";
import { Button, errorText, IconButton, ProvenanceTag, Select, SkeletonLines, StatusWord, Tabs } from "@/kit";
import { formatDate } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import s from "./Fires.module.css";
import { Quick } from "./Quick";
import type { Runs } from "./runs";
import { TF_LABEL, TF_MS, TFS } from "./vocabulary";
import { Why } from "./Why";
import { Empty, Failed } from "./States";

/** Bars asked for at once. Enough to scroll through, small enough to answer at once. */
const WINDOW = 3000;
const DAY = 86_400_000;
/** The engine lists every signal up to this many, and beyond that the newest ones. */
const MOST_LISTED = 5000;
export type Lower = "result" | "why";

export function Fires({
  spec,
  runs,
  errors,
  blank,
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
  /** Nothing has been written yet. */
  blank: boolean;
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

  // The first answer may lie outside the bars in view. Go to the newest signal once, so the marks are seen.
  const looked = useRef(false);
  const newest = list?.[list.length - 1]?.at;
  const drawn = shown !== undefined && shown.t.length > 0;
  useEffect(() => {
    if (looked.current || newest === undefined || !drawn) return;
    let left = 3;
    let id = 0;
    // The chart takes its size in the frame after it appears, and forgets a range set before that.
    const wait = () => {
      if ((left -= 1) > 0) id = requestAnimationFrame(wait);
      else {
        looked.current = true;
        if (at === null) showRef.current(newest);
      }
    };
    id = requestAnimationFrame(wait);
    return () => cancelAnimationFrame(id);
  }, [newest, drawn, at]);
  const showRef = useRef(show);
  showRef.current = show;

  // Where the reader is now. Only `ask` moves it, so it is right even before the screen has caught up.
  const asked = useRef(at);
  const ask = (time: number, scroll = true) => {
    asked.current = time;
    onAt(time);
    onLower("why");
    if (scroll) show(time);
  };
  /** Moves `by` signals from the one asked about, or from the end of the bars on screen. */
  const jump = (by: number) => {
    if (!list || list.length === 0) return;
    const here = asked.current;
    const now = list.findIndex((x) => x.at === here);
    const from = here ?? (shown ? shown.t[shown.t.length - 1]! + step : dataset.to);
    let i = now >= 0 ? now + by : by > 0 ? list.findIndex((x) => x.at > from) + by - 1 : list.findLastIndex((x) => x.at < from) + by + 1;
    i = Math.min(Math.max(i, 0), list.length - 1);
    if (i !== now) ask(list[i]!.at);
  };
  // A held key can fire faster than the chart draws, so steps are added up and taken once per frame.
  const steps = useRef(0);
  const jumpRef = useRef(jump);
  jumpRef.current = jump;
  const stepSignal = (by: -1 | 1) => {
    if (steps.current === 0)
      requestAnimationFrame(() => {
        const n = steps.current;
        steps.current = 0;
        if (n !== 0) jumpRef.current(n);
      });
    steps.current += by;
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
      levels: !signal && close !== undefined && at !== null ? [{ price: close, kind: "Close of the bar in question", label: "This bar", strength: 1, from: at - step, touched: 0 }] : [],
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
    blank ? (
      <StatusWord size="md" word="No rules yet" reason="Add the first condition. Every place it holds is then marked on this chart." />
    ) : errors > 0 ? (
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
      <StatusWord size="md" tone="danger" word="Did not run" reason={
          <>
            {errorText(runs.signals.error)}{" "}
            <button type="button" className={s.link} onClick={runs.signals.refetch}>
              Try again
            </button>
          </>
        } />
    ) : list === undefined ? (
      <StatusWord size="md" word="Running" reason={`Looking for signals in ${dataset.name}`} />
    ) : n === 0 ? (
      <StatusWord size="md" word="Never fires" reason={`Not once in ${days} days. Click a bar where you expected a trade to see what stopped it.`} />
    ) : (
      <StatusWord
        size="md"
        word={n === 1 ? "Fires once" : `Fires ${n < MOST_LISTED ? "" : "at least "}${n.toLocaleString("en-US")} times`}
        reason={`${n < MOST_LISTED ? `In ${days} days` : `The newest ${n.toLocaleString("en-US")} are marked, from ${formatDate(list[0]!.at, zone)} on`}: ${long.toLocaleString("en-US")} long, ${(n - long).toLocaleString("en-US")} short.`}
      />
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
      <div className={s.chart} onKeyDown={onKeyDown}>
        {bars.error && !shown ? (
          <Failed title="The bars could not be read" detail={errorText(bars.error)} onRetry={bars.refetch} />
        ) : !shown ? (
          <div className={s.wait}>
            <SkeletonLines lines={6} />
          </div>
        ) : shown.t.length === 0 ? (
          <Empty title="No bars here" reason={`${dataset.name} holds no ${TF_LABEL[tf]} bars.`} action={<Button onClick={() => openWith("market", { tab: "data", datasetId: dataset.id })}>Look at the data</Button>} />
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
          <span className="num">{n > 0 && (errors > 0 || runs.signals.updating) ? `${n.toLocaleString("en-US")} before this edit` : n === 0 ? "No signals" : current >= 0 ? `${(current + 1).toLocaleString("en-US")} of ${n.toLocaleString("en-US")}` : n === 1 ? "1 signal" : `${n.toLocaleString("en-US")} signals`}</span>
          <IconButton size="sm" label="Next signal" shortcut="]" icon={<CaretRight size={14} />} disabled={n === 0 || current === n - 1} onClick={() => stepSignal(1)} />
        </span>
        <span className={s.caveat}>Not evidence: this data has been looked at</span>
      </div>
      <div className={s.lower}>
        {lower === "result" ? (
          <Quick held={runs.quick} provenance={dataset.provenance} blocked={errors > 0} blank={blank} zone={zone} />
        ) : (
          <Why held={runs.trace} side={spec.side} at={at} step={step} zone={zone} dataset={dataset} decimals={inst?.price_decimals ?? 2} blocked={errors > 0} onAsk={ask} />
        )}
      </div>
    </div>
  );
}
