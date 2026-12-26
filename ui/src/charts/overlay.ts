import type {
  AutoscaleInfo,
  IPrimitivePaneRenderer,
  IPrimitivePaneView,
  ISeriesPrimitive,
  ISeriesPrimitiveAxisView,
  PrimitivePaneViewZOrder,
  SeriesAttachedParameter,
  Time,
} from "lightweight-charts";
import { DATA_FAMILY } from "./font.ts";
import { fmtPrice } from "./format.ts";
import { lastAtOrBefore } from "./math.ts";
import { type ChartColors, type OverlayInks, sessionColor } from "./profile.ts";
import type { HiddenFuture, NewsEvent, OrderLine, Overlays } from "./types.ts";

const FONT = `500 11px "${DATA_FAMILY}", "Archivo Variable", Archivo, sans-serif`;
const BAND = 18;

export interface OverlayState {
  /** Bar open times on the chart and how many are in use. */
  t: Float64Array;
  n: number;
  interval: number;
  volume: Float64Array;
  showVolume: boolean;
  /** Already cut at the curtain and with switched-off layers removed. */
  overlays: Overlays;
  curtain?: HiddenFuture;
  colors: ChartColors;
  inks: OverlayInks;
  decimals: number;
}

type Ctx = CanvasRenderingContext2D;
interface Frame {
  ctx: Ctx;
  w: number;
  h: number;
  /** Right limit for lines: the curtain edge, or the pane edge. */
  right: number;
  sp: number;
  /** Centre of the bar that contains the time. */
  at: (ms: number) => number;
  /** Boundary between bars at the time, for spans. */
  edge: (ms: number) => number;
  y: (price: number) => number | null;
  /** Visible times, with one screen of margin on the left for marks that extend. */
  from: number;
  to: number;
}

/** Draws every overlay except the indicator lines. One object, so all layers share one coordinate frame. */
export class OverlayPrimitive implements ISeriesPrimitive<Time> {
  private host: SeriesAttachedParameter<Time> | null = null;
  private readonly views: IPrimitivePaneView[];
  private axis: ISeriesPrimitiveAxisView[] = [];

  constructor(
    private state: OverlayState,
    private readonly onFrame: () => void,
  ) {
    const view = (z: PrimitivePaneViewZOrder, draw: (f: Frame) => void): IPrimitivePaneView => {
      const renderer: IPrimitivePaneRenderer = {
        draw: (target) =>
          target.useMediaCoordinateSpace(({ context, mediaSize }) => {
            const f = this.frame(context, mediaSize.width, mediaSize.height);
            if (!f) return;
            context.save();
            context.font = FONT;
            context.textBaseline = "middle";
            draw(f);
            context.restore();
          }),
      };
      return { zOrder: () => z, renderer: () => renderer };
    };
    this.views = [
      // "bottom" would put these under the grid lines, which then cut through them.
      view("normal", (f) => {
        this.volume(f);
        this.sessions(f);
        this.zones(f);
        this.levels(f);
      }),
      view("top", (f) => {
        this.waveLines(f);
        this.swings(f);
        this.trades(f);
        this.orders(f);
        this.news(f);
        this.curtain(f);
        this.onFrame();
      }),
    ];
  }

  attached(p: SeriesAttachedParameter<Time>) {
    this.host = p;
  }
  detached() {
    this.host = null;
  }
  paneViews() {
    return this.views;
  }
  priceAxisViews() {
    return this.axis;
  }
  updateAllViews() {
    const { inks } = this.state;
    this.axis = (this.state.overlays.orders ?? []).map((o) => ({
      coordinate: () => this.host?.series.priceToCoordinate(o.price) ?? -100,
      text: () => fmtPrice(o.price, this.state.decimals),
      textColor: () => inks.inverse,
      backColor: () => (o.kind === "stop" ? inks.danger : inks.ink),
    }));
  }
  autoscaleInfo(): AutoscaleInfo | null {
    const p = (this.state.overlays.orders ?? []).map((o) => o.price);
    return p.length ? { priceRange: { minValue: Math.min(...p), maxValue: Math.max(...p) } } : null;
  }

  set(state: OverlayState) {
    this.state = state;
    this.updateAllViews();
    this.host?.requestUpdate();
  }

