import { useMemo, useState } from "react";
import { useQuery } from "@/api";
import type { DatasetMeta } from "@/api/types/DatasetMeta";
import type { Instrument } from "@/api/types/Instrument";
import type { Tf } from "@/api/types/Tf";
import { type LayerId, PriceChart } from "@/charts";
import { layersOf } from "@/desk/marks";
import { TF_LONG, TF_ORDER, TF_SHORT } from "@/desk/words";
import { Button, Checkbox, EmptyState, ErrorState, errorText, Popover, Segmented, SkeletonLines } from "@/kit";
import { useStored } from "@/lib/storage";
import s from "./market.module.css";

const PAGE = 2000;
const MOST = 20_000;
const LAYERS: ReadonlyArray<{ id: LayerId; label: string }> = [
  { id: "levels", label: "Levels" },
  { id: "swings", label: "Swings" },
  { id: "waves", label: "Waves" },
  { id: "sessions", label: "Sessions" },
  { id: "news", label: "Releases" },
  { id: "volume", label: "Volume" },
];

/** The bars of one dataset with everything the engine knew at their end drawn on them. */
export function DatasetChart({ meta, instrument, zone }: { meta: DatasetMeta; instrument: Instrument; zone: string }) {
  const choices = TF_ORDER.slice(TF_ORDER.indexOf(meta.base_tf));
  const [wanted, setTf] = useStored<Tf>("market:tf", "M15");
  const tf = choices.includes(wanted) ? wanted : choices[0]!;
  const [layers, setLayers] = useStored<Partial<Record<LayerId, boolean>>>("market:layers", { swings: false });
  const [size, setSize] = useState(PAGE);
  const bars = useQuery("data.bars", { dataset_id: meta.id, tf, limit: size });
  const known = useQuery("market.overlays", { dataset_id: meta.id, tf, from: bars.data?.t[0] ?? 0 }, { enabled: (bars.data?.t.length ?? 0) > 0 });
  const overlays = useMemo(() => known.data && layersOf(known.data), [known.data]);
  return (
    <section className={s.chart} aria-label="Chart">
      <div className={s.chartBar}>
        <Segmented label="Bar length" size="sm" value={tf} onChange={setTf} options={choices.map((t) => ({ value: t, label: TF_SHORT[t] }))} />
        <span className={s.spacer} />
        {bars.data?.has_more && size < MOST && (
          <Button size="sm" variant="quiet" busy={bars.fetching} onClick={() => setSize((n) => n + PAGE * 2)}>
            Older bars
          </Button>
        )}
        <Popover
          label="Chart layers"
          trigger={
            <Button size="sm" variant="quiet">
              Layers
            </Button>
          }
        >
          {() => (
            <div className={s.layers}>
              {LAYERS.map((l) => (
                <Checkbox key={l.id} label={l.label} checked={layers[l.id] !== false} onChange={(on) => setLayers({ ...layers, [l.id]: on })} />
              ))}
            </div>
          )}
        </Popover>
      </div>
      {known.error && (
        <p className={s.chartNote} role="alert">
          The chart layers could not be read. {errorText(known.error)}
          <Button size="sm" variant="quiet" onClick={known.refetch}>
            Try again
          </Button>
        </p>
      )}
      <div className={s.stage}>
        {bars.error ? (
          <div className={s.pad}>
            <ErrorState title="The bars could not be read" detail={errorText(bars.error)} onRetry={bars.refetch} />
          </div>
        ) : !bars.data ? (
          <div className={s.pad}>
            <SkeletonLines lines={6} />
          </div>
        ) : bars.data.t.length === 0 ? (
          <div className={s.pad}>
            <EmptyState title="No bars of this length" reason="The data is too short to build one bar. Choose a shorter bar length." />
          </div>
        ) : (
          <PriceChart fill label={`${meta.name}, ${TF_LONG[tf]}`} bars={bars.data} decimals={instrument.price_decimals} timezone={zone} overlays={overlays} layers={layers} initialBars={140} />
        )}
      </div>
    </section>
  );
}
