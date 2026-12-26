import type { BarColumns, GraphLink, GraphNode, NewsEvent, Overlays, SessionSpan, SwingMark } from "@/charts";
import { seeded } from "@/charts";

/* Every figure on this page is generated from a fixed seed. Nothing here is market data. */

export const MIN = 60_000;
export const HOUR = 60 * MIN;
export const DAY = 24 * HOUR;
/** Wednesday 11 March 2026, 13:35 UTC. */
export const NOW = Date.UTC(2026, 2, 11, 13, 35);
export const TZ = "Europe/London";

function gauss(r: () => number): number {
  return Math.sqrt(-2 * Math.log(1 - r())) * Math.cos(2 * Math.PI * r());
}

type Growing = { [K in keyof BarColumns]: number[] };

/** Five-minute bars that end with the last one closed at `end`. Weekends are left out. */
export function makeBars(count: number, end: number, seed: number): Growing {
  const r = seeded(seed);
  const t: number[] = [];
  for (let ms = end - 5 * MIN; t.length < count; ms -= 5 * MIN) {
    const d = new Date(ms).getUTCDay();
    if (d !== 0 && d !== 6) t.push(ms);
  }
  t.reverse();
  const b: Growing = { t, o: [], h: [], l: [], c: [], v: [] };
  let p = 1.084;
  let drift = 0;
  for (const ms of t) {
    const h = new Date(ms).getUTCHours();
    const busy = h >= 7 && h < 17 ? 1 : 0.45;
    drift = drift * 0.93 + gauss(r) * 0.00003;
    const o = p;
    p += drift + gauss(r) * 0.00013 * busy + (1.084 - p) * 0.0006;
    const wick = () => Math.abs(gauss(r)) * 0.00008 * busy;
    b.o.push(o);
    b.c.push(p);
    b.h.push(Math.max(o, p) + wick());
    b.l.push(Math.min(o, p) - wick());
    b.v.push(Math.round((300 + 900 * r()) * busy));
  }
  return b;
}

export function appendBar(b: Growing, seed: number): void {
  const r = seeded(seed);
  const n = b.t.length - 1;
  const o = b.c[n]!;
  const c = o + gauss(r) * 0.00013;
  b.t.push(b.t[n]! + 5 * MIN);
  b.o.push(o);
  b.c.push(c);
  b.h.push(Math.max(o, c) + r() * 0.0001);
  b.l.push(Math.min(o, c) - r() * 0.0001);
  b.v.push(Math.round(300 + 900 * r()));
}

/** Swing points with `k` bars on each side, known once the last of those bars has closed. */
export function swingsOf(b: BarColumns, k = 5): SwingMark[] {
  const out: SwingMark[] = [];
  for (let i = k; i < b.t.length - k; i++) {
    let hi = true;
    let lo = true;
    for (let j = i - k; j <= i + k; j++) {
      if (j !== i && b.h[j]! >= b.h[i]!) hi = false;
      if (j !== i && b.l[j]! <= b.l[i]!) lo = false;
    }
    const confirmedAt = b.t[i + k]! + 5 * MIN;
    if (hi) out.push({ time: b.t[i]!, price: b.h[i]!, type: "high", confirmedAt });
    if (lo) out.push({ time: b.t[i]!, price: b.l[i]!, type: "low", confirmedAt });
  }
  return out;
}

export function ema(b: BarColumns, n: number): (number | null)[] {
  const k = 2 / (n + 1);
  let e = b.c[0]!;
  return Array.from({ length: b.t.length }, (_, i) => {
    e += (b.c[i]! - e) * k;
    return i < n ? null : e;
  });
}

export function sessionsOn(dayStart: number): SessionSpan[] {
  return [
    { name: "Asia", start: dayStart, end: dayStart + 7 * HOUR },
    { name: "London", start: dayStart + 8 * HOUR, end: dayStart + 16.5 * HOUR },
    { name: "New York", start: dayStart + 13.5 * HOUR, end: dayStart + 20 * HOUR },
  ];
}

