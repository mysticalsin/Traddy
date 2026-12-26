import { useEffect, useMemo } from "react";
import { type Instrument, type Overlays, type Tf, useQuery } from "@/api";
import { PriceChart } from "@/charts";
import { ErrorState, errorText, Segmented, SkeletonLines } from "@/kit";
import { layersOf } from "@/desk/marks";
import { TF_LONG, TF_SHORT } from "@/desk/words";
import { useDisplayZone } from "@/shell/status";
import s from "./Question.module.css";

const TFS = (["M5", "M15", "H1", "H4"] as const).map((value) => ({ value, label: TF_SHORT[value] }));

/** The strongest levels only: a question is read at a glance. */
const LEVELS = 8;
const LAYERS = { swings: false };
function layersFor(known: Overlays) {
  const all = layersOf(known);
  return { ...all, levels: [...(all.levels ?? [])].sort((a, b) => b.strength - a.strength).slice(0, LEVELS) };
}

/** One chart of a question. Before the answer it stops at the moment; afterwards `lift` (0 to 1) draws the curtain back. */
export function DrillChart({ drillId, itemId, tf, onTf, lift, market, price, onReady }: {
  drillId: string;
  itemId: string;
  tf: Tf;
  onTf: (tf: Tf) => void;
  lift: number;
  /** Known only after the answer. */
  market: Instrument | undefined;
  /** The last price before the curtain, once it may be shown. */
  price: number | undefined;
  onReady?: () => void;
}) {
  const zone = useDisplayZone();
  const query = useQuery("coach.bars", { drill_id: drillId, item_id: itemId, tf });
  const data = query.data;
  const layers = useMemo(() => data && layersFor(data.overlays), [data]);
  const moment = data ? (data.hidden_after ?? data.overlays.as_of) : 0;
  const end = data?.bars.t.at(-1) ?? 0;
  const open = data?.hidden_after != null;

  const overlays = useMemo(() => {
    if (!data || !layers || !open || price === undefined) return layers;
    // A dotted line carries the price of the moment into what came after.
    const t = data.bars.t.slice(Math.max(0, data.bars.t.findLastIndex((x) => x < moment)));
    return { ...layers, indicators: [{ id: "moment", label: "Price when you answered", t, v: t.map(() => price), dash: "dotted" as const }] };
  }, [data, layers, open, moment, price]);

  const curtain = useMemo(() => (open && lift >= 1 ? undefined : { time: open ? moment + (end - moment) * lift : moment, allowForming: true }), [open, lift, moment, end]);

  const ready = Boolean(data);
  useEffect(() => {
    if (ready) onReady?.();
  }, [ready, onReady]);

  return (
    <div className={s.chart}>
      <div className={s.chartTf}>
        <Segmented size="sm" label="Bar length" value={tf} onChange={onTf} options={TFS} />
      </div>
      <div className={s.canvas}>
        {query.error ? (
          <div className={s.pad}>
            <ErrorState title="This chart could not be drawn" detail={errorText(query.error)} onRetry={query.refetch} />
          </div>
        ) : data ? (
          <PriceChart fill label={`${open ? (market?.symbol ?? "Revealed") : "Hidden"}, ${TF_LONG[tf]}`} bars={data.bars} overlays={overlays} layers={LAYERS} curtain={curtain} decimals={open ? (market?.price_decimals ?? 2) : 2} timezone={zone} initialBars={110} syncGroup={`drill-${drillId}`} />
        ) : (
          <div className={s.pad}>
            <SkeletonLines lines={6} />
          </div>
        )}
      </div>
    </div>
  );
}
