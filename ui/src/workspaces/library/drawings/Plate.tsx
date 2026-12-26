import { type CSSProperties, type ReactNode, useEffect, useId, useState } from "react";
import { defaultProfile } from "@/charts";
import { cx } from "@/lib/cx";
import { useTheme } from "@/lib/theme";
import type { Bar } from "./candles";
import type { Item, Scene } from "./scenes";
import s from "./Plate.module.css";

export function useWidth() {
  const [el, ref] = useState<HTMLDivElement | null>(null);
  const [width, setWidth] = useState(0);
  // Kept as state, because the element may appear only after its data has.
  useEffect(() => {
    if (!el) return;
    const o = new ResizeObserver(() => setWidth(el.clientWidth));
    o.observe(el);
    return () => o.disconnect();
  }, [el]);
  return [ref, width] as const;
}

export interface Frame {
  x: (i: number) => number;
  y: (price: number) => number;
  slot: number;
  body: number;
}
export function frame(count: number, box: { left: number; right: number; top: number; bottom: number }, low = 0, high = 100): Frame {
  const slot = (box.right - box.left) / count;
  return {
    x: (i) => box.left + (i + 0.5) * slot,
    y: (p) => box.bottom - ((p - low) / (high - low)) * (box.bottom - box.top),
    slot,
    body: Math.max(1, Math.min(13, Math.round(slot * 0.62))),
  };
}

/** The price range that a drawing has to show, with a little air. */
export function range(bars: readonly Bar[], extra: readonly number[] = []): [number, number] {
  const low = Math.min(...bars.map((b) => b.l), ...extra);
  const high = Math.max(...bars.map((b) => b.h), ...extra);
  const air = (high - low) * 0.03 || 1;
  return [low - air, high + air];
}

/** Candles in the chart's own colours. `ghost` draws outlines only, for a part that nobody has approved yet. */
export function Candles({ bars, f, from = 0, ghost }: { bars: readonly Bar[]; f: Frame; from?: number; ghost?: boolean }) {
  const c = defaultProfile[useTheme()];
  return (
    <g className={ghost ? s.ghost : undefined}>
      {bars.map((b, n) => {
        const x = Math.round(f.x(from + n)) + 0.5;
        const up = b.c >= b.o;
        const [y1, y2] = [f.y(Math.max(b.o, b.c)), f.y(Math.min(b.o, b.c))];
        return (
          <g key={n}>
            <line x1={x} x2={x} y1={f.y(b.h)} y2={f.y(b.l)} stroke={ghost ? undefined : up ? c.upWick : c.downWick} />
            {f.body < 2 ? (
              <line x1={x} x2={x} y1={y1} y2={Math.max(y2, y1 + 1)} strokeWidth={1.6} stroke={ghost ? undefined : up ? c.upBorder : c.downBorder} />
            ) : (
              <rect
                x={x - f.body / 2}
                y={y1}
                width={f.body}
                height={Math.max(1, y2 - y1)}
                fill={ghost ? undefined : up ? c.upBody : c.downBody}
                stroke={ghost ? undefined : up ? c.upBorder : c.downBorder}
              />
            )}
          </g>
        );
      })}
    </g>
  );
}

const CHAR = 6.3;
type Anchor = "start" | "middle" | "end";
/** Keeps a label inside the drawing by turning its anchor. */
function fit(x: number, text: string, wanted: Anchor, left: number, right: number): { x: number; textAnchor: Anchor } {
  const w = text.length * CHAR;
  const start = wanted === "start" ? x : wanted === "end" ? x - w : x - w / 2;
  if (start < left) return { x: left, textAnchor: "start" };
  if (start + w > right) return { x: right, textAnchor: "end" };
  return { x, textAnchor: wanted };
}

/** The dial hand: a line with a counterweight on the scale. It slides when the settings move it. */
export function Hand({ x, top, bottom, label, danger, left, right }: { x: number; top: number; bottom: number; label?: string; danger?: boolean; left: number; right: number }) {
  const place = label ? fit(x + 7, label, "start", left, right) : null;
  // At the right edge the label stands on the other side of the hand.
  const turned = place && place.textAnchor === "end";
  return (
    <g className={cx(s.hand, danger && s.danger)} style={{ transform: `translateX(${x}px)` } as CSSProperties}>
      <line y1={top} y2={bottom} />
      <circle cy={bottom} r="3" />
      {label && (
        <text x={turned ? -7 : 7} y={top + 9} textAnchor={turned ? "end" : "start"}>
          {label}
        </text>
      )}
    </g>
  );
}

