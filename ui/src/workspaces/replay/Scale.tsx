import type { CSSProperties } from "react";
import s from "./Scale.module.css";

/** A graduated scale with one hand: how much of a replay has been seen. */
export function Scale({ label, value, text }: { label: string; /** 0 to 1. Empty when the length is kept hidden. */ value: number | null; text: string }) {
  const at = value === null ? null : Math.min(1, Math.max(0, value));
  return (
    <div className={s.scale} role="progressbar" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={at === null ? undefined : Math.round(at * 100)} aria-valuetext={text}>
      <span className={s.ticks} aria-hidden>
        {Array.from({ length: 41 }, (_, i) => (
          <i key={i} data-major={i % 10 === 0 || undefined} />
        ))}
      </span>
      {at !== null && (
        <>
          <span className={s.done} style={{ transform: `scaleX(${at})` }} />
          <span className={s.hand} style={{ "--at": at } as CSSProperties} />
        </>
      )}
    </div>
  );
}
