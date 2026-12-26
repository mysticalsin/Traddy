import { type ChartProfile, defaultProfile, importProfile } from "@/charts";

export type Read =
  | { kind: "none" }
  | { kind: "bad"; message: string }
  | { kind: "good"; profile: ChartProfile; used: string[]; ignored: { key: string; reason: string }[]; keep: string };

/** Every setting in the text as a flat path, the way the chart's importer names them. */
function flat(v: unknown, path: string, out: Record<string, unknown>): Record<string, unknown> {
  if (v !== null && typeof v === "object" && !Array.isArray(v)) for (const [k, x] of Object.entries(v)) flat(x, path ? `${path}.${k}` : k, out);
  else if (path) out[path] = v;
  return out;
}

/** Checks pasted chart settings. `keep` is what gets stored: only the settings the chart uses. */
export function readColours(text: string): Read {
  if (!text.trim()) return { kind: "none" };
  let json: unknown;
  try {
    json = JSON.parse(text);
  } catch (e) {
    return { kind: "bad", message: `This is not valid JSON. ${e instanceof Error ? `${e.message}.` : ""}` };
  }
  const { profile, used, ignored } = importProfile(json, "Your colours");
  if (used.length === 0)
    return { kind: "bad", message: 'No chart colour was found in it. The names look like "mainSeriesProperties.candleStyle.upColor" or "paneProperties.background".' };
  const all = flat(json, "", {});
  return { kind: "good", profile, used, ignored, keep: JSON.stringify(Object.fromEntries(used.map((k) => [k, all[k]]))) };
}

/** The profile to draw with, from what is stored. Anything unreadable falls back to the built-in colours. */
export function storedProfile(stored: string | null | undefined): ChartProfile {
  const r = readColours(stored ?? "");
  return r.kind === "good" ? r.profile : defaultProfile;
}

export const SAMPLE = `{
  "mainSeriesProperties.candleStyle.upColor": "#26a69a",
  "mainSeriesProperties.candleStyle.downColor": "#ef5350",
  "paneProperties.background": "#131722"
}`;
