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

const askAgain = () => {
  generation += 1;
  listeners.forEach((f) => f());
};

/* Two pages may show the same session. A change made in one is told to the others, which would otherwise go on
   showing a position that is closed. A page that is out of sight asks once it is looked at again. */
const pages = typeof document === "undefined" || typeof BroadcastChannel === "undefined" ? null : new BroadcastChannel("traddy");
if (pages) {
  let missed = false;
  const look = () => {
    if (!missed || document.hidden) return;
    missed = false;
    askAgain();
  };
  pages.onmessage = () => {
    missed = true;
    look();
  };
  document.addEventListener("visibilitychange", look);
}

/** Re-asks every query on screen, here and in every other open page. `useAction` does this by itself. */
export function refreshAll(): void {
  askAgain();
  pages?.postMessage(null);
}

let away = false;
let returns = 0;
/** Follows whether the engine answers. What is on screen when it comes back is from before it went, so all of it is asked again. */
function heard(error?: RpcError): void {
  if (error?.code === "offline") away = true;
  else if (away) {
    away = false;
    returns += 1;
    askAgain();
  }
}

let unanswered = 0;
/** Counts what is on screen without its first answer. The shell waits for it, a moment, before it shows a place. */
export function useUnanswered(waiting: boolean): void {
  useEffect(() => {
    if (!waiting) return;
    unanswered += 1;
    return () => void (unanswered -= 1);
  }, [waiting]);
}
export const anyUnanswered = () => unanswered > 0;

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
  const gen = useSyncExternalStore(subscribe, () => (live ? generation : returns));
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
      (data) => {
        if (ticket === latest.current) setState({ key, data, fetching: false });
        heard();
      },
      (e: unknown) => {
        const error = asError(e);
        if (ticket === latest.current) setState((s) => ({ key, data: s.key === key ? s.data : undefined, error, fetching: false }));
        heard(error);
      },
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
  const loading = enabled && (!current || (state.data === undefined && state.error === undefined));
  useUnanswered(loading);
  return {
    data: current ? state.data : undefined,
    error: current ? state.error : undefined,
    loading,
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
