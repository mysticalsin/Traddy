import type { SessionMeta } from "@/api/types/SessionMeta";

/** A blind session keeps its market and its dates secret until it is finished. */
export const isHidden = (m: SessionMeta | null | undefined): boolean => Boolean(m?.config.blind && m.status !== "finished");
