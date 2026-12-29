import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type {
  Candle,
  ChartProfile,
  FairValueGap,
  FullIntelSuitePayload,
  KeyLevel,
  RejectedSetup,
} from "../types";
import { formatCompactMetric, priceDecimalsForSymbol } from "../utils/format";

export interface ChartLayerToggles {
  levels: boolean;
  fvg: boolean;
  waves: boolean;
  sessions: boolean;
  movingAverages: boolean;
  news: boolean;
  volume?: boolean;
  manipulation?: boolean;
  goldenFib?: boolean;
  sinPlans?: boolean;
  instOrders?: boolean;
  crystalBall?: boolean;
  tonyVfi?: boolean;
}

export type DrawingToolKind = "pointer" | "hline" | "trendline" | "zone" | "fib" | "long_rr" | "short_rr";

export interface ChartDrawing {
  id: string;
  tool: Exclude<DrawingToolKind, "pointer">;
  p1: { timeMs: number; price: number };
  p2?: { timeMs: number; price: number };
}

export const DEFAULT_RECOVERED_FIB_LEVELS: Array<{ ratio: number; color: string; enabled: boolean }> = [
  { ratio: 0.0, color: "#9E9E9E", enabled: true },
  { ratio: 0.236, color: "#9E9E9E", enabled: true },
  { ratio: 0.382, color: "#C9AE5D", enabled: true },
  { ratio: 0.5, color: "#B0BEC5", enabled: true },
  { ratio: 0.618, color: "#B0BEC5", enabled: true },
  { ratio: 0.786, color: "#90A4AE", enabled: true },
  { ratio: 0.886, color: "#90A4AE", enabled: true },
  { ratio: 1.0, color: "#9E9E9E", enabled: true },
  { ratio: 1.1, color: "#B83B1D", enabled: true },
  { ratio: 1.2, color: "#B83B1D", enabled: true },
  { ratio: -0.27, color: "#2E5E24", enabled: true },
  { ratio: -0.618, color: "#2E5E24", enabled: true },
  { ratio: 1.618, color: "#9E9E9E", enabled: true },
];

export function computeFibPriceLevels(
  anchorPrice: number,
  targetPrice: number,
  profile: ChartProfile,
): Array<{ ratio: number; price: number; color: string }> {
  const levels = (profile.fib_levels && profile.fib_levels.length > 0
    ? profile.fib_levels
    : DEFAULT_RECOVERED_FIB_LEVELS
  ).filter((l) => l.enabled);
  const diff = anchorPrice - targetPrice;
  const darkBg = profile.background.toLowerCase().startsWith("#0") || profile.background.toLowerCase().startsWith("#1");
  return levels.map((l) => ({
    ratio: l.ratio,
    price: targetPrice + diff * l.ratio,
    color: darkBg && l.color.toLowerCase() === "#000000" ? "#D1D4DC" : l.color,
  }));
}

export interface ChartNewsMarker {
  event_id: string;
  title: string;
  release_time_ms: number;
  provider_color?: string;
}

export type DraggableMarkerField = "entry" | "stop_loss" | "take_profit";

export interface ChartTradeMarker {
  id: string;
  side: "BUY" | "SELL";
  entry_time_ms?: number;
  entry_price: number;
  exit_price?: number;
  stop_loss?: number;
  take_profit?: number;
  label?: string;
  draggable?: boolean;
  kind?: "position" | "working" | "draft";
  quantity?: number;
  originalStopLoss?: number;
  tickSize?: number;
  riskUsd?: number;
}

export interface CanvasChartProps {
  title: string;
  bars: Candle[];
  profile: ChartProfile;
  levels?: KeyLevel[];
  fvgs?: FairValueGap[];
  rejections?: RejectedSetup[];
  newsEvents?: ChartNewsMarker[];
  tradeMarkers?: ChartTradeMarker[];
  revealedFutureBars?: Candle[];
  layers: ChartLayerToggles;
  height?: number;
  syncTimestampMs?: number | null;
  onHoverTimestamp?: (tsMs: number | null) => void;
  syncGroup?: string;
  hideTimestamps?: boolean;
  showDrawingToolbar?: boolean;
  drawingStorageKey?: string;
  linkedVisibleCount?: number;
  linkedPanOffset?: number;
  onViewportChange?: (visibleCount: number, panOffset: number) => void;
  symbol?: string;
  priceDecimals?: number;
  microstructure?: any;
  intelSuite?: FullIntelSuitePayload | null;
  onModifyMarkerLine?: (id: string, field: DraggableMarkerField, price: number) => void;
}

/** Exact US Eastern Daylight Saving Time check matching crates/domain/src/lib.rs::is_us_dst_utc. */
export function isUsDstUtc(utcMs: number): boolean {
  const d = new Date(utcMs);
  const year = d.getUTCFullYear();
  const month = d.getUTCMonth() + 1;
  if (month < 3 || month > 11) return false;
  if (month > 3 && month < 11) return true;
  const nthSundayUtc = (m: number, n: number, hourUtc: number) => {
    const firstDow = new Date(Date.UTC(year, m - 1, 1)).getUTCDay();
    const firstSun = firstDow === 0 ? 1 : 8 - firstDow;
    return Date.UTC(year, m - 1, firstSun + (n - 1) * 7, hourUtc, 0, 0);
  };
  const dstStart = nthSundayUtc(3, 2, 7); // 2nd Sunday in March 02:00 EST = 07:00 UTC
  const dstEnd = nthSundayUtc(11, 1, 6); // 1st Sunday in November 02:00 EDT = 06:00 UTC
  return utcMs >= dstStart && utcMs < dstEnd;
}

function inferTickSize(sym: string | undefined, dp: number, explicit?: number): number {
  if (explicit !== undefined && Number.isFinite(explicit) && explicit > 0) return explicit;
  const upper = (sym || "").trim().toUpperCase();
  if (upper === "MNQ") return 0.25;
  if (upper === "US30") return 1.0;
  return Math.pow(10, -dp);
}

function parseCssColorRgba(color: string): [number, number, number, number] {
  const c = (color || "#000000").trim();
  if (c.startsWith("#")) {
    const hex = c.slice(1);
    if (hex.length === 3) {
      const r = parseInt(hex[0]! + hex[0]!, 16) / 255;
      const g = parseInt(hex[1]! + hex[1]!, 16) / 255;
      const b = parseInt(hex[2]! + hex[2]!, 16) / 255;
      return [r, g, b, 1];
    }
    if (hex.length === 6 || hex.length === 8) {
      const r = parseInt(hex.slice(0, 2), 16) / 255;
      const g = parseInt(hex.slice(2, 4), 16) / 255;
      const b = parseInt(hex.slice(4, 6), 16) / 255;
      const a = hex.length === 8 ? parseInt(hex.slice(6, 8), 16) / 255 : 1;
      return [r, g, b, a];
    }
  }
  const match = c.match(/rgba?\(\s*([\d.]+)\s*,\s*([\d.]+)\s*,\s*([\d.]+)(?:\s*,\s*([\d.]+))?\s*\)/i);
  if (match) {
    return [
      Math.min(1, Number(match[1]) / 255),
      Math.min(1, Number(match[2]) / 255),
      Math.min(1, Number(match[3]) / 255),
      match[4] !== undefined ? Math.min(1, Number(match[4])) : 1,
    ];
  }
  return [0.5, 0.5, 0.5, 1];
}

function binarySearchNearestTime(times: Float64Array, startIdx: number, endIdx: number, targetMs: number): number {
  if (endIdx <= startIdx) return startIdx;
  let lo = startIdx;
  let hi = endIdx - 1;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (times[mid]! < targetMs) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  if (lo > startIdx && Math.abs(times[lo - 1]! - targetMs) <= Math.abs(times[lo]! - targetMs)) {
    return lo - 1;
  }
  return lo;
}

interface ParsedBarCache {
  length: number;
  open: Float64Array;
  high: Float64Array;
  low: Float64Array;
  close: Float64Array;
  volume: Float64Array;
  closeTimeMs: Float64Array;
  ma18: Float64Array;
  ema8: Float64Array;
  nySessionFlag: Uint8Array;
  rawAt: (globalIdx: number) => Candle | undefined;
}

const MAX_LOD_BUCKETS = 4096;

interface LodScratchBuffers {
  open: Float64Array;
  high: Float64Array;
  low: Float64Array;
  close: Float64Array;
  vol: Float64Array;
  time: Float64Array;
  xNorm: Float64Array;
  session: Uint8Array;
}

interface WebGl2CandleState {
  gl: WebGL2RenderingContext;
  program: WebGLProgram;
  vao: WebGLVertexArrayObject;
  instanceBuffer: WebGLBuffer;
  uResolution: WebGLUniformLocation | null;
  instanceArray: Float32Array;
}

const WEBGL2_VS_SRC = `#version 300 es
layout(location = 0) in vec2 a_quad;
layout(location = 1) in vec4 a_rect;
layout(location = 2) in vec4 a_color;
uniform vec2 u_resolution;
out vec4 v_color;
void main() {
  float px = a_rect.x + (a_quad.x * 2.0 - 1.0) * a_rect.z;
  float py = a_rect.y + a_quad.y * a_rect.w;
  vec2 clip = vec2(
    (px / u_resolution.x) * 2.0 - 1.0,
    1.0 - (py / u_resolution.y) * 2.0
  );
  gl_Position = vec4(clip, 0.0, 1.0);
  v_color = a_color;
}
`;

const WEBGL2_FS_SRC = `#version 300 es
precision mediump float;
in vec4 v_color;
out vec4 outColor;
void main() {
  outColor = v_color;
}
`;

function initWebGl2CandleRenderer(canvas: HTMLCanvasElement): WebGl2CandleState | null {
  try {
    const gl = canvas.getContext("webgl2", {
      alpha: false,
      antialias: false,
      depth: false,
      stencil: false,
      preserveDrawingBuffer: true,
    });
    if (!gl) return null;

    const compileShader = (type: number, src: string): WebGLShader | null => {
      const sh = gl.createShader(type);
      if (!sh) return null;
      gl.shaderSource(sh, src);
      gl.compileShader(sh);
      if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
        gl.deleteShader(sh);
        return null;
      }
      return sh;
    };

    const vs = compileShader(gl.VERTEX_SHADER, WEBGL2_VS_SRC);
    const fs = compileShader(gl.FRAGMENT_SHADER, WEBGL2_FS_SRC);
    if (!vs || !fs) {
      if (vs) gl.deleteShader(vs);
      if (fs) gl.deleteShader(fs);
      return null;
    }

    const program = gl.createProgram();
    if (!program) return null;
    gl.attachShader(program, vs);
    gl.attachShader(program, fs);
    gl.linkProgram(program);
    gl.deleteShader(vs);
    gl.deleteShader(fs);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      gl.deleteProgram(program);
      return null;
    }

    const vao = gl.createVertexArray();
    const quadBuf = gl.createBuffer();
    const instanceBuffer = gl.createBuffer();
    if (!vao || !quadBuf || !instanceBuffer) return null;

    gl.bindVertexArray(vao);

    const quadVerts = new Float32Array([
      0, 0,
      1, 0,
      0, 1,
      0, 1,
      1, 0,
      1, 1,
    ]);
    gl.bindBuffer(gl.ARRAY_BUFFER, quadBuf);
    gl.bufferData(gl.ARRAY_BUFFER, quadVerts, gl.STATIC_DRAW);
    gl.enableVertexAttribArray(0);
    gl.vertexAttribPointer(0, 2, gl.FLOAT, false, 0, 0);
    gl.vertexAttribDivisor(0, 0);

    const maxInstances = MAX_LOD_BUCKETS * 3;
    const instanceArray = new Float32Array(maxInstances * 8);
    gl.bindBuffer(gl.ARRAY_BUFFER, instanceBuffer);
    gl.bufferData(gl.ARRAY_BUFFER, instanceArray.byteLength, gl.DYNAMIC_DRAW);

    const stride = 8 * 4;
    gl.enableVertexAttribArray(1);
    gl.vertexAttribPointer(1, 4, gl.FLOAT, false, stride, 0);
    gl.vertexAttribDivisor(1, 1);

    gl.enableVertexAttribArray(2);
    gl.vertexAttribPointer(2, 4, gl.FLOAT, false, stride, 16);
    gl.vertexAttribDivisor(2, 1);

    gl.bindVertexArray(null);

    return {
      gl,
      program,
      vao,
      instanceBuffer,
      uResolution: gl.getUniformLocation(program, "u_resolution"),
      instanceArray,
    };
  } catch {
    return null;
  }
}

interface PooledWebGl2Slot {
  canvas: HTMLCanvasElement;
  state: WebGl2CandleState;
}

const MAX_WEBGL2_POOL_SLOTS = 4;
const WEBGL2_CANVAS_POOL: PooledWebGl2Slot[] = [];
let webgl2Unsupported = false;
let webgl2PrewarmScheduled = false;

function buildPooledWebGl2Slot(): PooledWebGl2Slot | null {
  if (webgl2Unsupported || typeof document === "undefined") return null;
  const canvas = document.createElement("canvas");
  canvas.setAttribute("aria-hidden", "true");
  canvas.style.cssText =
    "position:absolute;inset:0;width:100%;height:100%;display:block;pointer-events:none;";
  const state = initWebGl2CandleRenderer(canvas);
  if (!state) {
    webgl2Unsupported = true;
    return null;
  }
  return { canvas, state };
}

function releasePooledWebGl2Slot(slot: PooledWebGl2Slot | null): void {
  if (!slot) return;
  if (slot.canvas.parentNode) {
    slot.canvas.parentNode.removeChild(slot.canvas);
  }
  if (!slot.state.gl.isContextLost() && WEBGL2_CANVAS_POOL.length < MAX_WEBGL2_POOL_SLOTS) {
    WEBGL2_CANVAS_POOL.push(slot);
  }
}

