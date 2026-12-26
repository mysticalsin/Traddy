export const clamp = (v: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, v));

export type Scale = ((v: number) => number) & { invert: (p: number) => number; domain: [number, number] };

export function linear(d0: number, d1: number, r0: number, r1: number): Scale {
  const span = d1 - d0 || 1;
  const f = ((v: number) => r0 + ((v - d0) / span) * (r1 - r0)) as Scale;
  f.invert = (p) => d0 + ((p - r0) / (r1 - r0 || 1)) * span;
  f.domain = [d0, d1];
  return f;
}

/** Clean tick values (1, 2, 5 steps) inside [lo, hi]. */
export function ticks(lo: number, hi: number, count: number): number[] {
  if (!(hi > lo) || count < 1) return [lo];
  const raw = (hi - lo) / count;
  const p = 10 ** Math.floor(Math.log10(raw));
  const n = raw / p;
  const step = (n > 5 ? 10 : n > 2 ? 5 : n > 1 ? 2 : 1) * p;
  const out: number[] = [];
  for (let i = Math.ceil(lo / step - 1e-9); i * step <= hi + step * 1e-9; i++) out.push(Number((i * step).toPrecision(12)));
  return out;
}

/** Decimals needed to tell neighbouring ticks apart. */
export function tickDigits(t: number[]): number {
  if (t.length < 2) return 2;
  const step = Math.abs(t[1]! - t[0]!);
  return clamp(Math.ceil(-Math.log10(step) - 1e-9), 0, 8);
}

export function extent(values: Iterable<number | null | undefined>): [number, number] {
  let lo = Infinity;
  let hi = -Infinity;
  for (const v of values) {
    if (v == null || !Number.isFinite(v)) continue;
    if (v < lo) lo = v;
    if (v > hi) hi = v;
  }
  return lo <= hi ? [lo, hi] : [0, 1];
}

export function pad([lo, hi]: [number, number], share = 0.06): [number, number] {
  const d = hi - lo || Math.abs(hi) || 1;
  return [lo - d * share, hi + d * share];
}

/** Small seeded generator (mulberry32), so layouts and demo data repeat exactly. */
export function seeded(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

/** Index of the last element at or before `x`, or -1. `a` is ascending. */
export function lastAtOrBefore(a: ArrayLike<number>, x: number, n = a.length): number {
  let lo = 0;
  let hi = n;
  while (lo < hi) {
    const m = (lo + hi) >> 1;
    if (a[m]! <= x) lo = m + 1;
    else hi = m;
  }
  return lo - 1;
}

/** SVG path through points. A null value breaks the line. */
export function linePath(xs: number[], ys: (number | null)[]): string {
  let d = "";
  let pen = false;
  for (let i = 0; i < xs.length; i++) {
    const y = ys[i];
    if (y == null || !Number.isFinite(y)) {
      pen = false;
      continue;
    }
    d += `${pen ? "L" : "M"}${xs[i]!.toFixed(1)} ${y.toFixed(1)}`;
    pen = true;
  }
  return d;
}
