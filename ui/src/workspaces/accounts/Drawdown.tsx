import { useId } from "react";
import type { DrawdownKind } from "@/api/types/DrawdownKind";
import { cx } from "@/lib/cx";
import s from "./accounts.module.css";
import { KIND_WORD } from "./model";

/** An invented balance over three days, only to show how each floor moves. Last point of a day is its close. */
const DAYS = [
  [0, 6, 2, 9, 5],
  [5, 14, 10, 21, 16],
  [16, 13, 19, 12, 15],
];
const ROOM = 12;
const W = 168;
const H = 72;

/** Where the floor stands at each point, for the drawing only. */
function floorPath(kind: DrawdownKind, stops: boolean): number[] {
  let peak = 0;
  return DAYS.flatMap((day) => {
    const out = day.map((v) => {
      if (kind === "trailing_intraday") peak = Math.max(peak, v);
      const floor = (kind === "static" ? 0 : peak) - ROOM;
      return stops ? Math.min(0, floor) : floor;
    });
    peak = kind === "trailing_end_of_day" ? Math.max(peak, day[day.length - 1] ?? 0) : peak;
    return out;
  });
}

function Sketch({ kind, stops }: { kind: DrawdownKind; stops: boolean }) {
  const balance = DAYS.flat();
  const floor = floorPath(kind, stops);
  const X = (i: number) => 2 + (i / (balance.length - 1)) * (W - 4);
  const Y = (v: number) => 4 + ((24 - v) / 38) * (H - 8);
  const line = balance.map((v, i) => `${i ? "L" : "M"}${X(i)} ${Y(v)}`).join("");
  // The floor jumps, it does not slope.
  const steps = floor.map((v, i) => (i ? `H${X(i)}V${Y(v)}` : `M${X(i)} ${Y(v)}`)).join("");
  return (
    <svg width={W} height={H} viewBox={`0 0 ${W} ${H}`} className={s.sketch} aria-hidden>
      {[4.5, 9.5].map((i) => (
        <line key={i} x1={X(i)} x2={X(i)} y1={2} y2={H - 2} className={s.sketchDay} />
      ))}
      <line x1={2} x2={W - 2} y1={Y(0)} y2={Y(0)} className={s.sketchStart} />
      <path d={line} className={s.sketchBalance} />
      <path d={steps} className={s.sketchFloor} />
    </svg>
  );
}

const TEXT: Record<DrawdownKind, string> = {
  static: "The floor is set on the first day and never moves. Profit gives you more room.",
  trailing_end_of_day: "The floor rises after a day that closes at a new high. Highs during the day do not count.",
  trailing_intraday: "The floor rises with every new high of the account, open profit included. Giving profit back uses up room.",
};

/** The drawdown types as choices, each with its explanation and a drawing. */
export function DrawdownChoice({ value, stops, onChange }: { value: DrawdownKind | null; stops: boolean; onChange: (kind: DrawdownKind | null) => void }) {
  const name = useId();
  return (
    <fieldset className={s.kinds}>
      <legend>How the overall floor moves</legend>
      <div className={s.kindGrid}>
        {(Object.keys(TEXT) as DrawdownKind[]).map((kind) => (
          <label key={kind} className={cx(s.kind, value === kind && s.kindOn)}>
            <span className={s.kindName}>
              <input type="radio" name={name} checked={value === kind} onChange={() => onChange(kind)} />
              {KIND_WORD[kind]}
            </span>
            <Sketch kind={kind} stops={stops && kind !== "static"} />
            <span className={s.kindText}>{TEXT[kind]}</span>
          </label>
        ))}
      </div>
      <div className={s.kindFoot}>
        <label className={s.kindName}>
          <input type="radio" name={name} checked={value === null} onChange={() => onChange(null)} />
          Not known yet
        </label>
        <span>Drawings: solid line, an invented balance over three days; stepped line, the floor; dotted line, the starting balance.</span>
      </div>
    </fieldset>
  );
}
