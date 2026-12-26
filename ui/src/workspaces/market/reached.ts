import type { WaveSnapshot } from "@/api/types/WaveSnapshot";
import type { WaveState } from "@/api/types/WaveState";
import { WAVE_STATES } from "@/charts";

/** When each state of the wave was reached. After a fall back to an earlier state, the times beyond it belong to the
 *  wave that was given up, so they are left out. */
export function reachedOf(wave: WaveSnapshot): Partial<Record<WaveState, number>> {
  const at: Partial<Record<WaveState, number>> = {};
  const rank = (s: WaveState) => (WAVE_STATES as readonly string[]).indexOf(s);
  const now = wave.state === "ABSTAIN" ? WAVE_STATES.length : rank(wave.state);
  for (const t of wave.transitions) if (rank(t.to) >= 0 && rank(t.to) <= now) at[t.to] = t.at;
  if (wave.state !== "ABSTAIN") at[wave.state] ??= wave.since;
  return at;
}
