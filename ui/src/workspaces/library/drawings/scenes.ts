import { type Bar, place, walk } from "./candles";

/* Each rule as candles. A scene is built from the numbers on the rule card and nothing else, so moving a number
   moves the drawing. Prices run from 0 to 100 and mean nothing: these are drawings, never market data. */

type Tone = "danger";
export type Item =
  | { t: "level"; y: number; from: number; to: number; label?: string; short?: string; below?: boolean; dash?: boolean; at?: "start" | "end" }
  | { t: "zone"; from: number; to: number; top: number; bottom: number }
  | { t: "hatch"; from: number; to: number; label?: string }
  /** A measured stretch of bars under the candles. */
  | { t: "span"; from: number; to: number; row?: 0 | 1; label: string; short?: string; anchor?: "start" | "middle" | "end" }
  | { t: "ruler"; top: number; bottom: number; marks: ReadonlyArray<{ at: number; label: string }> }
  /** "upper" and "lower" stand beside the candle, at its top or bottom. */
  | { t: "note"; i: number; place: "above" | "below" | "upper" | "lower"; label: string; short?: string; ring?: boolean; tone?: Tone; anchor?: "start" | "middle" | "end" }
  /** The one hand of the drawing: the close of bar `i`, when something is known. */
  | { t: "hand"; i: number; label: string; short?: string; tone?: Tone };

export interface Scene {
  key: string;
  /** Name of this case, for the switch above the drawing. */
  name: string;
  candle: string;
  bars: Bar[];
  /** A second set of candles on the same time scale, drawn quietly. */
  behind?: Bar[];
  items: Item[];
  /** What the drawing shows, in one or two sentences. Read out in place of the picture and printed under it. */
  says: string;
}

export type Numbers = Readonly<Record<string, number>>;
const pct = (v: number) => `${Math.round(v * 100)}%`;
const count = (n: number, one: string) => `${n} ${one}${n === 1 ? "" : "s"}`;
const whole = (v: number | undefined, fallback: number) => Math.max(1, Math.round(v ?? fallback));

function swing(p: Numbers): Scene[] {
  const left = whole(p.swing_left, 2);
  const right = whole(p.swing_right, 2);
  const k = Math.max(4, 15 - left) + left;
  const end = k + right + Math.max(5, 16 - right);
  const top = 84;
  const path = (after: number) =>
    [
      [0, 40],
      [Math.round(k * 0.42), 22],
      [k - 1, 66],
      [k, 74],
      [k + right, after],
      [end - 3, 30],
      [end, 42],
    ] as const;
  const limits = (i: number) => (i === k ? ([0, top] as const) : ([4, i < k ? top - 5 : top - 3] as const));
  const holds = walk(path(56), 11, limits);
  place(holds, k, { h: top });
  const broken = walk(
    [
      [0, 40],
      [Math.round(k * 0.42), 22],
      [k - 1, 66],
      [k, 74],
      [k + Math.max(1, right - 1), 72],
      [end, 88],
    ],
    12,
    (i) => (i > k + right ? undefined : i < k + right ? limits(i) : [0, 100]),
  );
  place(broken, k, { h: top });
  place(broken, k + right, { c: 86, h: 94 });
  const spans: Item[] = [
    { t: "span", from: k - left, to: k - 1, label: `${count(left, "bar")} before`, short: `${left} before`, anchor: "end" },
    { t: "span", from: k + 1, to: k + right, label: `${count(right, "bar")} after`, short: `${right} after`, anchor: "start" },
  ];
  return [
    {
      key: "holds",
      name: "A swing high",
      candle: "15-minute candles",
      bars: holds,
      items: [
        { t: "level", y: top, from: k, to: end, dash: true },
        { t: "note", i: k, place: "above", label: "Swing high", ring: true },
        ...spans,
        { t: "hand", i: k + right, label: "Known from here", short: "Known here" },
      ],
      says: `The high stands above ${count(left, "bar")} before it and is not exceeded by ${count(right, "bar")} after it. It exists only once the last of those has closed. A swing low is the mirror image.`,
    },
    {
      key: "fails",
      name: "Not a swing",
      candle: "15-minute candles",
      bars: broken,
      items: [
        { t: "level", y: top, from: k, to: end, dash: true },
        { t: "note", i: k, place: "above", label: "Only a high so far", short: "Only a high", anchor: "end" },
        ...spans,
        { t: "note", i: k + right, place: "below", label: "Goes higher before the count is done", short: "Goes higher", ring: true, anchor: "start" },
      ],
      says: `One of the ${count(right, "bar")} after the high goes above it, so the high never becomes a swing.`,
    },
  ];
}