  /** Fractional bar index of a time. Past the last bar it continues at the usual bar spacing. */
  index(ms: number): number {
    const { t, n, interval } = this.state;
    if (n === 0) return 0;
    const step = interval || 1;
    const i = lastAtOrBefore(t, ms, n);
    if (i < 0) return (ms - t[0]!) / step;
    const f = (ms - t[i]!) / step;
    return i === n - 1 ? i + f : i + Math.min(1, f);
  }

  /** News close to a point near the bottom edge. */
  newsAt(x: number, y: number, height: number): NewsEvent[] {
    if (y < height - 34 || !this.host) return [];
    const at = this.mapper();
    return at ? (this.state.overlays.news ?? []).filter((e) => Math.abs(at(Math.floor(this.index(e.time))) - x) <= 7) : [];
  }

  /** Pixel x of a bar index. The library's own call accepts whole numbers only, so this interpolates. */
  private mapper(): ((i: number) => number) | null {
    const ts = this.host?.chart.timeScale();
    const a = ts?.logicalToCoordinate(0 as never);
    const b = ts?.logicalToCoordinate(1000 as never);
    if (a == null || b == null) return null;
    return (i) => a + ((b - a) / 1000) * i;
  }

  private frame(ctx: Ctx, w: number, h: number): Frame | null {
    const map = this.mapper();
    const { n, t, interval, curtain } = this.state;
    if (!map || !this.host || n === 0) return null;
    const { series } = this.host;
    const sp = map(1) - map(0);
    const inv = (x: number) => (x - map(0)) / sp;
    const timeAt = (i: number) =>
      i <= 0 ? t[0]! + i * interval : i >= n - 1 ? t[n - 1]! + (i - n + 1) * interval : t[Math.floor(i)]!;
    const edge = (ms: number) => map(this.index(ms) - 0.5);
    return {
      ctx,
      w,
      h,
      sp,
      edge,
      at: (ms) => map(Math.floor(this.index(ms) + 1e-6)),
      right: curtain ? Math.min(w, edge(curtain.time)) : w,
      y: (p) => series.priceToCoordinate(p),
      from: timeAt(inv(-20)),
      to: timeAt(inv(w + 20)),
    };
  }

  private label(f: Frame, text: string, x: number, y: number, color: string, align: CanvasTextAlign = "left") {
    const { ctx } = f;
    ctx.textAlign = align;
    const tw = ctx.measureText(text).width;
    const left = align === "left" ? x : align === "right" ? x - tw : x - tw / 2;
    ctx.globalAlpha = 0.82;
    ctx.fillStyle = this.state.colors.background;
    ctx.fillRect(left - 3, y - 7, tw + 6, 14);
    ctx.globalAlpha = 1;
    ctx.fillStyle = color;
    ctx.fillText(text, x, y + 0.5);
  }

  private hline(f: Frame, x0: number, x1: number, y: number, dash: number[], width: number, color: string) {
    const { ctx } = f;
    const yy = Math.round(y) + (width % 2 ? 0.5 : 0);
    ctx.beginPath();
    ctx.setLineDash(dash);
    ctx.lineWidth = width;
    ctx.strokeStyle = color;
    ctx.moveTo(Math.max(x0, -2), yy);
    ctx.lineTo(Math.min(x1, f.right), yy);
    ctx.stroke();
    ctx.setLineDash([]);
  }

  /**
   * Volume is drawn here and not as a second library series: the library rebuilds every point of a
   * series on each new bar, which doubles the cost of an append on a long history.
   */
  private volume(f: Frame) {
    const { volume: v, n, showVolume, inks } = this.state;
    if (!showVolume) return;
    const { ctx, h, sp } = f;
    const x = f.at(this.state.t[0]!);
    const i0 = Math.max(0, Math.floor(-x / sp));
    const i1 = Math.min(n - 1, Math.ceil((f.right - x) / sp));
    // Below one pixel per bar, one column stands for several bars and shows the largest.
    const group = Math.max(1, Math.ceil(1.5 / sp));
    const start = i0 - (i0 % group);
    const cols: number[] = [];
    let max = 0;
    for (let i = start; i <= i1; i += group) {
      let m = 0;
      for (let k = i; k < Math.min(i + group, n); k++) m = Math.max(m, v[k]!);
      cols.push(m);
      max = Math.max(max, m);
    }
    if (!max) return;
    const w = Math.max(1, Math.floor(sp * group * 0.8));
    const base = h - BAND - 8;
    ctx.fillStyle = inks.quiet;
    ctx.globalAlpha = 0.34;
    ctx.beginPath();
    cols.forEach((m, k) => {
      const bh = Math.max(1, Math.round((m / max) * h * 0.09));
      ctx.rect(Math.round(x + (start + k * group + (group - 1) / 2) * sp - w / 2), base - bh, w, bh);
    });
    ctx.fill();
    ctx.globalAlpha = 1;
  }

