/** Shared chart data types. Every time is epoch milliseconds, UTC. Every price is a real price. */

/** Bars as parallel arrays, oldest first. `t` is each bar's open time. */
export interface BarColumns {
  t: ArrayLike<number>;
  o: ArrayLike<number>;
  h: ArrayLike<number>;
  l: ArrayLike<number>;
  c: ArrayLike<number>;
  v: ArrayLike<number>;
}

export type Side = "long" | "short";
export type Impact = "high" | "medium" | "low";

/** A horizontal price level, drawn from the moment it was known. */
export interface LevelMark {
  id?: string;
  price: number;
  /** Free text such as "Previous day high" or "Order block". Shown in the table. */
  kind: string;
  /** Short text drawn on the line, such as "PDH". */
  label: string;
  /** 0 to 1. Stronger levels draw heavier. */
  strength: number;
  /** When the level became known. The line starts here. */
  from: number;
  /** How many times price touched it, as known at the time shown. */
  touched: number;
}

/** A swing point. It is drawn at `time` but does not exist before `confirmedAt`. */
export interface SwingMark {
  time: number;
  price: number;
  type: "high" | "low";
  confirmedAt: number;
}

export interface TimePrice {
  time: number;
  price: number;
}

/** Indication leg, correction zone, continuation trigger and invalidation line of one wave. */
export interface WaveZone {
  id: string;
  direction: Side;
  indication: { from: TimePrice; to: TimePrice; /** when the leg was confirmed */ confirmedAt: number };
  correction?: { from: number; to?: number; top: number; bottom: number; confirmedAt: number };
  continuation?: { price: number; from: number };
  invalidation?: { price: number; from: number };
}

/** A named span of time, such as the London session. */
export interface SessionSpan {
  name: string;
  start: number;
  end: number;
}

export interface NewsEvent {
  time: number;
  impact: Impact;
  title: string;
  currency?: string;
}

/** One fill of a paper trade. A round trip is two marks. */
export interface TradeMark {
  id: string;
  time: number;
  price: number;
  type: "entry" | "exit";
  side: Side;
  /** Exit only: the result as text, already formatted, such as "+1.8 R" or "−1.0 R". */
  result?: string;
}

export type OrderLineKind = "entry" | "stop" | "target";

/** A line the user can drag or move with the arrow keys. At most one per kind. */
export interface OrderLine {
  kind: OrderLineKind;
  price: number;
  /** Extra text after the price, such as "−1.0 R". */
  note?: string;
  /** Draw it but do not let the user move it. */
  locked?: boolean;
}

/** An extra line on the price scale, such as an EMA or VWAP. Points without a matching bar are skipped. */
export interface IndicatorLine {
  id: string;
  label: string;
  t: ArrayLike<number>;
  v: ArrayLike<number | null>;
  /** Lines are told apart by dash and width, not hue. */
  dash?: "solid" | "dashed" | "dotted";
  width?: 1 | 2;
}

export interface Overlays {
  levels?: LevelMark[];
  swings?: SwingMark[];
  waves?: WaveZone[];
  sessions?: SessionSpan[];
  news?: NewsEvent[];
  trades?: TradeMark[];
  orders?: OrderLine[];
  indicators?: IndicatorLine[];
}

/** Every layer that can be switched off with the `layers` prop. All are on by default. */
export type LayerId = keyof Overlays | "volume";

/** Hides everything after `time`. */
export interface HiddenFuture {
  time: number;
  /** Also draw a bar that opened before `time` but has not closed. Pass only a bar built from past ticks. */
  allowForming?: boolean;
}
