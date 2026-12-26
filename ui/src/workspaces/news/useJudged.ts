import { useEffect, useMemo, useState } from "react";
import { rpc, RpcError, useQuery } from "@/api";
import type { NewsHypothesis } from "@/api/types/NewsHypothesis";

const SHORT = ["M1", "M5", "M15"];

/**
 * The beliefs with the verdict each one gets from the engine's study of its release on its market. The list itself
 * carries no verdicts, so the studies run here one after another, once per release and market, while `on`.
 */
export function useJudged(beliefs: readonly NewsHypothesis[] | undefined, on: boolean) {
  const data = useQuery("data.list", {}, { enabled: on });
  const names = useQuery("news.names", {}, { enabled: on });
  const pairs = useMemo(() => {
    const out = new Map<string, { event: string; dataset_id: string; ids: string[] }>();
    for (const b of beliefs ?? []) {
      const set = data.data?.filter((d) => d.instrument_id === b.instrument_id).sort((x, y) => Number(SHORT.includes(y.base_tf)) - Number(SHORT.includes(x.base_tf)))[0];
      if (!set) continue;
      const key = `${b.event}|${set.id}`;
      const pair = out.get(key) ?? { event: b.event, dataset_id: set.id, ids: [] };
      pair.ids.push(b.id);
      out.set(key, pair);
    }
    return [...out.values()];
  }, [beliefs, data.data]);
  // New beliefs, prices or releases make the earlier answers void; an ordinary refresh does not.
  const key = JSON.stringify([pairs, data.data?.map((d) => d.content_hash), names.data]);
  const [state, setState] = useState<{ key: string; done: number; found: Record<string, NewsHypothesis> }>({ key: "", done: 0, found: {} });
  const ready = on && beliefs !== undefined && data.data !== undefined && names.data !== undefined;
  const current = state.key === key;

  useEffect(() => {
    if (!ready || current) return;
    let live = true;
    const found: Record<string, NewsHypothesis> = {};
    const run = async () => {
      for (const [i, p] of pairs.entries()) {
        try {
          const study = await rpc("news.study", { event: p.event, dataset_id: p.dataset_id, exclude_overlaps: true });
          for (const h of study.hypotheses) found[h.id] = h;
        } catch (e) {
          // The reason belongs beside the belief it stopped, not in place of the whole list.
          const why = e instanceof RpcError ? e.message : "The study could not be run.";
          for (const b of beliefs ?? []) if (p.ids.includes(b.id)) found[b.id] = { ...b, evidence: why };
        }
        if (!live) return;
        setState({ key: "", done: i + 1, found: { ...found } });
      }
      if (live) setState({ key, done: pairs.length, found });
    };
    void run();
    return () => {
      live = false;
    };
    // The key stands for the pairs and the beliefs.
  }, [ready, current, key]);

  return {
    beliefs: beliefs?.map((b) => state.found[b.id] ?? b),
    progress: ready && !current && pairs.length > 0 ? { done: Math.min(state.done, pairs.length), of: pairs.length } : null,
  };
}
