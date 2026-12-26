/** Scores `text` against a typed query. Null means no match; higher is better. Letters must appear in order;
 *  runs and word starts score more, so "bt" finds Backtest and "fund" beats scattered letters. */
export function fuzzyScore(query: string, text: string): number | null {
  const q = query.toLowerCase().replace(/\s+/g, "");
  const t = text.toLowerCase();
  if (q === "") return 0;
  let best: number | null = null;
  // The first letter may occur in several places, and the earliest one is not always the best start.
  for (let start = t.indexOf(q[0]!); start !== -1; start = t.indexOf(q[0]!, start + 1)) {
    let score = 0;
    let at = start;
    let last = start - 1;
    let i = 0;
    for (; i < q.length; i++) {
      at = i === 0 ? start : t.indexOf(q[i]!, last + 1);
      if (at === -1) break;
      if (at === 0 || /[\s\-/]/.test(t[at - 1]!)) score += 8;
      score += at === last + 1 ? 5 : -Math.min(at - last, 6);
      last = at;
    }
    if (i === q.length) {
      score -= start * 0.2 + t.length * 0.05;
      if (best === null || score > best) best = score;
    }
  }
  return best;
}
