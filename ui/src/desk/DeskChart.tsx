import { Stack as StackIcon } from "@phosphor-icons/react/Stack";
import { type ReactNode, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type Overlays as Known, type Tf, useQuery } from "@/api";
import { type LayerId, type OrderLineKind, type Overlays, PriceChart, type PriceChartHandle } from "@/charts";
import { Button, Checkbox, EmptyState, ErrorState, Popover, ProvenanceTag, Segmented, Select, SkeletonLines, toast } from "@/kit";
import { formatTime, zoneName } from "@/lib/format";
import { isHidden } from "@/lib/session";
import { useStored } from "@/lib/storage";
import s from "./DeskChart.module.css";
import { layersOf, type Lines, linesOf, nearest, tradeMarks } from "./marks";
import { useFollowClock } from "./pace";
import { share } from "./share";
import type { Desk } from "./types";
import { useBars } from "./useBars";
import { snap, TF_LONG, TF_MIN, TF_ORDER, TF_SHORT } from "./words";

const LAYERS: { id: LayerId; label: string }[] = [
  { id: "levels", label: "Levels, the 3 nearest on each side" },
  { id: "swings", label: "Swings" },
  { id: "waves", label: "Waves, the newest 3, up to 1-hour bars" },
  { id: "sessions", label: "Sessions" },
  { id: "news", label: "News" },
  { id: "trades", label: "Trades" },
  { id: "volume", label: "Volume" },
];
/** Layers are read again at most this often while the clock runs. Bars and prices follow every step. */
const LAYERS_EVERY = 250;

const FIELD = { entry: "price", stop: "stop", target: "target" } as const;
const PARAM = { entry: "price", stop: "stop_loss", target: "take_profit" } as const;

export interface DeskChartProps {
  desk: Desk;
  tf: Tf;
  onTf?: (tf: Tf) => void;
  /** A companion market of the session. Empty is the main one. */
  datasetId?: string;
  /** Charts with the same id share the crosshair. */
  syncId?: string;
  /** Fewer controls and layers, for the second chart. */
  compact?: boolean;
  /** Tells several charts apart for a screen reader, such as "chart 3". */
  name?: string;
  /** Controls at the start and at the end of the bar above the chart. */
  lead?: ReactNode;
  actions?: ReactNode;
}

