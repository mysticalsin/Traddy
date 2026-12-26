import { memo, type ReactNode, useCallback, useEffect, useMemo, useState } from "react";
import type { Fill, Order, Position, SessionEvent, SessionView, Trade } from "@/api";
import { Button, type Column, ConfirmDialog, DataTable, Dialog, EmptyState, errorText, Field, NumberInput, Tabs, Tag } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatDuration, formatMoney, formatPrice, formatQuantity, formatR, formatTime } from "@/lib/format";
import { isHidden } from "@/lib/session";
import { useStored } from "@/lib/storage";
import { calm } from "./calm";
import s from "./Blotter.module.css";
import { useDeskKeys } from "./keys";
import type { Desk } from "./types";
import { isOpen } from "./useDesk";
import { capital, EXIT, ORDER_STATE, ROLE } from "./words";

type Tab = "positions" | "orders" | "fills" | "trades" | "events";
type Editing = { kind: "close" | "edit"; position: Position } | { kind: "edit"; order: Order };

const SIGN: Record<SessionEvent["severity"], string> = { info: "", good: "", warn: "Note", bad: "Problem" };

/** Positions, orders, fills, trades and events of the session, with the actions that belong to each. */
export const Blotter = calm(function Blotter({ desk }: { desk: Desk }) {
  const { view, readOnly, picked, pick } = desk;
  const { zone } = desk;
  const [tab, setTab] = useStored<Tab>("desk:blotter", "positions");
  const [editing, setEdit] = useState<Editing | null>(null);
  const [flattening, setFlat] = useState(false);
  // A dialog starts and ends without the failure of an earlier action.
  const { clearError } = desk;
  const setEditing = useCallback((e: Editing | null) => (clearError(), setEdit(e)), [clearError]);
  const setFlattening = (on: boolean) => (clearError(), setFlat(on));

  const ask = (position: Position | undefined) => position && setEditing({ kind: "close", position });
  useDeskKeys(readOnly ? [] : [{ combo: "x", label: "Close the selected position", group: "Desk", run: () => ask(desk.focus.position) }]);

  // Something picked elsewhere, for example a trade opened from the journal, brings its list forward.
  const trades = view?.trades;
  useEffect(() => {
    if (picked && trades?.some((t) => t.id === picked)) setTab("trades");
  }, [picked, trades === undefined]);

  const decimals = view?.instrument.price_decimals ?? 2;
  const currency = view?.account.currency ?? "USD";
  const blind = isHidden(view?.meta);
  const { cancel } = desk;
  const columns = useMemo(
    () => makeColumns({ decimals, currency, zone, blind, readOnly, cancel: (id) => void cancel(id), edit: setEditing }),
    [decimals, currency, zone, blind, readOnly, cancel, setEditing],
  );

  if (!view) return null;
  const open = view.orders.filter((o) => isOpen(o.state)).length;
  const busyWith = view.positions.length + view.orders.filter((o) => isOpen(o.state) && o.role === "entry").length;

  return (
    <div className={s.root}>
      <h2 className="visually-hidden">Session record</h2>
      <div className={s.head}>
        <Tabs<Tab>
          label="Session record"
          value={tab}
          onChange={setTab}
          items={[
            { key: "positions", label: "Positions", count: view.positions.length },
            { key: "orders", label: "Orders", count: open },
            { key: "fills", label: "Fills", count: view.fills.length },
            { key: "trades", label: "Trades", count: view.trades.length },
            { key: "events", label: "Events", count: view.events.length },
          ]}
        />
        {!readOnly && busyWith > 0 && (
          <span className={s.acts}>
            <Button size="sm" onClick={() => setFlattening(true)}>
              Flatten everything
            </Button>
          </span>
        )}
      </div>
      {!view.reconciliation.ok && (
        <p className={s.broken} role="alert">
          The fills and the positions do not agree. {view.reconciliation.issues.join(" ")}
        </p>
      )}
      <div className={s.body}>
        <Table tab={tab} view={view} columns={columns} picked={picked} pick={pick} />
      </div>
      {editing?.kind === "close" && <CloseDialog desk={desk} position={editing.position} onDone={() => setEditing(null)} />}
      {editing?.kind === "edit" && <EditDialog desk={desk} subject={editing} onDone={() => setEditing(null)} />}
      <ConfirmDialog
        open={flattening}
        onClose={() => setFlattening(false)}
        danger
        busy={desk.busy}
        title="Flatten everything?"
        confirmLabel="Flatten everything"
        onConfirm={async () => {
          if (await desk.flatten()) setFlattening(false);
        }}
      >
        <p>Every waiting order is cancelled and every open position is closed at the next bar.</p>
        <Failure desk={desk} />
      </ConfirmDialog>
    </div>
  );
});

