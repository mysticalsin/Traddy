import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@/api";
import type { DatasetMeta } from "@/api/types/DatasetMeta";
import type { Instrument } from "@/api/types/Instrument";
import type { Tf } from "@/api/types/Tf";
import type { Trade } from "@/api/types/Trade";
import { importProfile, type Overlays, PriceChart } from "@/charts";
import { Button, ErrorState, errorText, ProvenanceTag, Select, SkeletonLines } from "@/kit";
import { formatDate, formatR } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useJournal } from "../shared";
import s from "./Detail.module.css";

const MINUTES: Record<Tf, number> = { M1: 1, M5: 5, M15: 15, M30: 30, H1: 60, H4: 240, D1: 1440 };
const NAMES: Record<Tf, string> = { M1: "1 minute", M5: "5 minutes", M15: "15 minutes", M30: "30 minutes", H1: "1 hour", H4: "4 hours", D1: "1 day" };
const TFS = Object.keys(MINUTES) as Tf[];

const HIDDEN = "A replay that still runs on this data hides every price after its clock.";

/** The data the trade was made on, or else real prices of the same market that cover it. Generated prices never stand in. */
function dataFor(t: Trade, sets: DatasetMeta[]): DatasetMeta | null {
  const covers = (d: DatasetMeta) => d.instrument_id === t.instrument_id && d.from <= t.entry_at && d.to >= t.exit_at;
  return sets.find((d) => d.id === t.dataset_id) ?? sets.find((d) => covers(d) && d.provenance !== "synthetic") ?? null;
}

export function TradeChart({ trade: t, instrument }: { trade: Trade; instrument: Instrument | undefined }) {
  const { zone } = useJournal();
  const sets = useQuery("data.list", {});
  const settings = useQuery("settings.get", {});
  const [chosen, setChosen] = useState<Tf | null>(null);
  // Walking through the list with the keyboard should not ask for the bars of every trade passed.
  const [settled, setSettled] = useState(false);
  useEffect(() => {
    const id = window.setTimeout(() => setSettled(true), 140);
    return () => window.clearTimeout(id);
  }, []);

  const data = sets.data ? dataFor(t, sets.data) : null;
  const options = TFS.filter((tf) => data && MINUTES[tf] >= MINUTES[data.base_tf]);
  const minutes = (t.exit_at - t.entry_at) / 60_000;
  const tf = chosen ?? options.find((x) => minutes / MINUTES[x] <= 48) ?? options[options.length - 1] ?? "M5";
  const step = MINUTES[tf] * 60_000;
  const bars = useQuery(
    "data.bars",
    { dataset_id: data?.id ?? "", tf, after: t.entry_at - 48 * step, before: t.exit_at + 24 * step, limit: 2000 },
    { enabled: settled && data !== null, live: false },
  );

  const symbol = instrument?.symbol ?? t.instrument_id;
  const overlays = useMemo<Overlays>(
    () => ({
      trades: [
        { id: t.id, time: t.entry_at, price: t.entry_price, type: "entry", side: t.direction },
        { id: t.id, time: t.exit_at, price: t.exit_price, type: "exit", side: t.direction, result: typeof t.r === "number" ? formatR(t.r) : undefined },
      ],
      orders: [
        ...(typeof t.stop_loss === "number" ? [{ kind: "stop" as const, price: t.stop_loss, locked: true }] : []),
        ...(typeof t.take_profit === "number" ? [{ kind: "target" as const, price: t.take_profit, locked: true }] : []),
      ],
    }),
    [t],
  );
  const profile = useMemo(() => {
    try {
      return settings.data?.chart_profile ? importProfile(JSON.parse(settings.data.chart_profile), "Your colours").profile : undefined;
    } catch {
      return undefined;
    }
  }, [settings.data?.chart_profile]);

  if (sets.error || bars.error) {
    const e = sets.error ?? bars.error;
    return (
      <div className={s.chart}>
        <ErrorState title="The chart could not be drawn" detail={errorText(e)} onRetry={sets.error ? sets.refetch : bars.refetch} />
      </div>
    );
  }
  if (sets.data && !data)
    return (
      <div className={s.noChart}>
        <p>
          <b>No chart.</b> Traddy has no imported {symbol} prices that cover {formatDate(t.entry_at, zone)}.
        </p>
        <Button size="sm" onClick={() => openWith("market", { tab: "data", action: "import" })}>
          Import {symbol} data
        </Button>
      </div>
    );
  const last = bars.data?.t[bars.data.t.length - 1];
  const cutShort = data !== null && bars.data !== undefined && data.to >= t.exit_at && (last ?? 0) + step < t.exit_at;
  if (bars.data?.t.length === 0)
    return (
      <div className={s.noChart}>
        <p>
          <b>No chart.</b> {cutShort ? HIDDEN : `${data?.name ?? "The data"} has a gap at the time of this trade.`}
        </p>
        {cutShort && (
          <Button size="sm" onClick={() => openWith("replay", { tab: "sessions" })}>
            Show replays
          </Button>
        )}
      </div>
    );
  return (
    <div className={s.chart}>
      <div className={s.chartHead}>
        <span className={s.dim}>
          {data && (
            <>
              {data.id === t.dataset_id ? data.name : `Drawn on ${data.name}, not the data of the trade`} <ProvenanceTag kind={data.provenance} />
            </>
          )}
        </span>
        <Select label="Bar length" value={tf} onChange={setChosen} options={options.map((o) => ({ value: o, label: NAMES[o] }))} />
      </div>
      <div className={s.chartBox}>
        {bars.data ? (
          <PriceChart
            key={tf}
            fill
            label={`${symbol}, ${NAMES[tf]}, entry and exit`}
            bars={bars.data}
            decimals={instrument?.price_decimals ?? 2}
            timezone={zone}
            overlays={overlays}
            profile={profile}
            initialBars={bars.data.t.length + 4}
            followLatest={false}
          />
        ) : (
          <SkeletonLines lines={7} />
        )}
      </div>
      {cutShort && last !== undefined && <p className={s.warn}>{HIDDEN}</p>}
    </div>
  );
}