function indication(): Scene[] {
  const base = (after: readonly (readonly [number, number])[]) =>
    walk([[0, 38], [9, 54], [10, 58], [14, 44], [22, 28], [30, 55], ...after], 21, (i) => (i <= 30 ? [24, i === 10 ? 64 : 61] : undefined));
  const holds = base([
    [31, 72],
    [36, 82],
    [38, 78],
    [42, 88],
  ]);
  place(holds, 10, { h: 64 });
  place(holds, 31, { o: 55, c: 73, h: 76, l: 53 });
  const fails = base([
    [31, 57],
    [37, 44],
    [42, 38],
  ]);
  place(fails, 10, { h: 64 });
  place(fails, 31, { o: 55, c: 58, h: 76, l: 53 });
  const level: Item = { t: "level", y: 64, from: 10, to: 42, label: "Last unbroken swing high", short: "Swing high", at: "start" };
  return [
    {
      key: "holds",
      name: "Counts",
      candle: "15-minute candles",
      bars: holds,
      items: [level, { t: "note", i: 31, place: "lower", label: "The body closes beyond", short: "Body beyond", ring: true }, { t: "hand", i: 31, label: "Indication" }],
      says: "The body of a 15-minute candle closes beyond the last unbroken swing high. That is the indication, not the entry.",
    },
    {
      key: "fails",
      name: "Wick only",
      candle: "15-minute candles",
      bars: fails,
      items: [level, { t: "note", i: 31, place: "upper", label: "Closes back inside", ring: true }, { t: "hand", i: 31, label: "Recorded as rejected", short: "Rejected" }],
      says: "The wick goes through the swing high but the candle closes back inside. No indication; the attempt is recorded as rejected.",
    },
  ];
}

function correction(p: Numbers): Scene[] {
  const min = p.min_retrace_frac ?? 0.25;
  const max = p.max_retrace_frac ?? 0.9;
  const origin = 12;
  const top = 88;
  const leg = top - origin;
  const at = (share: number) => top - leg * share;
  const scene = (key: string, name: string, depth: number, after: number, note: string, short: string, says: string, tone?: Tone): Scene => {
    const low = at(depth);
    // A very small pullback leaves less room under the furthest price than the usual gap of three.
    const roof = Math.max(top - 3, low + (top - low) * 0.8);
    const bars = walk(
      [
        [0, 30],
        [5, 17],
        [13, 48],
        [16, 44],
        [23, Math.max(82, (low + top) / 2)],
        [26, at(depth * 0.45)],
        [33, low + Math.min(3, (roof - low) / 2)],
        [40, after],
      ],
      34,
      (i) => (i > 23 ? [low, i > 34 && after > top ? 98 : i > 34 ? 92 : roof] : [origin, i === 23 ? top : top - 4]),
    );
    place(bars, 5, { l: origin });
    place(bars, 23, { h: top });
    place(bars, 33, { l: at(depth) });
    return {
      key,
      name,
      candle: "5-minute candles",
      bars,
      items: [
        { t: "zone", from: 23, to: 40, top: at(min), bottom: at(max) },
        { t: "level", y: top, from: 23, to: 40, dash: true },
        { t: "level", y: origin, from: 5, to: 40, dash: true, label: "Origin swing", at: "start", below: true },
        { t: "note", i: 23, place: "above", label: "Furthest price", ring: false },
        // A pullback that nearly erases the leg ends on the origin line, so its words stand beside the candle.
        { t: "note", i: 33, place: tone ? "lower" : "below", label: note, short, ring: true, tone, anchor: tone ? "end" : undefined },
        {
          t: "ruler",
          top,
          bottom: origin,
          marks: [
            { at: 0, label: "0%" },
            { at: min, label: `${pct(min)} least` },
            { at: max, label: `${pct(max)} most` },
            { at: 1, label: "100%" },
          ],
        },
      ],
      says,
    };
  };
  const good = min + (max - min) * 0.45;
  const shallow = min * 0.6;
  const deep = Math.min(1.06, max + 0.06);
  return [
    scene(
      "holds",
      "In range",
      good,
      at(good * 0.45),
      `Gives back ${pct(good)}`,
      pct(good),
      `The leg runs from the origin swing to the furthest price. This pullback gives back ${pct(good)} of it, inside the allowed ${pct(min)} to ${pct(max)}.`,
    ),
    scene(
      "shallow",
      "Too shallow",
      shallow,
      96,
      `Only ${pct(shallow)}`,
      pct(shallow),
      `Price gives back ${pct(shallow)} of the leg and resumes at once. Less than ${pct(min)} is a pause, not a correction.`,
    ),
    scene(
      "deep",
      "Too deep",
      deep,
      at(deep * 0.86),
      `${pct(deep)}: the impulse is erased`,
      `${pct(deep)}: erased`,
      `Price gives back ${pct(deep)} of the leg, more than the ${pct(max)} allowed. The impulse is erased and the wave ends.`,
      "danger",
    ),
  ];
}

