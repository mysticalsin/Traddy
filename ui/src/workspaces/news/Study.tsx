import { type ReactNode, useMemo, useState } from "react";
import type { ImpactSample } from "@/api/types/ImpactSample";
import type { ImpactStudy } from "@/api/types/ImpactStudy";
import { type IntervalRow, IntervalPlot, LineChart, ScatterPlot } from "@/charts";
import { type Column, DataTable, KeyValue, Panel, Panels, ProvenanceTag, Segmented, SkeletonLines, StatusWord, Switch } from "@/kit";
import { formatDate, formatDuration, formatQuantity, formatTime } from "@/lib/format";
import { BeliefRow } from "./BeliefRow";
import { readStudy, shortWhen, SURPRISE_WORD, windowLabel } from "./model";
import s from "./news.module.css";

type Side = "all" | "better" | "worse";
const signed = (v: number | null | undefined) => (v == null ? "–" : `${v > 0 ? "+" : ""}${formatQuantity(v, 2)}`);

/** One study: the sentence first, then the horizons, the reach, and every release behind them. */
export function Study({
  study,
  zone,
  overlaps,
  event,
  market,
  controls,
  onOverlaps,
  onOpen,
}: {
  /** Undefined while the engine is measuring. */
  study: ImpactStudy | undefined;
  zone: string;
  overlaps: boolean;
  event: string;
  market: string;
  controls: ReactNode;
  onOverlaps: (on: boolean) => void;
  onOpen: (at: number, id: string) => void;
}) {
  const [side, setSide] = useState<Side>("all");
  const columns = useMemo<Column<ImpactSample>[]>(
    () => [
      { key: "at", header: "Released", width: 150, grow: 0, cell: (x) => `${formatDate(x.at, zone)} ${formatTime(x.at, zone)}`, value: (x) => x.at },
      { key: "surprise", header: "Result", width: 84, grow: 0, cell: (x) => SURPRISE_WORD[x.surprise], value: (x) => x.surprise },
      { key: "z", header: "Surprise", numeric: true, width: 80, cell: (x) => signed(x.surprise_z), value: (x) => x.surprise_z ?? null },
      { key: "move", header: "After 60 min", numeric: true, width: 100, cell: (x) => signed(x.move_60), value: (x) => x.move_60 ?? null },
      {
        key: "wave",
        header: "Wave confirmed",
        numeric: true,
        width: 118,
        cell: (x) => (x.wave_after_min == null ? "None in 4 h" : `after ${formatDuration(x.wave_after_min * 60_000)}`),
        value: (x) => x.wave_after_min ?? null,
      },
      { key: "why", header: "Left out because", width: 200, cell: (x) => <span title={x.excluded ?? undefined} className={s.cut}>{x.excluded ?? ""}</span>, value: (x) => x.excluded ?? null },
    ],
    [zone],
  );

  const rows: IntervalRow[] = (study?.windows ?? []).flatMap((w) => {
    const est = w[side];
    if (!est) return [];
    const name = windowLabel(w.minutes);
    return [
      { label: `${name}, release`, estimate: est.value, low: est.low, high: est.high, n: est.n },
      ...(w.matched ? [{ label: "quiet days", estimate: w.matched.value, low: w.matched.low, high: w.matched.high, n: w.matched.n }] : []),
    ];
  });
  const reach = (study?.windows ?? []).filter((w) => w.avg_up_excursion != null && w.avg_down_excursion != null);
  const used = study?.samples.filter((x) => x.excluded == null) ?? [];
  const waves = used.flatMap((x) => (x.wave_after_min == null ? [] : [x.wave_after_min])).sort((a, b) => a - b);
  const points = used.filter((x) => x.surprise_z != null && x.move_60 != null);
  const hour = study?.windows.find((w) => w.minutes === 60);
  const reading = study && readStudy(study);

  return (
    <>
      <Panel>
        <div className={s.studyBar}>
          {controls}
          <Switch label="Leave out releases with another high-impact one within four hours" checked={overlaps} onChange={onOverlaps} />
        </div>
        <div className={s.verdict} aria-live="polite" aria-busy={!study}>
          <h2>
            {event} on {market} {study && <ProvenanceTag kind={study.provenance} />}
          </h2>
          {reading ? <StatusWord word={reading.word} reason={reading.text} /> : <StatusWord word="Measuring" reason="Lining up every release with the prices around it." />}
        </div>
      </Panel>
      {!study ? (
        <Panel>
          <SkeletonLines lines={9} />
        </Panel>
      ) : (
        <>
          <Panels columns="minmax(0, 5fr) minmax(0, 3fr)">
            <Panel
              title="Move after the release"
              actions={
                <Segmented<Side>
                  size="sm"
                  label="Which releases"
                  value={side}
                  onChange={setSide}
                  options={[
                    { value: "all", label: "All" },
                    { value: "better", label: "Better" },
                    { value: "worse", label: "Worse" },
                  ]}
                />
              }
            >
              {rows.length > 0 ? (
                <IntervalPlot label={`${event} on ${market}: average move after the release and at the same time on quiet days`} unit="average 15-minute ranges, up is positive" rows={rows} />
              ) : (
                <p className={s.quiet}>
                  {side === "all"
                    ? "No release could be measured. The reasons are in the list below."
                    : `Too few releases came out ${side} than forecast to give an interval. Some releases have no agreed better or worse.`}
                </p>
              )}
            </Panel>
            <div className={s.stackedPanels}>
              <Panel title="What it rests on">
                <KeyValue
                  items={[
                    { label: "Releases measured", value: `${study.events_used} of ${study.events_found}` },
                    { label: "Distance in the first hour", value: hour?.size_ratio == null ? "Not known" : `${hour.size_ratio.toFixed(1)} times quiet days` },
                    { label: "Wave confirmed within 4 hours", value: used.length === 0 ? "Not known" : `${waves.length} of ${used.length}` },
                    { label: "Usual wait for that wave", value: waves.length === 0 ? "–" : formatDuration((waves[Math.floor(waves.length / 2)] ?? 0) * 60_000) },
                  ]}
                />
              </Panel>
              <Panel title="Read it with care">
                <ul className={s.notes}>
                  {study.caveats.map((c) => (
                    <li key={c}>{c}</li>
                  ))}
                </ul>
              </Panel>
            </div>
          </Panels>
          <Panels columns="minmax(0, 1fr) minmax(0, 1fr)">
            <Panel title="How far price reached">
              {reach.length > 1 ? (
                <LineChart
                  label="Average furthest point above and below the price before the release"
                  height={220}
                  x={reach.map((_, i) => i)}
                  formatX={(v) => (Number.isInteger(v) && reach[v] ? windowLabel(reach[v].minutes) : "")}
                  format={signed}
                  reference={{ value: 0, label: "Price before" }}
                  series={[
                    { name: "Furthest up", values: reach.map((w) => w.avg_up_excursion ?? null) },
                    { name: "Furthest down", values: reach.map((w) => -(w.avg_down_excursion ?? 0)) },
                  ]}
                />
              ) : (
                <p className={s.quiet}>No window has enough prices to show a reach.</p>
              )}
            </Panel>
            <Panel title="Did a bigger surprise move price further?">
              {points.length > 2 ? (
                <ScatterPlot
                  label="Size of the surprise against the move after 60 minutes"
                  height={220}
                  lossBelowZero={false}
                  xLabel="Surprise, in its usual sizes"
                  yLabel="Move after 60 min"
                  formatX={signed}
                  formatY={signed}
                  points={points.map((x) => ({ x: x.surprise_z ?? 0, y: x.move_60 ?? 0, label: shortWhen(x.at, zone) }))}
                  onSelect={(i) => {
                    const hit = points[i];
                    if (hit) onOpen(hit.at, hit.event_id);
                  }}
                />
              ) : (
                <p className={s.quiet}>A surprise needs a forecast, a result and earlier releases to compare with. Fewer than three have all of them.</p>
              )}
            </Panel>
          </Panels>
          {study.hypotheses.length > 0 && (
            <Panel title="What you believed about it" count={study.hypotheses.length} flush>
              <ul className={s.beliefs}>
                {study.hypotheses.map((h) => (
                  <BeliefRow key={h.id} belief={h} market={market} />
                ))}
              </ul>
            </Panel>
          )}
          <Panel title="Every release behind this" count={study.samples.length} flush footer="Choose a row to open that release in the calendar.">
            <DataTable label="Releases in this study" columns={columns} rows={study.samples} rowKey={(x) => x.event_id} initialSort={{ key: "at", dir: "desc" }} onSelect={(x) => onOpen(x.at, x.event_id)} />
          </Panel>
        </>
      )}
    </>
  );
}