const Failure = ({ desk }: { desk: Desk }) =>
  desk.actionError ? (
    <p className={s.bad} role="alert">
      {errorText(desk.actionError)}
    </p>
  ) : null;

const EMPTY: Record<Tab, [string, string]> = {
  positions: ["No open position", "A position appears here when an order fills. Press B or S to write one."],
  orders: ["No order yet", "Orders you place, and their stops and targets, are listed here with their history."],
  fills: ["No fill yet", "Every simulated fill is listed with its price, slippage and commission."],
  trades: ["No finished trade", "A trade is recorded here when its whole position is closed."],
  events: ["Nothing has happened yet", "Waves, orders, news and risk events are listed here as the clock moves."],
};

/** Only the open list is drawn, and only when its own rows change. */
const Table = memo(
  function Table({ tab, view, columns, picked, pick }: { tab: Tab; view: SessionView; columns: Columns; picked: string | null; pick: (id: string) => void }) {
    const empty = <EmptyState title={EMPTY[tab][0]} reason={view.meta.status !== "active" ? "The session ended without one." : EMPTY[tab][1]} />;
    if (view[tab].length === 0) return <div className={s.none}>{empty}</div>;
    const common = { fill: true, selected: picked } as const;
    switch (tab) {
      case "positions":
        return <DataTable key={tab} label="Open positions" columns={columns.positions} rows={view.positions} rowKey={(r) => r.id} onSelect={(r) => pick(r.id)} {...common} />;
      case "orders":
        return <DataTable key={tab} label="Orders" columns={columns.orders} rows={view.orders} rowKey={(r) => r.id} onSelect={(r) => pick(r.id)} {...common} />;
      case "fills":
        return <DataTable key={tab} label="Fills" columns={columns.fills} rows={view.fills} rowKey={(r) => r.id} initialSort={{ key: "at", dir: "desc" }} fill />;
      case "trades":
        return <DataTable key={tab} label="Finished trades" columns={columns.trades} rows={view.trades} rowKey={(r) => r.id} initialSort={{ key: "at", dir: "desc" }} onSelect={(r) => pick(r.id)} {...common} />;
      case "events":
        return <DataTable key={tab} label="Events" columns={columns.events} rows={view.events} rowKey={(r) => r.seq} fill />;
    }
  },
  (a, b) => a.tab === b.tab && a.columns === b.columns && a.picked === b.picked && a.pick === b.pick && a.view.meta.status === b.view.meta.status && a.view[b.tab] === b.view[b.tab],
);

type Columns = ReturnType<typeof makeColumns>;

