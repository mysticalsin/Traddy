export type DiffLine = { kind: "same" | "added" | "removed"; text: string };

/** Line diff by longest common subsequence. Very large changes fall back to "all of this became all of that". */
export function diffLines(before: string, after: string): DiffLine[] {
  const a = before === "" ? [] : before.split("\n");
  const b = after === "" ? [] : after.split("\n");
  let head = 0;
  while (head < a.length && head < b.length && a[head] === b[head]) head++;
  let tail = 0;
  while (tail < a.length - head && tail < b.length - head && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail++;
  const midA = a.slice(head, a.length - tail);
  const midB = b.slice(head, b.length - tail);
  const same = (text: string): DiffLine => ({ kind: "same", text });
  const removed = (text: string): DiffLine => ({ kind: "removed", text });
  const added = (text: string): DiffLine => ({ kind: "added", text });

  const middle: DiffLine[] = [];
  const n = midA.length;
  const m = midB.length;
  if (n * m > 4_000_000) middle.push(...midA.map(removed), ...midB.map(added));
  else {
    const w = m + 1;
    const len = new Uint32Array((n + 1) * w);
    for (let i = n - 1; i >= 0; i--)
      for (let j = m - 1; j >= 0; j--) len[i * w + j] = midA[i] === midB[j] ? len[(i + 1) * w + j + 1]! + 1 : Math.max(len[(i + 1) * w + j]!, len[i * w + j + 1]!);
    let i = 0;
    let j = 0;
    while (i < n || j < m) {
      if (i < n && j < m && midA[i] === midB[j]) {
        middle.push(same(midA[i]!));
        i++;
        j++;
      } else if (i < n && (j === m || len[(i + 1) * w + j]! >= len[i * w + j + 1]!)) middle.push(removed(midA[i++]!));
      else middle.push(added(midB[j++]!));
    }
  }
  return [...a.slice(0, head).map(same), ...middle, ...a.slice(a.length - tail).map(same)];
}
