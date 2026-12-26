import { type KeyboardEvent, useEffect, useMemo, useRef, useState } from "react";
import css from "./GraphView.module.css";
import { type ChartProps, Frame, frame } from "./Frame.tsx";
import { forceLayout } from "./layout.ts";
import { clamp, extent } from "./math.ts";

export interface GraphNode {
  id: string;
  label: string;
  /** Must match an id in `kinds`. */
  kind: string;
  /** Extra line for the tooltip and table. */
  detail?: string;
}
export interface GraphLink {
  source: string;
  target: string;
  label?: string;
}

export interface GraphViewProps extends ChartProps {
  nodes: GraphNode[];
  links: GraphLink[];
  /** Kinds in fixed order. Each takes the next shape: circle, square, triangle, diamond, hexagon, cross, ring, bar. */
  kinds: { id: string; label: string }[];
  /** Same seed and data give the same picture. */
  seed?: number;
  selected?: string | null;
  onSelect?: (id: string) => void;
}

const SHAPES = [
  "M-5 0a5 5 0 1 0 10 0a5 5 0 1 0-10 0Z",
  "M-4.5-4.5h9v9h-9Z",
  "M0-6L5.5 4.5h-11Z",
  "M0-6.5L6.5 0L0 6.5L-6.5 0Z",
  "M-3-5.2h6L6 0L3 5.2h-6L-6 0Z",
  "M-2-6h4v4h4v4h-4v4h-4v-4h-4v-4h4Z",
  "M-6 0a6 6 0 1 0 12 0a6 6 0 1 0-12 0ZM-2.5 0a2.5 2.5 0 1 1 5 0a2.5 2.5 0 1 1-5 0Z",
  "M-6.5-2.5h13v5h-13Z",
];

