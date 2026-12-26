import type { ReplayProof } from "@/api";
import { CopyButton } from "@/kit";
import { cx } from "@/lib/cx";
import { count } from "../words";
import s from "./Sessions.module.css";

/** What a rerun of the log found, in words and as the two hashes. */
export function Proof({ proof }: { proof: ReplayProof }) {
  const row = (label: string, hash: string) => (
    <div className={s.hashRow}>
      <dt>{label}</dt>
      <dd className="num">
        {(hash.match(/.{1,8}/g) ?? [hash]).map((part, i) => (
          <span key={i}>{part}</span>
        ))}
        <CopyButton text={hash} label={`Copy the hash of ${label.toLowerCase()}`} />
      </dd>
    </div>
  );
  return (
    <div className={s.proof} role="status">
      <p className={cx(s.proofWord, !proof.equal && s.bad)}>{proof.equal ? "Equal" : "Not equal"}</p>
      <p>
        {proof.equal
          ? `Running ${count(proof.bars, "bar")} and ${count(proof.actions, "action")} again from the log gave exactly this desk.`
          : `Running ${count(proof.bars, "bar")} and ${count(proof.actions, "action")} again from the log gave a different desk. That can happen when Traddy was updated since the session began. Otherwise do not rely on its results, and start a new replay on the same data.`}
      </p>
      <dl className={s.hashes}>
        {row("This desk", proof.live_hash)}
        {row("The rerun", proof.replayed_hash)}
      </dl>
    </div>
  );
}
