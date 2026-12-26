import type { Query } from "@/api";
import type { Position } from "@/api/types/Position";
import type { Proposal } from "@/api/types/Proposal";
import type { SessionView } from "@/api/types/SessionView";
import { Button, type Column, DataTable, Panel, panelState, Progress, ProvenanceTag, Stat } from "@/kit";
import { formatDuration, formatMoney, formatPrice, formatQuantity, formatR } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { isHidden } from "@/lib/session";
import s from "./command.module.css";

const side = (d: Position["direction"]) => (d === "long" ? "Long" : "Short");

function Waiting({ proposal: p, view }: { proposal: Proposal; view: SessionView }) {
  const price = (v: number) => formatPrice(v, view.instrument.price_decimals);
  const left = p.expires_at - view.meta.clock;
  return (
    <div className={s.proposal}>
      <p>
        <strong>
          {side(p.direction)} {formatQuantity(p.qty, 4)} {view.instrument.qty_label} at {price(p.entry)}
        </strong>
        <span className={`${s.dim} num`}>
          Stop {price(p.stop)}, target {price(p.target)}. Risks {formatMoney(p.risk_micros, { currency: view.account.currency })} for {formatR(p.reward_r, 1)}.{" "}
          {left > 0 ? `Expires in ${formatDuration(left)} of market time.` : "It has expired."}
        </span>
      </p>
      <Button variant="secondary" onClick={() => openWith("terminal", { sessionId: view.meta.id })}>
        Review
      </Button>
    </div>
  );
}

/** The open session: its money, its positions and what it waits for. */
export function Desk({ query, active, onStart }: { query: Query<SessionView>; active: boolean; onStart?: () => void }) {
  const v = query.data;
  if (!active)
    return (
      <Panel
        title="Paper session"
        state={{
          kind: "empty",
          title: "No session open",
          reason: "A session is one market, one clock and one simulated account. Its balance, positions and proposals appear here.",
          action: onStart && <Button onClick={onStart}>Start a paper session</Button>,
        }}
      />
    );
  const money = (n: number, plus = false) => formatMoney(n, { currency: v?.account.currency, plus });
  const blind = isHidden(v?.meta);
  const columns: ReadonlyArray<Column<Position>> = [
    { key: "side", header: "Position", width: 128, cell: (p) => `${side(p.direction)} ${formatQuantity(p.qty, 4)} ${v?.instrument.qty_label ?? ""}` },
    { key: "entry", header: "Entry", numeric: true, cell: (p) => formatPrice(p.avg_price, v?.instrument.price_decimals) },
    { key: "stop", header: "Stop", numeric: true, cell: (p) => (p.stop_loss == null ? <span className={s.loss}>None</span> : formatPrice(p.stop_loss, v?.instrument.price_decimals)) },
    { key: "r", header: "Open R", numeric: true, width: 72, cell: (p) => <span className={(p.open_r ?? 0) < 0 ? s.loss : undefined}>{formatR(p.open_r)}</span> },
    { key: "pnl", header: "Open result", numeric: true, width: 96, cell: (p) => <span className={p.unrealized_micros < 0 ? s.loss : undefined}>{money(p.unrealized_micros, true)}</span> },
  ];
  return (
    <Panel
      title="Paper session"
      tag={v && <ProvenanceTag kind={v.meta.provenance} />}
      actions={
        v && (
          <Button size="sm" variant="quiet" onClick={() => openWith("terminal", { sessionId: v.meta.id })}>
            Open the terminal
          </Button>
        )
      }
      state={panelState(query, { failed: "The session could not be read", lines: 4 })}
    >
      {v && (
        <div className={s.desk}>
          <div className={s.deskName}>
            <strong>{v.meta.name || "Paper session"}</strong>
            {v.meta.bars_total != null && !blind && (
              <span className={`${s.dim} num`}>
                {v.meta.bars_done.toLocaleString("en-US")} of {v.meta.bars_total.toLocaleString("en-US")} bars
              </span>
            )}
          </div>
          {v.meta.bars_total != null && !blind && <Progress label="Replay progress" value={v.meta.bars_done / Math.max(1, v.meta.bars_total)} />}
          <div className={s.stats}>
            <Stat size="sm" label="Equity" value={money(v.account.equity_micros)} />
            <Stat size="sm" label="Today" value={money(v.account.day_pnl_micros, true)} loss={v.account.day_pnl_micros < 0} note={`${v.account.trades_today} ${v.account.trades_today === 1 ? "trade" : "trades"}${v.positions.length > 0 ? ", open result counted" : ""}`} />
            <Stat size="sm" label="Open risk" value={money(v.account.open_risk_micros)} note="if every stop is hit" />
            <Stat size="sm" label="Below the peak" value={money(-v.account.drawdown_micros)} loss={v.account.drawdown_micros > 0} note={`${v.account.drawdown_pct.toFixed(1)}%`} />
          </div>
          {v.proposals
            .filter((p) => p.status === "pending")
            .map((p) => (
              <Waiting key={p.id} proposal={p} view={v} />
            ))}
          {v.positions.length > 0 ? (
            <div className={s.bleed}>
              <DataTable label="Open positions" columns={columns} rows={v.positions} rowKey={(p) => p.id} />
            </div>
          ) : (
            <p className={s.dim}>No open position.</p>
          )}
        </div>
      )}
    </Panel>
  );
}
