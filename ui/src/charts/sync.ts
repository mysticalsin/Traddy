/** Charts that share a syncGroup share crosshair time and, when asked, the visible time range. */
export interface SyncMember {
  setCrosshair: (ms: number | null) => void;
  setRange: (from: number, to: number) => void;
}
const groups = new Map<string, Set<SyncMember>>();

export function joinGroup(name: string, m: SyncMember): () => void {
  const g = groups.get(name) ?? new Set<SyncMember>();
  groups.set(name, g);
  g.add(m);
  return () => {
    g.delete(m);
    if (g.size === 0) groups.delete(name);
  };
}

export function tellOthers(name: string, me: SyncMember | null, fn: (m: SyncMember) => void): void {
  for (const m of groups.get(name) ?? []) if (m !== me) fn(m);
}
