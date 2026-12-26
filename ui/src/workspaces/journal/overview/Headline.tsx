import { Warning } from "@phosphor-icons/react/Warning";
import type { JournalReport } from "@/api/types/JournalReport";
import { Panel } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDuration, formatMoney, formatPercent, formatQuantity, formatR, MISSING } from "@/lib/format";
import { domain, Interval } from "../shared";
import { shortDay, trades, whole } from "../words";
import s from "./Overview.module.css";

function Figure({ name, value, loss, children }: { name: string; value: string; loss?: boolean; children?: React.ReactNode }) {
  return (
    <div className={s.figure}>
      <dt>{name}</dt>
      <dd>
        <span className={cx(s.value, "num", loss && s.loss)}>{value}</span>
        <span className={cx(s.small, "num")}>{children}</span>
      </dd>
    </div>
  );
}

/** The one answer first: what was made, whether that is more than luck, and what to doubt about it. */
export function Headline({ report }: { report: JournalReport }) {
  const { stats, daily, warnings } = report;
  const exp = stats.expectancy_r;
  const [from, to] = domain([exp]);
  const traded = daily.filter((d) => d.trades > 0);
  const first = traded[0];
  const last = traded[traded.length - 1];
  const verdict = !exp ? "No trade here has a stop on record, so there is no R." : exp.low > 0 ? "All of it is above zero." : exp.high < 0 ? "All of it is below zero." : "It includes zero, so luck alone could explain this.";
  return (
    <Panel flush>
      <div className={s.headline}>
        <div className={s.net}>
          <h2>Net result</h2>
          <p className={cx(s.big, "num", stats.net_micros < 0 && s.loss)}>{formatMoney(stats.net_micros, { plus: true })}</p>
          <p className={cx(s.small, "num")}>
            {trades(stats.n)}
            {first && last ? `, ${shortDay(first.date)} to ${shortDay(last.date)}` : ""}. {formatMoney(stats.costs_micros)} paid in commission. A trade lasts {formatDuration(stats.avg_hold_ms)} on average.
          </p>
        </div>
        <div className={s.expect}>
          <h2>Average trade</h2>
          <p className={cx(s.mid, "num", (exp?.value ?? 0) < 0 && s.loss)}>
            {formatR(exp?.value)}
            <span className={s.or}>{formatMoney(stats.expectancy_micros, { plus: true })}</span>
          </p>
          {exp && (
            <div className={s.scale}>
              <Interval {...exp} from={from} to={to} />
            </div>
          )}
          <p className={cx(s.small, "num")}>
            {exp && `95% interval ${formatR(exp.low)} to ${formatR(exp.high)}, n = ${whole(exp.n)}. `}
            {verdict}
          </p>
        </div>
        <dl className={s.figures}>
          <Figure name="Win rate" value={stats.win_rate_pct === null || stats.win_rate_pct === undefined ? MISSING : formatPercent(stats.win_rate_pct / 100)}>
            {whole(stats.wins)} of {whole(stats.n)}
          </Figure>
          <Figure name="Profit factor" value={formatQuantity(stats.profit_factor)}>
            {stats.profit_factor ? `n = ${whole(stats.n)}` : "No losses to divide by"}
          </Figure>
          <Figure name="Deepest drawdown" value={formatMoney(-stats.max_drawdown_micros, { decimals: 0 })} loss={stats.max_drawdown_micros > 0}>
            {formatPercent(-stats.max_drawdown_pct / 100)} from the peak
          </Figure>
          <Figure name="Average win" value={formatMoney(stats.avg_win_micros, { decimals: 0, plus: true })}>
            n = {whole(stats.wins)}
          </Figure>
          <Figure name="Average loss" value={formatMoney(stats.avg_loss_micros, { decimals: 0 })} loss={stats.losses > 0}>
            n = {whole(stats.losses)}
          </Figure>
          <Figure name="Losses in a row" value={String(stats.max_consecutive_losses)}>
            the longest run
          </Figure>
        </dl>
      </div>
      {warnings.length > 0 && (
        <ul className={s.warnings} aria-label="Before you trust these figures">
          {warnings.map((w) => (
            <li key={w}>
              <Warning weight="light" size={15} aria-hidden />
              {w}
            </li>
          ))}
        </ul>
      )}
    </Panel>
  );
}