/** A node and link graph you can pan, zoom and walk with the arrow keys. Kinds differ by shape. */
export function GraphView(p: GraphViewProps) {
  const { label, nodes, links, kinds, seed = 1, height = 420, selected, onSelect } = p;
  const pos = useMemo(() => forceLayout({ nodes, links }, seed), [nodes, links, seed]);
  const index = useMemo(() => new Map(nodes.map((n, i) => [n.id, i])), [nodes]);
  const near = useMemo(() => {
    const m = nodes.map(() => new Set<number>());
    for (const l of links) {
      const [a, b] = [index.get(l.source), index.get(l.target)];
      if (a == null || b == null) continue;
      m[a]!.add(b);
      m[b]!.add(a);
    }
    return m;
  }, [nodes, links, index]);
  const [view, setView] = useState<{ k: number; x: number; y: number } | null>(null);
  const [active, setActive] = useState<number | null>(null);
  const [spoken, setSpoken] = useState("");
  const drag = useRef<{ x: number; y: number; moved: boolean } | null>(null);
  const svg = useRef<SVGSVGElement>(null);
  const size = useRef({ w: 0, v: { k: 1, x: 0, y: 0 } });

  useEffect(() => setView(null), [pos]);

  const fit = (w: number) => {
    const [x0, x1] = extent(pos.map((q) => q.x));
    const [y0, y1] = extent(pos.map((q) => q.y));
    // Room for labels at the right edge and for the shapes themselves.
    const k = clamp(Math.min((w - 150) / (x1 - x0 || 1), (height - 60) / (y1 - y0 || 1)), 0.1, 1.8);
    return { k, x: w / 2 - ((x0 + x1) / 2) * k - 25, y: height / 2 - ((y0 + y1) / 2) * k };
  };
  const zoom = (f: number, cx: number, cy: number) => {
    const { v } = size.current;
    const k = clamp(v.k * f, 0.1, 6);
    setView({ k, x: cx - ((cx - v.x) / v.k) * k, y: cy - ((cy - v.y) / v.k) * k });
  };

  // React attaches wheel listeners as passive, and zooming must stop the page from scrolling.
  // Attached per event through a stable function, because the svg mounts only after measuring.
  const wheel = useRef((e: WheelEvent) => {
    if (!svg.current || document.activeElement !== svg.current && !e.ctrlKey && !e.metaKey) return;
    e.preventDefault();
    const b = svg.current.getBoundingClientRect();
    zoomRef.current(e.deltaY < 0 ? 1.15 : 1 / 1.15, e.clientX - b.left, e.clientY - b.top);
  });
  const zoomRef = useRef(zoom);
  zoomRef.current = zoom;
  const attach = (el: SVGSVGElement | null) => {
    svg.current?.removeEventListener("wheel", wheel.current);
    el?.addEventListener("wheel", wheel.current, { passive: false });
    svg.current = el;
  };

  const say = (i: number) => {
    const n = nodes[i]!;
    return `${n.label}, ${kinds.find((k) => k.id === n.kind)?.label ?? n.kind}, ${near[i]!.size} links`;
  };
  const go = (i: number) => {
    setActive(i);
    setSpoken(say(i));
    const { w, v } = size.current;
    const [sx, sy] = [pos[i]!.x * v.k + v.x, pos[i]!.y * v.k + v.y];
    if (sx < 30 || sy < 30 || sx > w - 30 || sy > height - 30) setView({ k: v.k, x: w / 2 - pos[i]!.x * v.k, y: height / 2 - pos[i]!.y * v.k });
  };
  const onKey = (e: KeyboardEvent) => {
    const { w } = size.current;
    const dir = { ArrowRight: [1, 0], ArrowLeft: [-1, 0], ArrowDown: [0, 1], ArrowUp: [0, -1] }[e.key];
    if (dir) {
      e.preventDefault();
      if (active == null) {
        // Start at the best connected node.
        go(near.reduce((m, s, i) => (s.size > near[m]!.size ? i : m), 0));
        return;
      }
      const o = pos[active]!;
      let best = -1;
      let score = Infinity;
      pos.forEach((q, i) => {
        const [dx, dy] = [q.x - o.x, q.y - o.y];
        const along = dx * dir[0]! + dy * dir[1]!;
        if (i === active || along <= 0) return;
        const off = Math.abs(dx * dir[1]!) + Math.abs(dy * dir[0]!);
        // Linked nodes count as closer, so arrows tend to follow the graph.
        const s = (along + off * 2) * (near[active]!.has(i) ? 0.5 : 1);
        if (s < score) [score, best] = [s, i];
      });
      if (best >= 0) go(best);
    } else if (e.key === "+" || e.key === "=") zoom(1.25, w / 2, height / 2);
    else if (e.key === "-") zoom(0.8, w / 2, height / 2);
    else if (e.key === "0") setView(null);
    else if (e.key === "Enter" && active != null) onSelect?.(nodes[active]!.id);
    else if (e.key === "Escape") setActive(null);
  };

  return (
    <Frame
      {...p}
      height={height}
      empty={nodes.length === 0 && "Nothing is linked yet."}
      spoken={spoken}
      legend={kinds.map((k, i) => (
        <span key={k.id}><svg width="14" height="14" viewBox="-7 -7 14 14" aria-hidden="true"><path d={SHAPES[i % 8]} fill="var(--ink)" fillRule="evenodd" /></svg>{k.label}</span>
      ))}
      table={() => ({ columns: ["Name", "Kind", "Linked to", "Detail"], rows: nodes.map((n, i) => [n.label, kinds.find((k) => k.id === n.kind)?.label ?? n.kind, [...near[i]!].map((j) => nodes[j]!.label).join(", "), n.detail ?? ""]) })}
      tip={active == null ? null : (w) => {
        const v = view ?? fit(w);
        const n = nodes[active]!;
        return { x: pos[active]!.x * v.k + v.x, y: clamp(pos[active]!.y * v.k + v.y + 12, 0, height - 60), title: kinds.find((k) => k.id === n.kind)?.label, rows: [{ value: n.label }, { value: String(near[active]!.size), name: near[active]!.size === 1 ? "link" : "links" }, ...(n.detail ? [{ value: "", name: n.detail }] : [])] };
      }}
    >
      {(w) => {
        const v = view ?? fit(w);
        size.current = { w, v };
        const focus = active ?? (selected != null ? index.get(selected) ?? null : null);
        const lit = (i: number) => focus == null || i === focus || near[focus]!.has(i);
        const sx = (i: number) => pos[i]!.x * v.k + v.x;
        const sy = (i: number) => pos[i]!.y * v.k + v.y;
        // Labels: the focused node and its neighbours first, then the best connected, each only where it fits.
        const boxes: [number, number, number, number][] = nodes.map((_, i) => [sx(i) - 7, sy(i) - 7, sx(i) + 7, sy(i) + 7]);
        const named = new Set<number>();
        const rank = nodes.map((_, i) => i).sort((a, b) => Number(focus != null && lit(b)) - Number(focus != null && lit(a)) || near[b]!.size - near[a]!.size || a - b);
        for (const i of rank) {
          if (named.size > 80) break;
          const b: [number, number, number, number] = [sx(i) + 9, sy(i) - 6, sx(i) + 12 + nodes[i]!.label.length * 6, sy(i) + 6];
          if (i !== focus && boxes.some((o) => b[0] < o[2] && b[2] > o[0] && b[1] < o[3] && b[3] > o[1])) continue;
          boxes.push(b);
          named.add(i);
        }
        return (
          <>
            <svg
              ref={attach} className={css.graph} width={w} height={height} tabIndex={0} role="application"
              aria-label={`${label}. Arrow keys walk between nodes, plus and minus zoom, zero fits, Enter opens.`}
              onKeyDown={onKey} onBlur={() => setActive(null)}
              onPointerDown={(e) => { drag.current = { x: e.clientX, y: e.clientY, moved: false }; }}
              onPointerMove={(e) => {
                const d = drag.current;
                if (!d || (!d.moved && Math.hypot(e.clientX - d.x, e.clientY - d.y) < 4)) return;
                if (!d.moved) e.currentTarget.setPointerCapture(e.pointerId);
                const c = size.current.v;
                setView({ k: c.k, x: c.x + e.clientX - d.x, y: c.y + e.clientY - d.y });
                drag.current = { x: e.clientX, y: e.clientY, moved: true };
              }}
              onPointerUp={() => { drag.current = null; }}
              onPointerLeave={() => { if (!drag.current?.moved) drag.current = null; }}
            >
              {links.map((l, i) => {
                const [a, b] = [index.get(l.source), index.get(l.target)];
                if (a == null || b == null) return null;
                const on = focus != null && (a === focus || b === focus);
                return <line key={i} x1={sx(a)} y1={sy(a)} x2={sx(b)} y2={sy(b)} stroke={on ? "var(--ink)" : "var(--line-strong)"} strokeWidth={on ? 1.5 : 1} opacity={focus == null || on ? 1 : 0.4} />;
              })}
              {nodes.map((n, i) => (
                <g key={n.id} transform={`translate(${sx(i).toFixed(1)} ${sy(i).toFixed(1)})`} opacity={lit(i) ? 1 : 0.35} onPointerEnter={() => { if (!drag.current?.moved) setActive(i); }} onPointerLeave={() => setActive(null)} onClick={() => onSelect?.(n.id)}>
                  <circle r="13" fill="transparent" />
                  {(i === focus || n.id === selected) && <circle r="11" fill="none" stroke="var(--ink)" strokeWidth="1.5" />}
                  <path d={SHAPES[Math.max(0, kinds.findIndex((k) => k.id === n.kind)) % 8]} fill="var(--ink)" fillRule="evenodd" stroke="var(--surface)" strokeWidth="2" paintOrder="stroke" />
                  {named.has(i) && <text className={i === focus ? frame.strong : undefined} x="10" dy="0.35em" stroke="var(--surface)" strokeWidth="3" paintOrder="stroke">{n.label}</text>}
                </g>
              ))}
            </svg>
            <div className={css.zoom}>
              <button type="button" aria-label="Zoom in" onClick={() => zoom(1.25, w / 2, height / 2)}>+</button>
              <button type="button" aria-label="Zoom out" onClick={() => zoom(0.8, w / 2, height / 2)}>{"\u2212"}</button>
              <button type="button" onClick={() => setView(null)}>Fit</button>
            </div>
          </>
        );
      }}
    </Frame>
  );
}