/**
 * Incrementally pre-warms reusable WebGL2 candlestick contexts during browser idle periods
 * (1 context per idle slice) so entering Terminal or Replay mounts in <16ms with zero shader stall.
 */
export function prewarmWebGl2Pool(targetSlots = 2): void {
  if (webgl2Unsupported || typeof window === "undefined" || webgl2PrewarmScheduled) return;
  const cap = Math.min(MAX_WEBGL2_POOL_SLOTS, Math.max(1, targetSlots));
  if (WEBGL2_CANVAS_POOL.length >= cap) return;
  webgl2PrewarmScheduled = true;
  const scheduleIdle = (fn: () => void) => {
    const ric = (window as unknown as { requestIdleCallback?: (cb: () => void, opts?: { timeout: number }) => number })
      .requestIdleCallback;
    if (typeof ric === "function") {
      ric(fn, { timeout: 600 });
    } else {
      window.setTimeout(fn, 48);
    }
  };
  const step = () => {
    if (WEBGL2_CANVAS_POOL.length < cap && !webgl2Unsupported) {
      const slot = buildPooledWebGl2Slot();
      if (slot) WEBGL2_CANVAS_POOL.push(slot);
    }
    if (WEBGL2_CANVAS_POOL.length < cap && !webgl2Unsupported) {
      scheduleIdle(step);
    } else {
      webgl2PrewarmScheduled = false;
    }
  };
  scheduleIdle(step);
}

type SyncGroupListener = (tsMs: number | null, sender: object) => void;
const SYNC_GROUP_BUS = new Map<string, Set<SyncGroupListener>>();

function publishSyncGroup(group: string, tsMs: number | null, sender: object): void {
  const listeners = SYNC_GROUP_BUS.get(group);
  if (!listeners) return;
  listeners.forEach((fn) => fn(tsMs, sender));
}

interface HandleHit {
  markerId: string;
  field: DraggableMarkerField;
  price: number;
  side: "BUY" | "SELL";
  kind: "position" | "working" | "draft";
  originalStopLoss?: number;
  tickSize: number;
}