  private sessions(f: Frame) {
    const { ctx, h } = f;
    let lastEnd = -Infinity;
    for (const s of this.state.overlays.sessions ?? []) {
      if (s.end < f.from || s.start > f.to) continue;
      const x0 = Math.max(0, f.edge(s.start));
      const x1 = Math.min(f.right, f.edge(s.end));
      if (x1 <= x0) continue;
      // Overlapping sessions (London and New York) sit on two thin rows inside the same band.
      const over = x0 < lastEnd - 1;
      lastEnd = Math.max(lastEnd, x1);
      ctx.fillStyle = sessionColor(this.state.colors, s.name);
      ctx.globalAlpha = 0.9;
      ctx.fillRect(x0, h - (over ? 6 : 3), x1 - x0 - 1, 2);
      ctx.globalAlpha = 0.1;
      ctx.fillRect(x0, h - BAND, x1 - x0 - 1, BAND);
      ctx.globalAlpha = 1;
      const tx = Math.max(x0 + 5, 48); // Clear of the attribution logo in the corner.
      if (!over && tx + ctx.measureText(s.name).width + 6 < x1) {
        ctx.fillStyle = this.state.inks.quiet;
        ctx.textAlign = "left";
        ctx.fillText(s.name, tx, h - 10.5);
      }
    }
  }

  private zones(f: Frame) {
    const { ctx } = f;
    const { ink } = this.state.inks;
    for (const w of this.state.overlays.waves ?? []) {
      const c = w.correction;
      if (!c || c.from > f.to || (c.to ?? Infinity) < f.from) continue;
      const x0 = f.edge(c.from);
      const x1 = Math.min(f.right, c.to != null ? f.edge(c.to) : f.right);
      const y0 = f.y(c.top);
      const y1 = f.y(c.bottom);
      if (y0 == null || y1 == null || x1 <= x0) continue;
      ctx.fillStyle = ink;
      ctx.globalAlpha = 0.07;
      ctx.fillRect(x0, y0, x1 - x0, y1 - y0);
      ctx.globalAlpha = 0.35;
      ctx.strokeStyle = ink;
      ctx.lineWidth = 1;
      ctx.strokeRect(Math.round(x0) + 0.5, Math.round(y0) + 0.5, Math.round(x1 - x0), Math.round(y1 - y0));
      ctx.globalAlpha = 1;
    }
  }

  private levels(f: Frame) {
    const placed: number[] = [];
    const byStrength = [...(this.state.overlays.levels ?? [])].sort((a, b) => b.strength - a.strength);
    for (const l of byStrength) {
      const y = f.y(l.price);
      if (y == null || y < 0 || y > f.h || l.from > f.to) continue;
      const x0 = f.at(l.from);
      if (x0 > f.right) continue;
      f.ctx.globalAlpha = 0.35 + 0.5 * Math.min(1, Math.max(0, l.strength));
      this.hline(f, x0, f.right, y, [], l.strength >= 0.75 ? 2 : 1, this.state.inks.quiet);
      f.ctx.globalAlpha = 1;
      // A weaker level whose label would overlap keeps its line and stays readable in the table.
      if (placed.some((p) => Math.abs(p - y) < 15)) continue;
      placed.push(y);
      this.label(f, l.touched > 0 ? `${l.label} \u00d7${l.touched}` : l.label, f.right - 6, y, this.state.inks.ink, "right");
    }
  }

