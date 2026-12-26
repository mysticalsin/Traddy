import type { JudgeOutcome, ReviewerRole, SessionMeta, Vote } from "@/api";

/** Seats keep this order everywhere, so a glance at the bench always reads the same way. */
export const ROLES: readonly ReviewerRole[] = ["bull", "bear", "wave", "fundamental", "confluence", "statistician", "skeptic", "risk"];

export const ROLE: Record<ReviewerRole, { name: string; brief: string }> = {
  bull: { name: "Bull", brief: "Argues for higher prices" },
  bear: { name: "Bear", brief: "Argues for lower prices" },
  wave: { name: "Wave", brief: "Impulse, correction, confirmation" },
  fundamental: { name: "Fundamental", brief: "Calendar and surprises" },
  confluence: { name: "Confluence", brief: "Independent evidence groups" },
  statistician: { name: "Statistician", brief: "Similar past cases" },
  skeptic: { name: "Skeptic", brief: "How this fails" },
  risk: { name: "Risk", brief: "Limits, size and stop" },
};

export const VOTE: Record<Vote, string> = { support: "For", oppose: "Against", abstain: "Abstains", veto: "Veto" };
export const OUTCOME: Record<JudgeOutcome, string> = { proceed: "Proceed", wait: "Wait", reject: "Reject" };

/** A blind practice session hides its market and dates until it ends, so nothing here may name them. */
export const isBlind = (s: SessionMeta | undefined): boolean => Boolean(s?.config.blind && s.status !== "finished");

export const plural = (n: number, one: string, many = `${one}s`) => `${n.toLocaleString("en-US")} ${n === 1 ? one : many}`;