/** One chart of the session, with everything known at the session clock drawn on it. */
export function DeskChart({ desk, tf: wanted, onTf, datasetId, syncId, compact, name: which = compact ? "the second chart" : "the chart", lead, actions }: DeskChartProps) {
  const { view, id, ticket, focus } = desk;
  const { zone } = desk;
  const clock = view?.meta.clock;
  const main = !datasetId || datasetId === view?.meta.dataset_id;
  const datasets = useQuery("data.list", {}, { enabled: !main, live: false });
  const other = datasets.data?.find((d) => d.id === datasetId);
  // Data with longer bars than asked for shows its own.
  const base = TF_ORDER.indexOf(other?.base_tf ?? desk.baseTf ?? "M1");
  const tf = TF_ORDER.indexOf(wanted) < base ? TF_ORDER[base]! : wanted;
  const data = useBars(id, tf, main ? undefined : datasetId, clock);
  const instruments = useQuery("instruments.list", {}, { enabled: !main, live: false });
  const instrument = main ? view?.instrument : instruments.data?.find((i) => i.id === other?.instrument_id);

  const [layers, setLayers] = useStored<Partial<Record<LayerId, boolean>>>(compact ? "desk:layers-small" : "desk:layers", compact ? { levels: false, swings: false, news: false, volume: false } : {});
  const chart = useRef<PriceChartHandle>(null);

  // Layers belong to the main market; the engine draws none for companions.
  const from = data.bars?.t[0] ?? 0;
  const known = useQuery("session.overlays", { id: id ?? "", tf, from }, { enabled: main && data.bars !== undefined, live: false });
  useFollowClock(known.refetch, clock, compact ? 1000 : LAYERS_EVERY);
  const kept = useRef<Known>(undefined);
  if (known.data) kept.current = share(kept.current, known.data);
  const price = view?.market.price ?? null;
  // Which levels are nearest changes slowly, so the layers are not built again for every tick.
  const near = useMemo(() => nearest(kept.current?.levels ?? [], price).map((l) => l.id).join(), [kept.current, price]);
  const drawn = useMemo(() => (known.data ? layersOf(known.data, { price, tf }) : undefined), [kept.current, known.data === undefined, near, tf]);

  const marks = useMemo(
    () => (main && view ? tradeMarks(view.trades, view.positions, view.fills, view.account.currency) : undefined),
    [main, view?.trades, view?.positions, view?.fills],
  );

  // While a line moves, the chart shows where it is going and the engine is asked once, on release.
  const [moving, setMoving] = useState<{ kind: OrderLineKind; price: number } | null>(null);
  const lines = useMemo<Lines>(
    () => (main && view ? linesOf(view, ticket, focus) : { orders: [], target: null }),
    [main, view?.positions, view?.orders, view?.market.price, view?.meta.status, ticket, focus],
  );
  const overlays = useMemo<Overlays>(
    () => ({ ...drawn, trades: marks, orders: lines.orders.map((o) => (moving?.kind === o.kind ? { ...o, price: moving.price } : o)) }),
    [drawn, marks, lines, moving],
  );
  const curtain = useMemo(() => (view?.meta.kind === "replay" && clock !== undefined ? { time: clock, allowForming: true } : undefined), [view?.meta.kind, clock]);

  const onLine = useCallback(
    (kind: OrderLineKind, raw: number, done: boolean) => {
      if (!instrument || !lines.target) return;
      const price = snap(instrument, raw);
      if (lines.target.kind === "ticket") {
        if (ticket) desk.setTicket({ ...ticket, [FIELD[kind]]: price });
        return;
      }
      setMoving({ kind, price });
      if (!done) return;
      void desk.modify({ target_id: lines.target.id, [PARAM[kind]]: price } as Parameters<Desk["modify"]>[0]).then((ok) => {
        setMoving(null);
        if (ok) toast(`${{ entry: "Entry", stop: "Stop", target: "Target" }[kind]} moved to ${price.toFixed(instrument.price_decimals)}.`, "done");
      });
    },
    [instrument, lines.target, ticket, desk],
  );
  const onClick = useCallback(
    (raw: number) => {
      if (!ticket || !desk.aim || !instrument) return;
      const next = { ...ticket, [FIELD[desk.aim]]: snap(instrument, raw) };
      desk.setTicket(next);
      desk.setAim(desk.aim === "entry" && next.stop === null ? "stop" : desk.aim === "stop" && next.target === null ? "target" : null);
    },
    [ticket, desk, instrument],
  );

  // A trade picked in the blotter is brought into view.
  const trade = main && !compact ? view?.trades.find((t) => t.id === desk.picked) : undefined;
  useEffect(() => {
    if (!trade) return;
    const pad = Math.max(trade.exit_at - trade.entry_at, TF_MIN[tf] * 60_000 * 40);
    chart.current?.showRange(trade.entry_at - pad, trade.exit_at + pad);
  }, [trade?.id, tf]);

  const aim = main && ticket ? desk.aim : null;
  // The controls stay as they are while bars arrive, so a running replay does not draw them again.
  const bar = useMemo(() => {
    const choices = TF_ORDER.filter((_, i) => i >= base).map((t) => ({ value: t, label: TF_SHORT[t] }));
    return (
      <div className={s.bar}>
        {lead}
        {onTf ? (
          compact ? (
            <span className={s.pickTf}>
              <Select label={`Bar length of ${which}`} value={tf} onChange={onTf} options={choices.map((c) => ({ ...c, label: TF_LONG[c.value] }))} />
            </span>
          ) : (
            <Segmented label={`Bar length of ${which}`} size="sm" value={tf} onChange={onTf} options={choices} />
          )
        ) : (
          <span className={s.tf}>{TF_LONG[tf]}</span>
        )}
        {!compact && data.provenance && <ProvenanceTag kind={data.provenance} />}
        {aim && !compact && (
          <span className={s.aim} role="status">
            Click to set the {aim}
          </span>
        )}
        <span className={s.spacer} />
        <Popover
          label="Chart layers"
          trigger={
            <Button size="sm" variant="quiet" icon={<StackIcon weight="light" size={16} aria-hidden />} aria-label={compact ? `Layers of ${which}` : "Layers"}>
              {compact ? null : <span className={s.word}>Layers</span>}
            </Button>
          }
        >
          {() => (
            <div className={s.layers}>
              {LAYERS.map((l) => (
                <Checkbox key={l.id} label={l.label} checked={layers[l.id] !== false} onChange={(on) => setLayers({ ...layers, [l.id]: on })} />
              ))}
              {data.loadOlder && (
                <Button size="sm" onClick={data.loadOlder}>
                  Load older bars
                </Button>
              )}
              {known.data && <p className={s.asOf}>As known at {formatTime(known.data.as_of, zone)} {zoneName(zone, known.data.as_of)}</p>}
            </div>
          )}
        </Popover>
        {actions}
      </div>
    );
  }, [lead, actions, tf, onTf, base, compact, which, data.provenance, data.loadOlder, aim, layers, known.data, zone]);

  // The companions of a blind session have no name to look up; their prices show how fine they are.
  const blind = isHidden(view?.meta);
  const decimals = instrument?.price_decimals ?? (blind && data.bars ? decimalsOf(data.bars.c) : undefined);

  if (!view || (decimals === undefined && !(blind && !data.bars)))
    return <div className={s.wait}>{desk.error ? null : <SkeletonLines lines={5} />}</div>;

  const name = blind || !instrument ? (main ? "Hidden market" : "Hidden companion") : instrument.symbol;

  return (
    <div className={s.root} data-compact={compact || undefined} data-aim={aim ?? undefined}>
      {bar}
      {known.error && (
        <p className={s.note} role="alert">
          The chart layers could not be read. {known.error.message}
          <Button size="sm" variant="quiet" onClick={known.refetch}>
            Try again
          </Button>
        </p>
      )}
      <div className={s.stage}>
        {data.bars ? (
          data.bars.t.length === 0 ? (
            <EmptyState title="No bars yet" reason="The session clock stands before the first bar. Step forward to begin." />
          ) : (
            <PriceChart
              ref={chart}
              fill
              label={`${name}, ${TF_LONG[tf]}`}
              bars={data.bars}
              decimals={decimals ?? 2}
              timezone={zone}
              initialBars={compact ? 70 : 150}
              overlays={overlays}
              layers={layers}
              curtain={curtain}
              syncGroup={syncId}
              onOrderLineMove={main && !desk.readOnly ? onLine : undefined}
              onPriceClick={onClick}
            />
          )
        ) : data.error ? (
          <ErrorState title="The bars could not be read" detail={data.error} onRetry={data.retry} />
        ) : (
          <div className={s.wait}>
            <SkeletonLines lines={6} />
          </div>
        )}
      </div>
    </div>
  );
}

const decimalsOf = (prices: ArrayLike<number>) => Math.max(0, ...Array.from(prices).slice(-200).map((p) => String(p).split(".")[1]?.length ?? 0));
