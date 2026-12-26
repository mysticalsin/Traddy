import { useLayoutEffect, useRef, useState } from "react";
import type { AccountStatus } from "@/api/types/AccountStatus";
import s from "./accounts.module.css";
import { money } from "./model";

/** One scale of money: where the account ends, where today ends, where it stands and where it wants to go. */
export function HeadroomScale({ status: st }: { status: AccountStatus }) {
  const box = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(0);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setW(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
  }, []);

  const now = st.balance_micros;
  const start = st.account.starting_balance_micros;
  const floor = st.floor_micros ?? null;
  const today = st.daily.left_micros == null ? null : now - st.daily.left_micros;
  const goal = st.target.limit_micros == null ? null : start + st.target.limit_micros;
  const marks = [floor, today, now, start, goal].filter((v): v is number => v !== null);
  const lo = Math.min(...marks);
  const hi = Math.max(...marks);
  if (hi === lo) return null;
  const room = (hi - lo) * 0.05;
  const inset = 8;
  const X = (v: number) => inset + ((v - lo + room) / (hi - lo + room * 2)) * (w - inset * 2);
  // The nearer floor ends the day or the account, whichever comes first on the way down.
  const near = Math.max(floor ?? Number.NEGATIVE_INFINITY, today ?? Number.NEGATIVE_INFINITY);
  const y = 58;
  const label = (v: number, name: string, line: number, tone?: "limit") => {
    const x = X(v);
    const anchor = x > w - 130 ? "end" : x < 70 ? "start" : "middle";
    return (
      <text x={anchor === "end" ? Math.min(x + 6, w) : anchor === "start" ? Math.max(0, x - 6) : x} y={line} textAnchor={anchor} className={tone ? s.scaleLimit : s.scaleText}>
        {name} <tspan className={s.scaleValue}>{money(v)}</tspan>
      </text>
    );
  };
  const spoken = [
    `The account stands at ${money(now)}.`,
    today !== null ? `Today ends at ${money(today)}.` : st.policy.daily_loss_micros === 0 ? "There is no daily limit." : "The daily floor is unknown.",
    floor !== null ? `The account ends at ${money(floor)}.` : "The overall floor is unknown.",
    goal !== null ? `The target is ${money(goal)}.` : "",
  ].join(" ");

  return (
    <div ref={box} className={s.scale}>
      {w > 0 && (
        <svg width={w} height={118} role="img" aria-label={spoken}>
          <line x1={inset} x2={w - inset} y1={y} y2={y} className={s.scaleBase} />
          {Array.from({ length: 41 }, (_, i) => {
            const x = inset + ((w - inset * 2) * i) / 40;
            return <line key={i} x1={x} x2={x} y1={y} y2={y + (i % 10 === 0 ? 9 : 5)} className={s.scaleTick} />;
          })}
          {Number.isFinite(near) && <rect x={X(near)} y={y - 5} width={Math.max(0, X(now) - X(near))} height={5} className={s.scaleRoom} />}
          {goal !== null && goal > now && <line x1={X(now)} x2={X(goal)} y1={y - 2.5} y2={y - 2.5} className={s.scaleGoal} />}
          <line x1={X(start)} x2={X(start)} y1={y - 9} y2={y} className={s.scaleTick} />
          {today !== null && (
            <g>
              <line x1={X(today)} x2={X(today)} y1={y - 14} y2={y + 28} className={s.scaleFloor} />
              {label(today, "Today ends", y + 40, "limit")}
            </g>
          )}
          {floor !== null && (
            <g>
              <line x1={X(floor)} x2={X(floor)} y1={y - 14} y2={y + 44} className={s.scaleFloor} />
              {label(floor, "Account ends", y + 57, "limit")}
            </g>
          )}
          {goal !== null && (
            <g>
              <line x1={X(goal)} x2={X(goal)} y1={y - 14} y2={y + 12} className={s.scaleMark} />
              {label(goal, "Target", y + 24)}
            </g>
          )}
          <line x1={X(now)} x2={X(now)} y1={22} y2={y + 9} className={s.scaleHand} />
          <circle cx={X(now)} cy={25} r={5} className={s.scaleDot} />
          {label(now, "Now", 13)}
        </svg>
      )}
    </div>
  );
}