export const today = Date.UTC(2026, 2, 11);
export const news: NewsEvent[] = [
  { time: today + 9.5 * HOUR, impact: "low", title: "Trade balance", currency: "GBP" },
  { time: today + 12.5 * HOUR, impact: "high", title: "Consumer prices", currency: "USD" },
  { time: today + 14.5 * HOUR, impact: "medium", title: "Oil stocks", currency: "USD" },
  { time: today + 18 * HOUR, impact: "high", title: "Rate decision", currency: "USD" },
  { time: today + 23.5 * HOUR, impact: "medium", title: "Machine orders", currency: "JPY" },
];

/** Overlays read from the bars themselves, so the marks sit where they should. */
export function overlaysFor(b: BarColumns): Overlays {
  const swings = swingsOf(b);
  const recent = swings.filter((s) => s.time > NOW - 11 * HOUR);
  // The largest low-to-next-high move becomes the example wave.
  let best: [SwingMark, SwingMark] | null = null;
  recent.forEach((s, i) => {
    const next = recent.slice(i + 1).find((x) => x.type === "high");
    if (s.type === "low" && next && next.time < NOW - 3 * HOUR && (!best || next.price - s.price > best[1].price - best[0].price)) best = [s, next];
  });
  const pair = best as [SwingMark, SwingMark] | null;
  const range = (from: number, to: number) => {
    let [hi, lo] = [-Infinity, Infinity];
    for (let i = 0; i < b.t.length; i++) {
      if (b.t[i]! < from || b.t[i]! >= to) continue;
      hi = Math.max(hi, b.h[i]!);
      lo = Math.min(lo, b.l[i]!);
    }
    return { hi, lo };
  };
  // The correction box spans what price really did in the 95 minutes after the leg.
  const pull = pair && range(pair[1].time + 5 * MIN, pair[1].time + 95 * MIN);
  const prev = range(today - DAY, today);
  const asia = range(today, today + 7 * HOUR);
  const at = (ms: number) => b.c[Math.max(0, Array.prototype.findIndex.call(b.t, (t: number) => t >= ms))]!;
  const [e1, x1] = [today + 9 * HOUR, today + 10.5 * HOUR];
  const [e2, x2] = [today + 11.25 * HOUR, today + 12.5 * HOUR];
  const r = 0.0006;
  const res = (d: number) => `${d < 0 ? "\u2212" : "+"}${Math.abs(d / r).toFixed(1)} R`;
  return {
    swings,
    sessions: [-1, 0].flatMap((d) => sessionsOn(today + d * DAY)),
    news,
    levels: [
      { price: prev.hi, kind: "Previous day high", label: "PDH", strength: 0.9, from: today, touched: 2 },
      { price: prev.lo, kind: "Previous day low", label: "PDL", strength: 0.9, from: today, touched: 0 },
      { price: asia.hi, kind: "Asia high", label: "Asia high", strength: 0.5, from: today + 7 * HOUR, touched: 1 },
      { price: asia.lo, kind: "Asia low", label: "Asia low", strength: 0.4, from: today + 7 * HOUR, touched: 3 },
    ],
    waves: pair && pull ? [{
      id: "w1",
      direction: "long",
      indication: { from: { time: pair[0].time, price: pair[0].price }, to: { time: pair[1].time, price: pair[1].price }, confirmedAt: pair[1].confirmedAt },
      correction: { from: pair[1].time + 5 * MIN, to: pair[1].time + 95 * MIN, top: pull.hi, bottom: pull.lo, confirmedAt: pair[1].confirmedAt },
      continuation: { price: pair[1].price, from: pair[1].confirmedAt },
      invalidation: { price: pair[0].price, from: pair[1].confirmedAt },
    }] : [],
    trades: [
      { id: "a", time: e1, price: at(e1), type: "entry", side: "long" },
      { id: "a", time: x1, price: at(x1), type: "exit", side: "long", result: res(at(x1) - at(e1)) },
      { id: "b", time: e2, price: at(e2), type: "entry", side: "short" },
      { id: "b", time: x2, price: at(x2), type: "exit", side: "short", result: res(at(e2) - at(x2)) },
    ],
    indicators: [
      { id: "ema20", label: "EMA 20", t: b.t, v: ema(b, 20) },
      { id: "ema50", label: "EMA 50", t: b.t, v: ema(b, 50), dash: "dashed" },
    ],
  };
}

