import { useEffect, useRef } from "react";
import { go } from "@/shell/router";

/** What one workspace can ask another to open. The URL stays a plain place name; the rest travels here. */
export interface Handoffs {
  command: Record<string, never>;
  terminal: { sessionId?: string; tradeId?: string };
  market: { tab?: "data" | "instruments" | "feed"; datasetId?: string; action?: "import" | "generate" };
  news: { tab?: "calendar" | "impact" | "beliefs"; eventName?: string; action?: "import" };
  strategy: { strategyId?: string; datasetId?: string };
  backtest: { tab?: "experiments" | "forward"; experimentId?: string; strategyId?: string; datasetId?: string };
  replay: { tab?: "sessions" | "practice"; sessionId?: string; drillId?: string; drillKind?: string; datasetId?: string; action?: "new" };
  journal: { tab?: "trades" | "report" | "coach" | "playbooks"; tradeId?: string; action?: "import" };
  accounts: { accountId?: string; policyId?: string };
  library: { tab?: "cards" | "documents" | "sources" | "coverage"; cardId?: string; documentId?: string; action?: "import" };
  swarm: { reviewId?: string; sessionId?: string };
  memory: { tab?: "recall" | "items" | "graph"; itemId?: string; focus?: string };
  preferences: { section?: string };
}

type Target = keyof Handoffs;
const EVENT = "traddy:handoff";
let waiting: { place: Target; note: unknown } | null = null;

/** Opens a workspace on something: `openWith("journal", { tradeId })`. */
export function openWith<P extends Target>(place: P, note: Handoffs[P]): void {
  waiting = { place, note };
  go(place);
  window.dispatchEvent(new Event(EVENT));
}

/** Receives such a request once, whether the workspace was already open or has just been mounted. */
export function useHandoff<P extends Target>(place: P, onNote: (note: Handoffs[P]) => void): void {
  const latest = useRef(onNote);
  latest.current = onNote;
  useEffect(() => {
    const take = () => {
      if (waiting?.place !== place) return;
      const { note } = waiting;
      waiting = null;
      latest.current(note as Handoffs[P]);
    };
    take();
    window.addEventListener(EVENT, take);
    return () => window.removeEventListener(EVENT, take);
  }, [place]);
}
