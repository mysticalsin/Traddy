import { cx } from "@/lib/cx";
import { formatR } from "@/lib/format";
import s from "./Detail.module.css";

/** How far the trade went each way, in R, and where it closed. */
export function Excursion({ against, favour, result }: { against: number; favour: number; result: number }) {
  const worst = -Math.abs(against);
  const lo = Math.min(worst, result, 0);
  const hi = Math.max(favour, result, 0);
  const at = (v: number) => `${((v - lo) / (hi - lo || 1)) * 100}%`;
  // Labels that would lie on top of each other give way to the sentence above, which has every figure.
  const clear = (a: number, b: number) => Math.abs(a - b) / (hi - lo || 1) > 0.16;
  return (
    <div className="num">
      <p className={s.small}>
        At worst {formatR(worst)}, at best {formatR(favour)}, closed at {formatR(result)}.
      </p>
      <div className={s.reach} aria-hidden style={{ marginTop: 14 }}>
        <i className={s.rail} />
        <i className={cx(s.span, s.against)} style={{ left: at(worst), right: `calc(100% - ${at(0)})` }} />
        <i className={cx(s.span, s.favour)} style={{ left: at(0), right: `calc(100% - ${at(favour)})` }} />
        <i className={s.zeroTick} style={{ left: at(0) }} />
        <i className={s.hand} style={{ left: at(result) }} />
        <span className={cx(s.mark, s.above, result < 0 && s.loss)} style={{ left: at(result) }}>
          Closed {formatR(result)}
        </span>
        {clear(worst, 0) && (
          <span className={cx(s.mark, s.below)} style={{ left: at(worst) }}>
            {formatR(worst)}
          </span>
        )}
        <span className={cx(s.mark, s.below)} style={{ left: at(0) }}>
          Entry
        </span>
        {clear(favour, 0) && (
          <span className={cx(s.mark, s.below)} style={{ left: at(favour) }}>
            {formatR(favour)}
          </span>
        )}
      </div>
    </div>
  );
}
