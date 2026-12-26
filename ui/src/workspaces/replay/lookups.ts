import { useMemo } from "react";
import { type Instrument, useQuery } from "@/api";

/** Names for the ids that sessions and practice sets carry. */
export function useNames() {
  const instruments = useQuery("instruments.list", {}, { live: false });
  const strategies = useQuery("strategy.list", {});
  return useMemo(() => {
    const byId = new Map<string, Instrument>(instruments.data?.map((i) => [i.id, i]));
    const named = new Map(strategies.data?.map((x) => [x.id, x.name]));
    return {
      instrument: (id: string) => byId.get(id),
      market: (id: string) => byId.get(id)?.symbol ?? id,
      strategy: (id: string | null | undefined) => (id ? (named.get(id) ?? id) : "Built-in wave engine"),
    };
  }, [instruments.data, strategies.data]);
}