  private waveLines(f: Frame) {
    const { ctx } = f;
    const { ink, danger, quiet } = this.state.inks;
    for (const w of this.state.overlays.waves ?? []) {
      const up = w.direction === "long";
      const { from, to } = w.indication;
      const [ya, yb] = [f.y(from.price), f.y(to.price)];
      if (ya != null && yb != null && to.time >= f.from && from.time <= f.to) {
        const [xa, xb] = [f.at(from.time), f.at(to.time)];
        ctx.strokeStyle = ink;
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.moveTo(xa, ya);
        ctx.lineTo(xb, yb);
        ctx.stroke();
        for (const [x, y] of [[xa, ya], [xb, yb]] as const) {
          ctx.beginPath();
          ctx.arc(x, y, 3.5, 0, 7);
          ctx.fillStyle = this.state.colors.background;
          ctx.fill();
          ctx.lineWidth = 1.5;
          ctx.stroke();
        }
        this.label(f, up ? "Indication up" : "Indication down", xb, yb + (up ? -14 : 14), ink, "center");
      }
      const c = w.correction;
      if (c && c.from <= f.to && (c.to ?? Infinity) >= f.from) {
        const y = f.y(up ? c.bottom : c.top);
        const x = f.edge(c.from) + 4;
        if (y != null && x > 0 && x < f.right - 60) this.label(f, "Correction", x, y + (up ? 10 : -10), quiet);
      }
      const line = (l: { price: number; from: number } | undefined, text: string, bad: boolean) => {
        const y = l && f.y(l.price);
        if (!l || y == null || l.from > f.to) return;
        const x0 = f.at(l.from);
        // Stops a little past the correction, so an old wave does not underline the whole chart.
        const end = c?.to != null ? f.edge(c.to) + Math.max(40, f.sp * 6) : f.right;
        if (end < 0) return;
        this.hline(f, x0, end, y, bad ? [2, 3] : [6, 4], 1.5, bad ? danger : ink);
        const x = Math.max(6, x0 + 6);
        const flip = x + ctx.measureText(text).width > f.right - 4;
        this.label(f, text, flip ? f.right - 6 : x, y + (up === bad ? 10 : -10), bad ? danger : ink, flip ? "right" : "left");
      };
      line(w.continuation, up ? "Trigger above" : "Trigger below", false);
      line(w.invalidation, up ? "Invalid below" : "Invalid above", true);
    }
  }

  private swings(f: Frame) {
    const list = this.state.overlays.swings ?? [];
    if (f.sp < 0.8) return; // Marks would be denser than pixels.
    const { ctx } = f;
    ctx.fillStyle = this.state.inks.quiet;
    for (const s of list) {
      if (s.time < f.from || s.time > f.to) continue;
      const y = f.y(s.price);
      if (y == null) continue;
      const x = f.at(s.time);
      const d = s.type === "high" ? -1 : 1;
      ctx.beginPath();
      ctx.moveTo(x, y + d * 5);
      ctx.lineTo(x - 3.5, y + d * 11);
      ctx.lineTo(x + 3.5, y + d * 11);
      ctx.fill();
    }
  }

  private trades(f: Frame) {
    const { ctx } = f;
    const { ink, danger } = this.state.inks;
    const bg = this.state.colors.background;
    const entries = new Map<string, { x: number; y: number }>();
    for (const t of this.state.overlays.trades ?? []) {
      const y = f.y(t.price);
      if (y == null) continue;
      const x = f.at(t.time);
      if (t.type === "entry") {
        entries.set(t.id, { x, y });
      } else {
        const e = entries.get(t.id);
        if (e) {
          ctx.strokeStyle = ink;
          ctx.globalAlpha = 0.6;
          ctx.lineWidth = 1;
          ctx.setLineDash([3, 3]);
          ctx.beginPath();
          ctx.moveTo(e.x, e.y);
          ctx.lineTo(x, y);
          ctx.stroke();
          ctx.setLineDash([]);
          ctx.globalAlpha = 1;
        }
      }
    }
    const words: { text: string; x: number; y: number; color: string; align: CanvasTextAlign }[] = [];
    for (const t of this.state.overlays.trades ?? []) {
      if (t.time < f.from || t.time > f.to) continue;
      const y = f.y(t.price);
      if (y == null) continue;
      const x = f.at(t.time);
      ctx.beginPath();
      if (t.type === "entry") {
        const d = t.side === "long" ? 1 : -1; // The triangle points the way the trade needs price to go.
        ctx.moveTo(x, y - d * 6);
        ctx.lineTo(x - 6, y + d * 5);
        ctx.lineTo(x + 6, y + d * 5);
        ctx.closePath();
      } else {
        ctx.rect(x - 4.5, y - 4.5, 9, 9);
      }
      ctx.lineWidth = 5;
      ctx.strokeStyle = bg;
      ctx.stroke();
      ctx.fillStyle = t.type === "entry" ? ink : bg;
      ctx.fill();
      ctx.lineWidth = 1.5;
      ctx.strokeStyle = ink;
      ctx.stroke();
      if (f.sp < 1.5) continue;
      if (t.type === "entry") words.push({ text: t.side === "long" ? "Long" : "Short", x, y: y + (t.side === "long" ? 17 : -17), color: ink, align: "center" });
      else if (t.result) {
        const flip = x + 16 + ctx.measureText(t.result).width > f.right;
        // Results come first: when there is no room for both, the triangle still says which way a trade went.
        words.unshift({ text: t.result, x: x + (flip ? -11 : 11), y, color: /^[-\u2212]/.test(t.result) ? danger : ink, align: flip ? "right" : "left" });
      }
    }
    const taken: number[][] = [];
    for (const w of words) {
      const tw = ctx.measureText(w.text).width;
      const left = w.align === "left" ? w.x : w.align === "right" ? w.x - tw : w.x - tw / 2;
      // Words that would touch another are left out. The mark stays, and the table has every trade.
      if (taken.some(([x0, x1, y]) => left < x1! + 4 && left + tw > x0! - 4 && Math.abs(w.y - y!) < 14)) continue;
      taken.push([left, left + tw, w.y]);
      this.label(f, w.text, w.x, w.y, w.color, w.align);
    }
  }

