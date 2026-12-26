import { useMemo } from "react";
import { type Trade, useQuery } from "@/api";

export interface Result {
  trades: number;
  netMicros: number;
  /** Empty when no trade had a stop, because then there is no R. */
  r: number | null;
}

const NONE: Result = { trades: 0, netMicros: 0, r: null };

export function resultOf(trades: readonly Trade[]): Result {
  return trades.reduce<Result>((a, t) => ({ trades: a.trades + 1, netMicros: a.netMicros + t.net_micros, r: t.r == null ? a.r : (a.r ?? 0) + t.r }), NONE);
}

/** Closed trades of every paper session, added up. */
export function useResults() {
  const trades = useQuery("journal.list", { sources: ["paper", "replay"] });
  const by = useMemo(() => {
    const groups = new Map<string, Trade[]>();
    for (const t of trades.data?.trades ?? []) {
      if (!t.session_id) continue;
      const g = groups.get(t.session_id);
      if (g) g.push(t);
      else groups.set(t.session_id, [t]);
    }
    return new Map([...groups].map(([id, list]) => [id, resultOf(list)]));
  }, [trades.data]);
  return { ready: trades.data !== undefined, error: trades.error, of: (id: string) => by.get(id) ?? NONE };
}
