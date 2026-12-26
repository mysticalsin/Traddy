import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@/api";
import type { QuickResult } from "@/api/types/QuickResult";
import type { StrategySignal } from "@/api/types/StrategySignal";
import type { StrategySpec } from "@/api/types/StrategySpec";
import type { TraceReport } from "@/api/types/TraceReport";
import type { Mark } from "./context";
import { behaviour, type Held, useHeld, usePaced } from "./live";

export interface Runs {
  signals: Held<StrategySignal[]>;
  quick: Held<QuickResult>;
  trace: Held<TraceReport[]>;
  marks: Map<string, Mark> | null;
}

/** Runs the strategy on a dataset after each edit: signals first, then the trades, one question at a time. */
export function useRuns(spec: StrategySpec, datasetId: string | null, blocked: boolean, at: number | null): Runs {
  const text = useMemo(() => behaviour(spec), [spec]);
  const [busy, setBusy] = useState(false);
  const paced = usePaced(text, 350, busy);
  const asked = useMemo(() => JSON.parse(paced) as StrategySpec, [paced]);
  const params = { spec: asked, dataset_id: datasetId ?? "" };
  const enabled = datasetId !== null && !blocked;
  const scope = `${spec.id}:${datasetId}`;

  const signals = useQuery("strategy.signals", params, { enabled, live: false });
  const quick = useQuery("strategy.quick", params, { enabled: enabled && !signals.loading, live: false });
  // Moving from bar to bar asks about the bar one stops at, not about every bar on the way.
  const [tracing, setTracing] = useState(false);
  const bar = usePaced(at, 80, tracing);
  const trace = useQuery("strategy.trace", { ...params, at: bar }, { enabled: enabled && bar !== null, live: false });
  useEffect(() => setTracing(trace.fetching), [trace.fetching]);
  const running = enabled && (signals.fetching || quick.fetching);
  useEffect(() => setBusy(running), [running]);

  const waiting = text !== paced || running;
  const held = useHeld(trace, text !== paced || bar !== at, scope);
  const reports = at === null ? undefined : held.data;
  const marks = useMemo(() => {
    if (!reports) return null;
    const out = new Map<string, Mark>();
    for (const r of reports) for (const x of r.rules) out.set(x.rule_id, { ...(out.get(x.rule_id) ?? { long: null, short: null }), [r.direction]: x.pass });
    return out;
  }, [reports]);
  return { signals: useHeld(signals, waiting, scope), quick: useHeld(quick, waiting, scope), trace: held, marks };
}
