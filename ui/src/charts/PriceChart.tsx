import {
  CandlestickSeries,
  type CandlestickData,
  type ChartOptions,
  ColorType,
  createChart,
  CrosshairMode,
  type DeepPartial,
  type IChartApi,
  type ISeriesApi,
  LineSeries,
  LineStyle,
  type MouseEventParams,
  TickMarkType,
  type Time,
  type UTCTimestamp,
} from "lightweight-charts";
import { type CSSProperties, type KeyboardEvent, type PointerEvent, type Ref, useEffect, useImperativeHandle, useMemo, useRef, useState } from "react";
import { barInterval, clipToCurtain, visibleBarCount } from "./curtain.ts";
import { DATA_FAMILY, loadDataFont } from "./font.ts";
import { fmtCompact, fmtDate, fmtDateTime, fmtDay, fmtMonth, fmtNum, fmtPrice, fmtSigned, fmtTime, fmtYear, wallClock, zoneName } from "./format.ts";
import { lastAtOrBefore } from "./math.ts";
import { OverlayPrimitive, type OverlayState } from "./overlay.ts";
import { type ChartColors, type ChartProfile, defaultProfile, overlayInks } from "./profile.ts";
import css from "./PriceChart.module.css";
import { joinGroup, type SyncMember, tellOthers } from "./sync.ts";
import { useThemeName } from "./theme.ts";
import type { BarColumns, HiddenFuture, LayerId, NewsEvent, OrderLine, OrderLineKind, Overlays } from "./types.ts";

export interface CrosshairInfo {
  /** Open time of the bar under the crosshair, epoch ms. */
  time: number;
  index: number;
  o: number;
  h: number;
  l: number;
  c: number;
  v: number;
}

export interface PriceChartHandle {
  /** Scroll to the newest bar. Following resumes from there. */
  scrollToLatest: () => void;
  /** Fit every bar in view. */
  fitAll: () => void;
  /** Show a time range, epoch ms. */
  showRange: (from: number, to: number) => void;
}

export interface PriceChartProps {
  /** What the chart shows, such as "EURUSD, 5 minutes". Used as the title and the accessible name. */
  label: string;
  /**
   * Bars, oldest first. Pass a new object for each change; the arrays inside may be the same ones with
   * values pushed on. Only what changed at the end is sent to the chart.
   */
  bars: BarColumns;
  /** Decimals of the price. One step of a keyboard move is one unit of the last decimal. */
  decimals: number;
  /** IANA zone for all times shown, such as "Europe/London". Default "UTC". */
  timezone?: string;
  profile?: ChartProfile;
  overlays?: Overlays;
  /** Switch single layers off: `{ swings: false }`. */
  layers?: Partial<Record<LayerId, boolean>>;
  /** Hides and drops everything later than this time. */
  curtain?: HiddenFuture;
  /** Height in pixels of the whole component. Default 420. Ignored with `fill`. */
  height?: number;
  /** Take the height of the parent, which must have one. */
  fill?: boolean;
  /** How many bars to show at first. Default 160. */
  initialBars?: number;
  /** Keep the newest bar in view as bars arrive, while the user has not scrolled away. Default true. */
  followLatest?: boolean;
  /** Charts with the same group name share the crosshair time. */
  syncGroup?: string;
  /** Also share the visible time range within the group. */
  syncRange?: boolean;
  onCrosshair?: (info: CrosshairInfo | null) => void;
  onPriceClick?: (price: number, time: number | null) => void;
  /** Fires while a line moves. `done` is true on release and for each keyboard step. Update `overlays.orders` in answer. */
  onOrderLineMove?: (kind: OrderLineKind, price: number, done: boolean) => void;
  ref?: Ref<PriceChartHandle>;
}

const COLS = ["t", "o", "h", "l", "c", "v"] as const;
/** Above this many changed bars one full reset is cheaper than single updates. */
const MAX_INCREMENTAL = 500;
const PAGE = 100;
const DAY = 86_400_000;
const ORDER_NAMES: Record<OrderLineKind, string> = { entry: "Entry", stop: "Stop", target: "Target" };

