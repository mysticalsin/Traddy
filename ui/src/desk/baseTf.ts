import { useEffect, useState } from "react";
import { type Tf, useQuery } from "@/api";
import { TF_ORDER } from "./words";

/** Bar length of the session's data. A blind session hides its dataset, so the shortest chart the engine agrees to draw tells. */
export function useBaseTf(id: string | undefined, datasetId: string | undefined, blind: boolean): Tf | undefined {
  // The data a session runs on never changes, so the list is only read again when a session needs one that is not on it.
  const list = useQuery("data.list", {}, { live: false, enabled: datasetId !== undefined && !blind });
  const found = list.data?.find((d) => d.id === datasetId)?.base_tf;
  const missing = !blind && list.data && !found ? datasetId : undefined;
  useEffect(() => {
    if (missing) list.refetch();
  }, [missing]);

  const [tried, setTried] = useState<{ id?: string; n: number }>({ n: 0 });
  const n = tried.id === id ? tried.n : 0;
  const tf = TF_ORDER[n];
  const probe = useQuery("session.bars", { id: id ?? "", tf: tf ?? "D1", limit: 1 }, { live: false, enabled: blind && id !== undefined && tf !== undefined });
  const refused = blind && probe.error?.code === "invalid";
  useEffect(() => {
    if (refused) setTried({ id, n: n + 1 });
  }, [refused, id, n]);

  return blind ? (probe.data ? tf : undefined) : found;
}
