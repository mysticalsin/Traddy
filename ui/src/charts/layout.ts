import { seeded } from "./math.ts";

export interface LayoutInput {
  nodes: { id: string }[];
  links: { source: string; target: string }[];
}

/**
 * Force layout in a unit-free plane. The same input and seed always give the same positions.
 * Cost grows with the square of the node count, so the number of rounds shrinks for large graphs.
 */
export function forceLayout({ nodes, links }: LayoutInput, seed = 1): { x: number; y: number }[] {
  const n = nodes.length;
  const rnd = seeded(seed);
  const at = new Map(nodes.map((d, i) => [d.id, i]));
  const x = new Float64Array(n);
  const y = new Float64Array(n);
  const vx = new Float64Array(n);
  const vy = new Float64Array(n);
  // Start on a sunflower spiral with a little noise: evenly spread, no two nodes on one spot.
  for (let i = 0; i < n; i++) {
    const r = 26 * Math.sqrt(i + 0.5);
    const a = i * 2.399963;
    x[i] = r * Math.cos(a) + rnd();
    y[i] = r * Math.sin(a) + rnd();
  }
  const edges = links.map((l) => [at.get(l.source), at.get(l.target)] as const).filter((e): e is readonly [number, number] => e[0] != null && e[1] != null && e[0] !== e[1]);
  const degree = new Float64Array(n);
  for (const [a, b] of edges) {
    degree[a]!++;
    degree[b]!++;
  }
  const rounds = Math.max(40, Math.min(300, Math.floor(3e7 / (n * n + 1))));
  for (let k = 0; k < rounds; k++) {
    const heat = 1 - k / rounds;
    for (let i = 0; i < n; i++) {
      for (let j = i + 1; j < n; j++) {
        const dx = x[i]! - x[j]!;
        const dy = y[i]! - y[j]!;
        const f = (1400 / (dx * dx + dy * dy + 20)) * heat;
        vx[i]! += dx * f * 0.1;
        vy[i]! += dy * f * 0.1;
        vx[j]! -= dx * f * 0.1;
        vy[j]! -= dy * f * 0.1;
      }
    }
    for (const [a, b] of edges) {
      const dx = x[b]! - x[a]!;
      const dy = y[b]! - y[a]!;
      const d = Math.hypot(dx, dy) || 1;
      // Hubs get softer springs, or their neighbours collapse onto them.
      const f = ((d - 62) / d) * 0.5 * heat / Math.sqrt(Math.min(degree[a]!, degree[b]!));
      vx[a]! += dx * f;
      vy[a]! += dy * f;
      vx[b]! -= dx * f;
      vy[b]! -= dy * f;
    }
    for (let i = 0; i < n; i++) {
      vx[i]! -= x[i]! * 0.012 * heat;
      vy[i]! -= y[i]! * 0.012 * heat;
      const v = Math.hypot(vx[i]!, vy[i]!);
      const cap = 24 / Math.max(24, v);
      x[i]! += vx[i]! * cap;
      y[i]! += vy[i]! * cap;
      vx[i]! *= 0.6;
      vy[i]! *= 0.6;
    }
  }
  return Array.from({ length: n }, (_, i) => ({ x: x[i]!, y: y[i]! }));
}
