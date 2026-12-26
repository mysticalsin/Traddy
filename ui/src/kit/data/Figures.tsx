import { CaretDown } from "@phosphor-icons/react/CaretDown";
import { CaretUp } from "@phosphor-icons/react/CaretUp";
import { Warning } from "@phosphor-icons/react/Warning";
import { WarningOctagon } from "@phosphor-icons/react/WarningOctagon";
import { type CSSProperties, type ReactNode, useId } from "react";
import { cx } from "@/lib/cx";
import { formatPercent } from "@/lib/format";
import s from "./Figures.module.css";
import { type Provenance, ProvenanceTag } from "./Tags";

/** Facts as label and value lines. */
export function KeyValue({ items, columns = 1 }: { items: ReadonlyArray<{ label: string; value: ReactNode }>; columns?: 1 | 2 | 3 }) {
  return (
    <dl className={s.kv} style={{ "--cols": columns } as CSSProperties}>
      {items.map((i) => (
        <div key={i.label} className={s.pair}>
          <dt className={s.key}>{i.label}</dt>
          <dd className={cx(s.val, "num")}>{i.value}</dd>
        </div>
      ))}
    </dl>
  );
}

export interface StatProps {
  label: string;
  /** Already formatted: use lib/format. */
  value: string;
  /** Marks the value as a loss or breach. The text must carry the minus sign or word itself. */
  loss?: boolean;
  /** Change since last time, already formatted, with its direction. */
  delta?: { text: string; direction: "up" | "down"; bad?: boolean };
  /** Required for any statistic: how many observations it rests on. */
  sampleSize?: number;
  provenance?: Provenance;
  note?: ReactNode;
  size?: "sm" | "md" | "lg";
}

/** One figure that matters, with what it rests on. */
export function Stat({ label, value, loss, delta, sampleSize, provenance, note, size = "md" }: StatProps) {
  const Caret = delta?.direction === "up" ? CaretUp : CaretDown;
  return (
    <div className={s.stat}>
      <span className={s.label}>{label}</span>
      <span className={cx(s.value, "num", size !== "md" && s[size], loss && s.loss)}>{value}</span>
      {(delta || sampleSize !== undefined || provenance || note) && (
        <span className={cx(s.notes, "num")}>
          {delta && (
            <span className={cx(s.delta, delta.bad && s.loss)}>
              <Caret weight="fill" size={9} aria-label={delta.direction === "up" ? "Up" : "Down"} />
              {delta.text}
            </span>
          )}
          {sampleSize !== undefined && <span>n = {sampleSize.toLocaleString("en-US")}</span>}
          {note}
          {provenance && <ProvenanceTag kind={provenance} />}
        </span>
      )}
    </div>
  );
}

/** How much of a limit is used. A missing limit reads as unsafe, never as plenty of room. */
export function Meter({
  label,
  used,
  limit,
  format = String,
  warnAt = 0.8,
}: {
  label: string;
  used: number | null;
  limit: number | null;
  format?: (value: number) => string;
  /** Share of the limit at which the reading turns amber. */
  warnAt?: number;
}) {
  const id = useId();
  const known = used !== null && limit !== null && limit > 0;
  const share = known ? used / limit : 0;
  const at = Math.min(1, Math.max(0, share));
  const state = !known ? "unknown" : share >= 1 ? "breach" : share >= warnAt ? "near" : "fine";
  const tone = state === "breach" ? s.danger : state === "fine" ? undefined : s.warn;
  const word =
    state === "breach" ? (share > 1 ? "Limit breached" : "Limit reached") : state === "near" ? `Close to the limit: ${formatPercent(share, 0)} used` : limit === null ? "No limit set" : "Usage unknown";
  return (
    <div
      className={s.meter}
      role="meter"
      aria-labelledby={id}
      aria-valuemin={0}
      aria-valuemax={limit ?? undefined}
      aria-valuenow={used ?? undefined}
      aria-valuetext={known ? `${format(used)} of ${format(limit)}${state === "fine" ? "" : `, ${word}`}` : word}
    >
      <div className={s.meterHead}>
        <span id={id}>{label}</span>
        <span className={cx(s.reading, "num")}>
          <b className={tone}>{used === null ? "–" : format(used)}</b> of {limit === null ? "–" : format(limit)}
        </span>
      </div>
      <div className={cx(s.scale, tone)} aria-hidden>
        <span className={s.ticks}>
          {Array.from({ length: 11 }, (_, i) => (
            <i key={i} />
          ))}
        </span>
        {known && (
          <>
            <span className={s.used} style={{ transform: `scaleX(${at})` }} />
            <span className={s.hand} style={{ transform: `translateX(${at * 100}%)`, "--at": at } as CSSProperties} />
          </>
        )}
      </div>
      {state !== "fine" && (
        <span className={cx(s.word, tone)}>
          {state === "breach" ? <WarningOctagon weight="light" size={14} aria-hidden /> : <Warning weight="light" size={14} aria-hidden />}
          {word}
        </span>
      )}
    </div>
  );
}

/** How far a job is, 0 to 1. Leave `value` out while the length is unknown. */
export function Progress({ label, value }: { label: string; value?: number }) {
  return (
    <div
      className={s.progress}
      role="progressbar"
      aria-label={label}
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={value === undefined ? undefined : Math.round(value * 100)}
    >
      <span className={value === undefined ? s.running : undefined} style={value === undefined ? undefined : { transform: `scaleX(${Math.min(1, Math.max(0, value))})` }} />
    </div>
  );
}