/** Own copy of the bars on the chart, so a caller may push onto the arrays it passed earlier. */
class Store {
  cap = 0;
  n = 0;
  interval = 0;
  col = {} as Record<(typeof COLS)[number], Float64Array>;
  /** Chart time of each bar: local wall-clock seconds, see wallClock(). */
  x = new Float64Array(0);
  constructor(private readonly tz: string) {
    this.grow(1024);
  }
  grow(cap: number) {
    if (cap <= this.cap) return;
    this.cap = Math.max(cap, this.cap * 2);
    for (const k of COLS) {
      const next = new Float64Array(this.cap);
      if (this.col[k]) next.set(this.col[k]);
      this.col[k] = next;
    }
    const x = new Float64Array(this.cap);
    x.set(this.x);
    this.x = x;
  }
  time(i: number) {
    return this.x[i]! as UTCTimestamp;
  }
  /** Bar at a chart time, or -1. */
  at(x: unknown): number {
    return lastAtOrBefore(this.x, Number(x), this.n);
  }
  /** First index where the new bars differ from the stored ones. */
  firstDiff(b: BarColumns, n: number): number {
    const m = Math.min(n, this.n);
    const { t, o, h, l, c, v } = this.col;
    let i = 0;
    while (i < m && t[i] === b.t[i] && c[i] === b.c[i] && h[i] === b.h[i] && l[i] === b.l[i] && o[i] === b.o[i] && v[i] === b.v[i]) i++;
    return i;
  }
  write(b: BarColumns, from: number, n: number) {
    this.grow(n);
    for (const k of COLS) {
      const [dst, src] = [this.col[k], b[k]];
      for (let i = from; i < n; i++) dst[i] = src[i]!;
    }
    this.n = n;
    this.interval = barInterval(b.t);
    // Daily bars are dates, not instants, so they are never moved into another zone.
    wallClock(b.t, this.x, from, n, this.interval >= DAY ? "UTC" : this.tz);
  }
  candle(i: number): CandlestickData<UTCTimestamp> {
    const { o, h, l, c } = this.col;
    return { time: this.time(i), open: o[i]!, high: h[i]!, low: l[i]!, close: c[i]! };
  }
  info(i: number): CrosshairInfo {
    const { t, o, h, l, c, v } = this.col;
    return { time: t[i]!, index: i, o: o[i]!, h: h[i]!, l: l[i]!, c: c[i]!, v: v[i]! };
  }
}

interface Line {
  api: ISeriesApi<"Line">;
  t: number[];
  v: (number | null)[];
}

interface Live {
  chart: IChartApi;
  candles: ISeriesApi<"Candlestick">;
  overlay: OverlayPrimitive;
  store: Store;
  lines: Map<string, Line>;
}

function chartOptions(c: ChartColors, tz: string, decimals: number, store: Store): DeepPartial<ChartOptions> {
  const inks = overlayInks(c);
  const real = (x: Time) => store.col.t[Math.max(0, store.at(x))]!;
  const daily = () => store.interval >= DAY;
  return {
    layout: { background: { type: ColorType.Solid, color: c.background }, textColor: c.text, fontSize: 11, attributionLogo: true },
    grid: { vertLines: { color: c.grid }, horzLines: { color: c.grid } },
    crosshair: {
      mode: CrosshairMode.Normal,
      vertLine: { color: c.crosshair, width: 1, style: LineStyle.Solid, labelBackgroundColor: inks.ink },
      horzLine: { color: c.crosshair, width: 1, style: LineStyle.Dotted, labelBackgroundColor: inks.ink },
    },
    rightPriceScale: { borderColor: c.grid, entireTextOnly: true, scaleMargins: { top: 0.08, bottom: 0.2 } },
    localization: {
      locale: "en-GB",
      priceFormatter: (p: number) => fmtPrice(p, decimals),
      timeFormatter: (t: Time) => (daily() ? fmtDate(real(t)) : fmtDateTime(real(t), tz)),
    },
    timeScale: {
      borderColor: c.grid,
      timeVisible: true,
      secondsVisible: false,
      minBarSpacing: 0.01,
      enableConflation: true,
      allowBoldLabels: false,
      tickMarkFormatter: (t: Time, type: TickMarkType) => {
        const ms = real(t);
        const z = daily() ? "UTC" : tz;
        return type === TickMarkType.Year ? fmtYear(ms, z) : type === TickMarkType.Month ? fmtMonth(ms, z) : type === TickMarkType.DayOfMonth ? fmtDay(ms, z) : fmtTime(ms, z);
      },
    },
  };
}

