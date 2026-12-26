import { useMemo } from "react";
import { useQuery } from "@/api";
import type { NewsEvent } from "@/api/types/NewsEvent";
import { MarketDial } from "@/charts";
import { formatDateTime, formatTime, zoneName } from "@/lib/format";
import s from "./command.module.css";
import { sessionLine, sessionsAround } from "./sessions";

const HOUR = 3_600_000;

const EMPTY = {
  none: { word: "No market", line: "Sessions and releases appear once prices are loaded." },
  failed: { word: "Unread", line: "Session hours could not be read." },
  blind: { word: "Hidden", line: "A blind session keeps its dates, session hours and releases to itself." },
  short: { word: "No hours", line: "There are too few days of prices to read the session hours from." },
};

/** The dial at market time. Before there is any market it shows the time of day and nothing else. */
export function Clock({ now, source, zone, datasetId, events, blind, failed }: { now: number; source: string; zone: string; datasetId?: string; events: readonly NewsEvent[]; blind: boolean; failed: boolean }) {
  // Sessions keep the same hours all day, so one request per day of market time is enough.
  const day = Math.floor(now / (24 * HOUR)) * 24 * HOUR;
  const past = useQuery("market.overlays", { dataset_id: datasetId ?? "", tf: "H1", from: day - 8 * 24 * HOUR, at: now }, { enabled: datasetId !== undefined && !blind, live: false });
  // The answer for the previous clock position is as good for the hours.
  const spans = useMemo(() => sessionsAround(past.data?.sessions ?? [], now), [past.data, now]);
  const news = useMemo(() => events.filter((e) => e.impact !== "none").map((e) => ({ time: e.at, title: e.title, currency: e.currency, impact: e.impact as "low" | "medium" | "high" })), [events]);
  const { word, line } = spans.length > 0 ? sessionLine(spans, now) : past.loading ? { word: "", line: "" } : EMPTY[blind ? "blind" : failed || past.error ? "failed" : datasetId ? "short" : "none"];
  return (
    <section className={s.dial} aria-label="Market time">
      <MarketDial label="Market dial" now={now} timezone={zone} sessions={spans} news={blind ? [] : news} word={word} line={line} wordLabel="Now" size={368} />
      <p className={s.dialNote}>
        <span className="num">{blind ? `${formatTime(now, zone)} ${zoneName(zone, now)}` : formatDateTime(now, zone)}</span>, {source}
      </p>
    </section>
  );
}
