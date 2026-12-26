import type { Vote } from "@/api";
import s from "./swarm.module.css";

/** One shape per vote, so the bench reads without colour: disc for, ring against, dash abstains, crossed octagon veto. */
export function VoteMark({ vote, size = 14 }: { vote: Vote; size?: number }) {
  return (
    <svg className={vote === "veto" ? s.vetoMark : undefined} width={size} height={size} viewBox="0 0 14 14" fill="none" stroke="currentColor" aria-hidden>
      {vote === "support" && <circle cx="7" cy="7" r="5.5" fill="currentColor" stroke="none" />}
      {vote === "oppose" && <circle cx="7" cy="7" r="4.75" strokeWidth="1.5" />}
      {vote === "abstain" && <path d="M2 7h10" strokeWidth="1.5" />}
      {vote === "veto" && (
        <>
          <path d="M4.7 1.5h4.6l3.2 3.2v4.6l-3.2 3.2H4.7L1.5 9.3V4.7Z" fill="currentColor" stroke="none" />
          <path d="M4.8 4.8l4.4 4.4M9.2 4.8L4.8 9.2" stroke="var(--surface)" strokeWidth="1.4" />
        </>
      )}
    </svg>
  );
}
