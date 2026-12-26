import { useAction } from "@/api";

/** Builds a new set and hands its id over. The engine picks the moments. */
export function useStart(onStarted: (drillId: string) => void) {
  const start = useAction("coach.start");
  return {
    busy: start.busy,
    error: start.error,
    clear: start.clear,
    run: async (kind: string, count: number, datasetId: string | null = null) => {
      const drill = await start.run({ kind, count, dataset_id: datasetId });
      if (drill) onStarted(drill.id);
    },
  };
}
