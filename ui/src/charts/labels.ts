/** A text on the chart and where it would like to stand. */
export interface Word {
  text: string;
  x: number;
  y: number;
  align: "left" | "center" | "right";
  color: string;
  /** Lower ranks are placed first and keep their place. */
  rank: number;
  /** A second height to try when the first one is taken. */
  otherY?: number;
}
export interface Placed {
  word: Word;
  left: number;
  y: number;
  width: number;
}
/** A mark that no text may cover. */
export interface Mark {
  x: number;
  y: number;
}

const HALF = 7;

/**
 * Keeps every text whole inside the plot and never sets two on top of each other. A text without room is left out:
 * its line or mark stays, and the table view names everything.
 */
export function placeWords(words: readonly Word[], widthOf: (text: string) => number, plot: { right: number; height: number; band: number }, marks: readonly Mark[] = []): Placed[] {
  const { right } = plot;
  const floor = plot.height - plot.band - HALF;
  const taken = marks.map((m) => ({ x0: m.x - HALF, x1: m.x + HALF, y: m.y, rank: -1 }));
  const out: Placed[] = [];
  for (const word of [...words].sort((a, b) => a.rank - b.rank)) {
    // The text of a bar outside the plot has scrolled away with it.
    if (word.x < 0 || word.x > right + 1 || word.y < -2 * HALF || word.y > plot.height + 2 * HALF) continue;
    const width = widthOf(word.text);
    if (width > right - 8) continue;
    const inside = (left: number) => Math.min(Math.max(left, 4), right - 4 - width);
    const wanted = inside(word.align === "left" ? word.x : word.align === "right" ? word.x - width : word.x - width / 2);
    const inWay = (left: number, y: number) => taken.find((b) => left < b.x1 + 4 && left + width > b.x0 - 4 && Math.abs(y - b.y) < 2 * HALF);
    const heights = [word.y, ...(word.otherY === undefined ? [] : [word.otherY])].map((y) => Math.min(Math.max(y, HALF + 1), floor));
    let at = heights.map((y) => ({ left: wanted, y })).find((p) => !inWay(p.left, p.y));
    if (!at && word.align === "right") {
      // A name at the right edge steps to the left of a text of another kind, and stays on its own line.
      const other = inWay(wanted, heights[0]!);
      const left = other && other.rank !== word.rank ? other.x0 - 8 - width : -1;
      if (left >= 4 && !inWay(left, heights[0]!)) at = { left, y: heights[0]! };
    }
    if (!at) continue;
    taken.push({ x0: at.left, x1: at.left + width, y: at.y, rank: word.rank });
    out.push({ word, ...at, width });
  }
  return out;
}
