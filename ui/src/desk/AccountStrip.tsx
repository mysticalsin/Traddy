import { memo, type ReactNode, useMemo } from "react";
import type { AccountState } from "@/api";
import { Sparkline } from "@/charts";
import { cx } from "@/lib/cx";
import { formatMoney, formatPercent } from "@/lib/format";
import { calm } from "./calm";
import s from "./AccountStrip.module.css";
import type { Desk } from "./types";

const Cell = ({ label, value, note, loss, children }: { label: string; value: string; note?: string; loss?: boolean; children?: ReactNode }) => (
  <div className={s.cell}>
    <dt>{label}</dt>
    <dd className={cx(loss && s.loss)}>
      {value}
      {note && <small>{note}</small>}
      {children}
    </dd>
  </div>
);

const Figures = memo(function Figures({ account: a, trail }: { account: AccountState; trail: number[] }) {
  const money = (v: number, plus = false) => formatMoney(v, { currency: a.currency, plus });
  const share = (v: number, of: number) => (of > 0 ? formatPercent(v / of, 2) : undefined);
  return (
    <dl className={cx(s.root, "num")}>
      <Cell label="Balance" value={money(a.balance_micros)} />
      <Cell label="Equity" value={money(a.equity_micros)}>
        {trail.length > 1 && (
          <span className={s.spark}>
            <Sparkline label="Equity over the session" values={trail} />
          </span>
        )}
      </Cell>
      <Cell label="Today" value={money(a.day_pnl_micros, true)} note={`${a.trades_today} trade${a.trades_today === 1 ? "" : "s"}`} loss={a.day_pnl_micros < 0} />
      {/* Risk is an amount at stake, not a loss, so it stays plain. */}
      <Cell label="Open risk" value={money(a.open_risk_micros)} note={share(a.open_risk_micros, a.equity_micros)} />
      <Cell label="Drawdown" value={money(-Math.abs(a.drawdown_micros))} note={formatPercent(a.drawdown_pct / 100, 2)} loss={a.drawdown_micros !== 0} />
    </dl>
  );
});

/** Balance, equity, the day, what is at risk and the drawdown, in one line. */
export const AccountStrip = calm(function AccountStrip({ desk }: { desk: Desk }) {
  const equity = desk.view?.equity;
  const trail = useMemo(() => (equity ?? []).map((p) => p.equity_micros / 1e6), [equity]);
  if (!desk.view) return null;
  return <Figures account={desk.view.account} trail={trail} />;
});