/** Candles with switchable overlays, a crosshair legend, draggable order lines and a table view. */
export function PriceChart(props: PriceChartProps) {
  const {
    label, bars, decimals, timezone = "UTC", profile = defaultProfile, overlays, layers, curtain,
    height = 420, fill = false, followLatest = true, syncGroup, onOrderLineMove,
  } = props;
  const theme = useThemeName();
  const colors = profile[theme];
  const inks = useMemo(() => overlayInks(colors), [colors]);

  const host = useRef<HTMLDivElement>(null);
  const live = useRef<Live | null>(null);
  const latest = useRef(props);
  latest.current = props;
  const active = useRef(false);
  const place = useRef<{ from: number; to: number } | null>(null);
  const cursor = useRef<number | null>(null);
  const legend = useRef<Record<string, HTMLSpanElement | null>>({});
  const handles = useRef<HTMLDivElement>(null);
  const announce = useRef<HTMLDivElement>(null);
  const [ready, setReady] = useState(0);
  const [away, setAway] = useState(false);
  const [table, setTable] = useState(false);
  const [tip, setTip] = useState<{ x: number; events: NewsEvent[] } | null>(null);
  const tipKey = useRef("");
  const [drag, setDrag] = useState<{ kind: OrderLineKind; price: number; start: number } | null>(null);

  const count = useMemo(() => visibleBarCount(bars, curtain), [bars, curtain?.time, curtain?.allowForming]);
  const shown = useMemo<Overlays>(() => {
    const on = Object.fromEntries(
      Object.entries(overlays ?? {}).filter(([k]) => layers?.[k as LayerId] !== false),
    ) as Overlays;
    // Trades and swings may arrive unsorted. A round trip needs its entry first.
    if (on.trades) on.trades = [...on.trades].sort((a, b) => a.time - b.time);
    return clipToCurtain(on, curtain);
  }, [overlays, layers, curtain?.time]);
  const orders = useMemo(
    () => (shown.orders ?? []).map((o) => (drag?.kind === o.kind ? { ...o, price: drag.price } : o)),
    [shown.orders, drag],
  );

  const showBar = (i: number | null) => {
    const L = live.current;
    const n = L?.store.n ?? 0;
    const el = legend.current;
    const { decimals: d, timezone: tz = "UTC" } = latest.current;
    if (!L || n === 0) return;
    const at = i ?? n - 1;
    const b = L.store.info(at);
    const prev = at > 0 ? L.store.col.c[at - 1]! : b.o;
    const set = (k: string, v: string) => {
      const e = el[k];
      if (e && e.textContent !== v) e.textContent = v;
    };
    set("o", fmtPrice(b.o, d));
    set("h", fmtPrice(b.h, d));
    set("l", fmtPrice(b.l, d));
    set("c", fmtPrice(b.c, d));
    set("chg", `${fmtSigned(b.c - prev, d)} (${fmtSigned(prev ? ((b.c - prev) / prev) * 100 : 0, 2)}%)`);
    if (el.chg) el.chg.dataset.loss = String(b.c < prev);
    set("v", fmtCompact(b.v));
    set("time", L.store.interval >= DAY ? fmtDate(b.time) : fmtDateTime(b.time, tz));
  };

  const placeHandles = () => {
    const L = live.current;
    const box = handles.current;
    if (!L || !box) return;
    const w = `${L.chart.timeScale().width()}px`;
    if (box.style.width !== w) box.style.width = w;
    for (const el of box.children as HTMLCollectionOf<HTMLElement>) {
      const y = L.candles.priceToCoordinate(Number(el.dataset.price));
      el.style.visibility = y == null ? "hidden" : "visible";
      if (y != null) el.style.transform = `translateY(${Math.round(y)}px)`;
    }
  };

  const overlayState = (store: Store): OverlayState => ({
    t: store.col.t, volume: store.col.v, showVolume: layers?.volume !== false, n: store.n, interval: store.interval,
    overlays: { ...shown, orders }, curtain, colors, inks, decimals,
  });

  // The range last asked for in code. The library keeps the width of a bar when a chart changes size, so while a page
  // is still settling the range is set again, until someone moves the chart or a new bar arrives.
  const asked = useRef<{ from: number; to: number } | null>(null);
  const view = (range: { from: number; to: number }) => {
    asked.current = range;
    live.current?.chart.timeScale().setVisibleLogicalRange(range);
  };

  // Create once.
  useEffect(() => {
    const el = host.current!;
    const store = new Store(timezone);
    const chart = createChart(el, { autoSize: true, ...chartOptions(colors, timezone, decimals, store) });
    const candles = chart.addSeries(CandlestickSeries, { priceLineStyle: LineStyle.Dotted });
    const overlay = new OverlayPrimitive(overlayState(store), placeHandles);
    candles.attachPrimitive(overlay);
    const L: Live = { chart, candles, overlay, store, lines: new Map() };
    live.current = L;

    const showTip = (x: number, events: NewsEvent[]) => {
      const key = events.map((e) => e.time + e.title).join();
      if (key === tipKey.current) return;
      tipKey.current = key;
      setTip(events.length ? { x, events } : null);
    };
    const onMove = (p: MouseEventParams) => {
      if (!p.sourceEvent && p.point) return; // Set by code, already handled there.
      const i = p.time != null && p.point ? store.at(p.time) : -1;
      cursor.current = i >= 0 ? i : null;
      showBar(cursor.current);
      showTip(p.point?.x ?? 0, p.point ? overlay.newsAt(p.point.x, p.point.y, chart.paneSize().height) : []);
      const { onCrosshair, syncGroup: g } = latest.current;
      onCrosshair?.(i >= 0 ? store.info(i) : null);
      if (g && active.current) tellOthers(g, member, (m) => m.setCrosshair(i >= 0 ? store.col.t[i]! : null));
    };
    const onClick = (p: MouseEventParams) => {
      const price = p.point && candles.coordinateToPrice(p.point.y);
      if (price == null) return;
      latest.current.onPriceClick?.(Number(price.toFixed(latest.current.decimals)), p.time != null ? store.col.t[store.at(p.time)] ?? null : null);
    };
    const timeOf = (i: number) => {
      const { t } = store.col;
      const k = Math.min(Math.max(Math.floor(i), 0), store.n - 1);
      return t[k]! + (i - k) * store.interval;
    };
    const onRange = () => {
      const r = chart.timeScale().getVisibleLogicalRange();
      if (!r || !store.n) return;
      setAway(r.to < store.n - 1.5);
      const { syncGroup: g, syncRange } = latest.current;
      // Only the chart the user is working in leads, so two charts cannot push each other around.
      if (g && syncRange && active.current) tellOthers(g, member, (m) => m.setRange(timeOf(r.from), timeOf(r.to)));
    };
    const member: SyncMember = {
      setCrosshair: (ms) => {
        const i = ms == null ? -1 : lastAtOrBefore(store.col.t, ms, store.n);
        if (i < 0) chart.clearCrosshairPosition();
        else chart.setCrosshairPosition(store.col.c[i]!, store.time(i), candles);
        showBar(i < 0 ? null : i);
      },
      setRange: (from, to) => {
        if (latest.current.syncRange && store.n) {
          chart.timeScale().setVisibleLogicalRange({ from: overlay.index(from), to: overlay.index(to) });
        }
      },
    };
    chart.subscribeCrosshairMove(onMove);
    chart.subscribeClick(onClick);
    chart.timeScale().subscribeVisibleLogicalRangeChange(onRange);
    // One frame later the library has taken over the new width.
    chart.timeScale().subscribeSizeChange(() => requestAnimationFrame(() => live.current === L && asked.current && view(asked.current)));
    const moved = () => {
      asked.current = null;
    };
    el.addEventListener("pointerdown", moved, { passive: true });
    el.addEventListener("wheel", moved, { passive: true });
    setReady((x) => x + 1);
    let gone = false;
    const leave = syncGroup ? joinGroup(syncGroup, member) : null;
    void loadDataFont().then((ok) => {
      if (!gone) chart.applyOptions({ layout: { fontFamily: `${ok ? `"${DATA_FAMILY}", ` : ""}"Archivo Variable", Archivo, sans-serif` } });
    });
    return () => {
      gone = true;
      place.current = chart.timeScale().getVisibleLogicalRange();
      leave?.();
      el.removeEventListener("pointerdown", moved);
      el.removeEventListener("wheel", moved);
      live.current = null;
      chart.remove();
    };
    // Everything else reaches the chart through the effects below or `latest`.
    // A new zone moves every bar on the time axis, so the chart is built again at the same place.
  }, [syncGroup, timezone]);

  // Look.
  useEffect(() => {
    const L = live.current;
    if (!L) return;
    L.chart.applyOptions(chartOptions(colors, timezone, decimals, L.store));
    L.candles.applyOptions({
      upColor: colors.upBody, downColor: colors.downBody, borderUpColor: colors.upBorder, borderDownColor: colors.downBorder,
      wickUpColor: colors.upWick, wickDownColor: colors.downWick, priceLineColor: colors.crosshair,
      priceFormat: { type: "price", precision: decimals, minMove: 10 ** -decimals },
    });
    showBar(cursor.current);
  }, [ready, colors, timezone, decimals]);

  useEffect(() => {
    live.current?.chart.applyOptions({
      timeScale: { shiftVisibleRangeOnNewBar: followLatest, rightOffset: curtain ? 18 : 8 },
    });
  }, [ready, followLatest, !curtain]);

  // Bars. Runs before the overlay effect so overlays see the new store.
  useEffect(() => {
    const L = live.current;
    if (!L) return;
    const { store, candles } = L;
    const had = store.n;
    const same = store.firstDiff(bars, count);
    if (same === had && had === count) return;
    const incremental = had > 0 && count >= had && same >= had - 1 && count - same <= MAX_INCREMENTAL;
    store.write(bars, same, count);
    if (incremental) {
      asked.current = null;
      for (let i = same; i < count; i++) candles.update(store.candle(i));
    } else {
      candles.setData(Array.from({ length: count }, (_, i) => store.candle(i)));
      if (same === 0 && count > 0) {
        const span = latest.current.initialBars ?? 160;
        view(place.current ?? { from: Math.max(count - span, 0), to: count + (curtain ? 18 : 8) });
        place.current = null;
      }
      cursor.current = null;
    }
    if (cursor.current == null || cursor.current >= count) showBar(null);
    else showBar(cursor.current);
  }, [ready, bars, count]);

  // Indicators are library line series; the store must be current because unmatched times are skipped.
  useEffect(() => {
    const L = live.current;
    if (!L) return;
    const { t } = L.store.col;
    const want = new Set((shown.indicators ?? []).map((i) => i.id));
    for (const [id, line] of L.lines) {
      if (want.has(id)) continue;
      L.chart.removeSeries(line.api);
      L.lines.delete(id);
    }
    for (const ind of shown.indicators ?? []) {
      let line = L.lines.get(ind.id);
      if (!line) {
        line = {
          api: L.chart.addSeries(LineSeries, { lastValueVisible: false, priceLineVisible: false, crosshairMarkerVisible: false }),
          t: [], v: [],
        };
        L.lines.set(ind.id, line);
      }
      line.api.applyOptions({
        color: inks.ink, lineWidth: ind.width ?? 1,
        lineStyle: ind.dash === "dashed" ? LineStyle.Dashed : ind.dash === "dotted" ? LineStyle.Dotted : LineStyle.Solid,
      });
      const nt: number[] = [];
      const nx: UTCTimestamp[] = [];
      const nv: (number | null)[] = [];
      for (let k = 0, i = 0; k < ind.t.length; k++) {
        const ms = ind.t[k]!;
        while (i < L.store.n && t[i]! < ms) i++;
        if (i >= L.store.n) break;
        if (t[i] !== ms) continue;
        const v = ind.v[k];
        nt.push(ms);
        nx.push(L.store.time(i));
        nv.push(v != null && Number.isFinite(v) ? v : null);
      }
      let same = 0;
      while (same < nt.length && same < line.t.length && nt[same] === line.t[same] && nv[same] === line.v[same]) same++;
      const point = (i: number) => (nv[i] == null ? { time: nx[i]! } : { time: nx[i]!, value: nv[i]! });
      if (line.t.length && nt.length >= line.t.length && same >= line.t.length - 1 && nt.length - same <= MAX_INCREMENTAL) {
        for (let i = same; i < nt.length; i++) line.api.update(point(i));
      } else {
        line.api.setData(nt.map((_, i) => point(i)));
      }
      line.t = nt;
      line.v = nv;
    }
  }, [ready, shown.indicators, count, bars, inks]);

  useEffect(() => {
    const L = live.current;
    L?.overlay.set(overlayState(L.store));
  }, [ready, shown, orders, curtain?.time, colors, inks, decimals, bars, count, layers?.volume]);

  const scrollToLatest = () => {
    asked.current = null;
    live.current?.chart.timeScale().scrollToRealTime();
  };
  useImperativeHandle(props.ref, () => ({
    scrollToLatest,
    fitAll: () => {
      asked.current = null;
      live.current?.chart.timeScale().fitContent();
    },
    showRange: (from, to) => {
      const L = live.current;
      if (L) view({ from: L.overlay.index(from), to: L.overlay.index(to) });
    },
  }));

  const onKey = (e: KeyboardEvent) => {
    const L = live.current;
    if (!L || !L.store.n || e.altKey || e.ctrlKey || e.metaKey) return;
    const ts = L.chart.timeScale();
    const r = ts.getVisibleLogicalRange();
    if (!r) return;
    asked.current = null;
    const last = L.store.n - 1;
    const step = e.shiftKey ? 10 : 1;
    let i = cursor.current ?? Math.min(last, Math.round(r.to));
    if (e.key === "ArrowLeft") i -= cursor.current == null ? 0 : step;
    else if (e.key === "ArrowRight") i += step;
    else if (e.key === "Home") i = 0;
    else if (e.key === "End") i = last;
    else if (e.key === "+" || e.key === "=" || e.key === "-") {
      const k = e.key === "-" ? 1.25 : 0.8;
      ts.setVisibleLogicalRange({ from: r.to - (r.to - r.from) * k, to: r.to });
      e.preventDefault();
      return;
    } else if (e.key === "Escape") {
      cursor.current = null;
      L.chart.clearCrosshairPosition();
      showBar(null);
      setTip(null);
      tipKey.current = "";
      return;
    } else return;
    e.preventDefault();
    i = Math.max(0, Math.min(last, i));
    cursor.current = i;
    const span = r.to - r.from;
    if (i < r.from + 1) ts.setVisibleLogicalRange({ from: i - span * 0.2, to: i + span * 0.8 });
    else if (i > r.to - 1) ts.setVisibleLogicalRange({ from: i - span * 0.8, to: i + span * 0.2 });
    const b = L.store.info(i);
    L.chart.setCrosshairPosition(b.c, L.store.time(i), L.candles);
    showBar(i);
    const events = (shown.news ?? []).filter((n) => Math.floor(L.overlay.index(n.time)) === i);
    tipKey.current = "";
    setTip(events.length ? { x: ts.logicalToCoordinate(i as never) ?? 0, events } : null);
    if (announce.current) {
      announce.current.textContent =
        `${fmtDateTime(b.time, timezone)}. Open ${fmtPrice(b.o, decimals)}, high ${fmtPrice(b.h, decimals)}, low ${fmtPrice(b.l, decimals)}, close ${fmtPrice(b.c, decimals)}.` +
        events.map((n) => ` News: ${n.title}, ${n.impact} impact.`).join("");
    }
    latest.current.onCrosshair?.(b);
    if (syncGroup) tellOthers(syncGroup, null, (m) => m.setCrosshair(b.time));
  };

  const field = (k: string, name: string) => (
    <span className={css.field}>
      <span className={css.key}>{name}</span>
      <span ref={(el) => { legend.current[k] = el; }} />
    </span>
  );

  return (
    <div
      className={css.root}
      data-fill={fill}
      style={{ height: fill ? undefined : height, "--pc-bg": colors.background, "--pc-ink": inks.ink, "--pc-text": colors.text, "--pc-danger": inks.danger, "--pc-line": colors.grid } as CSSProperties}
      onPointerEnter={() => { active.current = true; }}
      onPointerLeave={() => { active.current = false; }}
      role="group"
      aria-label={label}
    >
      <div className={css.legend}>
        {/* One row at every width: a field without room goes, the last ones first, and the chart below never moves. */}
        <div className={css.fields} data-lines={(shown.indicators ?? []).length > 0 || undefined}>
        <span className={css.title}>{label}</span>
        <span className={css.open}>
          {field("o", "O")}
          {field("h", "H")}
          {field("l", "L")}
        </span>
        {field("c", "C")}
        <span className={css.change} ref={(el) => { legend.current.chg = el; }} />
        <span className={css.more}>{field("v", "Vol")}</span>
        <span className={`${css.when} ${css.more}`}>
          <span ref={(el) => { legend.current.time = el; }} /> {zoneName(timezone)}
        </span>
        {(shown.indicators ?? []).map((i) => (
          <span key={i.id} className={css.when}>
            <svg width="20" height="8" aria-hidden="true">
              <line x1="1" x2="19" y1="4" y2="4" stroke="var(--pc-ink)" strokeWidth={i.width ?? 1} strokeDasharray={i.dash === "dashed" ? "5 3" : i.dash === "dotted" ? "1.5 2.5" : undefined} />
            </svg>{" "}
            {i.label}
          </span>
        ))}
        {profile.provisional && <span className={`${css.note} ${css.more}`} title="Built-in neutral colours. Import your own in Preferences.">Provisional colours</span>}
        </div>
        <button type="button" className={css.button} aria-pressed={table} onClick={() => setTable(!table)}>
          <span className={css.long}>{table ? "Show chart" : "Show as table"}</span>
          <span className={css.short}>{table ? "Chart" : "Table"}</span>
        </button>
      </div>
      <div className={css.stage}>
        <div
          ref={host}
          className={css.canvas}
          tabIndex={table ? -1 : 0}
          role="application"
          aria-label={`${label}. Arrow keys move along the bars, plus and minus zoom, Home and End jump.`}
          aria-hidden={table}
          onKeyDown={onKey}
          onFocus={() => { active.current = true; }}
          onBlur={() => { active.current = false; }}
        />
        <div ref={handles} className={css.handles} hidden={table}>
          {orders.map((o) => (
            <OrderHandle
              key={o.kind}
              line={o}
              decimals={decimals}
              fixed={!!o.locked || !onOrderLineMove}
              priceAt={(clientY) => {
                const L = live.current;
                const p = L?.candles.coordinateToPrice(clientY - host.current!.getBoundingClientRect().top);
                return p == null ? null : Number(p.toFixed(decimals));
              }}
              onStart={() => setDrag({ kind: o.kind, price: o.price, start: o.price })}
              onMove={(price, done) => {
                setDrag((d) => (done ? null : d && { ...d, price }));
                onOrderLineMove?.(o.kind, price, done);
              }}
              onCancel={() => {
                if (!drag) return;
                onOrderLineMove?.(o.kind, drag.start, true);
                setDrag(null);
              }}
            />
          ))}
        </div>
        {tip && !table && (
          <div className={css.tip} style={{ left: Math.max(8, tip.x) }} data-flip={tip.x > (host.current?.clientWidth ?? 0) / 2}>
            {tip.events.map((n) => (
              <div key={n.time + n.title}>
                <strong>{n.title}</strong>
                <span>{[n.currency, `${n.impact[0]!.toUpperCase()}${n.impact.slice(1)} impact`, fmtTime(n.time, timezone)].filter(Boolean).join(", ")}</span>
              </div>
            ))}
          </div>
        )}
        {away && !table && (
          <button type="button" className={css.latest} onClick={scrollToLatest}>Go to latest bar</button>
        )}
        {count === 0 && <p className={css.empty}>No bars to show. Load data for this market to draw the chart.</p>}
        {table && <PriceTable label={label} bars={bars} count={count} overlays={{ ...shown, orders }} decimals={decimals} timezone={timezone} />}
      </div>
      <div ref={announce} className={css.sr} aria-live="polite" />
    </div>
  );
}

