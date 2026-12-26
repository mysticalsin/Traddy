import css from "./MarketDial.module.css";
import { fmtTime, minuteOfDay, zoneName } from "./format.ts";
import { type ChartProps, Frame, useActive, useSvgId } from "./Frame.tsx";
import type { NewsEvent, SessionSpan } from "./types.ts";

export interface MarketDialProps extends ChartProps {
  /** Current time, epoch ms. The dial has no clock of its own. */
  now: number;
  /** Zone the ring is drawn in. Midnight is at the top. */
  timezone: string;
  /** Session spans around now. For each name the running one is drawn, or else the next. */
  sessions: SessionSpan[];
  /** News from 6 hours ago to 18 hours ahead is drawn, so every point on the ring means one moment. */
  news?: NewsEvent[];
  /** The decision word, such as "Wait". */
  word: string;
  /** A short sentence under it. When it does not fit inside the ring it stands below the dial. */
  line?: string;
  /** Largest side in pixels. The dial shrinks to fit its container. Default 440. */
  /** What the centre word is, for the table view. */
  wordLabel?: string;
  size?: number;
}

const H = 3_600_000;
const TAU = Math.PI * 2;

/** 24-hour ring: sessions as arcs, news as ticks, one hand for now, and the decision in the centre. */
export function MarketDial(p: MarketDialProps) {
  const { label, now, timezone, sessions, news = [], word, line = "", wordLabel = "Decision", size: max = 440 } = p;
  const id = useSvgId();
  const angle = (ms: number) => (minuteOfDay(ms, timezone) / 1440) * TAU;
  const names = [...new Set(sessions.map((s) => s.name))].slice(0, 4);
  const arcs = names.flatMap((n) => {
    const s = sessions.filter((x) => x.name === n && x.end > now).sort((a, b) => a.start - b.start)[0];
    return s && s.start - now < 18 * H ? [{ ...s, open: s.start <= now }] : [];
  });
  const events = news.filter((e) => e.time > now - 6 * H && e.time < now + 18 * H).sort((a, b) => a.time - b.time);
  const { active, keys, point, spoken } = useActive(arcs.length + events.length);
  const span = (s: { start: number; end: number }) => `${fmtTime(s.start, timezone)} to ${fmtTime(s.end, timezone)}`;
  const describe = (i: number) => {
    const s = arcs[i];
    if (s) return { title: s.name, value: span(s), name: s.open ? "open now" : `opens in ${wait(s.start - now)}` };
    const e = events[i - arcs.length]!;
    return { title: e.title, value: fmtTime(e.time, timezone), name: [e.currency, `${e.impact} impact`, e.time < now ? "passed" : `in ${wait(e.time - now)}`].filter(Boolean).join(", ") };
  };

  const geo = (w: number) => {
    const size = Math.min(w, max);
    const c = size / 2;
    const roomy = size >= 340;
    const gap = roomy ? 16 : 7;
    const tick = c - (roomy ? 22 : 18); // outer end of the ticks; the numerals sit outside
    const newsR = tick - (roomy ? 20 : 14);
    const track = (i: number) => newsR - (roomy ? 25 : 14) - i * gap;
    return { size, c, cx: w / 2, roomy, tick, newsR, track, inner: track(Math.max(0, names.length - 1)) - 12 };
  };
  const at = (c: number, r: number, a: number) => [c + r * Math.sin(a), c - r * Math.cos(a)] as const;
  const now0 = angle(now);

  return (
    <Frame
      {...p}
      height={undefined}
      spoken={spoken && active != null ? Object.values(describe(active)).join(", ") : ""}
      table={() => ({
        columns: ["What", "When", "State"],
        rows: [[wordLabel, fmtTime(now, timezone), `${word}. ${line}`], ...arcs.map((s) => [`${s.name} session`, span(s), s.open ? "Open now" : "Not open yet"]), ...events.map((e) => [e.title, fmtTime(e.time, timezone), `${e.impact} impact, ${e.time < now ? "passed" : "ahead"}`])],
      })}
      tip={active == null ? null : (w) => {
        const g = geo(w);
        const d = describe(active);
        const s = arcs[active];
        const [x, y] = s ? at(g.c, g.track(names.indexOf(s.name)), angle(s.start) + arcLen(angle(s.start), angle(s.end)) / 2) : at(g.c, g.newsR, angle(events[active - arcs.length]!.time));
        return { x: x + g.cx - g.c, y: y + 10, title: d.title, rows: [{ value: d.value, name: d.name }] };
      }}
    >
      {(w) => {
        const { size, c, roomy, tick, newsR, track, inner } = geo(w);
        const wordSize = Math.min(size * 0.135, (inner * 1.72) / (word.length * 0.69));
        // Characters that fit the chord of the inner ring at each row, at about 6.2 px each.
        const rows = wrap(line, [0, 1, 2].map((i) => {
          const y = wordSize * 0.2 + 24 + i * 17;
          return Math.floor((2 * Math.sqrt(Math.max(0, (inner - 10) ** 2 - y * y))) / 6.2);
        }).filter((n) => n >= 12));
        return (
          <>
          <svg className={css.dial} width={size} height={size} role="application" aria-label={`${label}. ${word}. ${line} It is ${fmtTime(now, timezone)} in ${zoneName(timezone)}. Arrow keys read sessions and news.`} {...keys}>
            {Array.from({ length: 144 }, (_, i) => {
              const a = (i / 144) * TAU;
              const len = (i % 18 === 0 ? 15 : i % 6 === 0 ? 10 : 5) * (roomy ? 1 : 0.7);
              const [x0, y0] = at(c, tick, a);
              const [x1, y1] = at(c, tick - len, a);
              return <line key={i} x1={x0} y1={y0} x2={x1} y2={y1} stroke={i % 6 === 0 ? "var(--ink)" : "var(--ink-3)"} strokeWidth={i % 18 === 0 ? 2 : 1} />;
            })}
            {Array.from({ length: 8 }, (_, i) => {
              const [x, y] = at(c, tick + 11, (i / 8) * TAU);
              return <text key={i} className={css.numeral} x={x} y={y} dy="0.35em" textAnchor="middle">{String(i * 3).padStart(2, "0")}</text>;
            })}
            {names.map((n, i) => {
              const r = track(i);
              const s = arcs.find((x) => x.name === n);
              const k = s ? arcs.indexOf(s) : -1;
              if (!s) return <circle key={n} cx={c} cy={c} r={r} fill="none" stroke="var(--line)" />;
              const a0 = angle(s.start);
              const len = arcLen(a0, angle(s.end));
              const mid = (a0 + len / 2) % TAU;
              const low = mid > TAU * 0.25 && mid < TAU * 0.75; // Lower half: run the text the other way so it reads upright.
              const tr = r + (low ? 12 : 5);
              const fits = roomy && r * len > n.length * 7 + 16;
              return (
                <g key={n} onPointerEnter={() => point(k)} onPointerLeave={() => point(null)}>
                  <circle cx={c} cy={c} r={r} fill="none" stroke="var(--line)" />
                  <path d={arc(c, r, a0, a0 + len)} fill="none" stroke="transparent" strokeWidth="16" />
                  <path d={arc(c, r, a0, a0 + len)} fill="none" stroke={s.open ? "var(--ink)" : active === k ? "var(--ink-2)" : "var(--ink-3)"} strokeWidth={s.open ? (roomy ? 5 : 3) : 2} />
                  {fits && (
                    <>
                      <path id={`${id}${i}`} d={low ? arc(c, tr, mid + 1.2, mid - 1.2) : arc(c, tr, mid - 1.2, mid + 1.2)} fill="none" />
                      <text className={css.session} data-open={s.open}><textPath href={`#${id}${i}`} startOffset="50%" textAnchor="middle">{n}</textPath></text>
                    </>
                  )}
                </g>
              );
            })}
            {events.map((e, i) => {
              const k = arcs.length + i;
              const deg = (angle(e.time) / TAU) * 360;
              const [hw, len] = { high: [5, 12], medium: [3.5, 8], low: [1.5, 5] }[e.impact] as [number, number];
              const y = c - newsR;
              return (
                <g key={i} transform={`rotate(${deg} ${c} ${c})`} opacity={e.time < now ? 0.55 : 1} onPointerEnter={() => point(k)} onPointerLeave={() => point(null)}>
                  <rect x={c - 9} y={y - 8} width={18} height={26} fill="transparent" />
                  <path d={`M${c - hw} ${y - 1}H${c + hw}L${c} ${y - 1 + len}Z`} fill={e.impact === "high" ? "var(--ink)" : "var(--surface)"} stroke="var(--ink)" strokeWidth={active === k ? 2.5 : 1.25} strokeLinejoin="round" />
                </g>
              );
            })}
            <g className={css.hand} style={{ transform: `rotate(${(now0 / TAU) * 360}deg)`, transformOrigin: `${c}px ${c}px` }}>
              <path d={`M${c - 2.5} ${c - inner + 2}L${c - 0.75} ${c - tick - 2}H${c + 0.75}L${c + 2.5} ${c - inner + 2}Z`} fill="var(--ink)" stroke="var(--surface)" strokeWidth="3" paintOrder="stroke" />
              <circle cx={c} cy={c - inner + 2} r="4" fill="var(--surface)" stroke="var(--ink)" strokeWidth="2" />
            </g>
            <circle cx={c} cy={c} r={inner - 8} fill="none" stroke="var(--line)" />
            <text className={css.clock} x={c} y={c - wordSize * 0.78 - 6} textAnchor="middle">{`${fmtTime(now, timezone)} ${zoneName(timezone)}`}</text>
            <text className={css.word} x={c} y={c + wordSize * 0.2} textAnchor="middle" style={{ fontSize: wordSize }}>{word}</text>
            {rows?.map((r, i) => <text key={i} className={css.line} x={c} y={c + wordSize * 0.2 + 24 + i * 17} textAnchor="middle">{r}</text>)}
          </svg>
          {!rows && <div className={css.below}>{line}</div>}
          </>
        );
      }}
    </Frame>
  );
}

const arcLen = (a: number, b: number) => (b > a ? b - a : b - a + TAU);

function arc(c: number, r: number, a: number, b: number): string {
  const p = (t: number) => `${(c + r * Math.sin(t)).toFixed(2)} ${(c - r * Math.cos(t)).toFixed(2)}`;
  return `M${p(a)}A${r} ${r} 0 ${Math.abs(b - a) > Math.PI ? 1 : 0} ${b > a ? 1 : 0} ${p(b)}`;
}

function wait(ms: number): string {
  const m = Math.round(ms / 60_000);
  return m < 60 ? `${m} min` : `${Math.floor(m / 60)} h ${String(m % 60).padStart(2, "0")} min`;
}

/** One row per width, or null when the text does not fit whole. */
function wrap(s: string, widths: number[]): string[] | null {
  const rows: string[] = [];
  for (const w of s.split(" ")) {
    const last = rows.length - 1;
    if (last >= 0 && rows[last]!.length + 1 + w.length <= widths[last]!) rows[last] += ` ${w}`;
    else if (rows.length < widths.length && w.length <= widths[rows.length]!) rows.push(w);
    else return null;
  }
  return rows;
}
