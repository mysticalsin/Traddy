/** Returns `next`, reusing every part of `prev` that is equal. The engine sends the whole session after each step;
 *  this lets memoised tables and the chart skip the parts that did not move. */
export function share<T>(prev: T | undefined, next: T): T {
  if (Object.is(prev, next)) return next;
  if (typeof prev !== "object" || typeof next !== "object" || prev === null || next === null) return next;
  if (Array.isArray(prev) !== Array.isArray(next)) return next;
  const a = prev as Record<string, unknown>;
  const b = next as Record<string, unknown>;
  const keys = Object.keys(b);
  let same = keys.length === Object.keys(a).length;
  for (const k of keys) {
    const kept = share(a[k], b[k]);
    if (!Object.is(kept, a[k]) || !(k in a)) same = false;
    b[k] = kept;
  }
  return same ? prev : next;
}