/** One tick per bar, a longer one every fifth, like the edge of a dial. */
export function Scale({ count, f, y }: { count: number; f: Frame; y: number }) {
  const step = f.slot < 3.4 ? 5 : 1;
  return <path className={s.scale} d={Array.from({ length: count }, (_, i) => (i % step === 0 ? `M${Math.round(f.x(i)) + 0.5} ${y}v${i % 5 === 0 ? 6 : 3}` : "")).join("")} />;
}

export function Hatch({ id }: { id: string }) {
  return (
    <pattern id={id} width="6" height="6" patternUnits="userSpaceOnUse" patternTransform="rotate(45)">
      <line className={s.hatchLine} y2="6" />
    </pattern>
  );
}

function rowOf(items: readonly Item[]) {
  return items.reduce((n, it) => (it.t === "span" ? Math.max(n, (it.row ?? 0) + 1) : n), 0);
}

/** A rule drawn on candles, with its measurements. The sentence under it carries the same facts. */
export function Plate({ scene, height, children }: { scene: Scene; height: number; children?: ReactNode }) {
  const [ref, width] = useWidth();
  return (
    <figure className={s.figure}>
      <div ref={ref} style={{ height }} className={s.canvas}>
        {width > 0 && <Drawing scene={scene} width={width} height={height} />}
      </div>
      <figcaption className={s.caption}>
        {scene.says}
        {children}
      </figcaption>
    </figure>
  );
}

/** The same drawing without words, small enough for a list. */
export function Thumb({ scene, width = 136, height = 52 }: { scene: Scene; width?: number; height?: number }) {
  return <Drawing scene={scene} width={width} height={height} bare />;
}