function OrderHandle(p: {
  line: OrderLine;
  decimals: number;
  fixed: boolean;
  priceAt: (clientY: number) => number | null;
  onStart: () => void;
  onMove: (price: number, done: boolean) => void;
  onCancel: () => void;
}) {
  const { line, decimals, fixed } = p;
  const name = ORDER_NAMES[line.kind];
  const last = useRef<number | null>(null);
  const move = (e: PointerEvent) => {
    if (last.current == null) return;
    const price = p.priceAt(e.clientY);
    if (price == null || price === last.current) return;
    last.current = price;
    p.onMove(price, false);
  };
  const key = (e: KeyboardEvent) => {
    if (e.key === "Escape" && last.current != null) {
      last.current = null;
      p.onCancel();
      return;
    }
    const big = e.shiftKey || e.key.startsWith("Page") ? 10 : 1;
    const dir = e.key === "ArrowUp" || e.key === "PageUp" ? 1 : e.key === "ArrowDown" || e.key === "PageDown" ? -1 : 0;
    if (!dir) return;
    e.preventDefault();
    p.onMove(Number((line.price + dir * big * 10 ** -decimals).toFixed(decimals)), true);
  };
  return (
    <div
      className={css.order}
      data-kind={line.kind}
      data-fixed={fixed}
      data-price={line.price}
      role="slider"
      tabIndex={fixed ? -1 : 0}
      aria-orientation="vertical"
      aria-disabled={fixed}
      aria-label={`${name} price`}
      aria-valuenow={line.price}
      aria-valuetext={`${fmtPrice(line.price, decimals)}${line.note ? `, ${line.note}` : ""}`}
      onKeyDown={fixed ? undefined : key}
      onPointerDown={(e) => {
        if (fixed || e.button !== 0) return;
        e.currentTarget.setPointerCapture(e.pointerId);
        last.current = line.price;
        p.onStart();
      }}
      onPointerMove={move}
      onPointerUp={() => {
        if (last.current == null) return;
        const price = last.current;
        last.current = null;
        p.onMove(price, true);
      }}
      onPointerCancel={() => {
        last.current = null;
        p.onCancel();
      }}
    >
      <span className={css.grip}>
        {name} {fmtPrice(line.price, decimals)}
        {line.note && <em>{line.note}</em>}
      </span>
    </div>
  );
}

