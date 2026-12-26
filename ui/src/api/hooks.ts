import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import { rpc, RpcError } from "./client";
import type { Method, RpcMap } from "./rpc.gen";

/* Traddy runs on one machine and answers in milliseconds, so the cache rule is simple: after any change,
   everything on screen is asked again. Nothing can be stale and no screen needs to know about another. */

let generation = 0;
const listeners = new Set<() => void>();
const subscribe = (f: () => void) => {
  listeners.add(f);
  return () => void listeners.delete(f);
};

/** Re-asks every query on screen. `useAction` does this by itself. */
export function refreshAll(): void {
  generation += 1;
  listeners.forEach((f) => f());
}

export interface Query<T> {
  data: T | undefined;
  error: RpcError | undefined;
  /** True only while there is nothing to show yet. */
  loading: boolean;
  /** True during any request, including background refreshes. */
  fetching: boolean;
  refetch: () => void;
}

export interface QueryOptions {
  /** False holds the request back, for example until an id is known. */
  enabled?: boolean;
  /** Ask again this often, in milliseconds. */
  every?: number;
  /** False keeps this query out of the refresh after every change. For large, unchanging data such as bars. */
  live?: boolean;
}

const asError = (e: unknown) =>
  e instanceof RpcError ? e : new RpcError({ code: "client", message: e instanceof Error ? e.message : String(e), hint: null });

export function useQuery<M extends Method>(method: M, params: RpcMap[M]["params"], options: QueryOptions = {}): Query<RpcMap[M]["result"]> {
  type T = RpcMap[M]["result"];
  const { enabled = true, every, live = true } = options;
  const gen = useSyncExternalStore(subscribe, () => (live ? generation : 0));
  const [manual, setManual] = useState(0);
  const [state, setState] = useState<{ key: string; data?: T; error?: RpcError; fetching: boolean }>({ key: "", fetching: false });
  const body = JSON.stringify(params);
  const key = `${method}:${body}`;
  const latest = useRef(0);

  useEffect(() => {
    if (!enabled) return;
    const ticket = ++latest.current;
    setState((s) => (s.key === key ? { ...s, fetching: true } : { key, fetching: true }));
    rpc(method, JSON.parse(body) as RpcMap[M]["params"]).then(
      (data) => ticket === latest.current && setState({ key, data, fetching: false }),
      (e: unknown) => ticket === latest.current && setState((s) => ({ key, data: s.key === key ? s.data : undefined, error: asError(e), fetching: false })),
    );
  }, [method, body, key, enabled, gen, manual]);

  useEffect(() => () => void (latest.current += 1), []);

  useEffect(() => {
    if (!every || !enabled) return;
    const id = setInterval(() => document.visibilityState === "visible" && setManual((n) => n + 1), every);
    return () => clearInterval(id);
  }, [every, enabled]);

  const refetch = useCallback(() => setManual((n) => n + 1), []);
  const current = state.key === key;
  return {
    data: current ? state.data : undefined,
    error: current ? state.error : undefined,
    loading: enabled && (!current || (state.data === undefined && state.error === undefined)),
    fetching: current && state.fetching,
    refetch,
  };
}

export interface Action<M extends Method> {
  /** Resolves to the result, or undefined when it failed; the failure is in `error`. */
  run: (params: RpcMap[M]["params"]) => Promise<RpcMap[M]["result"] | undefined>;
  busy: boolean;
  error: RpcError | undefined;
  clear: () => void;
}

/** A change. Refreshes every query afterwards unless `quiet` is set. */
export function useAction<M extends Method>(method: M, options: { quiet?: boolean } = {}): Action<M> {
  const { quiet = false } = options;
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<RpcError>();
  const run = useCallback(
    async (params: RpcMap[M]["params"]) => {
      setBusy(true);
      setError(undefined);
      try {
        const result = await rpc(method, params);
        if (!quiet) refreshAll();
        return result;
      } catch (e) {
        setError(asError(e));
        return undefined;
      } finally {
        setBusy(false);
      }
    },
    [method, quiet],
  );
  const clear = useCallback(() => setError(undefined), []);
  return { run, busy, error, clear };
}
