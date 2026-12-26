import { luck, pct } from "./words";
import s from "./NewExperiment.module.css";

const W = 288;
const H = 84;
const MOST = 100;

/** What trying many settings does to the odds: the chance that at least one worthless try still looks good. */
export function Luck({ tries }: { tries: number }) {
  const x = (n: number) => (Math.min(n, MOST) / MOST) * (W - 8) + 4;
  const y = (n: number) => H - 6 - luck(n) * (H - 14);
  const curve = Array.from({ length: MOST }, (_, i) => `${i ? "L" : "M"}${x(i + 1).toFixed(1)} ${y(i + 1).toFixed(1)}`).join("");
  return (
    <div className={s.luck}>
      <p className={s.luckFigure}>
        <b className="num">{pct(luck(tries) * 100)}</b>
        <span>chance that luck alone finds a winner</span>
      </p>
      <svg viewBox={`0 0 ${W} ${H}`} className={s.luckCurve} aria-hidden>
        <line x1="4" x2={W - 4} y1={H - 6} y2={H - 6} className={s.luckAxis} />
        {Array.from({ length: 11 }, (_, i) => (
          <line key={i} x1={x(i * 10)} x2={x(i * 10)} y1={H - 6} y2={H - (i % 5 ? 10 : 14)} className={s.luckAxis} />
        ))}
        <path d={curve} className={s.luckLine} />
        <line x1={x(tries)} x2={x(tries)} y1={H - 6} y2={y(tries)} className={s.luckHand} />
        <circle cx={x(tries)} cy={y(tries)} r="4" className={s.luckDot} />
      </svg>
      <p className={s.note}>
        {tries === 1
          ? "One try, judged at the usual one-in-twenty bar. Every combination you add raises this."
          : `If none of these ${tries} combinations had an edge, this is the chance that at least one would still clear the usual one-in-twenty bar. Neighbouring settings behave alike, so the true odds are somewhat lower. The engine measures them and charges every try to the result.`}
      </p>
    </div>
  );
}