function PriceTable({ label, bars, count, overlays: o, decimals, timezone: tz }: {
  label: string; bars: BarColumns; count: number; overlays: Overlays; decimals: number; timezone: string;
}) {
  const [page, setPage] = useState(0);
  const end = count - page * PAGE;
  const start = Math.max(0, end - PAGE);
  const p = (v: number) => fmtPrice(v, decimals);
  const t = (ms: number) => fmtDateTime(ms, tz);
  const marks: [string, string, string][] = [
    ...(o.orders ?? []).map((x): [string, string, string] => ["", `${ORDER_NAMES[x.kind]} order line`, `${p(x.price)} ${x.note ?? ""}`]),
    ...(o.levels ?? []).map((x): [string, string, string] => [t(x.from), `${x.kind} (${x.label})`, `${p(x.price)}, strength ${fmtNum(x.strength)}, touched ${x.touched}`]),
    ...(o.trades ?? []).map((x): [string, string, string] => [t(x.time), `${x.side === "long" ? "Long" : "Short"} ${x.type}`, `${p(x.price)} ${x.result ?? ""}`]),
    ...(o.waves ?? []).map((x): [string, string, string] => [
      t(x.indication.confirmedAt),
      `Wave ${x.direction === "long" ? "up" : "down"}`,
      [
        `indication ${p(x.indication.from.price)} to ${p(x.indication.to.price)}`,
        x.correction && `correction ${p(x.correction.bottom)} to ${p(x.correction.top)}`,
        x.continuation && `trigger ${p(x.continuation.price)}`,
        x.invalidation && `invalid at ${p(x.invalidation.price)}`,
      ].filter(Boolean).join(", "),
    ]),
    ...(o.news ?? []).map((x): [string, string, string] => [t(x.time), `News, ${x.impact} impact`, x.title]),
    ...(o.swings ?? []).slice(-50).map((x): [string, string, string] => [t(x.time), `Swing ${x.type}`, `${p(x.price)}, confirmed ${t(x.confirmedAt)}`]),
  ];
  return (
    <div className={css.table} tabIndex={0} role="region" aria-label={`${label}, as a table`}>
      <div className={css.pager}>
        <button type="button" className={css.button} disabled={start === 0} onClick={() => setPage(page + 1)}>Earlier bars</button>
        <button type="button" className={css.button} disabled={page === 0} onClick={() => setPage(page - 1)}>Later bars</button>
        <span>{count ? `Bars ${(start + 1).toLocaleString("en-US")} to ${end.toLocaleString("en-US")} of ${count.toLocaleString("en-US")}, newest first. Times in ${zoneName(tz)}.` : "No bars."}</span>
      </div>
      <div className={css.columns}>
        <table>
          <thead><tr><th>Time</th><th>Open</th><th>High</th><th>Low</th><th>Close</th><th>Volume</th></tr></thead>
          <tbody>
            {Array.from({ length: Math.max(0, end - start) }, (_, k) => end - 1 - k).map((i) => (
              <tr key={i}>
                <td>{t(bars.t[i]!)}</td><td>{p(bars.o[i]!)}</td><td>{p(bars.h[i]!)}</td><td>{p(bars.l[i]!)}</td><td>{p(bars.c[i]!)}</td><td>{fmtCompact(bars.v[i]!)}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {marks.length > 0 && (
          <table>
            <thead><tr><th>Time</th><th>Mark</th><th>Detail</th></tr></thead>
            <tbody>{marks.map((m, i) => <tr key={i}><td>{m[0]}</td><td>{m[1]}</td><td>{m[2]}</td></tr>)}</tbody>
          </table>
        )}
      </div>
    </div>
  );
}
