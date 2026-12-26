import type { BarFormat } from "@/api/types/BarFormat";
import type { DatasetMeta } from "@/api/types/DatasetMeta";
import type { InstrumentKind } from "@/api/types/InstrumentKind";
import type { LevelStatus } from "@/api/types/LevelStatus";
import type { QualityVerdict } from "@/api/types/QualityVerdict";
import type { Trend } from "@/api/types/Trend";
import type { Zone } from "@/api/types/Zone";
import { formatDate } from "@/lib/format";

/* The engine's fixed names, as a trader reads them. Names the desk already has come from there. */

export const TREND: Record<Trend, string> = { up: "Up", down: "Down", range: "Range", unknown: "Not known" };
export const VERDICT: Record<QualityVerdict, string> = { usable: "Usable", degraded: "Degraded", rejected: "Rejected" };
export const KIND: Record<InstrumentKind, string> = { cfd: "CFD", spot: "Spot", future: "Future", etf: "ETF" };
export const FORMAT: Record<BarFormat, string> = { mt4: "MetaTrader 4", mt5: "MetaTrader 5", trading_view: "TradingView", generic: "Plain columns" };
export const LEVEL_STATUS: Record<LevelStatus, string> = { fresh: "Fresh", tested: "Tested", broken: "Broken", flipped: "Flipped" };

export const ZONE: Record<Zone, string> = {
  broker_ny_close: "MetaTrader server time",
  utc: "UTC",
  new_york: "New York",
  chicago: "Chicago",
  london: "London",
  tokyo: "Tokyo",
  sydney: "Sydney",
};
export const ZONES = Object.keys(ZONE) as Zone[];
export const ZONE_HINT = "MetaTrader server time runs seven hours ahead of New York, so its day starts when New York closes.";

export const period = (d: Pick<DatasetMeta, "from" | "to">, zone: string) => `${formatDate(d.from, zone)} to ${formatDate(d.to, zone)}`;
export const count = (n: number, one: string) => `${n.toLocaleString("en-US")} ${n === 1 ? one : `${one}s`}`;

/**
 * The instrument a price file names itself: its symbol stands in the file's name, or nothing else fits the prices.
 * Otherwise nothing is chosen, because the wrong contract would give every later order the wrong size.
 */
export function suggestion(fileName: string, fits: readonly string[]): string | null {
  // "MNQZ4.csv" and "XAUUSDm.csv" name theirs, "silver.csv" does not name SIL.
  const named = fits.filter((id) => new RegExp(`(^|[^A-Z])${id.toUpperCase().replace(/\W/g, "\\$&")}(?![A-Z]{2})`).test(fileName.toUpperCase()));
  const only = named.length > 0 ? named : fits;
  return only.length === 1 ? (only[0] ?? null) : null;
}
