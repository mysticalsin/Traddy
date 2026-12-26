/** Colours of the price chart. Kept apart from the shell theme so a trader can bring their own. */
export interface ChartColors {
  upBody: string;
  upBorder: string;
  upWick: string;
  downBody: string;
  downBorder: string;
  downWick: string;
  background: string;
  grid: string;
  crosshair: string;
  text: string;
  /** Session band fills. Unknown session names use `other`. */
  sessions: { asia: string; london: string; newYork: string; other: string };
}

export interface ChartProfile {
  name: string;
  /** True until the trader has confirmed or imported their own colours. Say so next to the chart. */
  provisional: boolean;
  dark: ChartColors;
  light: ChartColors;
}

/** Neutral built-in profile. Up is the light candle and down the dark one in both themes. */
export const defaultProfile: ChartProfile = {
  name: "Neutral",
  provisional: true,
  dark: {
    upBody: "#ececec",
    upBorder: "#ececec",
    upWick: "#ececec",
    downBody: "#101010",
    downBorder: "#8f8f8f",
    downWick: "#8f8f8f",
    background: "#101010",
    grid: "#1d1d1d",
    crosshair: "#8c8c8c",
    text: "#a3a3a3",
    sessions: { asia: "#5c5c5c", london: "#8c8c8c", newYork: "#bdbdbd", other: "#444444" },
  },
  light: {
    upBody: "#ffffff",
    upBorder: "#6b6b6b",
    upWick: "#6b6b6b",
    downBody: "#1c1c1c",
    downBorder: "#1c1c1c",
    downWick: "#1c1c1c",
    background: "#ffffff",
    grid: "#f0f0f0",
    crosshair: "#717171",
    text: "#626262",
    sessions: { asia: "#bdbdbd", london: "#8c8c8c", newYork: "#4a4a4a", other: "#d6d6d6" },
  },
};

/** The colour for a session name, matched loosely ("New York AM" uses newYork). */
export function sessionColor(c: ChartColors, name: string): string {
  const n = name.toLowerCase();
  if (/asia|tokyo|sydney/.test(n)) return c.sessions.asia;
  if (/london|europe|frankfurt/.test(n)) return c.sessions.london;
  if (/new ?york|^ny|\bus\b/.test(n)) return c.sessions.newYork;
  return c.sessions.other;
}

export interface ImportResult {
  profile: ChartProfile;
  /** Setting paths that changed the profile. */
  used: string[];
  ignored: { key: string; reason: string }[];
}

type Slot = keyof Omit<ChartColors, "sessions">;

/** Setting name to the slots it fills. More specific names come later and win. */
const COLOR_KEYS: [string, Slot[]][] = [
  ["mainSeriesProperties.candleStyle.upColor", ["upBody"]],
  ["mainSeriesProperties.candleStyle.downColor", ["downBody"]],
  ["mainSeriesProperties.candleStyle.borderColor", ["upBorder", "downBorder"]],
  ["mainSeriesProperties.candleStyle.borderUpColor", ["upBorder"]],
  ["mainSeriesProperties.candleStyle.borderDownColor", ["downBorder"]],
  ["mainSeriesProperties.candleStyle.wickColor", ["upWick", "downWick"]],
  ["mainSeriesProperties.candleStyle.wickUpColor", ["upWick"]],
  ["mainSeriesProperties.candleStyle.wickDownColor", ["downWick"]],
  ["paneProperties.backgroundGradientStartColor", ["background"]],
  ["paneProperties.background", ["background"]],
  ["paneProperties.vertGridProperties.color", ["grid"]],
  ["paneProperties.horzGridProperties.color", ["grid"]],
  ["paneProperties.crossHairProperties.color", ["crosshair"]],
  ["scalesProperties.textColor", ["text"]],
];
const FLAGS = ["mainSeriesProperties.candleStyle.drawBorder", "mainSeriesProperties.candleStyle.drawWick"];
const KNOWN = [...COLOR_KEYS.map(([k]) => k), ...FLAGS];

/** Accepts #rgb, #rrggbb, #rrggbbaa, rgb() and rgba(). Returns null for anything else. */
export function parseColor(v: unknown): { css: string; r: number; g: number; b: number } | null {
  if (typeof v !== "string") return null;
  const s = v.trim();
  const hex = /^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$/i.exec(s)?.[1];
  if (hex) {
    const f = hex.length === 3 ? [...hex].map((x) => x + x).join("") : hex;
    const [r, g, b] = [0, 2, 4].map((i) => parseInt(f.slice(i, i + 2), 16)) as [number, number, number];
    return { css: s.toLowerCase(), r, g, b };
  }
  const m = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*(?:,\s*(\d*\.?\d+)\s*)?\)$/i.exec(s);
  if (!m) return null;
  const [r, g, b] = [Number(m[1]), Number(m[2]), Number(m[3])] as [number, number, number];
  const a = m[4] == null ? 1 : Number(m[4]);
  if (r > 255 || g > 255 || b > 255 || a > 1) return null;
  return { css: a === 1 ? `rgb(${r}, ${g}, ${b})` : `rgba(${r}, ${g}, ${b}, ${a})`, r, g, b };
}

