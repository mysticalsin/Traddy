import type { Instrument } from "@/api/types/Instrument";
import type { TradingHours } from "@/api/types/TradingHours";
import { formatMoney, formatQuantity, MISSING } from "@/lib/format";
import { count, KIND, ZONE } from "./words";

const pad = (n: number) => String(n).padStart(2, "0");

/** Minutes after midnight as a clock time. 1440 is written 24:00, the end of the day. */
export const clockText = (m: number | null | undefined) => (m == null ? "" : `${pad(Math.floor(m / 60))}:${pad(m % 60)}`);

/** Null when it is not a time between 00:00 and 24:00. */
export function clockMinutes(text: string): number | null {
  const m = /^(\d{1,2}):(\d{2})$/.exec(text.trim());
  if (!m) return null;
  const total = Number(m[1]) * 60 + Number(m[2]);
  return Number(m[2]) < 60 && total <= 1440 ? total : null;
}

const zoneWords = (h: TradingHours) => (h.zone === "broker_ny_close" ? ZONE.broker_ny_close : h.zone === "utc" ? "UTC" : `${ZONE[h.zone]} time`);

/** Trading hours as a sentence. */
export function hoursText(h: TradingHours): string {
  const { break_start_min: a, break_end_min: b } = h;
  // A market that shuts overnight has a break that runs past midnight.
  if (a != null && b != null && a > b) return `Monday to Friday, ${clockText(b)} to ${clockText(a)}, ${zoneWords(h)}`;
  const week = `Sunday ${clockText(h.week_open_min)} to Friday ${clockText(h.week_close_min)}`;
  return `${week}${a != null && b != null ? `, daily break ${clockText(a)} to ${clockText(b)}` : ""}, ${zoneWords(h)}`;
}

export const cash = (micros: number, i: Pick<Instrument, "quote_ccy">) => {
  // Small tick values need more than cents to be told apart.
  const decimals = micros % 10_000 === 0 ? 2 : micros % 100 === 0 ? 4 : 6;
  return formatMoney(micros, { currency: i.quote_ccy, decimals });
};

/** "1 contract", "0.01 lots": the engine names every unit in the plural. */
export const size = (i: Pick<Instrument, "qty_label">, q: number) => `${formatQuantity(q, 6)} ${q === 1 ? i.qty_label.replace(/s$/, "") : i.qty_label}`;

/** The contract as the engine will use it. */
export function contractRows(i: Instrument): Array<{ label: string; value: string }> {
  return [
    { label: "Type", value: KIND[i.kind] },
    { label: "Smallest price step", value: `${formatQuantity(i.tick_size, 9)}, ${count(i.price_decimals, "decimal")}` },
    { label: `One step is worth, for ${size(i, i.qty_step)}`, value: cash(i.tick_value_micros, i) + (i.convert_by_price ? ", converted by the price" : "") },
    { label: "Sizes", value: `${formatQuantity(i.min_qty, 6)} to ${formatQuantity(i.max_qty, 6)} ${i.qty_label}, in steps of ${formatQuantity(i.qty_step, 6)}` },
    { label: "Usual spread", value: `${i.typical_spread_ticks} ${i.typical_spread_ticks === 1 ? "step" : "steps"}` },
    { label: "Commission", value: i.commission_micros === 0 ? "None" : `${formatMoney(i.commission_micros)} per side, for ${size(i, i.qty_step)}` },
    { label: "Trading hours", value: hoursText(i.hours) },
    { label: "Also called", value: i.aliases.length ? i.aliases.join(", ") : MISSING },
  ];
}