export function results() {
  const r = seeded(7);
  const R = Array.from({ length: 220 }, () => (r() < 0.44 ? 0.4 + r() * 2.4 : -1 + Math.max(0, gauss(r) * 0.18)));
  let e = 50_000;
  const equity = [e, ...R.map((x) => (e += x * 180))];
  const t = equity.map((_, i) => Date.UTC(2025, 5, 2) + i * 1.25 * DAY);
  const lower = equity.map((_, i) => 50_000 + i * 32 - Math.sqrt(i) * 470);
  const upper = equity.map((_, i) => 50_000 + i * 32 + Math.sqrt(i) * 470);
  const days = Array.from({ length: 31 }, (_, i) => i + 1)
    .filter((d) => d <= 27 && ![0, 6].includes(new Date(Date.UTC(2026, 2, d)).getUTCDay()) && r() < 0.86)
    .map((d) => ({ date: `2026-03-${String(d).padStart(2, "0")}`, value: Math.round(gauss(r) * 310 + 60), count: 1 + Math.floor(r() * 4) }));
  const scatter = R.map((y, i) => ({ x: Math.max(3, 40 + gauss(r) * 22 + (y > 0 ? 30 : 0)), y, label: `Trade ${i + 1}` }));
  const xs = [8, 12, 16, 20, 24, 28, 32, 36, 40, 44];
  const ys = [1, 1.5, 2, 2.5, 3, 3.5];
  const heat = ys.map((b) => xs.map((a) => (a === 8 && b === 3.5 ? null : 0.32 * Math.exp(-(((a - 24) / 10) ** 2) - ((b - 2) / 0.9) ** 2) - 0.12 + gauss(r) * 0.03)));
  const lines = [0.05, 0.02, -0.02, 0.0].map((d) => {
    let v = 0;
    return Array.from({ length: 90 }, () => (v += d + gauss(r) * 0.16));
  });
  return { R, equity, t, lower, upper, days, scatter, xs, ys, heat, lines };
}

export function graph(): { nodes: GraphNode[]; links: GraphLink[]; kinds: { id: string; label: string }[] } {
  const r = seeded(11);
  const kinds = [
    { id: "rule", label: "Rule" }, { id: "trade", label: "Trade" }, { id: "lesson", label: "Lesson" }, { id: "market", label: "Market" }, { id: "source", label: "Source" },
  ];
  const nodes: GraphNode[] = [];
  const add = (kind: string, n: number, name: string) => {
    for (let i = 1; i <= n; i++) nodes.push({ id: `${kind}${i}`, kind, label: `${name} ${i}` });
  };
  add("market", 4, "Market");
  add("rule", 8, "Rule");
  add("lesson", 14, "Lesson");
  add("source", 5, "Source");
  add("trade", 29, "Trade");
  const pick = (k: string, n: number) => `${k}${1 + Math.floor(r() * n)}`;
  const links: GraphLink[] = [];
  for (const n of nodes) {
    if (n.kind === "trade") links.push({ source: n.id, target: pick("rule", 8) }, { source: n.id, target: pick("market", 4) });
    if (n.kind === "lesson") links.push({ source: n.id, target: pick("trade", 29) }, { source: n.id, target: pick("source", 5) });
    if (n.kind === "rule") links.push({ source: n.id, target: pick("source", 5) });
  }
  return { nodes, links, kinds };
}