function makeColumns(o: {
  decimals: number;
  currency: string;
  zone: string;
  blind: boolean;
  readOnly: boolean;
  cancel: (id: string) => void;
  edit: (e: Editing) => void;
}) {
  const price = (v: number | null | undefined) => formatPrice(v, o.decimals);
  const money = (v: number, plus = true) => formatMoney(v, { currency: o.currency, plus });
  const result = (v: number): ReactNode => <span className={cx(v < 0 && s.bad)}>{money(v)}</span>;
  const r = (v: number | null | undefined): ReactNode => <span className={cx(v != null && v < 0 && s.bad)}>{formatR(v)}</span>;
  // The date is left out in a blind session, and shortened elsewhere: a session rarely spans a year.
  const when = (t: number) => (o.blind ? formatTime(t, o.zone) : `${formatDate(t, o.zone).slice(0, 6)} ${formatTime(t, o.zone)}`);
  const side = (long: boolean) => (long ? "Long" : "Short");
  const WHEN = { width: 104, grow: 0 };
  const acts = (node: ReactNode) => <span className={s.rowActs}>{node}</span>;

  const positions: Column<Position>[] = [
    { key: "side", header: "Side", width: 64, grow: 0, cell: (p) => side(p.direction === "long") },
    { key: "qty", header: "Size", numeric: true, width: 56, cell: (p) => formatQuantity(p.qty, 4) },
    { key: "entry", header: "Entry", numeric: true, width: 84, cell: (p) => price(p.avg_price) },
    { key: "mark", header: "Now", numeric: true, width: 84, cell: (p) => price(p.mark_price) },
    { key: "stop", header: "Stop", numeric: true, width: 84, cell: (p) => (p.stop_loss == null ? <span className={s.bad}>No stop</span> : price(p.stop_loss)) },
    { key: "target", header: "Target", numeric: true, width: 84, cell: (p) => (p.take_profit == null ? "None" : price(p.take_profit)) },
    { key: "open", header: "Open result", numeric: true, width: 96, cell: (p) => result(p.unrealized_micros), value: (p) => p.unrealized_micros },
    { key: "r", header: "R", numeric: true, width: 68, cell: (p) => r(p.open_r), value: (p) => p.open_r ?? null },
    {
      key: "acts",
      header: o.readOnly ? "" : "Actions",
      width: 128,
      grow: 1,
      cell: (p) =>
        o.readOnly
          ? ""
          : acts(
              <>
                <Button size="sm" variant="quiet" aria-label={`Edit stop and target of the ${side(p.direction === "long").toLowerCase()} position`} onClick={() => o.edit({ kind: "edit", position: p })}>
                  Edit
                </Button>
                <Button size="sm" variant="quiet" aria-label={`Close the ${side(p.direction === "long").toLowerCase()} position`} onClick={() => o.edit({ kind: "close", position: p })}>
                  Close
                </Button>
              </>,
            ),
    },
  ];

  const orders: Column<Order>[] = [
    { key: "at", header: "Placed", ...WHEN, cell: (x) => when(x.created_at), value: (x) => x.created_at },
    { key: "what", header: "Order", width: 116, grow: 0, cell: (x) => `${x.role === "entry" ? "" : `${ROLE[x.role]}, `}${x.role === "entry" ? capital(x.side) : x.side} ${x.kind}` },
    { key: "qty", header: "Size", numeric: true, width: 72, cell: (x) => (x.filled_qty > 0 && x.filled_qty < x.qty ? `${formatQuantity(x.filled_qty, 4)}/${formatQuantity(x.qty, 4)}` : formatQuantity(x.qty, 4)) },
    { key: "price", header: "Price", numeric: true, width: 84, cell: (x) => price(x.price ?? x.avg_fill_price) },
    { key: "stop", header: "Stop", numeric: true, width: 84, cell: (x) => price(x.stop_loss) },
    { key: "target", header: "Target", numeric: true, width: 84, cell: (x) => price(x.take_profit) },
    {
      key: "state",
      header: "State",
      width: 130,
      cell: (x) => {
        const text = x.reject_reason ? `${ORDER_STATE[x.state]}: ${x.reject_reason}` : ORDER_STATE[x.state];
        return (
          <span className={cx(s.clip, (x.state === "rejected" || x.state === "unknown") && s.bad)} title={[text, ...x.history.map((h) => `${when(h.at)} ${h.note}`)].join("\n")}>
            {text}
          </span>
        );
      },
    },
    {
      key: "acts",
      header: o.readOnly ? "" : "Actions",
      width: 128,
      grow: 0,
      // A protective stop can be moved but never cancelled, so it is edited through its position.
      cell: (x) =>
        o.readOnly || !isOpen(x.state) || x.role === "stop_loss"
          ? ""
          : acts(
              <>
                {x.role === "entry" && (
                  <Button size="sm" variant="quiet" aria-label={`Edit the ${x.side} ${x.kind} order`} onClick={() => o.edit({ kind: "edit", order: x })}>
                    Edit
                  </Button>
                )}
                <Button size="sm" variant="quiet" aria-label={`Cancel the ${x.role === "entry" ? `${x.side} ${x.kind}` : ROLE[x.role].toLowerCase()} order`} onClick={() => o.cancel(x.id)}>
                  Cancel
                </Button>
              </>,
            ),
    },
  ];

  const fills: Column<Fill>[] = [
    { key: "at", header: "Filled", ...WHEN, cell: (f) => when(f.at), value: (f) => f.at },
    { key: "side", header: "Fill", width: 100, grow: 0, cell: (f) => `${capital(f.side)}, ${ROLE[f.role].toLowerCase()}` },
    { key: "qty", header: "Size", numeric: true, width: 56, cell: (f) => formatQuantity(f.qty, 4) },
    { key: "price", header: "Price", numeric: true, width: 84, cell: (f) => price(f.price) },
    { key: "slip", header: "Slippage", numeric: true, width: 84, cell: (f) => `${f.slippage_ticks} ticks` },
    { key: "spread", header: "Spread", numeric: true, width: 84, cell: (f) => `${f.spread_ticks} ticks` },
    { key: "fee", header: "Commission", numeric: true, width: 92, cell: (f) => money(f.commission_micros, false) },
    { key: "why", header: "How it filled", cell: (f) => <span className={s.clip} title={f.reason}>{f.reason}</span> },
  ];

  const trades: Column<Trade>[] = [
    { key: "at", header: "Closed", ...WHEN, cell: (t) => when(t.exit_at), value: (t) => t.exit_at },
    { key: "side", header: "Side", width: 60, grow: 0, cell: (t) => side(t.direction === "long") },
    { key: "qty", header: "Size", numeric: true, width: 56, cell: (t) => formatQuantity(t.qty, 4) },
    { key: "entry", header: "Entry", numeric: true, width: 84, cell: (t) => price(t.entry_price) },
    { key: "exit", header: "Exit", numeric: true, width: 84, cell: (t) => price(t.exit_price) },
    { key: "net", header: "Net result", numeric: true, width: 96, cell: (t) => result(t.net_micros), value: (t) => t.net_micros },
    { key: "r", header: "R", numeric: true, width: 68, cell: (t) => r(t.r), value: (t) => t.r ?? null },
    { key: "held", header: "Held", numeric: true, width: 72, cell: (t) => formatDuration(t.exit_at - t.entry_at), value: (t) => t.exit_at - t.entry_at },
    { key: "exitWhy", header: "Ended by", cell: (t) => EXIT[t.exit_reason] },
  ];

  const events: Column<SessionEvent>[] = [
    { key: "at", header: "Time", ...WHEN, cell: (e) => when(e.at) },
    { key: "kind", header: "Kind", width: 72, grow: 0, cell: (e) => capital(e.kind) },
    {
      key: "what",
      header: "What happened",
      width: 280,
      cell: (e) => (
        <span className={s.clip} title={`${e.title} ${e.detail}`}>
          {SIGN[e.severity] && <Tag tone={e.severity === "bad" ? "danger" : "warn"}>{SIGN[e.severity]}</Tag>} <b>{e.title}</b> <span className={s.quiet}>{e.detail}</span>
        </span>
      ),
    },
  ];
  return { positions, orders, fills, trades, events };
}