function continuation(): Scene[] {
  const path = (after: readonly (readonly [number, number])[], cap = 60) =>
    walk([[0, 86], [4, 72], [7, 76], [12, 50], [16, 58], [24, 28], [28, 38], [32, 54], ...after], 43, (i) =>
      i > 32 ? undefined : i >= 13 ? [i === 24 ? 24 : 26, i === 16 ? 63 : cap] : [40, i < 3 ? 94 : 84],
    );
  const swingAndEnd: Item[] = [
    { t: "level", y: 63, from: 16, to: 43, label: "Last lower high", at: "start" },
    { t: "level", y: 24, from: 24, to: 43, dash: true, label: "End of the correction", at: "start", below: true },
  ];
  const fix = (bars: Bar[], bar: Partial<Bar>) => {
    place(bars, 16, { h: 63 });
    place(bars, 24, { l: 24 });
    place(bars, 33, bar);
    return bars;
  };
  const holds = fix(
    path([
      [33, 69],
      [37, 79],
      [39, 75],
      [43, 88],
    ]),
    { o: 54, c: 70, h: 73, l: 52 },
  );
  const wick = fix(
    path([
      [33, 57],
      [36, 50],
      [40, 56],
      [43, 52],
    ]),
    { o: 54, c: 58, h: 72, l: 52 },
  );
  const failed = fix(
    path([
      [33, 68],
      [35, 60],
      [38, 32],
      [39, 17],
      [43, 13],
    ]),
    { o: 54, c: 69, h: 72, l: 52 },
  );
  place(failed, 39, { c: 15, l: 11 });
  return [
    {
      key: "holds",
      name: "Counts",
      candle: "5-minute candles",
      bars: holds,
      items: [
        ...swingAndEnd,
        { t: "note", i: 33, place: "lower", label: "The body closes beyond", short: "Body beyond", ring: true },
        { t: "hand", i: 33, label: "Wave confirmed", short: "Confirmed" },
      ],
      says: "The correction leaves a last lower high. A closed 5-minute body beyond it, in the direction of the indication, confirms the wave.",
    },
    {
      key: "wick",
      name: "Not closed beyond",
      candle: "5-minute candles",
      bars: wick,
      items: [...swingAndEnd, { t: "note", i: 33, place: "upper", label: "Trades beyond, closes inside", short: "Closes inside", ring: true, anchor: "end" }],
      says: "The candle trades beyond the last lower high but closes below it. Nothing is confirmed and the engine keeps waiting.",
    },
    {
      key: "failed",
      name: "Fails later",
      candle: "5-minute candles",
      bars: failed,
      items: [
        ...swingAndEnd,
        { t: "note", i: 33, place: "above", label: "Confirmed", ring: true },
        { t: "hand", i: 39, label: "Confirmation failed", short: "Failed", tone: "danger" },
      ],
      says: "After the confirmation a 5-minute body closes beyond the end of the correction. The confirmation has failed.",
    },
  ];
}

function invalidation(): Scene[] {
  const path = (after: readonly (readonly [number, number])[]) =>
    walk([[0, 52], [6, 38], [13, 64], [16, 60], [20, 84], [25, 66], [28, 46], ...after], 57, (i) => (i <= 28 ? [i === 6 ? 32 : 35, 92] : undefined));
  const origin: Item = { t: "level", y: 32, from: 6, to: 41, dash: true, label: "Origin swing", at: "start", below: true };
  const ends = path([
    [29, 24],
    [32, 27],
    [37, 18],
    [41, 22],
  ]);
  place(ends, 6, { l: 32 });
  place(ends, 29, { o: 46, c: 22, h: 47, l: 19 });
  const stays = path([
    [29, 40],
    [33, 52],
    [37, 60],
    [41, 56],
  ]);
  place(stays, 6, { l: 32 });
  place(stays, 29, { o: 46, c: 40, h: 47, l: 21 });
  return [
    {
      key: "holds",
      name: "Ends the wave",
      candle: "15-minute candles",
      bars: ends,
      items: [
        origin,
        { t: "hatch", from: 30, to: 31, label: "Stands aside" },
        { t: "note", i: 29, place: "lower", label: "The body closes beyond the origin", short: "Body beyond", ring: true, tone: "danger", anchor: "end" },
        { t: "hand", i: 29, label: "The wave ends", short: "Ends", tone: "danger" },
      ],
      says: "A 15-minute body closes beyond the origin swing. The wave is over, and the engine stands aside for at least one more candle.",
    },
    {
      key: "wick",
      name: "Wick only",
      candle: "15-minute candles",
      bars: stays,
      items: [origin, { t: "note", i: 29, place: "lower", label: "Closes back inside", ring: true }],
      says: "The wick goes beyond the origin and the candle closes back inside. By this rule the wave is still alive.",
    },
  ];
}