export const CanvasChart: React.FC<CanvasChartProps> = ({
  title,
  bars,
  profile,
  levels = [],
  fvgs = [],
  rejections = [],
  newsEvents = [],
  tradeMarkers = [],
  revealedFutureBars = [],
  layers,
  height = 360,
  syncTimestampMs = null,
  onHoverTimestamp,
  syncGroup,
  hideTimestamps = false,
  showDrawingToolbar = false,
  drawingStorageKey,
  linkedVisibleCount,
  linkedPanOffset,
  onViewportChange,
  symbol,
  priceDecimals,
  microstructure,
  intelSuite,
  onModifyMarkerLine,
}) => {
  const effectiveSymbol = symbol || bars[0]?.symbol || title.split(" ")[0];
  const priceDp = priceDecimals ?? priceDecimalsForSymbol(effectiveSymbol);

  const stageRef = useRef<HTMLDivElement | null>(null);
  const pooledSlotRef = useRef<PooledWebGl2Slot | null>(null);
  const webglCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const overlayCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const sparkCanvasRef = useRef<HTMLCanvasElement | null>(null);
  const perfHudRef = useRef<HTMLSpanElement | null>(null);
  const engineBadgeRef = useRef<HTMLSpanElement | null>(null);
  const headerOhlcRef = useRef<HTMLSpanElement | null>(null);
  const headerProvRef = useRef<HTMLSpanElement | null>(null);
  const floatPillRef = useRef<HTMLDivElement | null>(null);

  const webglStateRef = useRef<WebGl2CandleState | null>(null);
  const frameSamplesRef = useRef<number[]>([]);
  const lodScratchRef = useRef<LodScratchBuffers | null>(null);
  const [stageWidth, setStageWidth] = useState<number>(0);
  const [glReadyTick, setGlReadyTick] = useState<number>(0);

  // Acquire a pre-compiled WebGL2 slot from the 4-slot pool synchronously if ready (0.01ms),
  // or render frame 1 immediately via 2D LOD and attach a freshly compiled slot off the critical path.
  useEffect(() => {
    const stageEl = stageRef.current;
    if (!stageEl || webgl2Unsupported) return;
    let cancelled = false;
    let idleTimer: number | null = null;

    const attachSlot = (slot: PooledWebGl2Slot) => {
      pooledSlotRef.current = slot;
      webglCanvasRef.current = slot.canvas;
      webglStateRef.current = slot.state;
      stageEl.insertBefore(slot.canvas, stageEl.firstChild);
    };

    const ready = WEBGL2_CANVAS_POOL.pop();
    if (ready && !ready.state.gl.isContextLost()) {
      attachSlot(ready);
      setGlReadyTick((n) => n + 1);
    } else {
      idleTimer = window.setTimeout(() => {
        if (cancelled) return;
        const fresh = WEBGL2_CANVAS_POOL.pop() || buildPooledWebGl2Slot();
        if (fresh && !cancelled) {
          attachSlot(fresh);
          setGlReadyTick((n) => n + 1);
        }
      }, 16);
    }

    return () => {
      cancelled = true;
      if (idleTimer !== null) window.clearTimeout(idleTimer);
      const slot = pooledSlotRef.current;
      pooledSlotRef.current = null;
      webglCanvasRef.current = null;
      webglStateRef.current = null;
      releasePooledWebGl2Slot(slot);
    };
  }, []);

  // Coalesced ResizeObserver so sidebar splitter drag & multi-chart grid switches reflow smoothly
  useEffect(() => {
    const el = stageRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    let raf: number | null = null;
    const ro = new ResizeObserver((entries) => {
      const nextW = Math.floor(entries[0]?.contentRect.width ?? 0);
      if (nextW <= 0) return;
      if (raf !== null) window.cancelAnimationFrame(raf);
      raf = window.requestAnimationFrame(() => {
        raf = null;
        setStageWidth((prev) => (prev === nextW ? prev : nextW));
      });
    });
    ro.observe(el);
    return () => {
      if (raf !== null) window.cancelAnimationFrame(raf);
      ro.disconnect();
    };
  }, []);

  const scaleRef = useRef<{
    minP: number;
    maxP: number;
    span: number;
    padTop: number;
    plotH: number;
    padLeft: number;
    padRight: number;
    plotW: number;
    width: number;
    height: number;
    startIdx: number;
    endIdx: number;
  }>({
    minP: 0,
    maxP: 1,
    span: 1,
    padTop: 14,
    plotH: 300,
    padLeft: 10,
    padRight: 72,
    plotW: 600,
    width: 720,
    height,
    startIdx: 0,
    endIdx: 0,
  });

  const dragStateRef = useRef<{ active: boolean; startX: number; startPan: number }>({
    active: false,
    startX: 0,
    startPan: 0,
  });

  const pointerRef = useRef<{
    inside: boolean;
    mouseX: number;
    mouseY: number;
    localBarIdx: number | null;
    snappedPrice: number | null;
    snappedLabel: string | null;
    hoveredHandle: HandleHit | null;
    draggingHandle: {
      hit: HandleHit;
      currentPrice: number;
      clampedByRiskGuard: boolean;
    } | null;
  }>({
    inside: false,
    mouseX: 0,
    mouseY: 0,
    localBarIdx: null,
    snappedPrice: null,
    snappedLabel: null,
    hoveredHandle: null,
    draggingHandle: null,
  });

  const overlayRafRef = useRef<number | null>(null);
  const lastEmittedSyncTsRef = useRef<number | null>(null);

  const [internalVisibleCount, setInternalVisibleCount] = useState<number>(96);
  const [internalPanOffset, setInternalPanOffset] = useState<number>(0);
  const [magnetOn, setMagnetOn] = useState<boolean>(true);
  const [activeTool, setActiveTool] = useState<DrawingToolKind>("pointer");
  const [pendingAnchor, setPendingAnchor] = useState<{ timeMs: number; price: number } | null>(null);
  const [drawings, setDrawings] = useState<ChartDrawing[]>(() => {
    if (!drawingStorageKey || typeof window === "undefined") return [];
    try {
      const raw = window.localStorage.getItem(`traddy.drawings.${drawingStorageKey}`);
      return raw ? (JSON.parse(raw) as ChartDrawing[]) : [];
    } catch {
      return [];
    }
  });

  useEffect(() => {
    if (!drawingStorageKey || typeof window === "undefined") return;
    try {
      window.localStorage.setItem(`traddy.drawings.${drawingStorageKey}`, JSON.stringify(drawings));
    } catch {
      // ignore quota errors
    }
  }, [drawingStorageKey, drawings]);

  // Pre-parse numeric OHLCV, timestamps, SMA(18), EMA(8), and DST session flags ONCE when bars change
  const barCache = useMemo<ParsedBarCache>(() => {
    const baseLen = bars.length;
    const revLen = revealedFutureBars.length;
    const total = baseLen + revLen;
    const open = new Float64Array(total);
    const high = new Float64Array(total);
    const low = new Float64Array(total);
    const close = new Float64Array(total);
    const volume = new Float64Array(total);
    const closeTimeMs = new Float64Array(total);
    const ma18 = new Float64Array(total);
    const ema8 = new Float64Array(total);
    const nySessionFlag = new Uint8Array(total);

    let smaSum = 0;
    const emaK = 2 / 9;
    let emaVal = 0;
    let cachedHourBucket = -1;
    let cachedOffsetMin = 300;

    for (let i = 0; i < total; i++) {
      const b = i < baseLen ? bars[i]! : revealedFutureBars[i - baseLen]!;
      const o = parseFloat(b.open);
      const h = parseFloat(b.high);
      const l = parseFloat(b.low);
      const c = parseFloat(b.close);
      const v = parseFloat(b.volume) || 0;
      const t = b.close_time_ms;

      open[i] = o;
      high[i] = h;
      low[i] = l;
      close[i] = c;
      volume[i] = v;
      closeTimeMs[i] = t;

      smaSum += c;
      if (i >= 18) smaSum -= close[i - 18]!;
      ma18[i] = i >= 17 ? smaSum / 18 : Number.NaN;

      emaVal = i === 0 ? c : c * emaK + emaVal * (1 - emaK);
      ema8[i] = i >= 7 ? emaVal : Number.NaN;

      const hourBucket = Math.floor(t / 3_600_000);
      if (hourBucket !== cachedHourBucket) {
        cachedHourBucket = hourBucket;
        cachedOffsetMin = isUsDstUtc(t) ? 240 : 300;
      }
      const dayMs = ((t % 86_400_000) + 86_400_000) % 86_400_000;
      const utcMin = Math.floor(dayMs / 60_000);
      const nyMin = (((utcMin - cachedOffsetMin) % 1440) + 1440) % 1440;
      nySessionFlag[i] = (nyMin >= 450 && nyMin <= 525) || (nyMin >= 540 && nyMin <= 720) ? 1 : 0;
    }

    return {
      length: total,
      open,
      high,
      low,
      close,
      volume,
      closeTimeMs,
      ma18,
      ema8,
      nySessionFlag,
      rawAt: (idx: number) => {
        if (idx < 0 || idx >= total) return undefined;
        return idx < baseLen ? bars[idx] : revealedFutureBars[idx - baseLen];
      },
    };
  }, [bars, revealedFutureBars]);

  const revealSplitGlobalIdx = revealedFutureBars.length > 0 ? bars.length : -1;
  const maxZoomBars = Math.max(360, barCache.length);

  const visibleCount = linkedVisibleCount ?? internalVisibleCount;
  const panOffset = linkedPanOffset ?? internalPanOffset;

  const setViewport = useCallback(
    (nextVis: number, nextPan: number) => {
      setInternalVisibleCount(nextVis);
      setInternalPanOffset(nextPan);
      onViewportChange?.(nextVis, nextPan);
    },
    [onViewportChange],
  );

  const clampedPan = Math.max(0, Math.min(panOffset, Math.max(0, barCache.length - 12)));
  const endIdx = Math.max(0, barCache.length - clampedPan);
  const startIdx = Math.max(0, endIdx - visibleCount);
  const sliceLen = Math.max(0, endIdx - startIdx);

  // Use native non-passive wheel listener so preventDefault() suppresses page scroll without passive-listener warnings.
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    const handleWheel = (e: WheelEvent) => {
      e.preventDefault();
      const factor = e.deltaY < 0 ? 0.84 : 1.19;
      const next = Math.max(24, Math.min(maxZoomBars, Math.round(visibleCount * factor)));
      setViewport(next, panOffset);
    };
    canvas.addEventListener("wheel", handleWheel, { passive: false });
    return () => canvas.removeEventListener("wheel", handleWheel);
  }, [visibleCount, panOffset, maxZoomBars, setViewport]);

  // Pre-parse numeric level prices for fast magnetic snap
  const parsedLevelPrices = useMemo(() => {
    const out: Array<{ price: number; label: string }> = [];
    for (const lvl of levels) {
      const px = parseFloat(lvl.price);
      if (Number.isFinite(px)) {
        out.push({ price: px, label: lvl.kind });
      }
    }
    return out;
  }, [levels]);

  const isMarkerDraggable = useCallback(
    (tm: ChartTradeMarker) => tm.draggable === true || (tm.draggable !== false && Boolean(onModifyMarkerLine)),
    [onModifyMarkerLine],
  );

  // Draw the 56x16 240 FPS frame-time sparkline next to Draw X.Xms HUD
  const drawPerfSparkline = useCallback(() => {
    const sc = sparkCanvasRef.current;
    if (!sc) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const w = 56;
    const h = 16;
    const tw = Math.floor(w * dpr);
    const th = Math.floor(h * dpr);
    if (sc.width !== tw) sc.width = tw;
    if (sc.height !== th) sc.height = th;
    const ctx = sc.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);

    const samples = frameSamplesRef.current;
    const maxBudget = Math.max(6.0, ...samples);
    const yForMs = (ms: number) => Math.max(1.5, Math.min(h - 1.5, h - 1.5 - (ms / maxBudget) * (h - 3)));

    // 4.17ms (240 Hz) dashed reference hairline
    const refY = Math.round(yForMs(4.167)) + 0.5;
    ctx.strokeStyle = "rgba(159, 159, 156, 0.5)";
    ctx.lineWidth = 1;
    ctx.setLineDash([2, 2]);
    ctx.beginPath();
    ctx.moveTo(1, refY);
    ctx.lineTo(w - 1, refY);
    ctx.stroke();
    ctx.setLineDash([]);

    if (samples.length === 0) return;
    const latest = samples[samples.length - 1] ?? 0;
    ctx.strokeStyle = latest <= 4.167 ? "#7cc49a" : "#e8ba8a";
    ctx.lineWidth = 1.25;
    ctx.beginPath();
    for (let i = 0; i < samples.length; i++) {
      const x = samples.length === 1 ? w - 2 : 1 + (i / (samples.length - 1)) * (w - 2);
      const y = yForMs(samples[i]!);
      if (i === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  }, []);

  const syncGroupSenderRef = useRef<object>({});
  const busSyncTsRef = useRef<number | null>(null);

  const overlayEnvRef = useRef({
    barCache,
    effectiveSymbol,
    hideTimestamps,
    isMarkerDraggable,
    magnetOn,
    microstructure,
    priceDp,
    profile,
    syncTimestampMs,
    tradeMarkers,
  });
  overlayEnvRef.current = {
    barCache,
    effectiveSymbol,
    hideTimestamps,
    isMarkerDraggable,
    magnetOn,
    microstructure,
    priceDp,
    profile,
    syncTimestampMs,
    tradeMarkers,
  };

  // Imperatively updates the top overlay HUD canvas + floating magnetic OHLCV/microstructure pill (ZERO React setState or static redraw on mousemove!)
  const renderOverlayHud = useCallback(() => {
    overlayRafRef.current = null;
    const overlay = overlayCanvasRef.current;
    if (!overlay) return;
    const {
      barCache,
      effectiveSymbol,
      hideTimestamps,
      isMarkerDraggable,
      magnetOn,
      microstructure,
      priceDp,
      profile,
      syncTimestampMs,
      tradeMarkers,
    } = overlayEnvRef.current;
    const effectiveSyncTs = syncTimestampMs !== null ? syncTimestampMs : busSyncTsRef.current;
    const sc = scaleRef.current;
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const targetW = Math.floor(sc.width * dpr);
    const targetH = Math.floor(sc.height * dpr);
    if (overlay.width !== targetW) overlay.width = targetW;
    if (overlay.height !== targetH) overlay.height = targetH;

    const ctx = overlay.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, sc.width, sc.height);

    const curSliceLen = sc.endIdx - sc.startIdx;
    if (curSliceLen <= 0 || barCache.length === 0) return;

    const xForLocal = (localIdx: number) => sc.padLeft + ((localIdx + 0.5) / curSliceLen) * sc.plotW;
    const yForPrice = (price: number) => sc.padTop + (1 - (price - sc.minP) / sc.span) * sc.plotH;

    const ptr = pointerRef.current;

    // Resolve active bar index (local pointer hover or binary-searched sync timestamp)
    let activeLocalIdx: number | null = null;
    if (ptr.inside && ptr.localBarIdx !== null && ptr.localBarIdx >= 0 && ptr.localBarIdx < curSliceLen) {
      activeLocalIdx = ptr.localBarIdx;
    } else if (effectiveSyncTs !== null) {
      const nearestGlobal = binarySearchNearestTime(barCache.closeTimeMs, sc.startIdx, sc.endIdx, effectiveSyncTs);
      const diff = Math.abs(barCache.closeTimeMs[nearestGlobal]! - effectiveSyncTs);
      if (diff <= 3_600_000) {
        activeLocalIdx = nearestGlobal - sc.startIdx;
      }
    }

    // 1. Render Draggable SL / TP / Draft-Entry Grab Pills & Live Drag Ghost Overlay
    const activeDrag = ptr.draggingHandle;
    const hoveredHit = ptr.hoveredHandle;

    for (const tm of tradeMarkers) {
      if (!isMarkerDraggable(tm)) continue;
      const isDraggingThis = activeDrag && activeDrag.hit.markerId === tm.id;
      const effEntry =
        isDraggingThis && activeDrag.hit.field === "entry" ? activeDrag.currentPrice : tm.entry_price;
      const effSl =
        isDraggingThis && activeDrag.hit.field === "stop_loss" ? activeDrag.currentPrice : tm.stop_loss;
      const effTp =
        isDraggingThis && activeDrag.hit.field === "take_profit" ? activeDrag.currentPrice : tm.take_profit;

      const baseSl = tm.originalStopLoss ?? effSl;
      const unitRisk = baseSl !== undefined ? Math.abs(effEntry - baseSl) : 0;

      // Dynamic reward/risk bands while dragging
      if (isDraggingThis) {
        const yE = yForPrice(effEntry);
        if (effTp !== undefined) {
          const yT = yForPrice(effTp);
          ctx.fillStyle = "rgba(124, 196, 154, 0.09)";
          ctx.fillRect(sc.padLeft, Math.min(yE, yT), sc.plotW, Math.abs(yT - yE));
        }
        if (effSl !== undefined) {
          const yS = yForPrice(effSl);
          ctx.fillStyle = "rgba(238, 120, 103, 0.09)";
          ctx.fillRect(sc.padLeft, Math.min(yE, yS), sc.plotW, Math.abs(yS - yE));
        }
      }

      const drawHandlePill = (
        field: DraggableMarkerField,
        px: number | undefined,
        color: string,
        tagText: string,
      ) => {
        if (px === undefined || px < sc.minP || px > sc.maxP) return;
        const isHovered = hoveredHit?.markerId === tm.id && hoveredHit?.field === field;
        const isDragged = isDraggingThis && activeDrag.hit.field === field;
        if (!isHovered && !isDragged && !tm.draggable) return;

        const y = Math.round(yForPrice(px)) + 0.5;
        if (isDragged || isHovered) {
          ctx.strokeStyle = color;
          ctx.lineWidth = isDragged ? 1.8 : 1.4;
          ctx.setLineDash([3, 2]);
          ctx.beginPath();
          ctx.moveTo(sc.padLeft, y);
          ctx.lineTo(sc.padLeft + sc.plotW, y);
          ctx.stroke();
          ctx.setLineDash([]);
        }

        ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
        const pillText = `[≡ ${tagText}]`;
        const tw = ctx.measureText(pillText).width + 12;
        const pxLeft = Math.max(sc.padLeft + 88, sc.padLeft + sc.plotW - tw - 10);
        const pyTop = Math.max(sc.padTop + 2, Math.min(sc.padTop + sc.plotH - 18, y - 8));

        ctx.fillStyle = isDragged || isHovered ? color : "rgba(20, 20, 20, 0.86)";
        ctx.strokeStyle = color;
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.roundRect(pxLeft, pyTop, tw, 16, 4);
        ctx.fill();
        ctx.stroke();

        ctx.fillStyle = isDragged || isHovered ? "#101010" : color;
        ctx.fillText(pillText, pxLeft + 6, pyTop + 11.5);

        if (isDragged && activeDrag.clampedByRiskGuard) {
          const warnTxt = "Stop-widening blocked by RiskGuard";
          const ww = ctx.measureText(warnTxt).width + 12;
          const wx = Math.max(sc.padLeft + 8, pxLeft - ww - 6);
          ctx.fillStyle = "rgba(238, 120, 103, 0.94)";
          ctx.beginPath();
          ctx.roundRect(wx, pyTop, ww, 16, 4);
          ctx.fill();
          ctx.fillStyle = "#ffffff";
          ctx.fillText(warnTxt, wx + 6, pyTop + 11.5);
        }
      };

      if (effTp !== undefined) {
        const rr = unitRisk > 1e-9 ? Math.abs(effTp - effEntry) / unitRisk : 0;
        const usdStr =
          tm.riskUsd && rr > 0 ? ` · +$${(tm.riskUsd * rr).toFixed(0)}` : "";
        drawHandlePill(
          "take_profit",
          effTp,
          "#7cc49a",
          `TP ${effTp.toFixed(priceDp)} · +${rr.toFixed(1)}R${usdStr}`,
        );
      }
      if (effSl !== undefined) {
        const signedR =
          unitRisk > 1e-9
            ? (tm.side === "BUY" ? effSl - effEntry : effEntry - effSl) / unitRisk
            : -1;
        drawHandlePill(
          "stop_loss",
          effSl,
          "#ee7867",
          `SL ${effSl.toFixed(priceDp)} · ${signedR >= 0 ? "+" : ""}${signedR.toFixed(1)}R`,
        );
      }
      if (tm.kind === "draft" || tm.kind === "working") {
        drawHandlePill(
          "entry",
          effEntry,
          tm.side === "BUY" ? "#7cc49a" : "#ee7867",
          `${tm.kind === "draft" ? "DRAFT" : "LIMIT"} ${tm.side} ${effEntry.toFixed(priceDp)}`,
        );
      }
    }

    // 2. Render True 2D Magnetic Crosshair + Right-Axis Inverted Price Pill + Bottom-Axis Time Pill
    if (activeLocalIdx !== null && activeLocalIdx >= 0 && activeLocalIdx < curSliceLen) {
      const globalIdx = sc.startIdx + activeLocalIdx;
      const barX = Math.round(xForLocal(activeLocalIdx)) + 0.5;
      let crossPrice = barCache.close[globalIdx]!;
      let crossY = Math.round(yForPrice(crossPrice)) + 0.5;
      let isSnapped = false;

      if (ptr.inside) {
        if (activeDrag) {
          crossPrice = activeDrag.currentPrice;
          crossY = Math.round(yForPrice(crossPrice)) + 0.5;
        } else if (magnetOn && ptr.snappedPrice !== null) {
          crossPrice = ptr.snappedPrice;
          crossY = Math.round(yForPrice(crossPrice)) + 0.5;
          isSnapped = true;
        } else {
          const clampedRelY = Math.max(0, Math.min(sc.plotH, ptr.mouseY - sc.padTop));
          crossPrice = sc.minP + (1 - clampedRelY / Math.max(1, sc.plotH)) * sc.span;
          crossY = Math.round(sc.padTop + clampedRelY) + 0.5;
        }
      }

      ctx.strokeStyle = profile.crosshair;
      ctx.lineWidth = 1;
      ctx.setLineDash([3, 3]);
      ctx.beginPath();
      ctx.moveTo(barX, sc.padTop);
      ctx.lineTo(barX, sc.padTop + sc.plotH);
      ctx.moveTo(sc.padLeft, crossY);
      ctx.lineTo(sc.padLeft + sc.plotW, crossY);
      ctx.stroke();
      ctx.setLineDash([]);

      // Subtle magnetic snap target ring
      if (isSnapped) {
        ctx.strokeStyle = profile.text;
        ctx.lineWidth = 1.3;
        ctx.beginPath();
        ctx.arc(barX, crossY, 4.5, 0, Math.PI * 2);
        ctx.stroke();
      }

      // Right-axis inverted price pill
      const priceText = crossPrice.toFixed(priceDp);
      ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
      const pw = Math.max(sc.padRight - 6, ctx.measureText(priceText).width + 10);
      const py = Math.max(sc.padTop, Math.min(sc.padTop + sc.plotH - 16, crossY - 8));
      ctx.fillStyle = profile.text;
      ctx.beginPath();
      ctx.roundRect(sc.padLeft + sc.plotW + 3, py, Math.min(pw, sc.padRight - 4), 16, 3);
      ctx.fill();
      ctx.fillStyle = profile.background;
      ctx.fillText(priceText, sc.padLeft + sc.plotW + 7, py + 11.5);

      // Bottom-axis inverted timestamp pill
      const ts = barCache.closeTimeMs[globalIdx]!;
      const timeText = hideTimestamps
        ? `T-${String(curSliceLen - 1 - activeLocalIdx).padStart(2, "0")}`
        : (() => {
            const dt = new Date(ts);
            const mm = String(dt.getUTCMonth() + 1).padStart(2, "0");
            const dd = String(dt.getUTCDate()).padStart(2, "0");
            const hh = String(dt.getUTCHours()).padStart(2, "0");
            const mi = String(dt.getUTCMinutes()).padStart(2, "0");
            return curSliceLen > 240 ? `${mm}-${dd} ${hh}:${mi}` : `${hh}:${mi} UTC`;
          })();
      const tw = ctx.measureText(timeText).width + 12;
      const tx = Math.max(sc.padLeft, Math.min(sc.padLeft + sc.plotW - tw, barX - tw / 2));
      const ty = sc.height - 18;
      ctx.fillStyle = profile.text;
      ctx.beginPath();
      ctx.roundRect(tx, ty, tw, 15, 3);
      ctx.fill();
      ctx.fillStyle = profile.background;
      ctx.fillText(timeText, tx + 6, ty + 11);
    }

    // 3. Update Header OHLC + Floating Glassmorphic OHLCV / Microstructure Pill via DOM refs
    const inspectGlobalIdx =
      activeLocalIdx !== null && activeLocalIdx >= 0 && activeLocalIdx < curSliceLen
        ? sc.startIdx + activeLocalIdx
        : sc.endIdx - 1;

    if (inspectGlobalIdx >= 0 && inspectGlobalIdx < barCache.length) {
      const o = barCache.open[inspectGlobalIdx]!;
      const h = barCache.high[inspectGlobalIdx]!;
      const l = barCache.low[inspectGlobalIdx]!;
      const c = barCache.close[inspectGlobalIdx]!;
      const v = barCache.volume[inspectGlobalIdx]!;
      const rawCandle = barCache.rawAt(inspectGlobalIdx);

      const ohlcLine = `O ${o.toFixed(priceDp)} · H ${h.toFixed(priceDp)} · L ${l.toFixed(priceDp)} · C ${c.toFixed(priceDp)}`;
      if (headerOhlcRef.current) {
        headerOhlcRef.current.textContent = ohlcLine;
      }
      if (headerProvRef.current && rawCandle) {
        headerProvRef.current.textContent = rawCandle.is_synthetic ? "SYNTHETIC" : "REAL OHLCV";
        headerProvRef.current.className = rawCandle.is_synthetic ? "tag warn" : "tag ok";
      }

      if (floatPillRef.current) {
        const delta = c - o;
        const deltaPct = o !== 0 ? (delta / o) * 100 : 0;
        const tickSz = inferTickSize(effectiveSymbol, priceDp);
        const rangeTicks = tickSz > 0 ? Math.round((h - l) / tickSz) : 0;
        const sign = delta >= 0 ? "+" : "";
        const snapSuffix =
          ptr.inside && magnetOn && ptr.snappedPrice !== null && ptr.snappedLabel
            ? ` · SNAP ${ptr.snappedLabel} ${ptr.snappedPrice.toFixed(priceDp)}`
            : "";

        let microLine = "";
        if (microstructure && typeof microstructure === "object") {
          const cvdRaw =
            microstructure.cvd ?? microstructure.cumulative_delta ?? microstructure.net_delta;
          const pocRaw =
            microstructure.poc ?? microstructure.poc_price ?? microstructure.point_of_control;
          const parts: string[] = [];
          if (cvdRaw !== undefined && cvdRaw !== null) {
            const cvdNum = Number(cvdRaw);
            parts.push(
              `CVD ${Number.isFinite(cvdNum) ? `${cvdNum >= 0 ? "+" : ""}${formatCompactMetric(cvdNum, 1)}` : String(cvdRaw)}`,
            );
          }
          if (pocRaw !== undefined && pocRaw !== null) {
            const pocNum = Number(pocRaw);
            parts.push(`POC ${Number.isFinite(pocNum) ? pocNum.toFixed(priceDp) : String(pocRaw)}`);
          }
          if (parts.length > 0) microLine = ` · ${parts.join(" · ")}`;
        }

        floatPillRef.current.textContent = `${ohlcLine} · Δ ${sign}${delta.toFixed(priceDp)} (${sign}${deltaPct.toFixed(2)}%) · ${rangeTicks}t · Vol ${formatCompactMetric(v)}${microLine}${snapSuffix}`;

        if (ptr.inside && ptr.mouseX < 290 && ptr.mouseY < 84) {
          floatPillRef.current.classList.add("dodge-right");
        } else {
          floatPillRef.current.classList.remove("dodge-right");
        }
      }
    }
  }, []);

  const scheduleOverlayHud = useCallback(() => {
    if (overlayRafRef.current !== null) return;
    if (typeof window !== "undefined" && typeof window.requestAnimationFrame === "function") {
      overlayRafRef.current = window.requestAnimationFrame(renderOverlayHud);
    } else {
      renderOverlayHud();
    }
  }, [renderOverlayHud]);

  useEffect(() => {
    return () => {
      if (overlayRafRef.current !== null && typeof window !== "undefined") {
        window.cancelAnimationFrame(overlayRafRef.current);
      }
    };
  }, []);

  // Main static/viewport layer render (Pooled WebGL2 Instanced Candlesticks + HiDPI 2D Overlays & Pixel-Column LOD)
  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;

    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    const width = stageWidth > 0 ? stageWidth : canvas.clientWidth || 720;
    const targetW = Math.floor(width * dpr);
    const targetH = Math.floor(height * dpr);
    if (canvas.width !== targetW) canvas.width = targetW;
    if (canvas.height !== targetH) canvas.height = targetH;

    const glState = webglStateRef.current;
    const webglCanvas = webglCanvasRef.current;
    let usedWebGl2 = false;

    if (glState && webglCanvas && !glState.gl.isContextLost()) {
      if (webglCanvas.width !== targetW) webglCanvas.width = targetW;
      if (webglCanvas.height !== targetH) webglCanvas.height = targetH;
      usedWebGl2 = true;
    }

    const t0 = performance.now();

    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);

    const padLeft = 10;
    const padRight = 72;
    const padTop = 14;
    const padBottom = 24;
    const plotW = Math.max(100, width - padLeft - padRight);
    const plotH = Math.max(80, height - padTop - padBottom);

    if (sliceLen === 0) {
      if (usedWebGl2 && glState) {
        const [r, g, b] = parseCssColorRgba(profile.background);
        glState.gl.viewport(0, 0, targetW, targetH);
        glState.gl.clearColor(r, g, b, 1);
        glState.gl.clear(glState.gl.COLOR_BUFFER_BIT);
        ctx.clearRect(0, 0, width, height);
      } else {
        ctx.fillStyle = profile.background;
        ctx.fillRect(0, 0, width, height);
      }
      ctx.fillStyle = profile.text;
      ctx.font = "12px monospace";
      ctx.fillText("No closed bars visible at virtual clock", 20, height / 2);
      return;
    }

    // Allocate reusable scratch typed arrays once (zero per-frame GC churn!)
    if (!lodScratchRef.current) {
      lodScratchRef.current = {
        open: new Float64Array(MAX_LOD_BUCKETS),
        high: new Float64Array(MAX_LOD_BUCKETS),
        low: new Float64Array(MAX_LOD_BUCKETS),
        close: new Float64Array(MAX_LOD_BUCKETS),
        vol: new Float64Array(MAX_LOD_BUCKETS),
        time: new Float64Array(MAX_LOD_BUCKETS),
        xNorm: new Float64Array(MAX_LOD_BUCKETS),
        session: new Uint8Array(MAX_LOD_BUCKETS),
      };
    }
    const scratch = lodScratchRef.current;

    // Pixel-column LOD bucketing when visible bars exceed 1.5 * plotWidth (<= 2 * plotW candlesticks even at 100k+ bars)
    const maxBuckets = Math.min(MAX_LOD_BUCKETS, Math.max(64, Math.floor(plotW * 1.5)));
    const isLodActive = sliceLen > maxBuckets;
    const bucketCount = isLodActive ? maxBuckets : sliceLen;

    let minP = Infinity;
    let maxP = -Infinity;
    let maxBucketVol = 1;

    if (!isLodActive) {
      for (let i = 0; i < sliceLen; i++) {
        const gIdx = startIdx + i;
        const o = barCache.open[gIdx]!;
        const h = barCache.high[gIdx]!;
        const l = barCache.low[gIdx]!;
        const c = barCache.close[gIdx]!;
        const v = barCache.volume[gIdx]!;
        scratch.open[i] = o;
        scratch.high[i] = h;
        scratch.low[i] = l;
        scratch.close[i] = c;
        scratch.vol[i] = v;
        scratch.time[i] = barCache.closeTimeMs[gIdx]!;
        scratch.xNorm[i] = (i + 0.5) / sliceLen;
        scratch.session[i] = barCache.nySessionFlag[gIdx]!;
        if (l < minP) minP = l;
        if (h > maxP) maxP = h;
        if (v > maxBucketVol) maxBucketVol = v;
      }
    } else {
      for (let b = 0; b < bucketCount; b++) {
        const relStart = Math.floor((b * sliceLen) / bucketCount);
        const relEnd = Math.max(relStart + 1, Math.floor(((b + 1) * sliceLen) / bucketCount));
        const gStart = startIdx + relStart;
        const gEnd = Math.min(endIdx, startIdx + relEnd);

        const o = barCache.open[gStart]!;
        const c = barCache.close[gEnd - 1]!;
        let bh = -Infinity;
        let bl = Infinity;
        let bv = 0;
        let sess = 0;
        for (let g = gStart; g < gEnd; g++) {
          const hVal = barCache.high[g]!;
          const lVal = barCache.low[g]!;
          if (hVal > bh) bh = hVal;
          if (lVal < bl) bl = lVal;
          bv += barCache.volume[g]!;
          if (barCache.nySessionFlag[g] === 1) sess = 1;
        }
        scratch.open[b] = o;
        scratch.high[b] = bh;
        scratch.low[b] = bl;
        scratch.close[b] = c;
        scratch.vol[b] = bv;
        scratch.time[b] = barCache.closeTimeMs[gEnd - 1]!;
        scratch.xNorm[b] = ((relStart + relEnd - 1) * 0.5 + 0.5) / sliceLen;
        scratch.session[b] = sess;
        if (bl < minP) minP = bl;
        if (bh > maxP) maxP = bh;
        if (bv > maxBucketVol) maxBucketVol = bv;
      }
    }

    for (const tm of tradeMarkers) {
      if (tm.entry_price && tm.entry_price > 0) {
        minP = Math.min(minP, tm.entry_price);
        maxP = Math.max(maxP, tm.entry_price);
      }
      if (tm.stop_loss && tm.stop_loss > 0) {
        minP = Math.min(minP, tm.stop_loss);
        maxP = Math.max(maxP, tm.stop_loss);
      }
      if (tm.take_profit && tm.take_profit > 0) {
        minP = Math.min(minP, tm.take_profit);
        maxP = Math.max(maxP, tm.take_profit);
      }
    }
    const margin = Math.max((maxP - minP) * 0.08, 1e-5);
    minP -= margin;
    maxP += margin;
    const span = Math.max(maxP - minP, 1e-6);

    const xForNorm = (norm: number) => padLeft + norm * plotW;
    const xForLocalIdx = (localIdx: number) => padLeft + ((localIdx + 0.5) / sliceLen) * plotW;
    const yFor = (price: number) => padTop + (1 - (price - minP) / span) * plotH;

    scaleRef.current = {
      minP,
      maxP,
      span,
      padTop,
      plotH,
      padLeft,
      padRight,
      plotW,
      width,
      height,
      startIdx,
      endIdx,
    };

    const candleW = Math.max(1.4, Math.min(26, (plotW / bucketCount) * 0.68));

    // Pass A: Render Candlesticks on WebGL2 Instanced GPU Layer (or prepare Canvas2D fallback)
    if (usedWebGl2 && glState) {
      const { gl, program, vao, instanceBuffer, uResolution, instanceArray } = glState;
      gl.viewport(0, 0, targetW, targetH);
      const [bgR, bgG, bgB] = parseCssColorRgba(profile.background);
      gl.clearColor(bgR, bgG, bgB, 1.0);
      gl.clear(gl.COLOR_BUFFER_BIT);

      const bullWick = parseCssColorRgba(profile.candle_bull_wick);
      const bearWick = parseCssColorRgba(profile.candle_bear_wick);
      const bullBody = parseCssColorRgba(profile.candle_bull_body);
      const bearBody = parseCssColorRgba(profile.candle_bear_body);
      const bullBorder = parseCssColorRgba(profile.candle_bull_border);
      const bearBorder = parseCssColorRgba(profile.candle_bear_border);
      const hasDistinctBullBorder =
        candleW >= 4 && profile.candle_bull_border.toLowerCase() !== profile.candle_bull_body.toLowerCase();
      const hasDistinctBearBorder =
        candleW >= 4 && profile.candle_bear_border.toLowerCase() !== profile.candle_bear_body.toLowerCase();

      let ptrOffset = 0;
      let instanceCount = 0;
      const pushRect = (cx: number, yTop: number, halfW: number, rectH: number, col: [number, number, number, number]) => {
        instanceArray[ptrOffset++] = cx;
        instanceArray[ptrOffset++] = yTop;
        instanceArray[ptrOffset++] = halfW;
        instanceArray[ptrOffset++] = rectH;
        instanceArray[ptrOffset++] = col[0];
        instanceArray[ptrOffset++] = col[1];
        instanceArray[ptrOffset++] = col[2];
        instanceArray[ptrOffset++] = col[3];
        instanceCount++;
      };

      for (let i = 0; i < bucketCount; i++) {
        const o = scratch.open[i]!;
        const h = scratch.high[i]!;
        const l = scratch.low[i]!;
        const c = scratch.close[i]!;
        const x = Math.round(xForNorm(scratch.xNorm[i]!)) + 0.5;
        const bull = c >= o;
        const yH = yFor(h);
        const yL = yFor(l);
        const yO = yFor(o);
        const yC = yFor(c);

        pushRect(x, yH, 0.55, Math.max(1.0, yL - yH), bull ? bullWick : bearWick);

        const bodyTop = Math.min(yO, yC);
        const bodyH = Math.max(1.5, Math.abs(yC - yO));
        const distinctBorder = bull ? hasDistinctBullBorder : hasDistinctBearBorder;
        if (distinctBorder) {
          pushRect(x, bodyTop, candleW * 0.5, bodyH, bull ? bullBorder : bearBorder);
          if (bodyH > 2.2) {
            pushRect(x, bodyTop + 1, Math.max(0.6, candleW * 0.5 - 1), bodyH - 2, bull ? bullBody : bearBody);
          }
        } else {
          pushRect(x, bodyTop, candleW * 0.5, bodyH, bull ? bullBody : bearBody);
        }
      }

      gl.useProgram(program);
      if (uResolution) gl.uniform2f(uResolution, width, height);
      gl.bindVertexArray(vao);
      gl.bindBuffer(gl.ARRAY_BUFFER, instanceBuffer);
      gl.bufferSubData(gl.ARRAY_BUFFER, 0, instanceArray.subarray(0, ptrOffset));
      gl.drawArraysInstanced(gl.TRIANGLES, 0, 6, instanceCount);
      gl.bindVertexArray(null);

      // Clear 2D composite canvas to transparent so WebGL2 candlesticks show through cleanly
      ctx.clearRect(0, 0, width, height);
    } else {
      ctx.fillStyle = profile.background;
      ctx.fillRect(0, 0, width, height);
    }

    // Blind Practice post-decision revealed future shading + vertical decision divider
    if (revealSplitGlobalIdx >= 0) {
      const localSplit = revealSplitGlobalIdx - startIdx;
      if (localSplit >= 0 && localSplit < sliceLen) {
        const sx = Math.round(xForLocalIdx(localSplit) - plotW / sliceLen / 2) + 0.5;
        ctx.fillStyle = "rgba(255, 255, 255, 0.05)";
        ctx.fillRect(sx, padTop, padLeft + plotW - sx, plotH);
        ctx.strokeStyle = "#FF9800";
        ctx.lineWidth = 1.4;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.moveTo(sx, padTop);
        ctx.lineTo(sx, padTop + plotH);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.fillStyle = "#FF9800";
        ctx.font = "9px ui-monospace, monospace";
        ctx.fillText("REVEALED FUTURE (+24)", Math.min(sx + 5, padLeft + plotW - 125), padTop + 11);
      }
    }

    // Optional Volume Histogram along lower 16% of plot
    if (layers.volume) {
      const volH = plotH * 0.16;
      const bw = Math.max(1.5, Math.floor((plotW / bucketCount) * 0.65));
      for (let i = 0; i < bucketCount; i++) {
        const vRatio = scratch.vol[i]! / maxBucketVol;
        const barH = Math.max(1, vRatio * volH);
        const bull = scratch.close[i]! >= scratch.open[i]!;
        ctx.fillStyle = bull ? "rgba(38, 166, 154, 0.28)" : "rgba(239, 83, 80, 0.28)";
        ctx.fillRect(Math.round(xForNorm(scratch.xNorm[i]!)) - bw / 2, padTop + plotH - barH, bw, barH);
      }
    }

    // Subtle horizontal grid + right price scale
    ctx.strokeStyle = profile.grid;
    ctx.lineWidth = 1;
    ctx.fillStyle = profile.text;
    ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
    for (let g = 0; g <= 5; g++) {
      const y = padTop + (g / 5) * plotH;
      const priceVal = maxP - (g / 5) * span;
      ctx.beginPath();
      ctx.moveTo(padLeft, Math.round(y) + 0.5);
      ctx.lineTo(padLeft + plotW, Math.round(y) + 0.5);
      ctx.stroke();
      ctx.fillText(priceVal.toFixed(priceDp), padLeft + plotW + 6, y + 3);
    }

    // DST-aware NY Session Liquidity Window shading (precomputed in Uint8Array!)
    if (layers.sessions) {
      const step = plotW / bucketCount;
      ctx.fillStyle = "rgba(255, 255, 255, 0.04)";
      for (let i = 0; i < bucketCount; i++) {
        if (scratch.session[i] === 1) {
          const x = xForNorm(scratch.xNorm[i]!);
          ctx.fillRect(x - step / 2, padTop, step, plotH);
        }
      }
    }

    // Active 3-Candle FVG Zones
    if (layers.fvg) {
      for (const f of fvgs) {
        const lo = parseFloat(f.zone_low);
        const hi = parseFloat(f.zone_high);
        if (hi < minP || lo > maxP) continue;
        const yTop = yFor(hi);
        const yBot = yFor(lo);
        ctx.fillStyle =
          f.direction === "BUY"
            ? profile.fvg_bull || "rgba(38,166,154,0.16)"
            : profile.fvg_bear || "rgba(239,83,80,0.16)";
        ctx.fillRect(padLeft, yTop, plotW, Math.max(2, yBot - yTop));
      }
    }

    // Macro News Event vertical markers with lane staggering
    if (layers.news && newsEvents.length > 0) {
      const firstT = barCache.closeTimeMs[startIdx]!;
      const lastT = barCache.closeTimeMs[endIdx - 1]!;
      const placedLabels: Array<{ x0: number; x1: number; lane: number }> = [];
      for (const ev of newsEvents) {
        if (ev.release_time_ms < firstT - 900_000 || ev.release_time_ms > lastT + 900_000) {
          continue;
        }
        const bestGlobal = binarySearchNearestTime(barCache.closeTimeMs, startIdx, endIdx, ev.release_time_ms);
        const x = Math.round(xForLocalIdx(bestGlobal - startIdx)) + 0.5;
        ctx.strokeStyle =
          ev.provider_color === "RED"
            ? "rgba(239, 83, 80, 0.72)"
            : ev.provider_color === "GREEN"
              ? "rgba(38, 166, 154, 0.72)"
              : "rgba(255, 152, 0, 0.72)";
        ctx.lineWidth = 1;
        ctx.setLineDash([2, 3]);
        ctx.beginPath();
        ctx.moveTo(x, padTop);
        ctx.lineTo(x, padTop + plotH);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.font = "9px ui-monospace, SFMono-Regular, monospace";
        const label = ev.title.length > 16 ? `${ev.title.slice(0, 15)}…` : ev.title;
        const textW = ctx.measureText(label).width + 6;
        const clampedX = Math.max(padLeft + 3, Math.min(x + 3, padLeft + plotW - textW - 2));
        let lane = 0;
        while (
          lane < 4 &&
          placedLabels.some((p) => p.lane === lane && clampedX < p.x1 + 4 && clampedX + textW > p.x0 - 4)
        ) {
          lane++;
        }
        placedLabels.push({ x0: clampedX, x1: clampedX + textW, lane });
        const labelY = padTop + 10 + lane * 12;
        ctx.fillStyle = profile.background;
        ctx.fillRect(clampedX - 2, labelY - 8, textW, 10);
        ctx.fillStyle = ctx.strokeStyle;
        ctx.fillText(label, clampedX, labelY);
      }
    }

    // Key Levels ("Bosses")
    if (layers.levels) {
      for (const lvl of levels) {
        const px = parseFloat(lvl.price);
        if (px < minP || px > maxP) continue;
        const y = Math.round(yFor(px)) + 0.5;
        ctx.strokeStyle = lvl.kind.includes("HIGH")
          ? profile.level_resistance
          : lvl.kind.includes("LOW")
            ? profile.level_support
            : profile.level_key_intermediate;
        ctx.lineWidth = 1;
        ctx.setLineDash([4, 3]);
        ctx.beginPath();
        ctx.moveTo(padLeft, y);
        ctx.lineTo(padLeft + plotW, y);
        ctx.stroke();
        ctx.setLineDash([]);
      }
    }

    // Fallback 2D LOD Candlestick Pass (only runs when WebGL2 context is unavailable)
    if (!usedWebGl2) {
      for (let i = 0; i < bucketCount; i++) {
        const o = scratch.open[i]!;
        const h = scratch.high[i]!;
        const l = scratch.low[i]!;
        const c = scratch.close[i]!;
        const x = Math.round(xForNorm(scratch.xNorm[i]!));
        const bull = c >= o;
        const yH = yFor(h);
        const yL = yFor(l);
        const yO = yFor(o);
        const yC = yFor(c);

        ctx.strokeStyle = bull ? profile.candle_bull_wick : profile.candle_bear_wick;
        ctx.lineWidth = 1;
        ctx.beginPath();
        ctx.moveTo(x + 0.5, yH);
        ctx.lineTo(x + 0.5, yL);
        ctx.stroke();

        const bodyTop = Math.min(yO, yC);
        const bodyH = Math.max(1.5, Math.abs(yC - yO));
        ctx.fillStyle = bull ? profile.candle_bull_body : profile.candle_bear_body;
        ctx.strokeStyle = bull ? profile.candle_bull_border : profile.candle_bear_border;
        ctx.fillRect(x - candleW / 2, bodyTop, candleW, bodyH);
        if (candleW >= 3) {
          ctx.strokeRect(x - candleW / 2, bodyTop, candleW, bodyH);
        }
      }
    }

    // Active Paper Position / Journal Fill Entry, SL & TP Horizontal Overlays + Soft 8% Reward/Risk Bands
    for (const tm of tradeMarkers) {
      if (tm.entry_price > 0 && tm.take_profit !== undefined) {
        const yE = Math.max(padTop, Math.min(padTop + plotH, yFor(tm.entry_price)));
        const yTp = Math.max(padTop, Math.min(padTop + plotH, yFor(tm.take_profit)));
        ctx.fillStyle = "rgba(124, 196, 154, 0.08)";
        ctx.fillRect(padLeft, Math.min(yE, yTp), plotW, Math.abs(yTp - yE));
      }
      if (tm.entry_price > 0 && tm.stop_loss !== undefined) {
        const yE = Math.max(padTop, Math.min(padTop + plotH, yFor(tm.entry_price)));
        const ySl = Math.max(padTop, Math.min(padTop + plotH, yFor(tm.stop_loss)));
        ctx.fillStyle = "rgba(238, 120, 103, 0.08)";
        ctx.fillRect(padLeft, Math.min(yE, ySl), plotW, Math.abs(ySl - yE));
      }

      const drawPriceLine = (px: number | undefined, col: string, lbl: string) => {
        if (px === undefined || px < minP || px > maxP) return;
        const y = Math.round(yFor(px)) + 0.5;
        ctx.strokeStyle = col;
        ctx.lineWidth = 1.25;
        ctx.setLineDash([5, 2]);
        ctx.beginPath();
        ctx.moveTo(padLeft, y);
        ctx.lineTo(padLeft + plotW, y);
        ctx.stroke();
        ctx.setLineDash([]);
        ctx.fillStyle = col;
        ctx.font = "9.5px ui-monospace, SFMono-Regular, monospace";
        ctx.fillText(`${lbl} ${px.toFixed(priceDp)}`, padLeft + 6, y - 3);
      };
      drawPriceLine(tm.entry_price, tm.side === "BUY" ? "#26A69A" : "#EF5350", tm.label || tm.side);
      drawPriceLine(tm.stop_loss, "#EF5350", "SL");
      drawPriceLine(tm.take_profit, "#4CAF50", "TP");
      if (tm.exit_price !== undefined) {
        drawPriceLine(tm.exit_price, "#90CAF9", "EXIT");
      }
    }

    // Optional Recovered CueFX / Markups.png MA(18) & EMA(8) overlay (decimated cleanly when LOD active)
    if (layers.movingAverages) {
      const maStep = Math.max(1, Math.floor(sliceLen / Math.max(256, Math.floor(plotW * 1.2))));
      const drawMemoMa = (arr: Float64Array, color: string) => {
        ctx.strokeStyle = color;
        ctx.lineWidth = 1.25;
        ctx.beginPath();
        let started = false;
        for (let i = 0; i < sliceLen; i += maStep) {
          const v = arr[startIdx + i]!;
          if (Number.isNaN(v)) continue;
          const x = xForLocalIdx(i);
          const y = yFor(v);
          if (!started) {
            ctx.moveTo(x, y);
            started = true;
          } else {
            ctx.lineTo(x, y);
          }
        }
        const lastV = arr[endIdx - 1]!;
        if (started && !Number.isNaN(lastV)) {
          ctx.lineTo(xForLocalIdx(sliceLen - 1), yFor(lastV));
        }
        ctx.stroke();
      };
      drawMemoMa(barCache.ma18, profile.ma_18 || "#2196F3");
      drawMemoMa(barCache.ema8, profile.ema_8 || "#64B5F6");
    }

    // Vesper Unfair Edge 8-Script Suite Overlays (Manipulation, Ghost Liq, Golden Fib, Sin NY Box/Sniper, Orders, Crystal Ball)
    if (intelSuite && sliceLen > 0) {
      const manip = intelSuite.manipulation;
      const cbSin = intelSuite.crystal_ball_sin;
      const xAtTime = (tMs: number) => {
        const gIdx = binarySearchNearestTime(barCache.closeTimeMs, startIdx, endIdx, tMs);
        return xForLocalIdx(Math.max(0, Math.min(sliceLen - 1, gIdx - startIdx)));
      };

      // A. Manipulation & Ghost Liquidity (EQH/EQL, Ghost Liquidity cut on sweep, Judas/Stop-Hunt Zones, Breakers, OBs, BOS/CHoCH)
      if (layers.manipulation && manip) {
        for (const mz of manip.manipulation_zones || []) {
          if (mz.zone_high < minP || mz.zone_low > maxP) continue;
          const x0 = Math.max(padLeft, xAtTime(mz.formed_at_ms));
          const yT = yFor(mz.zone_high);
          const yB = yFor(mz.zone_low);
          const isBull = mz.direction === "BUY";
          ctx.fillStyle = isBull ? "rgba(16, 185, 129, 0.22)" : "rgba(239, 68, 68, 0.22)";
          ctx.strokeStyle = isBull ? "#10B981" : "#EF4444";
          ctx.lineWidth = 1.25;
          ctx.fillRect(x0, yT, Math.max(18, padLeft + plotW - x0), Math.max(3, yB - yT));
          ctx.strokeRect(x0, yT, Math.max(18, padLeft + plotW - x0), Math.max(3, yB - yT));
          ctx.fillStyle = isBull ? "#10B981" : "#EF4444";
          ctx.font = "9px ui-monospace, monospace";
          ctx.fillText(
            `JUDAS ${mz.direction} (${mz.initial_score})`,
            Math.min(x0 + 4, padLeft + plotW - 110),
            Math.max(padTop + 10, yT - 2),
          );
        }

        for (const ob of (manip.order_blocks || []).slice(0, 6)) {
          if (ob.status === "INVALIDATED" || ob.zone_high < minP || ob.zone_low > maxP) continue;
          const x0 = Math.max(padLeft, xAtTime(ob.formed_at_ms));
          const yT = yFor(ob.zone_high);
          const yB = yFor(ob.zone_low);
          ctx.fillStyle =
            ob.direction === "BUY" ? "rgba(49, 121, 245, 0.14)" : "rgba(247, 124, 128, 0.14)";
          ctx.fillRect(x0, yT, Math.max(12, padLeft + plotW - x0), Math.max(2, yB - yT));
        }

        for (const br of (manip.breaker_blocks || []).slice(0, 4)) {
          if (br.zone_high < minP || br.zone_low > maxP) continue;
          const x0 = Math.max(padLeft, xAtTime(br.flipped_at_ms));
          const yT = yFor(br.zone_high);
          const yB = yFor(br.zone_low);
          ctx.fillStyle = "rgba(245, 158, 11, 0.16)";
          ctx.strokeStyle = "rgba(245, 158, 11, 0.7)";
          ctx.setLineDash([3, 2]);
          ctx.fillRect(x0, yT, Math.max(12, padLeft + plotW - x0), Math.max(2, yB - yT));
          ctx.strokeRect(x0, yT, Math.max(12, padLeft + plotW - x0), Math.max(2, yB - yT));
          ctx.setLineDash([]);
        }

        for (const gl of manip.ghost_liquidity_lines || []) {
          if (gl.price < minP || gl.price > maxP) continue;
          const x0 = Math.max(padLeft, xAtTime(gl.start_time_ms));
          const x1 = gl.swept && gl.swept_at_ms ? xAtTime(gl.swept_at_ms) : padLeft + plotW;
          if (x1 <= x0) continue;
          const y = Math.round(yFor(gl.price)) + 0.5;
          ctx.strokeStyle = gl.session === "ASIA" ? "rgba(56, 189, 248, 0.8)" : "rgba(251, 191, 36, 0.82)";
          ctx.lineWidth = 1.2;
          ctx.setLineDash(gl.swept ? [2, 2] : [6, 3]);
          ctx.beginPath();
          ctx.moveTo(x0, y);
          ctx.lineTo(x1, y);
          ctx.stroke();
          ctx.setLineDash([]);
          ctx.fillStyle = ctx.strokeStyle;
          ctx.font = "8.5px ui-monospace, monospace";
          ctx.fillText(
            `${gl.session} ${gl.side}${gl.swept ? " ✕" : ""}`,
            Math.min(x0 + 4, padLeft + plotW - 76),
            y - 2,
          );
        }

        for (const lp of (manip.liquidity_pools || []).slice(0, 8)) {
          if (lp.price < minP || lp.price > maxP) continue;
          const x0 = Math.max(padLeft, xAtTime(lp.formed_at_ms));
          const x1 = lp.swept_at_ms ? xAtTime(lp.swept_at_ms) : padLeft + plotW;
          const y = Math.round(yFor(lp.price)) + 0.5;
          ctx.strokeStyle = lp.kind === "EQH" ? "rgba(244, 63, 94, 0.78)" : "rgba(20, 184, 166, 0.78)";
          ctx.lineWidth = 1;
          ctx.setLineDash([2, 3]);
          ctx.beginPath();
          ctx.moveTo(x0, y);
          ctx.lineTo(Math.max(x0 + 14, x1), y);
          ctx.stroke();
          ctx.setLineDash([]);
          ctx.fillStyle = ctx.strokeStyle;
          ctx.font = "8.5px ui-monospace, monospace";
          ctx.fillText(`${lp.kind}×${lp.touch_count}`, Math.min(x0 + 3, padLeft + plotW - 55), y - 2);
        }

        for (const sb of (manip.structure_breaks || []).slice(-6)) {
          if (sb.level_price < minP || sb.level_price > maxP) continue;
          const x0 = Math.max(padLeft, xAtTime(sb.pivot_time_ms));
          const x1 = Math.max(x0 + 12, xAtTime(sb.broken_at_ms));
          const y = Math.round(yFor(sb.level_price)) + 0.5;
          ctx.strokeStyle = sb.direction === "BUY" ? "#089981" : "#F23645";
          ctx.lineWidth = sb.tier === "SWING" ? 1.4 : 1;
          ctx.setLineDash(sb.tier === "INTERNAL" ? [3, 2] : []);
          ctx.beginPath();
          ctx.moveTo(x0, y);
          ctx.lineTo(x1, y);
          ctx.stroke();
          ctx.setLineDash([]);
          ctx.fillStyle = ctx.strokeStyle;
          ctx.font = "8.5px ui-monospace, monospace";
          ctx.fillText(sb.kind, (x0 + x1) / 2 - 10, y - 2);
        }
      }

      // B. Golden Fib (61.8%–70.5% Golden Zone + FVG+GZ Overlap), Fill-% FVG, Turk OFI, and S/R Pro V6 Clusters
      if (layers.goldenFib && manip) {
        if (manip.golden_fib?.valid) {
          const [gzLo, gzHi] = manip.golden_fib.golden_zone;
          if (gzHi >= minP && gzLo <= maxP) {
            const yT = yFor(Math.max(gzLo, gzHi));
            const yB = yFor(Math.min(gzLo, gzHi));
            ctx.fillStyle = "rgba(234, 179, 8, 0.16)";
            ctx.strokeStyle = "rgba(234, 179, 8, 0.8)";
            ctx.lineWidth = 1.1;
            ctx.fillRect(padLeft, yT, plotW, Math.max(3, yB - yT));
            ctx.strokeRect(padLeft, yT, plotW, Math.max(3, yB - yT));
            ctx.fillStyle = "#EAB308";
            ctx.font = "9px ui-monospace, monospace";
            ctx.fillText(
              `GOLDEN ZONE 61.8–70.5% · MTF ${manip.golden_fib.trend_score_pct}%`,
              padLeft + 6,
              Math.max(padTop + 10, yT - 2),
            );
          }
          for (const ov of manip.golden_fib.fvg_gz_overlaps || []) {
            if (ov.overlap_high < minP || ov.overlap_low > maxP) continue;
            const yT = yFor(ov.overlap_high);
            const yB = yFor(ov.overlap_low);
            ctx.fillStyle = "rgba(250, 204, 21, 0.30)";
            ctx.fillRect(padLeft, yT, plotW, Math.max(3, yB - yT));
          }
        }

        for (const sr of (manip.sr_pro_zones || []).slice(0, 8)) {
          if (sr.zone_high < minP || sr.zone_low > maxP) continue;
          const yT = yFor(sr.zone_high);
          const yB = yFor(sr.zone_low);
          ctx.fillStyle = sr.is_support
            ? "rgba(34, 197, 94, 0.10)"
            : "rgba(239, 68, 68, 0.10)";
          ctx.fillRect(padLeft, yT, plotW, Math.max(2, yB - yT));
        }

        for (const tk of (manip.turk_imbalances || []).slice(-6)) {
          if (tk.zone_high < minP || tk.zone_low > maxP) continue;
          const x0 = Math.max(padLeft, xAtTime(tk.formed_at_ms));
          const yT = yFor(tk.zone_high);
          const yB = yFor(tk.zone_low);
          ctx.strokeStyle = tk.direction === "BUY" ? "rgba(52, 211, 153, 0.7)" : "rgba(251, 113, 133, 0.7)";
          ctx.lineWidth = 1;
          ctx.strokeRect(x0, yT, Math.max(12, padLeft + plotW - x0), Math.max(2, yB - yT));
        }
      }

      // C. Sin NY 08:00–08:15 ET Open Box (1:3.0 R:R) + Sin ICC Sniper Auto-OTE + EMA 50/200 & Daily VWAP
      if (layers.sinPlans) {
        const nyBox = cbSin?.ny_box_plan;
        if (nyBox && nyBox.box_high != null && nyBox.box_low != null) {
          if (nyBox.box_high >= minP && nyBox.box_low <= maxP) {
            const yT = yFor(nyBox.box_high);
            const yB = yFor(nyBox.box_low);
            ctx.fillStyle = "rgba(99, 102, 241, 0.15)";
            ctx.strokeStyle = "#818CF8";
            ctx.lineWidth = 1.25;
            ctx.fillRect(padLeft + plotW * 0.35, yT, plotW * 0.65, Math.max(3, yB - yT));
            ctx.strokeRect(padLeft + plotW * 0.35, yT, plotW * 0.65, Math.max(3, yB - yT));
            ctx.fillStyle = "#A5B4FC";
            ctx.font = "9px ui-monospace, monospace";
            ctx.fillText(
              `SIN NY 8:00 BOX (${nyBox.status})`,
              padLeft + plotW * 0.35 + 4,
              Math.max(padTop + 10, yT - 2),
            );
          }
        }
        const drawOverlaySeries = (series: Array<number | null> | undefined, color: string, width = 1.2) => {
          if (!series || series.length === 0) return;
          const offset = barCache.length - series.length;
          ctx.strokeStyle = color;
          ctx.lineWidth = width;
          ctx.beginPath();
          let started = false;
          const step = Math.max(1, Math.floor(sliceLen / 300));
          for (let i = 0; i < sliceLen; i += step) {
            const sIdx = startIdx + i - Math.max(0, offset);
            const val = sIdx >= 0 && sIdx < series.length ? series[sIdx] : null;
            if (val == null || !Number.isFinite(val)) continue;
            const x = xForLocalIdx(i);
            const y = yFor(val);
            if (!started) {
              ctx.moveTo(x, y);
              started = true;
            } else {
              ctx.lineTo(x, y);
            }
          }
          ctx.stroke();
        };
        drawOverlaySeries(manip?.overlays?.ema50, "#38BDF8", 1.15);
        drawOverlaySeries(manip?.overlays?.ema200, "#F59E0B", 1.45);
        drawOverlaySeries(manip?.overlays?.zlma15, "#A855F7", 1.15);
        drawOverlaySeries(manip?.overlays?.daily_vwap, "#EC4899", 1.25);
      }

      // D. ForexLive /Orders Institutional Resting Bids/Offers/Stops/NY-Cut Option Expiries
      if (layers.instOrders && (intelSuite.orderflow_levels?.length ?? 0) > 0) {
        for (const ord of intelSuite.orderflow_levels) {
          if (ord.price < minP || ord.price > maxP) continue;
          const y = Math.round(yFor(ord.price)) + 0.5;
          const col =
            ord.kind === "RESTING_BID"
              ? "#22C55E"
              : ord.kind === "RESTING_OFFER"
                ? "#F43F5E"
                : "#EAB308";
          ctx.strokeStyle = col;
          ctx.lineWidth = 1.25;
          ctx.setLineDash([7, 3]);
          ctx.beginPath();
          ctx.moveTo(padLeft, y);
          ctx.lineTo(padLeft + plotW, y);
          ctx.stroke();
          ctx.setLineDash([]);
          ctx.fillStyle = col;
          ctx.font = "9px ui-monospace, monospace";
          ctx.fillText(
            `${ord.kind.replace("RESTING_", "")} ${ord.size_text || ""} @ ${ord.price.toFixed(priceDp)}`,
            padLeft + plotW - 190,
            y - 3,
          );
        }
      }

      // E. Sin Market Structure Crystal Ball [V2.0 DYNAMIC] Target Zone & Non-Overlapping HUD Card
      if (layers.crystalBall && cbSin?.crystal_ball) {
        const cb = cbSin.crystal_ball;
        if (cb.target_zone) {
          const [tzLo, tzHi] = cb.target_zone;
          if (tzHi >= minP && tzLo <= maxP) {
            const yT = yFor(Math.max(tzLo, tzHi));
            const yB = yFor(Math.min(tzLo, tzHi));
            ctx.fillStyle = "rgba(168, 85, 247, 0.17)";
            ctx.strokeStyle = "#C084FC";
            ctx.lineWidth = 1.2;
            ctx.fillRect(padLeft + plotW * 0.72, yT, plotW * 0.28, Math.max(4, yB - yT));
            ctx.strokeRect(padLeft + plotW * 0.72, yT, plotW * 0.28, Math.max(4, yB - yT));
            ctx.fillStyle = "#E9D5FF";
            ctx.font = "8.5px ui-monospace, monospace";
            ctx.fillText("CRYSTAL TARGET", padLeft + plotW * 0.72 + 4, Math.max(padTop + 10, yT - 2));
          }
        }
        const cardX = padLeft + 6;
        const cardY = padTop + 22;
        const cardW = 196;
        const cardH = 44;
        ctx.fillStyle = "rgba(16, 16, 20, 0.84)";
        ctx.strokeStyle = "rgba(192, 132, 252, 0.45)";
        ctx.lineWidth = 1;
        ctx.fillRect(cardX, cardY, cardW, cardH);
        ctx.strokeRect(cardX, cardY, cardW, cardH);
        ctx.fillStyle = "#E9D5FF";
        ctx.font = "9px ui-monospace, monospace";
        ctx.fillText(
          `CRYSTAL BALL · ${cb.market_phase.slice(0, 14)} (n=${cb.matched_windows})`,
          cardX + 6,
          cardY + 13,
        );
        ctx.fillStyle = "#B2B5BE";
        ctx.fillText(
          `HH ${cb.hh_prob_pct.toFixed(0)}% · HL ${cb.hl_prob_pct.toFixed(0)}% · LH ${cb.lh_prob_pct.toFixed(0)}% · LL ${cb.ll_prob_pct.toFixed(0)}%`,
          cardX + 6,
          cardY + 26,
        );
        ctx.fillText(
          `Sim ${cb.top_similarity_score.toFixed(0)}% · HA Streak ${cb.ha_streak >= 0 ? `+${cb.ha_streak}` : cb.ha_streak}`,
          cardX + 6,
          cardY + 38,
        );
      }
    }

    // Rejected Wick-Only Sweeps markers (Orange X)
    if (layers.waves && rejections.length > 0) {
      const firstT = barCache.closeTimeMs[startIdx]!;
      const lastT = barCache.closeTimeMs[endIdx - 1]!;
      for (const r of rejections) {
        if (r.rejection_code !== "WICK_ONLY_BREAK") continue;
        if (r.timestamp_ms < firstT - 900_000 || r.timestamp_ms > lastT + 900_000) continue;
        const gIdx = binarySearchNearestTime(barCache.closeTimeMs, startIdx, endIdx, r.timestamp_ms);
        if (Math.abs(barCache.closeTimeMs[gIdx]! - r.timestamp_ms) <= 900_000) {
          const x = xForLocalIdx(gIdx - startIdx);
          const y = yFor(barCache.high[gIdx]!) - 8;
          ctx.strokeStyle = "#FF9800";
          ctx.lineWidth = 1.5;
          ctx.beginPath();
          ctx.moveTo(x - 4, y - 4);
          ctx.lineTo(x + 4, y + 4);
          ctx.moveTo(x + 4, y - 4);
          ctx.lineTo(x - 4, y + 4);
          ctx.stroke();
        }
      }
    }

    // User Interactive Drawings (H-Line, Trendline, Zone, 13-Level Recovered Fib, Long/Short R:R)
    const xForTime = (timeMs: number) => {
      if (sliceLen === 0) return padLeft;
      const gIdx = binarySearchNearestTime(barCache.closeTimeMs, startIdx, endIdx, timeMs);
      return xForLocalIdx(gIdx - startIdx);
    };

    for (const d of drawings) {
      const x1 = xForTime(d.p1.timeMs);
      const y1 = yFor(d.p1.price);
      if (d.tool === "hline") {
        ctx.strokeStyle = profile.level_pivot || "#2962FF";
        ctx.lineWidth = 1.3;
        ctx.beginPath();
        ctx.moveTo(padLeft, Math.round(y1) + 0.5);
        ctx.lineTo(padLeft + plotW, Math.round(y1) + 0.5);
        ctx.stroke();
        ctx.fillStyle = profile.level_pivot || "#2962FF";
        ctx.font = "9.5px ui-monospace, monospace";
        ctx.fillText(`H ${d.p1.price.toFixed(priceDp)}`, padLeft + 6, y1 - 3);
      } else if (d.p2) {
        const x2 = xForTime(d.p2.timeMs);
        const y2 = yFor(d.p2.price);
        if (d.tool === "trendline") {
          ctx.strokeStyle = "#F5F5F5";
          ctx.lineWidth = 1.5;
          ctx.beginPath();
          ctx.moveTo(x1, y1);
          ctx.lineTo(x2, y2);
          ctx.stroke();
        } else if (d.tool === "zone") {
          const rx = Math.min(x1, x2);
          const ry = Math.min(y1, y2);
          const rw = Math.max(12, Math.abs(x2 - x1));
          const rh = Math.max(6, Math.abs(y2 - y1));
          ctx.fillStyle = "rgba(41, 98, 255, 0.16)";
          ctx.strokeStyle = "#2962FF";
          ctx.lineWidth = 1;
          ctx.fillRect(rx, ry, rw, rh);
          ctx.strokeRect(rx, ry, rw, rh);
        } else if (d.tool === "fib") {
          const fibs = computeFibPriceLevels(d.p1.price, d.p2.price, profile);
          const rx0 = Math.min(x1, x2);
          const rx1 = Math.max(Math.max(x1, x2), rx0 + 120);
          ctx.font = "9px ui-monospace, monospace";
          for (const fl of fibs) {
            const fy = Math.round(yFor(fl.price)) + 0.5;
            if (fy < padTop - 4 || fy > padTop + plotH + 4) continue;
            ctx.strokeStyle = fl.color;
            ctx.lineWidth =
              fl.ratio === 0.382 || fl.ratio === 0.618 || fl.ratio === 1.1 || fl.ratio === -0.27 ? 1.4 : 0.9;
            ctx.beginPath();
            ctx.moveTo(rx0, fy);
            ctx.lineTo(Math.min(rx1, padLeft + plotW), fy);
            ctx.stroke();
            ctx.fillStyle = fl.color;
            ctx.fillText(`${fl.ratio} (${fl.price.toFixed(priceDp)})`, rx0 + 4, fy - 2);
          }
        } else if (d.tool === "long_rr" || d.tool === "short_rr") {
          const isLong = d.tool === "long_rr";
          const entry = d.p1.price;
          const risk = Math.max(Math.abs(d.p1.price - d.p2.price), Math.pow(10, -priceDp));
          const sl = isLong ? entry - risk : entry + risk;
          const tp = isLong ? entry + risk * 3.0 : entry - risk * 3.0;
          const bx = Math.min(x1, x2);
          const bw = Math.max(70, Math.abs(x2 - x1));
          const yE = yFor(entry);
          const ySl = yFor(sl);
          const yTp = yFor(tp);
          ctx.fillStyle = "rgba(38, 166, 154, 0.18)";
          ctx.fillRect(bx, Math.min(yE, yTp), bw, Math.abs(yTp - yE));
          ctx.fillStyle = "rgba(239, 83, 80, 0.18)";
          ctx.fillRect(bx, Math.min(yE, ySl), bw, Math.abs(ySl - yE));
          ctx.strokeStyle = "#26A69A";
          ctx.strokeRect(bx, Math.min(yE, yTp), bw, Math.abs(yTp - yE));
          ctx.strokeStyle = "#EF5350";
          ctx.strokeRect(bx, Math.min(yE, ySl), bw, Math.abs(ySl - yE));
          ctx.fillStyle = "#F5F5F5";
          ctx.font = "9px ui-monospace, monospace";
          ctx.fillText(`${isLong ? "LONG" : "SHORT"} 3.0R · E ${entry.toFixed(priceDp)}`, bx + 4, yE - 3);
        }
      }
    }

    if (pendingAnchor) {
      const ax = xForTime(pendingAnchor.timeMs);
      const ay = yFor(pendingAnchor.price);
      ctx.fillStyle = "#FF9800";
      ctx.beginPath();
      ctx.arc(ax, ay, 4, 0, Math.PI * 2);
      ctx.fill();
    }

    // Time axis labels (masked during Blind Guided Practice)
    ctx.fillStyle = profile.text;
    ctx.font = "10px ui-monospace, SFMono-Regular, monospace";
    const stepIdx = Math.max(1, Math.floor(sliceLen / 6));
    for (let i = 0; i < sliceLen; i += stepIdx) {
      const gIdx = startIdx + i;
      const lbl = hideTimestamps
        ? `T-${String(sliceLen - 1 - i).padStart(2, "0")}`
        : (() => {
            const dt = new Date(barCache.closeTimeMs[gIdx]!);
            if (sliceLen > 500) {
              return `${String(dt.getUTCMonth() + 1).padStart(2, "0")}-${String(dt.getUTCDate()).padStart(2, "0")}`;
            }
            return `${String(dt.getUTCHours()).padStart(2, "0")}:${String(dt.getUTCMinutes()).padStart(2, "0")}`;
          })();
      ctx.fillText(lbl, xForLocalIdx(i) - 14, height - 7);
    }

    // Update rolling p50/p95 draw latency + 240 FPS sparkline + WebGL2/2D LOD badge directly on DOM refs
    const drawMs = performance.now() - t0;
    const samples = frameSamplesRef.current;
    samples.push(drawMs);
    if (samples.length > 60) samples.shift();
    if (perfHudRef.current) {
      const sorted = [...samples].sort((a, b) => a - b);
      const p50 = sorted[Math.floor(sorted.length * 0.5)] ?? drawMs;
      const p95 = sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * 0.95))] ?? drawMs;
      perfHudRef.current.textContent = `Draw ${drawMs.toFixed(1)}ms · p50 ${p50.toFixed(1)} · p95 ${p95.toFixed(1)}ms`;
      perfHudRef.current.className = p95 <= 4.167 ? "tag ok canvas-draw-hud" : "tag warn canvas-draw-hud";
    }
    if (engineBadgeRef.current) {
      engineBadgeRef.current.textContent = usedWebGl2
        ? isLodActive
          ? "WebGL2 · LOD"
          : "WebGL2"
        : "2D LOD";
      engineBadgeRef.current.className = usedWebGl2 ? "tag ok mono" : "tag mono";
    }
    drawPerfSparkline();
    renderOverlayHud();
  }, [
    barCache,
    startIdx,
    endIdx,
    sliceLen,
    profile,
    levels,
    fvgs,
    rejections,
    newsEvents,
    tradeMarkers,
    layers,
    intelSuite,
    height,
    hideTimestamps,
    drawings,
    pendingAnchor,
    revealSplitGlobalIdx,
    priceDp,
    stageWidth,
    glReadyTick,
    drawPerfSparkline,
    renderOverlayHud,
  ]);

  // Re-draw top overlay HUD whenever synced timestamp, magnet toggle, or microstructure changes
  useEffect(() => {
    scheduleOverlayHud();
  }, [syncTimestampMs, magnetOn, microstructure, scheduleOverlayHud]);

  // Direct pub-sub crosshair linking across sibling charts (ZERO parent React re-renders on hover)
  useEffect(() => {
    if (!syncGroup) return;
    let groupSet = SYNC_GROUP_BUS.get(syncGroup);
    if (!groupSet) {
      groupSet = new Set();
      SYNC_GROUP_BUS.set(syncGroup, groupSet);
    }
    const senderToken = syncGroupSenderRef.current;
    const listener: SyncGroupListener = (tsMs, sender) => {
      if (sender === senderToken) return;
      if (busSyncTsRef.current !== tsMs) {
        busSyncTsRef.current = tsMs;
        scheduleOverlayHud();
      }
    };
    groupSet.add(listener);
    return () => {
      groupSet?.delete(listener);
      if (groupSet && groupSet.size === 0) {
        SYNC_GROUP_BUS.delete(syncGroup);
      }
      busSyncTsRef.current = null;
    };
  }, [syncGroup, scheduleOverlayHud]);

  const hitTestDraggableMarker = (mouseY: number): HandleHit | null => {
    if (activeTool !== "pointer") return null;
    const sc = scaleRef.current;
    const yFor = (price: number) => sc.padTop + (1 - (price - sc.minP) / sc.span) * sc.plotH;
    let best: HandleHit | null = null;
    let bestDist = 7.5;

    for (const tm of tradeMarkers) {
      if (!isMarkerDraggable(tm)) continue;
      const kind = tm.kind ?? "position";
      const tickSize = inferTickSize(effectiveSymbol, priceDp, tm.tickSize);
      const candidates: Array<{ field: DraggableMarkerField; price: number | undefined }> = [
        { field: "stop_loss", price: tm.stop_loss },
        { field: "take_profit", price: tm.take_profit },
      ];
      if (kind === "draft" || kind === "working") {
        candidates.push({ field: "entry", price: tm.entry_price });
      }
      for (const cand of candidates) {
        if (cand.price === undefined || cand.price <= 0) continue;
        const dist = Math.abs(yFor(cand.price) - mouseY);
        if (dist <= bestDist) {
          bestDist = dist;
          best = {
            markerId: tm.id,
            field: cand.field,
            price: cand.price,
            side: tm.side,
            kind,
            originalStopLoss: tm.originalStopLoss ?? tm.stop_loss,
            tickSize,
          };
        }
      }
    }
    return best;
  };

  const computeMagneticSnap = (
    localIdx: number,
    mouseY: number,
  ): { price: number | null; label: string | null } => {
    if (!magnetOn) return { price: null, label: null };
    const sc = scaleRef.current;
    const gIdx = sc.startIdx + localIdx;
    if (gIdx < 0 || gIdx >= barCache.length) return { price: null, label: null };
    const yFor = (price: number) => sc.padTop + (1 - (price - sc.minP) / sc.span) * sc.plotH;

    let bestPrice: number | null = null;
    let bestLabel: string | null = null;
    let bestDist = 14.0;

    const barCands: Array<[string, number]> = [
      ["H", barCache.high[gIdx]!],
      ["L", barCache.low[gIdx]!],
      ["C", barCache.close[gIdx]!],
      ["O", barCache.open[gIdx]!],
    ];
    for (const [lbl, px] of barCands) {
      const dist = Math.abs(yFor(px) - mouseY);
      if (dist <= bestDist) {
        bestDist = dist;
        bestPrice = px;
        bestLabel = lbl;
      }
    }
    if (layers.levels) {
      for (const lvl of parsedLevelPrices) {
        const dist = Math.abs(yFor(lvl.price) - mouseY);
        if (dist <= bestDist) {
          bestDist = dist;
          bestPrice = lvl.price;
          bestLabel = "LVL";
        }
      }
    }
    return { price: bestPrice, label: bestLabel };
  };

  const exportChartSnapshot = () => {
    const mainCanvas = canvasRef.current;
    if (!mainCanvas) return;
    const out = document.createElement("canvas");
    out.width = mainCanvas.width;
    out.height = mainCanvas.height;
    const octx = out.getContext("2d");
    if (!octx) return;

    if (webglCanvasRef.current && webglStateRef.current && !webglStateRef.current.gl.isContextLost()) {
      octx.drawImage(webglCanvasRef.current, 0, 0);
    }
    octx.drawImage(mainCanvas, 0, 0);
    if (overlayCanvasRef.current) {
      octx.drawImage(overlayCanvasRef.current, 0, 0);
    }

    const url = out.toDataURL("image/png");
    const a = document.createElement("a");
    a.href = url;
    a.download = `vesper-chart-${title.replace(/[^a-z0-9]/gi, "_").toLowerCase()}.png`;
    a.style.display = "none";
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
  };

  const tailBar = barCache.length > 0 ? barCache.rawAt(Math.max(0, endIdx - 1)) : undefined;

  return (
    <div className="chart-box">
      {/* DOM-first full-size chart stage (CSS order: 2) ensures Playwright locator("canvas").first always targets full chart bounds */}
      <div
        ref={stageRef}
        className="chart-stage"
        style={{
          position: "relative",
          width: "100%",
          height: `${height}px`,
          order: 2,
        }}
      >
        <canvas
          ref={canvasRef}
          style={{
            position: "relative",
            width: "100%",
            height: `${height}px`,
            display: "block",
            cursor: activeTool === "pointer" ? "crosshair" : "cell",
          }}
          onMouseDown={(e) => {
            const rect = e.currentTarget.getBoundingClientRect();
            const sc = scaleRef.current;
            const mouseX = e.clientX - rect.left;
            const mouseY = e.clientY - rect.top;
            const curLen = Math.max(1, sc.endIdx - sc.startIdx);
            const relX = mouseX - sc.padLeft;
            const relY = mouseY - sc.padTop;
            const localIdx = Math.max(0, Math.min(curLen - 1, Math.floor((relX / Math.max(1, sc.plotW)) * curLen)));

            // Check draggable SL / TP / Draft-Entry handle hit first
            if (activeTool === "pointer") {
              const hit = hitTestDraggableMarker(mouseY);
              if (hit) {
                pointerRef.current.draggingHandle = {
                  hit,
                  currentPrice: hit.price,
                  clampedByRiskGuard: false,
                };
                e.currentTarget.style.cursor = "ns-resize";
                scheduleOverlayHud();
                return;
              }
              dragStateRef.current = { active: true, startX: e.clientX, startPan: clampedPan };
              e.currentTarget.style.cursor = "grabbing";
              return;
            }

            const snap = computeMagneticSnap(localIdx, mouseY);
            const rawPrice = sc.minP + (1 - relY / Math.max(1, sc.plotH)) * sc.span;
            const clickedPrice = snap.price !== null ? snap.price : rawPrice;
            const clickedTime = barCache.closeTimeMs[sc.startIdx + localIdx] ?? Date.now();

            if (activeTool === "hline") {
              setDrawings((prev) => [
                ...prev,
                { id: `DRW-${Date.now()}`, tool: "hline", p1: { timeMs: clickedTime, price: clickedPrice } },
              ]);
              setActiveTool("pointer");
              return;
            }
            if (!pendingAnchor) {
              setPendingAnchor({ timeMs: clickedTime, price: clickedPrice });
            } else {
              setDrawings((prev) => [
                ...prev,
                {
                  id: `DRW-${Date.now()}`,
                  tool: activeTool,
                  p1: pendingAnchor,
                  p2: { timeMs: clickedTime, price: clickedPrice },
                },
              ]);
              setPendingAnchor(null);
              setActiveTool("pointer");
            }
          }}
          onMouseUp={(e) => {
            const ptr = pointerRef.current;
            if (ptr.draggingHandle) {
              const finished = ptr.draggingHandle;
              ptr.draggingHandle = null;
              onModifyMarkerLine?.(
                finished.hit.markerId,
                finished.hit.field,
                Number(finished.currentPrice.toFixed(priceDp)),
              );
              scheduleOverlayHud();
            }
            dragStateRef.current.active = false;
            const hoverHit = ptr.hoveredHandle;
            e.currentTarget.style.cursor =
              activeTool !== "pointer" ? "cell" : hoverHit ? "ns-resize" : "crosshair";
          }}
          onMouseMove={(e) => {
            const rect = e.currentTarget.getBoundingClientRect();
            const sc = scaleRef.current;
            const mouseX = e.clientX - rect.left;
            const mouseY = e.clientY - rect.top;
            const ptr = pointerRef.current;
            ptr.inside = true;
            ptr.mouseX = mouseX;
            ptr.mouseY = mouseY;

            // 1. Active SL / TP / Draft-Entry handle drag
            if (ptr.draggingHandle) {
              const { hit } = ptr.draggingHandle;
              const clampedRelY = Math.max(0, Math.min(sc.plotH, mouseY - sc.padTop));
              let nextPrice = sc.minP + (1 - clampedRelY / Math.max(1, sc.plotH)) * sc.span;
              if (hit.tickSize > 0) {
                nextPrice = Math.round(nextPrice / hit.tickSize) * hit.tickSize;
              }
              let clampedByRiskGuard = false;
              if (
                hit.field === "stop_loss" &&
                hit.kind === "position" &&
                hit.originalStopLoss !== undefined
              ) {
                if (hit.side === "BUY" && nextPrice < hit.originalStopLoss - 1e-9) {
                  nextPrice = hit.originalStopLoss;
                  clampedByRiskGuard = true;
                } else if (hit.side === "SELL" && nextPrice > hit.originalStopLoss + 1e-9) {
                  nextPrice = hit.originalStopLoss;
                  clampedByRiskGuard = true;
                }
              }
              ptr.draggingHandle.currentPrice = nextPrice;
              ptr.draggingHandle.clampedByRiskGuard = clampedByRiskGuard;
              e.currentTarget.style.cursor = "ns-resize";
              scheduleOverlayHud();
              return;
            }

            // 2. Active horizontal viewport pan drag
            const curSliceLen = sc.endIdx - sc.startIdx;
            if (dragStateRef.current.active) {
              const dx = e.clientX - dragStateRef.current.startX;
              const pxPerBar = sc.plotW / Math.max(1, curSliceLen);
              const deltaBars = Math.round(dx / Math.max(0.05, pxPerBar));
              const maxPan = Math.max(0, barCache.length - 12);
              setViewport(visibleCount, Math.max(0, Math.min(maxPan, dragStateRef.current.startPan + deltaBars)));
              return;
            }

            // 3. Zero-setState rAF magnetic crosshair + handle hover detection
            const hoverHit = hitTestDraggableMarker(mouseY);
            ptr.hoveredHandle = hoverHit;
            e.currentTarget.style.cursor =
              activeTool !== "pointer" ? "cell" : hoverHit ? "ns-resize" : "crosshair";

            if (curSliceLen > 0) {
              const relX = mouseX - sc.padLeft;
              const idx = Math.floor((relX / Math.max(1, sc.plotW)) * curSliceLen);
              if (idx >= 0 && idx < curSliceLen) {
                ptr.localBarIdx = idx;
                const snap = computeMagneticSnap(idx, mouseY);
                ptr.snappedPrice = snap.price;
                ptr.snappedLabel = snap.label;

                const hoveredTs = barCache.closeTimeMs[sc.startIdx + idx]!;
                if (lastEmittedSyncTsRef.current !== hoveredTs) {
                  lastEmittedSyncTsRef.current = hoveredTs;
                  if (syncGroup) publishSyncGroup(syncGroup, hoveredTs, syncGroupSenderRef.current);
                  if (onHoverTimestamp) onHoverTimestamp(hoveredTs);
                }
              } else {
                ptr.localBarIdx = null;
                ptr.snappedPrice = null;
                ptr.snappedLabel = null;
              }
            }
            scheduleOverlayHud();
          }}
          onMouseLeave={(e) => {
            dragStateRef.current.active = false;
            const ptr = pointerRef.current;
            ptr.inside = false;
            ptr.localBarIdx = null;
            ptr.snappedPrice = null;
            ptr.snappedLabel = null;
            ptr.hoveredHandle = null;
            ptr.draggingHandle = null;
            e.currentTarget.style.cursor = activeTool === "pointer" ? "crosshair" : "cell";
            if (lastEmittedSyncTsRef.current !== null) {
              lastEmittedSyncTsRef.current = null;
              if (syncGroup) publishSyncGroup(syncGroup, null, syncGroupSenderRef.current);
              if (onHoverTimestamp) onHoverTimestamp(null);
            }
            scheduleOverlayHud();
          }}
        />
        <canvas
          ref={overlayCanvasRef}
          aria-hidden="true"
          style={{
            position: "absolute",
            inset: 0,
            width: "100%",
            height: `${height}px`,
            display: "block",
            pointerEvents: "none",
          }}
        />
        {tailBar && (
          <div ref={floatPillRef} className="ag-chart-float-pill mono" aria-hidden="true">
            O {Number(tailBar.open).toFixed(priceDp)} · H {Number(tailBar.high).toFixed(priceDp)} · L{" "}
            {Number(tailBar.low).toFixed(priceDp)} · C {Number(tailBar.close).toFixed(priceDp)}
          </div>
        )}
      </div>

      {/* Top HUD bar (CSS order: 0) */}
      <div className="chart-hud mono" style={{ order: 0 }}>
        <div className="row" style={{ gap: 6, flexWrap: "wrap" }}>
          <strong>{title}</strong>
          {tailBar && (
            <>
              <span
                ref={headerProvRef}
                className={tailBar.is_synthetic ? "tag warn" : "tag ok"}
                title={`Bar source: ${tailBar.source}`}
              >
                {tailBar.is_synthetic ? "SYNTHETIC" : "REAL OHLCV"}
              </span>
              <span ref={headerOhlcRef} className="text-muted">
                O {Number(tailBar.open).toFixed(priceDp)} · H {Number(tailBar.high).toFixed(priceDp)} · L{" "}
                {Number(tailBar.low).toFixed(priceDp)} · C {Number(tailBar.close).toFixed(priceDp)}
              </span>
            </>
          )}
        </div>
        <div className="chart-hud-controls">
          <button
            type="button"
            className={`layer-chip ${magnetOn ? "on" : ""}`}
            onClick={() => setMagnetOn((m) => !m)}
            title="Magnetic crosshair snap (14px radius to O/H/L/C & key levels)"
          >
            Magnet: {magnetOn ? "ON" : "OFF"}
          </button>
          <span
            ref={engineBadgeRef}
            className="tag ok mono"
            style={{ fontSize: 10 }}
            title="Dual-layer instanced WebGL2 + HiDPI 2D LOD renderer"
          >
            WebGL2
          </span>
          <span
            ref={perfHudRef}
            className="tag ok canvas-draw-hud"
            title={`Chart Profile: ${profile.name}${profile.provisional ? " (Provisional)" : ""}`}
          >
            Draw 0.0ms / 4.17ms
          </span>
          <canvas
            ref={sparkCanvasRef}
            width={56}
            height={16}
            aria-label="240 FPS Frame-Time Sparkline"
            title="Rolling frame draw latency vs 4.17ms (240 Hz) budget hairline"
            style={{
              width: "56px",
              height: "16px",
              display: "inline-block",
              borderRadius: "4px",
              background: "var(--track)",
              border: "1px solid var(--line0)",
              flexShrink: 0,
            }}
          />
          {clampedPan > 0 && (
            <button
              className="btn small"
              onClick={() => setViewport(visibleCount, 0)}
              title="Snap back to live edge"
            >
              Live (-{clampedPan})
            </button>
          )}
          <button
            className="btn small"
            onClick={() => setViewport(Math.max(24, Math.floor(visibleCount * 0.75)), panOffset)}
            title="Zoom in (or scroll wheel up)"
          >
            +
          </button>
          <button
            className="btn small"
            onClick={() =>
              setViewport(
                Math.min(maxZoomBars, Math.max(visibleCount + 1, Math.floor(visibleCount * 1.35))),
                panOffset,
              )
            }
            title={`Zoom out up to ${formatCompactMetric(maxZoomBars)} bars (or scroll wheel down)`}
          >
            −
          </button>
          {showDrawingToolbar && (
            <button className="btn small" onClick={exportChartSnapshot} title="Export chart PNG snapshot">
              PNG
            </button>
          )}
        </div>
      </div>

      {/* Interactive Drawing Toolbar (CSS order: 1) */}
      {showDrawingToolbar && (
        <div
          className="row mono"
          role="toolbar"
          aria-label="Chart Drawing Tools"
          style={{
            order: 1,
            padding: "4px 8px",
            gap: 4,
            flexWrap: "wrap",
            borderBottom: "1px solid var(--border)",
            background: "var(--surface-subtle)",
            fontSize: 10.5,
          }}
        >
          {(
            [
              ["pointer", "Pan"],
              ["hline", "H-Line"],
              ["trendline", "Trend"],
              ["zone", "Zone/FVG"],
              ["fib", "TV Fib (13)"],
              ["long_rr", "Long R:R"],
              ["short_rr", "Short R:R"],
            ] as const
          ).map(([toolKey, label]) => (
            <button
              key={toolKey}
              type="button"
              className={`btn small ${activeTool === toolKey ? "primary" : ""}`}
              onClick={() => {
                setActiveTool(toolKey);
                setPendingAnchor(null);
              }}
            >
              {label}
            </button>
          ))}
          {pendingAnchor && (
            <span className="tag warn">Click 2nd point ({pendingAnchor.price.toFixed(priceDp)})</span>
          )}
          {drawings.length > 0 && (
            <>
              <button
                type="button"
                className="btn small"
                onClick={() => setDrawings((d) => d.slice(0, -1))}
              >
                Undo ({drawings.length})
              </button>
              <button
                type="button"
                className="btn small"
                onClick={() => {
                  setDrawings([]);
                  setPendingAnchor(null);
                }}
              >
                Clear
              </button>
            </>
          )}
        </div>
      )}
    </div>
  );
};