function Drawing({ scene, width, height, bare }: { scene: Scene; width: number; height: number; bare?: boolean }) {
  const hatch = useId();
  const { bars, items } = scene;
  const narrow = width < 560;
  const words = (it: { label?: string; short?: string }) => (narrow ? (it.short ?? it.label) : it.label) ?? "";
  const ruler = items.find((i) => i.t === "ruler");
  const rows = rowOf(items);
  // A label under the lowest line needs a row of its own above the scale.
  const reserve = items.some((i) => i.t === "level" && i.below && i.label) ? 14 : 0;
  const box = bare
    ? { left: 0, right: width, top: 4, bottom: height - 4 }
    : { left: narrow ? 8 : 16, right: width - (ruler ? (narrow ? 82 : 104) : narrow ? 8 : 16), top: 38, bottom: height - 14 - rows * 20 };
  const levels = items.flatMap((i) => (i.t === "level" ? [i.y] : i.t === "zone" || i.t === "ruler" ? [i.top, i.bottom] : []));
  const f = frame(bars.length, bare ? box : { ...box, bottom: box.bottom - reserve }, ...range([...bars, ...(scene.behind ?? [])], levels));
  const edge = f.slot / 2;
  const scaleY = box.bottom + 4;
  const inside = [4, width - 4] as const;

  const draw = (it: Item, n: number): ReactNode => {
    switch (it.t) {
      case "zone": {
        const [x1, x2] = [f.x(it.from), f.x(it.to) + edge];
        return (
          <g key={n} className={s.zone}>
            <rect x={x1} y={f.y(it.top)} width={x2 - x1} height={f.y(it.bottom) - f.y(it.top)} />
            <path d={`M${x1} ${Math.round(f.y(it.top)) + 0.5}H${x2}M${x1} ${Math.round(f.y(it.bottom)) + 0.5}H${x2}`} />
          </g>
        );
      }
      case "hatch": {
        const [x1, x2] = [f.x(it.from) - edge, f.x(it.to) + edge];
        const top = bare ? 0 : box.top - 6;
        return (
          <g key={n} className={s.hatch}>
            <rect x={x1} y={top} width={x2 - x1} height={box.bottom - top + (bare ? 4 : 4)} fill={`url(#${hatch})`} />
            <path d={`M${x1} ${top}V${box.bottom + 4}M${x2} ${top}V${box.bottom + 4}`} />
            {!bare && it.label && (
              <text {...fit(x2 + 6, it.label, "start", ...inside)} y={box.top + 18}>
                {it.label}
              </text>
            )}
          </g>
        );
      }
      case "level": {
        const y = Math.round(f.y(it.y)) + 0.5;
        const [x1, x2] = [f.x(it.from), f.x(it.to) + edge];
        return (
          <g key={n} className={cx(s.level, it.dash && s.dash)}>
            <line x1={x1} x2={x2} y1={y} y2={y} />
            {!bare && it.label && (
              <text {...fit(it.at === "end" ? x2 : x1 + (it.below ? 0 : 10), words(it), it.at ?? "start", ...inside)} y={it.below ? y + 15 : y - 6}>
                {words(it)}
              </text>
            )}
          </g>
        );
      }
      case "span": {
        if (bare) return null;
        const y = box.bottom + 18 + (it.row ?? 0) * 20;
        const [x1, x2] = [f.x(it.from) - edge + 1, f.x(it.to) + edge - 1];
        const text = words(it);
        const wide = text.length * CHAR + 24 < x2 - x1;
        // A long stretch carries its label in the middle of the line, a short one beside it.
        const a = wide ? null : it.anchor === "end" ? fit(x1 - 6, text, "end", ...inside) : fit(x2 + 6, text, "start", ...inside);
        const mid = (x1 + x2) / 2;
        const half = (text.length * CHAR) / 2 + 8;
        return (
          <g key={n} className={s.span}>
            <path d={`M${x1} ${y - 4}v8M${x2} ${y - 4}v8${wide ? `M${x1} ${y}H${mid - half}M${mid + half} ${y}H${x2}` : `M${x1} ${y}H${x2}`}`} />
            <text x={a ? a.x : mid} textAnchor={a ? a.textAnchor : "middle"} y={y + 4}>
              {text}
            </text>
          </g>
        );
      }
      case "ruler": {
        if (bare) return null;
        const x = box.right + 12;
        const y = (share: number) => f.y(it.top - (it.top - it.bottom) * share);
        // Labels that would touch are pushed apart, from the top down.
        let last = -Infinity;
        const placed = it.marks.map((m) => ({ ...m, tick: y(m.at), text: (last = Math.max(y(m.at), last + 14)) }));
        const over = Math.max(0, last - (box.bottom + 8));
        return (
          <g key={n} className={s.ruler}>
            <path className={s.scale} d={`M${x} ${y(0)}V${y(1)}${Array.from({ length: 21 }, (_, i) => `M${x} ${y(i / 20)}h${i % 5 === 0 ? 6 : 3}`).join("")}`} />
            {placed.map((m) => (
              <g key={m.label}>
                <path className={s.mark} d={`M${x} ${m.tick}h8`} />
                <text x={x + 13} y={m.text - over + 4}>
                  {m.label}
                </text>
              </g>
            ))}
          </g>
        );
      }
      case "note": {
        const b = bars[it.i];
        if (!b) return null;
        const x = f.x(it.i);
        const half = Math.max(f.body / 2 + 4, 5);
        const [y1, y2] = [f.y(b.h) - 5, f.y(b.l) + 5];
        if (bare) return null;
        const text = words(it);
        const beside = it.place === "upper" || it.place === "lower";
        const side = it.anchor ?? (beside ? "start" : "middle");
        // Beside a candle the label clears the hand, which stands at the candle's close.
        const a = beside
          ? fit(side === "end" ? x - half - 7 : x + edge + 8, text, side, ...inside)
          : fit(side === "end" ? x + half : side === "start" ? x - half : x, text, side, ...inside);
        const level = { above: y1 - 6, below: y2 + 14, upper: y1 + 9, lower: y2 - 1 }[it.place];
        return (
          <g key={n} className={cx(s.note, it.tone && s[it.tone])}>
            {it.ring && <rect x={x - half} y={y1} width={half * 2} height={y2 - y1} rx="3" />}
            <text {...a} y={level}>
              {text}
            </text>
          </g>
        );
      }
      case "hand":
        return (
          <Hand
            key={`hand${n}`}
            x={f.x(it.i) + edge}
            top={bare ? 0 : 6}
            bottom={bare ? height : scaleY}
            label={bare ? undefined : words(it)}
            danger={it.tone === "danger"}
            left={inside[0]}
            right={inside[1]}
          />
        );
    }
  };
  const under = items.filter((i) => i.t === "zone" || i.t === "hatch" || i.t === "level");
  const over = items.filter((i) => i.t !== "zone" && i.t !== "hatch" && i.t !== "level");
  return (
    <svg
      className={cx(s.svg, bare && s.bare)}
      width={width}
      height={height}
      viewBox={`0 0 ${width} ${height}`}
      role={bare ? undefined : "img"}
      aria-label={bare ? undefined : `Drawing. ${scene.says}`}
      aria-hidden={bare}
    >
      <defs>
        <Hatch id={hatch} />
      </defs>
      {under.map(draw)}
      {!bare && <Scale count={bars.length} f={f} y={scaleY} />}
      {scene.behind && (
        <g className={s.behind}>
          <Candles bars={scene.behind} f={f} />
        </g>
      )}
      <Candles bars={bars} f={f} />
      {over.map((i, n) => draw(i, n + under.length))}
    </svg>
  );
}