function expiry(p: Numbers): Scene[] {
  const first = whole(p.correction_expiry_bars, 16);
  const second = whole(p.continuation_expiry_bars, 12);
  const b = 9;
  const seen = b + Math.max(1, Math.round(first * 0.55));
  const top = b + Math.min(3, seen - b - 1);
  const done = seen + Math.max(1, Math.round(second * 0.6));
  const end = Math.max(seen + second, b + first) + 3;
  const one: Item = { t: "span", from: b + 1, to: b + first, row: 0, label: `${count(first, "candle")} for the correction`, short: `${first} for the correction`, anchor: "start" };
  const two: Item = {
    t: "span",
    from: seen + 1,
    to: seen + second,
    row: 1,
    label: `${count(second, "candle")} for the continuation`,
    short: `${second} for the continuation`,
    anchor: "start",
  };
  const start = [
    [0, 34],
    [3, 20],
    [b - 1, 44],
  ] as const;
  const marked: Item = { t: "note", i: b, place: "above", label: "Indication", ring: true, anchor: "end" };
  const inTime = walk([...start, [b, 60], ...(top > b ? [[top, 84] as const] : []), [seen, 42], [done, 74], [end, 92]], 63, undefined, 6);
  const noCorrection = walk([...start, [b, 60], [b + Math.max(1, Math.round(first * 0.3)), 82], [b + first, 80], [end, 77]], 64, (i) => (i > b + 1 ? [66, 90] : undefined), 6);
  const noContinuation = walk(
    [...start, [b, 60], ...(top > b ? [[top, 84] as const] : []), [seen, 42], [seen + second, 47], [end, 41]],
    65,
    (i) => (i > seen ? [32, 58] : undefined),
    6,
  );
  return [
    {
      key: "holds",
      name: "In time",
      candle: "15-minute candles",
      bars: inTime,
      items: [
        marked,
        one,
        two,
        { t: "note", i: seen, place: "below", label: "Correction seen", short: "Correction", ring: true },
        { t: "hand", i: done, label: "Confirmed in time", short: "In time" },
      ],
      says: `The correction comes within ${count(first, "candle")} of the indication and the continuation within ${count(second, "candle")} after that.`,
    },
    {
      key: "first",
      name: "No correction",
      candle: "15-minute candles",
      bars: noCorrection,
      items: [marked, one, { t: "hand", i: b + first, label: "Expired" }],
      says: `${count(first, "candle")} pass after the indication without a large enough correction. The setup has expired.`,
    },
    {
      key: "second",
      name: "No continuation",
      candle: "15-minute candles",
      bars: noContinuation,
      items: [
        marked,
        one,
        two,
        { t: "note", i: seen, place: "below", label: "Correction seen", short: "Correction", ring: true, anchor: "end" },
        { t: "hand", i: seen + second, label: "Expired" },
      ],
      says: `The correction comes, but ${count(second, "candle")} pass after it without a confirmed continuation. The setup has expired.`,
    },
  ];
}

/** Bars of the whole wave and where its parts are. */
export function wholeWave(p: Numbers) {
  const left = whole(p.swing_left, 2);
  const right = whole(p.swing_right, 2);
  const min = p.min_retrace_frac ?? 0.25;
  const max = p.max_retrace_frac ?? 0.9;
  const depth = min + (max - min) * 0.4;
  const [k, origin, broken, extreme, low, lower, close, end] = [12, 22, 30, 37, 48, 44, 55, 63];
  const top = 86;
  const bottom = 20;
  const deep = top - (top - bottom) * depth;
  const lowerHigh = deep + (top - deep) * 0.5;
  const bars = walk(
    [
      [0, 30],
      [k, 47],
      [k + 4, 36],
      [origin, 26],
      [broken - 1, 44],
      [broken, 60],
      [extreme, 81],
      [lower - 2, deep + (top - deep) * 0.25],
      [lower, lowerHigh - 3],
      [low, deep + 4],
      [close - 1, lowerHigh - 4],
      [close, lowerHigh + 6],
      [end, 94],
    ],
    75,
    (i) =>
      i < broken
        ? [i === origin ? bottom : bottom + 3, i === k ? 52 : 49.5]
        : i <= extreme
          ? [30, i === extreme ? top : top - 3]
          : i < close
            ? [i === low ? deep : deep + 1, i === lower ? lowerHigh : i > lower ? lowerHigh - 1.5 : top - 4]
            : undefined,
    8,
  );
  place(bars, k, { h: 52 });
  place(bars, origin, { l: bottom });
  place(bars, extreme, { h: top });
  place(bars, lower, { h: lowerHigh });
  place(bars, low, { l: deep });
  return {
    bars,
    k,
    left,
    right,
    origin,
    broken,
    extreme,
    low,
    lower,
    close,
    end,
    top,
    bottom,
    deep,
    lowerHigh,
    swingTop: 52,
    zone: [top - (top - bottom) * min, top - (top - bottom) * max] as const,
  };
}

