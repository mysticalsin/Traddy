import { formatQuantity } from "@/lib/format";

export interface Frames {
  /** Frames drawn a second. */
  rate: number;
  /** Milliseconds between frames. */
  typical: number;
  slow: number;
  longest: number;
  /** The shortest step the display takes, whatever kept the page from using every one. */
  refresh: number;
  count: number;
  seconds: number;
}

const at = (sorted: readonly number[], share: number) => sorted[Math.min(sorted.length - 1, Math.floor(sorted.length * share))] ?? 0;

/** The display's own rhythm: the middle of the shortest group of gaps. A busy computer skips frames, which makes some
 *  gaps two or three times as long, but it never makes one shorter. */
function refreshOf(sorted: readonly number[]): number {
  const quick = at(sorted, 0.1);
  return at(sorted.filter((g) => g >= quick * 0.8 && g <= quick * 1.3), 0.5);
}

/** Times between frames, in milliseconds, turned into a rate. Null when there were too few to say anything. */
export function summarise(gaps: readonly number[]): Frames | null {
  if (gaps.length < 10) return null;
  const sorted = [...gaps].sort((a, b) => a - b);
  const total = gaps.reduce((a, b) => a + b, 0);
  return { rate: (gaps.length / total) * 1000, typical: at(sorted, 0.5), slow: at(sorted, 0.95), longest: at(sorted, 1), refresh: refreshOf(sorted), count: gaps.length, seconds: total / 1000 };
}

/** Frames that came more than half a refresh late. */
export const lateFrames = (gaps: readonly number[], refreshMs: number) => gaps.filter((g) => g > refreshMs * 1.5).length;

/** Fewer gaps than this say little about a p95. */
const ENOUGH = 30;

/** Collects the gaps between frames for `ms`, calling `draw` in each one. A busy computer draws few frames, so it goes
 *  on for up to four times as long until there are enough. Fails when the page is hidden, because
 *  browsers stop drawing then and the numbers would be meaningless. */
export function collectFrames(ms: number, draw?: () => void): Promise<number[]> {
  return new Promise((resolve, reject) => {
    const gaps: number[] = [];
    let first = 0;
    let last = 0;
    const step = (now: number) => {
      if (document.visibilityState !== "visible") return reject(new Error("The page was in the background, where browsers stop drawing. Keep it in view and measure again."));
      if (last) gaps.push(now - last);
      else first = now;
      last = now;
      if (now - first >= ms && (gaps.length >= ENOUGH || now - first >= ms * 4)) return resolve(gaps);
      draw?.();
      requestAnimationFrame(step);
    };
    // A hidden page never gets a frame, so this check cannot wait for one.
    if (document.visibilityState !== "visible") return reject(new Error("The page is in the background. Bring it into view and measure again."));
    requestAnimationFrame(step);
  });
}

/** Refreshes a second, from the shortest step seen in any of the runs. Null when even that is slower than displays go:
 *  then the computer skipped frames all the time and the display's own rate stayed hidden. */
export function refreshRate(...runs: readonly Frames[]): number | null {
  const hz = 1000 / Math.min(...runs.map((r) => r.refresh));
  return hz >= 23 ? hz : null;
}

/** What the display allows, in words. */
export function refreshNote(hz: number | null): string {
  if (hz === null) return "The computer was too busy to read how often this display refreshes.";
  const n = Math.round(hz);
  return n >= 235 ? `This display refreshes ${formatQuantity(n)} times a second.` : `This display refreshes ${formatQuantity(n)} times a second, so 240 cannot be shown here.`;
}

/** Microseconds as "12.4 µs" or "1.24 ms". */
export function formatMicros(us: number): string {
  if (!Number.isFinite(us)) return "–";
  if (us < 1000) return `${us < 10 ? us.toFixed(2) : us < 100 ? us.toFixed(1) : Math.round(us)} µs`;
  const ms = us / 1000;
  return `${ms < 10 ? ms.toFixed(2) : ms < 100 ? ms.toFixed(1) : formatQuantity(Math.round(ms))} ms`;
}