function CloseDialog({ desk, position: p, onDone }: { desk: Desk; position: Position; onDone: () => void }) {
  const { instrument: i, account } = desk.view!;
  const now = desk.view!.positions.find((x) => x.id === p.id) ?? p;
  const [qty, setQty] = useState<number | null>(p.qty);
  const all = qty !== null && qty >= p.qty;
  const go = async () => {
    if (qty && (await desk.close(p.id, all ? undefined : qty))) onDone();
  };
  return (
    <Dialog
      open
      onClose={onDone}
      title={`Close the ${p.direction} position`}
      width={400}
      footer={
        <>
          <Button onClick={onDone}>Keep it open</Button>
          <Button variant="primary" busy={desk.busy} disabled={!qty} data-autofocus onClick={go}>
            {all ? "Close all of it" : `Close ${formatQuantity(qty, 4)}`}
          </Button>
        </>
      }
    >
      <p className={cx(s.lead, "num")}>
        {formatQuantity(now.qty, 4)} {i.qty_label} from {formatPrice(now.avg_price, i.price_decimals)}, now {formatPrice(now.mark_price, i.price_decimals)}. Open result{" "}
        <b className={cx(now.unrealized_micros < 0 && s.bad)}>{formatMoney(now.unrealized_micros, { currency: account.currency, plus: true })}</b>
        {now.open_r != null && `, ${formatR(now.open_r)}`}. It is closed at market when the next bar opens.
      </p>
      <Field label="Size to close">
        <NumberInput value={qty} onChange={setQty} min={i.qty_step} max={p.qty} step={i.qty_step} suffix={i.qty_label} />
      </Field>
      <Failure desk={desk} />
    </Dialog>
  );
}