function mirror(p: Numbers): Scene[] {
  const w = wholeWave(p);
  // The rising wave fills the upper half; the falling one is its reflection in the middle line.
  const up = (y: number) => 54 + y * 0.46;
  const down = (y: number) => 100 - up(y);
  const flip = (f: (y: number) => number, over: boolean) => w.bars.map((b) => ({ o: f(b.o), c: f(b.c), h: f(over ? b.l : b.h), l: f(over ? b.h : b.l) }));
  return [
    {
      key: "holds",
      name: "Mirror image",
      candle: "15 and 5 minute candles",
      bars: flip(down, true),
      behind: flip(up, false),
      items: [
        { t: "level", y: 50, from: 0, to: w.end },
        { t: "level", y: down(w.swingTop), from: w.k, to: w.broken + 2, label: "Swing low", at: "start", below: true, dash: true },
        { t: "note", i: w.broken, place: "below", label: "Closes below", ring: true, anchor: "end" },
        { t: "note", i: w.low, place: "above", label: "Corrects upwards", short: "Corrects", ring: true },
        { t: "hand", i: w.close, label: "Confirmed downwards", short: "Confirmed" },
      ],
      says: "The falling wave is the rising one turned upside down: it breaks a swing low, corrects upwards and continues down. It is approved on its own, because proof for one direction is not proof for the other.",
    },
  ];
}

function news(p: Numbers): Scene[] {
  const minutes = Math.max(0, p.news_blackout_min ?? 15);
  const per = minutes <= 60 ? 5 : minutes <= 120 ? 10 : 15;
  const side = minutes / per;
  const mid = Math.ceil(side) + 14;
  const end = mid * 2;
  const bars = walk(
    [
      [0, 44],
      [Math.round(mid / 2), 52],
      [mid - 1, 47],
      [mid, 72],
      [mid + 1, 62],
      [mid + 3, 78],
      [mid + Math.round(mid / 2), 66],
      [end, 74],
    ],
    88,
    (i) => (i < mid ? [36, 60] : undefined),
    6,
  );
  place(bars, mid, { h: 90, l: 30 });
  const items: Item[] = [{ t: "hand", i: mid - 1, label: "Release" }];
  if (minutes > 0)
    items.unshift(
      { t: "hatch", from: mid - side, to: mid + side - 1 },
      { t: "span", from: mid - side, to: mid - 1, label: `${Math.round(minutes)} minutes before`, short: `${Math.round(minutes)} min before`, anchor: "end" },
      { t: "span", from: mid, to: mid + side - 1, label: `${Math.round(minutes)} minutes after`, short: `${Math.round(minutes)} min after`, anchor: "start" },
    );
  return [
    {
      key: "holds",
      name: "News window",
      candle: `${per}-minute candles`,
      bars,
      items,
      says:
        minutes > 0
          ? `No new trade from ${count(Math.round(minutes), "minute")} before a high-impact release until ${count(Math.round(minutes), "minute")} after it.`
          : "At zero minutes there is no window: a trade could be opened right at the release.",
    },
  ];
}

const SCENES: Record<string, (p: Numbers) => Scene[]> = {
  "icc.swing": swing,
  "icc.indication": indication,
  "icc.correction": correction,
  "icc.continuation": continuation,
  "icc.invalidation": invalidation,
  "icc.expiry": expiry,
  "icc.bearish": mirror,
  "icc.news_blackout": news,
};

/** The drawings for a rule: first the case that counts, then what does not. Empty for rules without a drawing. */
export function scenesFor(id: string, numbers: Numbers): Scene[] {
  return SCENES[id]?.(numbers) ?? [];
}
