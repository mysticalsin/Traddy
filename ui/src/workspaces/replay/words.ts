import { WAVE_LABELS } from "@/charts";
import type { DrillAnswer, SessionMeta, SessionStatus, WaveState } from "@/api";

export const STATUS_WORDS: Record<SessionStatus, string> = { active: "Open", finished: "Finished", halted: "Halted" };
export const ANSWER_WORDS: Record<DrillAnswer, string> = { long: "Buy", short: "Sell", wait: "Wait" };
export const waveWord = (s: WaveState) => WAVE_LABELS[s];

/** "1 trade", "3 trades". */
export const count = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;

/** A blind session keeps its market and dates to itself until it ends. */
export const isHidden = (m: SessionMeta) => m.config.blind && m.status === "active";