function EditDialog({ desk, subject, onDone }: { desk: Desk; subject: { position: Position } | { order: Order }; onDone: () => void }) {
  const i = desk.view!.instrument;
  const order = "order" in subject ? subject.order : null;
  const was = "order" in subject ? subject.order : subject.position;
  const [price, setPrice] = useState(order?.price ?? null);
  const [stop, setStop] = useState(was.stop_loss ?? null);
  const [target, setTarget] = useState(was.take_profit ?? null);
  const changed = (order && price !== (order.price ?? null)) || stop !== (was.stop_loss ?? null) || target !== (was.take_profit ?? null);
  const save = async () => {
    // Only what moved is sent; the engine reads an empty value as "leave it".
    const diff = (v: number | null, old: number | null | undefined) => (v !== (old ?? null) ? v : null);
    if (await desk.modify({ target_id: was.id, price: order ? diff(price, order.price) : null, stop_loss: diff(stop, was.stop_loss), take_profit: diff(target, was.take_profit) })) onDone();
  };
  const field = { step: i.tick_size, min: i.tick_size };
  return (
    <Dialog
      open
      onClose={onDone}
      title={order ? `Edit the ${order.side} ${order.kind} order` : "Edit stop and target"}
      width={400}
      footer={
        <>
          <Button onClick={onDone}>Leave as is</Button>
          <Button variant="primary" busy={desk.busy} disabled={!changed} onClick={save}>
            {order ? "Save order" : "Move levels"}
          </Button>
        </>
      }
    >
      <div className={s.fields}>
        {order && order.kind !== "market" && (
          <Field label={order.kind === "limit" ? "Limit price" : "Stop price"}>
            <NumberInput value={price} onChange={(v) => setPrice(v ?? order.price ?? null)} {...field} />
          </Field>
        )}
        <Field label="Protective stop" hint="It can be moved, not removed.">
          <NumberInput value={stop} onChange={(v) => setStop(v ?? was.stop_loss ?? null)} {...field} />
        </Field>
        <Field label="Target" hint={order ? undefined : "To remove a target, cancel its order."}>
          <NumberInput value={target} onChange={(v) => setTarget(v ?? was.take_profit ?? null)} {...field} />
        </Field>
      </div>
      <Failure desk={desk} />
    </Dialog>
  );
}