const luminance = (c: { r: number; g: number; b: number }) => (0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b) / 255;

/** Overlay inks that stay legible on the chart's own background, whatever the shell theme is. */
export interface OverlayInks {
  ink: string;
  quiet: string;
  danger: string;
  inverse: string;
}
const ON_DARK: OverlayInks = { ink: "#f5f5f5", quiet: "#a3a3a3", danger: "#ff7a6b", inverse: "#101010" };
const ON_LIGHT: OverlayInks = { ink: "#151515", quiet: "#626262", danger: "#b3261e", inverse: "#fafafa" };
export function overlayInks(c: ChartColors): OverlayInks {
  const bg = parseColor(c.background);
  return !bg || luminance(bg) < 0.5 ? ON_DARK : ON_LIGHT;
}

function flatten(v: unknown, path: string, out: Map<string, unknown>, depth = 0): void {
  if (v !== null && typeof v === "object" && !Array.isArray(v) && depth < 12) {
    for (const [k, x] of Object.entries(v)) flatten(x, path ? `${path}.${k}` : k, out, depth + 1);
  } else if (path) out.set(path, v);
}

/**
 * Reads chart colours from a JSON object of common TradingView setting names. Keys may be nested, flat
 * ("paneProperties.background") or inside a wrapper such as `overrides`. The imported look is used in
 * both shell themes, because it is the trader's own chart. Unset colours come from the built-in variant
 * that suits the imported background.
 */
export function importProfile(input: unknown, name = "Imported"): ImportResult {
  const flat = new Map<string, unknown>();
  flatten(input, "", flat);
  const used: string[] = [];
  const ignored: ImportResult["ignored"] = [];
  const colors = new Map<string, { css: string; r: number; g: number; b: number }>();
  const flags = new Map<string, boolean>();
  const source = new Map<string, string>();

  for (const [key, value] of flat) {
    const known = KNOWN.find((k) => key === k || key.endsWith(`.${k}`));
    if (!known) {
      ignored.push({ key, reason: "Not a setting this chart uses" });
    } else if (source.has(known)) {
      ignored.push({ key, reason: `Already set by ${source.get(known)}` });
    } else if (FLAGS.includes(known)) {
      if (typeof value !== "boolean") ignored.push({ key, reason: "Expected true or false" });
      else {
        flags.set(known, value);
        source.set(known, key);
        used.push(key);
      }
    } else {
      const c = parseColor(value);
      if (!c) ignored.push({ key, reason: "Not a colour this chart can read" });
      else {
        colors.set(known, c);
        source.set(known, key);
        used.push(key);
      }
    }
  }

  const bg = colors.get("paneProperties.background") ?? colors.get("paneProperties.backgroundGradientStartColor");
  const build = (base: ChartColors): ChartColors => {
    const out: ChartColors = { ...base, sessions: { ...base.sessions } };
    for (const [k, slots] of COLOR_KEYS) {
      const c = colors.get(k);
      if (c) for (const s of slots) out[s] = c.css;
    }
    // A body colour alone also colours its border and wick, or a red body would keep a grey outline.
    const has = (...n: string[]) => n.some((k) => colors.has(`mainSeriesProperties.candleStyle.${k}`));
    if (has("upColor") && !has("borderColor", "borderUpColor")) out.upBorder = out.upBody;
    if (has("downColor") && !has("borderColor", "borderDownColor")) out.downBorder = out.downBody;
    if (has("upColor") && !has("wickColor", "wickUpColor")) out.upWick = out.upBody;
    if (has("downColor") && !has("wickColor", "wickDownColor")) out.downWick = out.downBody;
    if (flags.get(FLAGS[0]!) === false) {
      out.upBorder = out.upBody;
      out.downBorder = out.downBody;
    }
    if (flags.get(FLAGS[1]!) === false) out.upWick = out.downWick = "transparent";
    return out;
  };
  const base = bg ? (luminance(bg) < 0.5 ? defaultProfile.dark : defaultProfile.light) : null;
  return {
    profile: {
      name: used.length ? name : defaultProfile.name,
      // Without candle colours the look is still mostly the built-in one.
      provisional: ![...colors.keys()].some((k) => k.includes("candleStyle")),
      dark: build(base ?? defaultProfile.dark),
      light: build(base ?? defaultProfile.light),
    },
    used,
    ignored,
  };
}
