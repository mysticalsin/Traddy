import type { ReadinessItem } from "@/api/types/ReadinessItem";
import type { SessionView } from "@/api/types/SessionView";
import type { SystemStatus } from "@/api/types/SystemStatus";
import type { WatchRow } from "@/api/types/WatchRow";
import type { Decision } from "@/api/types/Decision";

/** What the screen says when asked "is there anything to do right now?". */
export interface Answer {
  kind: "step" | "proposal" | "stopped" | "session" | "over" | "market";
  /** Set very large. Ends with a full stop. */
  word: string;
  /** The reason, in the engine's own words. */
  reason: string;
  more: string[];
  danger?: boolean;
  /** The step to take, when setting up. */
  step?: ReadinessItem;
}

const WORDS = { wait: "Wait.", watch: "Watch.", candidate: "Candidate.", blocked: "Blocked." } as const;

/** Each step as an instruction. The engine supplies the reason and the name of the button. */
const STEPS: Record<string, string> = {
  data: "Load a market.",
  limits: "Set your limits.",
  rules: "Approve the rules.",
  instrument: "Check the contract.",
  calendar: "Add a calendar.",
  session: "Start a session.",
};

function decided(d: Decision): Pick<Answer, "word" | "reason" | "more" | "danger"> {
  const word = WORDS[d.word];
  // The engine's headline starts with the same word, which is already on screen.
  const reason = d.headline.startsWith(word) ? d.headline.slice(word.length).trim() : d.headline;
  return { word, reason, more: d.reasons.filter((r) => !reason.includes(r)).slice(0, 2), danger: d.word === "blocked" };
}

/** The step that comes next: whatever blocks first, then a session. */
export function nextStep(items: readonly ReadinessItem[]): ReadinessItem | undefined {
  return items.find((i) => i.required && !i.done) ?? items.find((i) => i.id === "session" && !i.done);
}

/** Null while the answer needs something that has not arrived. */
export function answer(status: SystemStatus, session: SessionView | undefined, rows: readonly WatchRow[] | undefined): Answer | null {
  if (status.kill.engaged)
    return { kind: "stopped", word: "Stopped.", reason: "The kill switch is on. No new order is accepted until you release it.", more: status.kill.reason ? [`Reason given: ${status.kill.reason}`] : [], danger: true };

  const meta = status.active_session;
  if (meta) {
    if (!session) return null;
    const waiting = session.proposals.filter((p) => p.status === "pending").length;
    if (waiting > 0)
      return { kind: "proposal", word: "Decide.", reason: waiting === 1 ? "A paper proposal is waiting for your approval." : `${waiting} paper proposals are waiting for your approval.`, more: [] };
    if (meta.status !== "active") {
      const halted = meta.status === "halted";
      return { kind: "over", word: halted ? "Halted." : "Finished.", reason: halted ? (session.blockers[0] ?? "This session stopped by itself.") : "This session has ended. Its trades are in the journal.", more: halted ? session.blockers.slice(1, 3) : [], danger: halted };
    }
    // A blocker is a reason no order could be accepted, so it outranks whatever the chart says.
    if (session.blockers.length > 0 && session.market.decision.word !== "blocked")
      return { kind: "session", word: WORDS.blocked, reason: session.blockers[0]!, more: session.blockers.slice(1, 3), danger: true };
    return { kind: "session", ...decided(session.market.decision) };
  }

  const required = status.readiness.find((i) => i.required && !i.done);
  // Only a live file says something about now. Stored prices end in the past.
  const live = required ? undefined : rows?.find((r) => r.provenance === "live_file");
  if (live) return { kind: "market", ...decided(live.decision) };
  if (!required && !rows) return null;
  const step = nextStep(status.readiness);
  if (step) {
    // The engine names every missing limit. That list belongs in the small print, not in the headline.
    const long = step.id === "limits" && step.detail.length > 90;
    return { kind: "step", word: STEPS[step.id] ?? `${step.label}.`, reason: long ? "Until every risk limit is set, every order is rejected." : step.detail, more: long ? [`${step.detail.split(". ")[0]}.`] : [], step };
  }
  return { kind: "market", word: WORDS.wait, reason: "No session is open.", more: [] };
}