  private orders(f: Frame) {
    const style: Record<OrderLine["kind"], number[]> = { entry: [], stop: [2, 3], target: [6, 4] };
    for (const o of this.state.overlays.orders ?? []) {
      const y = f.y(o.price);
      if (y == null) continue;
      this.hline(f, 0, f.right, y, style[o.kind], 1.5, o.kind === "stop" ? this.state.inks.danger : this.state.inks.ink);
    }
  }

  private news(f: Frame) {
    const { ctx, h } = f;
    const len = { high: 16, medium: 11, low: 6 } as const;
    for (const e of this.state.overlays.news ?? []) {
      if (e.time < f.from || e.time > f.to) continue;
      const x = Math.round(f.at(e.time));
      ctx.fillStyle = this.state.colors.background;
      ctx.fillRect(x - 2, h - len[e.impact] - 1, 4, len[e.impact] + 1);
      ctx.fillStyle = this.state.inks.ink;
      ctx.fillRect(x - 1, h - len[e.impact], 2, len[e.impact]);
      if (e.impact === "high") {
        ctx.beginPath();
        ctx.moveTo(x, h - 24);
        ctx.lineTo(x + 4, h - 20);
        ctx.lineTo(x, h - 16);
        ctx.lineTo(x - 4, h - 20);
        ctx.fill();
      }
    }
  }

  private curtain(f: Frame) {
    if (!this.state.curtain || f.right >= f.w) return;
    const { ctx, h, w } = f;
    const x0 = Math.max(0, f.right);
    const { quiet } = this.state.inks;
    ctx.save();
    ctx.beginPath();
    ctx.rect(x0, 0, w - x0, h);
    ctx.clip();
    ctx.fillStyle = this.state.colors.background;
    ctx.fillRect(x0, 0, w - x0, h);
    ctx.strokeStyle = quiet;
    ctx.globalAlpha = 0.28;
    ctx.lineWidth = 1;
    ctx.beginPath();
    for (let x = x0 - h; x < w; x += 9) {
      ctx.moveTo(x, h);
      ctx.lineTo(x + h, 0);
    }
    ctx.stroke();
    ctx.globalAlpha = 1;
    ctx.beginPath();
    ctx.moveTo(Math.round(x0) + 0.5, 0);
    ctx.lineTo(Math.round(x0) + 0.5, h);
    ctx.stroke();
    const cx = (x0 + w) / 2;
    if (w - x0 > 100) this.label(f, "Future hidden", cx, h / 2, this.state.inks.ink, "center");
    else if (w - x0 > 22) {
      ctx.translate(cx, h / 2);
      ctx.rotate(-Math.PI / 2);
      this.label(f, "Future hidden", 0, 0, this.state.inks.ink, "center");
    }
    ctx.restore();
  }
}
