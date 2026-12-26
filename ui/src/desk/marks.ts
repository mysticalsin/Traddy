import type { Fill, Overlays as Known, Position, SessionView, Tf, Trade } from "@/api";
import type { LevelMark, NewsEvent, OrderLine, Overlays, SwingMark, TradeMark, WaveZone } from "@/charts";
import { formatMoney, formatR } from "@/lib/format";
import type { Ticket } from "./types";
import { LEVEL, SESSION } from "./words";

/** Standing levels closest to the price. More than a few labels on top of each other cannot be read. */
export function nearest(levels: Known["levels"], price: number | null, each = 3): Known["levels"] {
  const standing = levels.filter((l) => l.status !== "broken" && l.invalidated_at == null);
  if (price === null) return standing;
  const by = (a: (typeof levels)[number], b: (typeof levels)[number]) => Math.abs(a.price - price) - Math.abs(b.price - price);
  return [...standing.filter((l) => l.price >= price).sort(by).slice(0, each), ...standing.filter((l) => l.price < price).sort(by).slice(0, each)];
}

/** Levels at one price carry all their names. The chart has room for the first and a count of the others. */
function shortLevel(label: string): string {
  const names = label.split(" + ");
  return names.length > 1 ? `${names[0]} +${names.length - 1}` : label;
}

/** Turns the engine's layers into the chart's. Only what can be read at this price and bar length is kept. */
export function layersOf(k: Known, { price = null, tf }: { price?: number | null; tf?: Tf } = {}): Overlays {
  const levels: LevelMark[] = nearest(k.levels, price)
    .map((l) => ({ id: l.id, price: l.price, kind: LEVEL[l.kind], label: shortLevel(l.label), strength: l.strength, from: l.created_at, touched: l.touches.length }));
  const swings: SwingMark[] = k.swings.map((x) => ({ time: x.t, price: x.price, type: x.kind, confirmedAt: x.confirmed_at }));
  // Waves are 15-minute structure. On four-hour bars they would cover each other and the bars.
  const newest = tf === "H4" || tf === "D1" ? [] : [...k.waves].sort((a, b) => a.indication_at - b.indication_at).slice(-3);
  const waves: WaveZone[] = newest.map((w) => {
    const zone: WaveZone = {
      id: `${w.direction}:${w.indication_at}`,
      direction: w.direction,
      indication: { from: { time: w.origin_t, price: w.origin_price }, to: { time: w.extreme_t, price: w.extreme_price }, confirmedAt: w.indication_at },
      invalidation: { price: w.invalidation_price, from: w.indication_at },
    };
    if (w.correction_t != null && w.correction_price != null) {
      zone.correction = {
        from: w.extreme_t,
        to: w.confirmed_at ?? undefined,
        top: Math.max(w.extreme_price, w.correction_price),
        bottom: Math.min(w.extreme_price, w.correction_price),
        confirmedAt: w.correction_t,
      };
      if (w.trigger_price != null) zone.continuation = { price: w.trigger_price, from: w.correction_t };
    }
    return zone;
  });
  const news: NewsEvent[] = k.news.map((n) => ({ time: n.at, impact: n.impact === "none" ? "low" : n.impact, title: n.title, currency: n.currency }));
  return { levels, swings, waves, news, sessions: k.sessions.map((x) => ({ name: SESSION[x.name], start: x.from, end: x.to })) };
}

/** Entries and exits: finished trades, and the entries of what is still open. */
export function tradeMarks(trades: readonly Trade[], positions: readonly Position[], fills: readonly Fill[], currency: string): TradeMark[] {
  const marks: TradeMark[] = [];
  for (const t of trades) {
    marks.push({ id: t.id, time: t.entry_at, price: t.entry_price, type: "entry", side: t.direction });
    marks.push({
      id: t.id,
      time: t.exit_at,
      price: t.exit_price,
      type: "exit",
      side: t.direction,
      result: t.r != null ? formatR(t.r) : formatMoney(t.net_micros, { currency, plus: true }),
    });
  }
  const open = new Map(positions.map((p) => [p.id, p]));
  for (const f of fills) {
    const p = open.get(f.position_id);
    if (p) marks.push({ id: p.id, time: f.at, price: f.price, type: f.role === "entry" ? "entry" : "exit", side: p.direction });
  }
  return marks;
}

export interface Lines {
  orders: OrderLine[];
  /** What a dragged line changes. */
  target: { kind: "ticket" } | { kind: "position" | "order"; id: string } | null;
}

const distanceR = (side: 1 | -1, entry: number, stop: number, at: number) => ((at - entry) * side) / Math.abs(entry - stop);

/** The lines for the ticket being written, or else for the position or order in focus. */
export function linesOf(view: SessionView, ticket: Ticket | null, focus: { position?: Position; order?: SessionView["orders"][number] }): Lines {
  const orders: OrderLine[] = [];
  const add = (kind: OrderLine["kind"], price: number | null | undefined, note?: string, locked?: boolean) => {
    if (price != null) orders.push({ kind, price, note, locked });
  };
  if (ticket) {
    const way = ticket.side === "buy" ? 1 : -1;
    const entry = ticket.kind === "market" ? view.market.price : ticket.price;
    const r = (at: number | null) => (at != null && entry != null && ticket.stop != null && ticket.stop !== entry ? formatR(distanceR(way, entry, ticket.stop, at), 1) : undefined);
    add("entry", entry, ticket.kind === "market" ? "at market" : ticket.kind, ticket.kind === "market");
    add("stop", ticket.stop, r(ticket.stop));
    add("target", ticket.target, r(ticket.target));
    return { orders, target: { kind: "ticket" } };
  }
  const closed = view.meta.status !== "active";
  const { position, order } = focus;
  if (position) {
    add("entry", position.avg_price, position.open_r != null ? formatR(position.open_r) : formatMoney(position.unrealized_micros, { currency: view.account.currency, plus: true }), true);
    add("stop", position.stop_loss, undefined, closed);
    add("target", position.take_profit, undefined, closed);
    return { orders, target: { kind: "position", id: position.id } };
  }
  if (order) {
    add("entry", order.price ?? view.market.price, `${order.kind}, waiting`, closed || order.kind === "market");
    add("stop", order.stop_loss, undefined, closed);
    add("target", order.take_profit, undefined, closed);
    return { orders, target: { kind: "order", id: order.id } };
  }
  return { orders, target: null };
}
