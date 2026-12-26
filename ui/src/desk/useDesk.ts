import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type Method, refreshAll, rpc, RpcError, type RpcMap, type SessionView, type StopOn, useQuery } from "@/api";
import { useStored } from "@/lib/storage";
import { share } from "./share";
import type { Aim, Desk, Ticket } from "./types";

/** Bars asked for at once while looking for the next event. Small enough that Pause feels immediate. */
const SEARCH_BARS = 240;
/** Other panels (top bar, session list) follow a running replay at this pace. */
const REFRESH_MS = 1000;

const nextFrame = () => new Promise<void>((done) => requestAnimationFrame(() => done()));
const asError = (e: unknown) =>
  e instanceof RpcError ? e : new RpcError({ code: "client", message: e instanceof Error ? e.message : String(e), hint: null });

const finished = (v: SessionView) => {
  const { kind, clock, end_at, bars_done, bars_total } = v.meta;
  return kind === "replay" && ((end_at != null && clock >= end_at) || (bars_total != null && bars_done >= bars_total));
};

/** Drives one paper session. All requests that move or change it go out one after another, never two at once. */
export function useDesk(sessionId: string | undefined): Desk {
  const id = sessionId;
  const [shown, setShown] = useState<{ id: string; view: SessionView }>();
  const [playing, setPlaying] = useState(false);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<RpcError>();
  const [speed, setSpeed] = useStored("desk:speed", 5);
  const [stopOn, setStopOn] = useStored<StopOn>("desk:stop-on", "proposal");
  const [ticket, setTicketState] = useState<Ticket | null>(null);
  const [aim, setAim] = useState<Aim | null>(null);
  const [picked, pick] = useState<string | null>(null);

  const view = shown && shown.id === id ? shown.view : undefined;
  const now = useRef({ id, view, speed, stopOn });
  now.current = { id, view: now.current.id === id ? (now.current.view ?? view) : view, speed, stopOn };

  const accept = useCallback((v: SessionView) => {
    if (v.meta.id !== now.current.id) return;
    const next = share(now.current.view, v);
    if (next === now.current.view) return;
    now.current.view = next;
    setShown({ id: v.meta.id, view: next });
  }, []);

  /** For an answer that only read the session: why the last step stopped is told once, so it is kept until the clock moves. */
  const reread = useCallback((v: SessionView): SessionView => {
    const old = now.current.view;
    return old && old.meta.id === v.meta.id && old.meta.clock === v.meta.clock ? { ...v, paused_on: v.paused_on ?? old.paused_on } : v;
  }, []);

  const tail = useRef<Promise<unknown>>(Promise.resolve());
  const inLine = useCallback(<T,>(job: () => Promise<T>): Promise<T> => {
    const run = tail.current.then(job, job);
    tail.current = run.catch(() => undefined);
    return run;
  }, []);

  // While playing, every step already answers with the whole session.
  const live = view?.meta.kind === "live" && view.meta.status === "active";
  const query = useQuery("session.get", { id: id ?? "" }, { enabled: id !== undefined && !playing, every: live ? 1000 : undefined });
  useEffect(() => {
    const v = query.data;
    if (!v || v.meta.id !== now.current.id) return;
    if (!now.current.view) return accept(v);
    // This answer may be older than a change made since it was asked for, so a difference is only a reason to look again.
    if (share(now.current.view, reread(structuredClone(v))) === now.current.view) return;
    void inLine(() => rpc("session.get", { id: v.meta.id })).then((next) => accept(reread(next)), () => undefined);
  }, [query.data, accept, reread, inLine]);

  // Playing. A run ends when its number is no longer the current one.
  const run = useRef(0);
  const pause = useCallback(() => {
    run.current += 1;
    setPlaying(false);
  }, []);

  const start = useCallback(
    async (search: boolean) => {
      const mine = now.current.id;
      if (!mine) return;
      const ticketNo = ++run.current;
      const on = () => run.current === ticketNo;
      setPlaying(true);
      setActionError(undefined);
      let last = performance.now();
      let refreshed = last;
      let owed = search ? SEARCH_BARS : 1;
      while (on()) {
        await nextFrame();
        const t = performance.now();
        // A slow answer is caught up with more bars per request, but never by more than a second's worth.
        owed = search ? SEARCH_BARS : Math.min(owed + ((t - last) / 1000) * now.current.speed, Math.max(1, now.current.speed));
        last = t;
        const bars = Math.floor(owed);
        if (bars < 1 || !on()) continue;
        owed -= bars;
        const before = now.current.view?.meta.clock;
        try {
          const v = await inLine(() => rpc("session.step", { id: mine, bars, stop_on: search ? "any_event" : now.current.stopOn }));
          accept(v);
          if (v.paused_on || finished(v) || v.meta.status !== "active" || v.meta.clock === before) break;
        } catch (e) {
          if (on()) setActionError(asError(e));
          break;
        }
        if (t - refreshed > REFRESH_MS) {
          refreshed = t;
          refreshAll();
        }
      }
      if (on()) pause();
      refreshAll();
    },
    [accept, inLine, pause],
  );

  useEffect(() => {
    const hide = () => document.hidden && pause();
    document.addEventListener("visibilitychange", hide);
    return () => {
      document.removeEventListener("visibilitychange", hide);
      run.current += 1;
    };
  }, [pause]);

  // Another session: nothing written for the old one may reach it.
  useEffect(() => {
    pause();
    setTicketState(null);
    setAim(null);
    pick(null);
    setActionError(undefined);
  }, [id, pause]);

  const acting = useRef(0);
  const act = useCallback(
    async <M extends Method, R>(method: M, params: RpcMap[M]["params"], then: (r: RpcMap[M]["result"]) => R | Promise<R>): Promise<R | undefined> => {
      acting.current += 1;
      setBusy(true);
      setActionError(undefined);
      try {
        return await inLine(async () => then(await rpc(method, params)));
      } catch (e) {
        setActionError(asError(e));
        return undefined;
      } finally {
        acting.current -= 1;
        setBusy(acting.current > 0);
        refreshAll();
      }
    },
    [inLine],
  );

  const owedBars = useRef(0);
  const refreshTimer = useRef(0);
  const refreshSoon = useCallback(() => {
    window.clearTimeout(refreshTimer.current);
    refreshTimer.current = window.setTimeout(refreshAll, 250);
  }, []);

  const actions = useMemo(() => {
    const session = id ?? "";
    const done = (v: SessionView) => {
      accept(v);
      return true;
    };
    const ok = async (p: Promise<boolean | undefined>) => (await p) === true;
    const setTicket = (t: Ticket | null) => {
      setTicketState(t);
      // A refusal belongs to the order as it was. A lost answer stays until it is settled.
      setActionError((e) => (e?.code === "offline" ? e : undefined));
      if (!t) setAim(null);
    };
    return {
      setTicket,
      step: (bars: number) => {
        pause();
        // Presses that arrive while a step is under way are added up and sent as one.
        const waiting = owedBars.current > 0;
        owedBars.current += bars;
        if (waiting) return;
        void inLine(() => {
          const n = owedBars.current;
          owedBars.current = 0;
          return rpc("session.step", { id: session, bars: n, stop_on: now.current.stopOn });
        })
          .then(
            (v) => {
              setActionError(undefined);
              accept(v);
            },
            (e: unknown) => setActionError(asError(e)),
          )
          .finally(refreshSoon);
      },
      seek: (to: number) => {
        pause();
        void act("session.seek", { id: session, to }, done);
      },
      order: (order: Parameters<Desk["order"]>[0]) =>
        act("session.order", { id: session, order }, async (outcome) => {
          accept(reread(await rpc("session.get", { id: session })));
          return outcome;
        }),
      cancel: (target_id: string) => ok(act("session.cancel", { id: session, target_id }, done)),
      modify: (p: Parameters<Desk["modify"]>[0]) => ok(act("session.modify", { id: session, ...p }, done)),
      close: (target_id: string, qty?: number) => ok(act("session.close", { id: session, target_id, qty: qty ?? null }, done)),
      flatten: () => ok(act("session.flatten", { id: session }, done)),
      decide: (proposal_id: string, approve: boolean, reason?: string) =>
        ok(act("session.decide", { id: session, proposal_id, approve, reason: reason?.trim() || null }, done)),
      finish: () => {
        pause();
        setTicket(null);
        return ok(act("session.finish", { id: session }, done));
      },
      clearError: () => setActionError(undefined),
    };
  }, [id, accept, reread, act, inLine, pause, refreshSoon]);

  // The data a session runs on never changes, so the list is only read again when a session needs one that is not on it.
  const datasets = useQuery("data.list", {}, { live: false, enabled: view !== undefined });
  const dataset = datasets.data?.find((d) => d.id === view?.meta.dataset_id);
  const unknown = datasets.data && !dataset ? view?.meta.dataset_id : undefined;
  useEffect(() => {
    if (unknown) datasets.refetch();
  }, [unknown]);
  const baseTf = dataset?.base_tf;

  const focus = useMemo<Desk["focus"]>(() => {
    if (!view) return {};
    const resting = view.orders.filter((o) => o.role === "entry" && isOpen(o.state));
    const position = view.positions.find((p) => p.id === picked);
    if (position) return { position };
    const order = resting.find((o) => o.id === picked);
    if (order) return { order };
    return view.positions[0] ? { position: view.positions[0] } : { order: resting[0] };
  }, [view?.positions, view?.orders, picked]);

  return {
    id,
    view,
    error: view ? undefined : query.error,
    loading: id !== undefined && !view && !query.error,
    retry: query.refetch,
    playing,
    speed,
    setSpeed,
    play: () => void start(false),
    pause,
    nextEvent: () => void start(true),
    stopOn,
    setStopOn,
    baseTf,
    readOnly: !view || view.meta.status !== "active",
    atEnd: view ? finished(view) : false,
    busy,
    actionError,
    ticket,
    aim,
    setAim,
    picked,
    pick,
    focus,
    ...actions,
  };
}

export const isOpen = (s: SessionView["orders"][number]["state"]) => s === "proposed" || s === "validated" || s === "accepted" || s === "partial";
