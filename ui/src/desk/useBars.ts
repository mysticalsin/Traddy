import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type BarsCol, type Provenance, rpc, type RpcError, type Tf } from "@/api";
import type { BarColumns } from "@/charts";
import { errorText } from "@/kit";

const FIRST_LOAD = 2000;
/** The chart slows down above this many bars, so a longer run is loaded afresh. */
const MOST = 15_000;
const COLS = ["t", "o", "h", "l", "c", "v"] as const;
type Store = Record<(typeof COLS)[number], number[]>;

interface Loaded {
  key: string;
  bars: BarColumns;
  provenance: Provenance;
  hasOlder: boolean;
}

/** The session's bars, kept up to date by asking only for the newest ones after each step. */
export function useBars(id: string | undefined, tf: Tf, datasetId: string | undefined, clock: number | undefined) {
  const [size, setSize] = useState(FIRST_LOAD);
  const key = `${id}:${tf}:${datasetId ?? ""}:${size}`;
  const [loaded, setLoaded] = useState<Loaded>();
  const [error, setError] = useState<{ key: string; error: RpcError }>();
  const have = useRef<{ key: string; clock: number; store: Store; hasOlder: boolean } | null>(null);
  const want = useRef({ key, clock });
  want.current = { key, clock };
  const running = useRef<string | null>(null);

  const sync = useCallback(async () => {
    if (running.current === key) return; // The running pass looks at `want` again before it stops.
    running.current = key;
    try {
      for (;;) {
        const { key: k, clock: c } = want.current;
        const h = have.current;
        if (k !== key || !id || c === undefined || (h?.key === k && h.clock === c)) return;
        const last = h?.key === k && c >= h.clock && h.store.t.length < MOST ? h.store.t.at(-1) : undefined;
        const base = { id, tf, dataset_id: datasetId ?? null };
        const got: BarsCol = await rpc("session.bars", last === undefined ? { ...base, limit: size } : { ...base, after: last });
        if (want.current.key !== k) return;
        let store: Store;
        let hasOlder = got.has_more;
        if (last === undefined || !h) store = { t: got.t, o: got.o, h: got.h, l: got.l, c: got.c, v: got.v };
        else {
          ({ store, hasOlder } = h);
          for (let i = 0; i < got.t.length; i++) {
            const n = store.t.length;
            // The bar that was forming comes back finished; later ones are new.
            const at = got.t[i] === store.t[n - 1] ? n - 1 : got.t[i]! > store.t[n - 1]! ? n : -1;
            if (at >= 0) for (const col of COLS) store[col][at] = got[col][i]!;
          }
        }
        have.current = { key: k, clock: c, store, hasOlder };
        setError(undefined);
        // A new object tells the chart to look; the arrays inside stay the same.
        setLoaded({ key: k, bars: { ...store }, provenance: got.provenance, hasOlder });
      }
    } catch (e) {
      setError({ key, error: e as RpcError });
    } finally {
      if (running.current === key) running.current = null;
    }
  }, [key, id, tf, datasetId, size]);

  useEffect(() => void sync(), [sync, clock]);

  const current = loaded?.key === key ? loaded : undefined;
  const failed = error?.key === key ? errorText(error.error) : undefined;
  return useMemo(
    () => ({
      bars: current?.bars,
      provenance: current?.provenance,
      error: failed,
      retry: () => void sync(),
      loadOlder: current?.hasOlder ? () => setSize((n) => n + FIRST_LOAD) : undefined,
    }),
    [current, failed, sync],
  );
}
