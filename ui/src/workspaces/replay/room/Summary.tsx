import { useMemo } from "react";
import { type CoachFinding, type SessionView, type Trade, useQuery } from "@/api";
import { EquityChart } from "@/charts";
import { Button, type Column, DataTable, errorText, Panel, Panels, panelState, Stat } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDateTime, formatMoney, formatPercent, formatPrice, formatQuantity, formatR } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useDisplayZone } from "@/shell/status";
import { resultOf } from "../sessions/results";
import { count, isHidden } from "../words";
import s from "./Room.module.css";

const WEIGHT = { bad: 0, warn: 1, info: 2, good: 3 } as const;
const EXITS: Record<Trade["exit_reason"], string> = {
  stop: "Stop",
  target: "Target",
  manual: "Closed by hand",
  time_stop: "Time stop",
  trail: "Trailing stop",
  kill_switch: "Kill switch",
  session_end: "Replay finished",
  reported: "Reported",
};

/** How a finished replay ended: the result, what cost the most, and every trade. */
export function Summary({ view }: { view: SessionView }) {
  const zone = useDisplayZone();
  const { meta, instrument, account, trades, equity } = view;
  const report = useQuery("journal.report", { session_id: meta.id });
  const coach = useQuery("coach.report", { session_id: meta.id });
  const result = resultOf(trades);
  const stats = report.data?.stats;
  const findings = [...(coach.data?.findings ?? [])]
    .filter((f) => f.severity === "bad" || f.severity === "warn")
    .sort((a, b) => WEIGHT[a.severity] - WEIGHT[b.severity] || Math.abs(b.cost_micros ?? 0) - Math.abs(a.cost_micros ?? 0));
  const hidden = isHidden(meta);
  const line = useMemo(() => ({ t: equity.map((p) => p.t), v: equity.map((p) => p.equity_micros / 1_000_000) }), [equity]);

  const columns: Column<Trade>[] = [
    { key: "in", header: "Entered", width: 168, grow: 0, cell: (t) => formatDateTime(t.entry_at, zone), value: (t) => t.entry_at },
    { key: "side", header: "Side", width: 60, grow: 0, cell: (t) => (t.direction === "long" ? "Buy" : "Sell"), value: (t) => t.direction },
    { key: "qty", header: "Size", numeric: true, width: 64, cell: (t) => formatQuantity(t.qty) },
    { key: "from", header: "Entry", numeric: true, width: 88, cell: (t) => formatPrice(t.entry_price, instrument.price_decimals) },
    { key: "to", header: "Exit", numeric: true, width: 88, cell: (t) => formatPrice(t.exit_price, instrument.price_decimals) },
    { key: "why", header: "Closed by", width: 112, cell: (t) => EXITS[t.exit_reason], value: (t) => EXITS[t.exit_reason] },
    { key: "net", header: "Result", numeric: true, width: 100, cell: (t) => <span className={cx(t.net_micros < 0 && s.loss)}>{formatMoney(t.net_micros, { plus: true })}</span>, value: (t) => t.net_micros },
    { key: "r", header: "R", numeric: true, width: 72, cell: (t) => <span className={cx((t.r ?? 0) < 0 && s.loss)}>{formatR(t.r)}</span>, value: (t) => t.r ?? null },
  ];

  return (
    <>
      <div className={s.end}>
        <div className={s.verdict}>
          <strong className={cx(s.net, "num", result.netMicros < 0 && s.loss)}>
            {trades.length === 0 ? "No trades" : result.netMicros < 0 ? `Lost ${formatMoney(-result.netMicros)}` : `Made ${formatMoney(result.netMicros)}`}
          </strong>
          <p className={s.endLine}>
            {trades.length === 0
              ? "The replay ended without a closed trade. Standing aside is a result too."
              : hidden
                ? `${count(trades.length, "trade")} on a hidden market. Dates are moved by whole weeks; times of day are real.`
                : `${count(trades.length, "trade")} on ${instrument.name}, ended at ${formatDateTime(meta.clock, zone)}.`}
          </p>
          {trades.length > 0 && (
            <div className={s.endButtons}>
              <Button variant="primary" onClick={() => openWith("journal", trades.length === 1 ? { tab: "trades", tradeId: trades[0]!.id } : { tab: "trades" })}>
                Review in the journal
              </Button>
            </div>
          )}
        </div>
        {trades.length > 0 && (
          <div className={s.stats}>
            <Stat label="Result in R" value={formatR(result.r)} loss={(result.r ?? 0) < 0} sampleSize={trades.length} provenance="paper" />
            <Stat label="Won" value={stats?.win_rate_pct == null ? "–" : formatPercent(stats.win_rate_pct / 100, 0)} sampleSize={stats?.n} />
            <Stat label="Costs paid" value={formatMoney(stats?.costs_micros)} />
            <Stat label="Deepest drawdown" value={stats ? (stats.max_drawdown_micros ? formatMoney(-Math.abs(stats.max_drawdown_micros)) : "None") : "–"} loss={Boolean(stats?.max_drawdown_micros)} />
            <Stat label="Balance" value={formatMoney(account.balance_micros)} />
          </div>
        )}
      </div>
      {report.error && (
        <p className={s.failed} role="alert">
          The figures of this replay could not be read. {errorText(report.error)}
          <Button size="sm" variant="quiet" onClick={report.refetch}>
            Try again
          </Button>
        </p>
      )}
      {trades.length > 0 && (
        <Panels columns="minmax(0, 1fr) minmax(280px, 372px)">
          <div className={s.column}>
            {line.t.length > 1 && (
              <Panel title="Equity">
                <EquityChart label="Equity in this replay" t={line.t} equity={line.v} timezone={zone} height={260} />
              </Panel>
            )}
            <Panel title="Trades" count={trades.length} flush>
              <DataTable label="Trades in this replay" columns={columns} rows={trades} rowKey={(t) => t.id} onSelect={(t) => openWith("journal", { tab: "trades", tradeId: t.id })} initialSort={{ key: "in", dir: "asc" }} />
            </Panel>
          </div>
          <Panel
            title="What cost the most"
            state={panelState(coach, { failed: "The coach could not read this session" })}
            footer={coach.data?.caveats.length ? <span>{coach.data.caveats.join(" ")}</span> : undefined}
          >
            {findings.length === 0 ? (
              <p className={s.quiet}>No repeated mistake in {count(trades.length, "trade")}.</p>
            ) : (
              <ol className={s.findings}>
                {findings.slice(0, 4).map((f) => (
                  <Finding key={f.id} f={f} />
                ))}
              </ol>
            )}
          </Panel>
        </Panels>
      )}
    </>
  );
}

function Finding({ f }: { f: CoachFinding }) {
  return (
    <li>
      <h3>
        {f.title}
        {f.cost_micros != null && f.cost_micros !== 0 && <span className={cx("num", s.loss)}>{formatMoney(-Math.abs(f.cost_micros))}</span>}
      </h3>
      <p>{f.observed}</p>
      <p className={s.quiet}>{f.inference}</p>
      {f.drill && (
        <Button size="sm" onClick={() => openWith("replay", { tab: "practice", drillKind: f.drill! })}>
          Practise this
        </Button>
      )}
    </li>
  );
}
