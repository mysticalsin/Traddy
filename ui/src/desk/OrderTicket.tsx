import { Crosshair } from "@phosphor-icons/react/Crosshair";
import { X } from "@phosphor-icons/react/X";
import { useEffect, useMemo, useRef, useState } from "react";
import { type OrderRequest, type OrderType, type Side, useQuery } from "@/api";
import { Button, errorText, Field, IconButton, Kbd, NumberInput, Segmented, TextInput, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatMoney, formatPrice, formatQuantity, formatR } from "@/lib/format";
import { useDeskKeys } from "./keys";
import s from "./OrderTicket.module.css";
import { useFollowClock, usePaced } from "./pace";
import { RiskChecks } from "./RiskChecks";
import type { Aim, Desk, Ticket } from "./types";
import { LIMITED_BY, limits } from "./words";

const SIDE: Record<Side, string> = { buy: "Buy", sell: "Sell" };

function newKey(): string {
  const raw = crypto.getRandomValues(new Uint8Array(16));
  return `ui-${Array.from(raw, (b) => b.toString(16).padStart(2, "0")).join("")}`;
}

/** Writes one paper order: side, kind, size from risk, stop and target, with every risk check read before it is sent. */
export function OrderTicket({ desk }: { desk: Desk }) {
  const { view, ticket, readOnly } = desk;

  const open = (side: Side) => {
    if (!view || readOnly) return;
    if (ticket) desk.setTicket({ ...ticket, side, ...(ticket.side === side ? {} : { stop: null, target: null }) });
    else desk.setTicket({ side, kind: "market", qty: null, price: null, stop: null, target: null, followRisk: view.meta.config.risk_pct });
    desk.setAim("stop");
  };
  useDeskKeys(
    readOnly
      ? []
      : [
          { combo: "b", label: "Open a buy ticket", group: "Desk", run: () => open("buy") },
          { combo: "s", label: "Open a sell ticket", group: "Desk", run: () => open("sell") },
        ],
  );

  if (!view) return null;
  if (readOnly) return <p className={s.over}>{view.meta.status === "halted" ? "This session was halted. No order can be placed in it." : "This session is finished. No order can be placed in it."}</p>;
  if (ticket) return <Form desk={desk} ticket={ticket} onSide={open} />;

  const { price, liquidity } = view.market;
  return (
    <div className={s.idle}>
      <div className={cx(s.quote, "num")}>
        <b>{formatPrice(price, view.instrument.price_decimals)}</b>
        <span>{liquidity.spread_ticks == null ? "Spread unknown" : `Spread ${liquidity.spread_ticks} ticks`}</span>
      </div>
      <Button aria-keyshortcuts="b" onClick={() => open("buy")}>
        Buy <Kbd combo="b" />
      </Button>
      <Button aria-keyshortcuts="s" onClick={() => open("sell")}>
        Sell <Kbd combo="s" />
      </Button>
    </div>
  );
}

function Form({ desk, ticket, onSide }: { desk: Desk; ticket: Ticket; onSide: (side: Side) => void }) {
  const view = desk.view!;
  const { instrument: i, account, meta } = view;
  const money = (micros: number | null | undefined) => formatMoney(micros, { currency: account.currency });
  const set = (part: Partial<Ticket>) => desk.setTicket({ ...ticket, ...part });
  const [setup, setSetup] = useState("");
  const [note, setNote] = useState("");
  const box = useRef<HTMLFormElement>(null);

  // The stop is the first thing to decide, so the caret waits there.
  useEffect(() => box.current?.querySelector<HTMLInputElement>("[data-first] input")?.focus(), [ticket.side]);

  const market = ticket.kind === "market";
  const priced = market || ticket.price !== null;

  // Size from risk. It follows the stop until a size is typed by hand.
  const following = ticket.followRisk !== null && ticket.stop !== null && priced;
  const ask = usePaced(JSON.stringify([ticket.side, market ? null : ticket.price, ticket.stop, ticket.followRisk]), 150);
  const [side, entry, stop_loss, risk_pct] = JSON.parse(ask) as [Side, number | null, number | null, number | null];
  const size = useQuery("session.size", { id: meta.id, side, entry, stop_loss: stop_loss ?? 0, risk_pct }, { enabled: following && stop_loss !== null && risk_pct !== null });
  useFollowClock(size.refetch, meta.clock, 500);
  const suggested = following ? size.data?.qty : undefined;
  const latest = useRef(ticket);
  latest.current = ticket;
  useEffect(() => {
    if (suggested !== undefined && latest.current.followRisk !== null && latest.current.qty !== suggested) desk.setTicket({ ...latest.current, qty: suggested });
  }, [suggested]);

  // The gate is asked about exactly the order that would be sent.
  const draft = useMemo<Omit<OrderRequest, "client_key"> | null>(
    () =>
      ticket.qty === null || ticket.qty <= 0 || !priced
        ? null
        : {
            side: ticket.side,
            kind: ticket.kind,
            qty: ticket.qty,
            price: market ? null : ticket.price,
            stop_loss: ticket.stop,
            take_profit: ticket.target,
            expires_bars: null,
            setup: setup.trim() || null,
            note: note.trim() || null,
            proposal_id: null,
          },
    [ticket, priced, market, setup, note],
  );
  const asked = usePaced(JSON.stringify(draft), 200);
  const check = useQuery("session.check", { id: meta.id, order: { client_key: "check", ...(JSON.parse(asked) as Omit<OrderRequest, "client_key">) } }, { enabled: asked !== "null" });
  useFollowClock(check.refetch, meta.clock, 500);
  // While a changed order is being checked the last answer stays, dimmed, so the list does not jump.
  const lastCheck = useRef(check.data);
  if (check.data) lastCheck.current = check.data;
  const decision = draft ? (check.data ?? lastCheck.current) : undefined;
  const settled = check.data !== undefined && asked === JSON.stringify(draft);

  // An order whose answer was lost may have arrived. It is sent again under the same key, which can never fill twice.
  const [attempt, setAttempt] = useState<OrderRequest | null>(null);
  const [refused, setRefused] = useState<string | null>(null);
  const lost = attempt !== null && desk.actionError?.code === "offline";
  useEffect(() => setRefused(null), [draft]);
  const send = async () => {
    if (desk.busy || !(lost || (draft && settled && decision?.allowed))) return;
    const order = lost ? attempt : { client_key: newKey(), ...draft! };
    setAttempt(order);
    const outcome = await desk.order(order);
    if (!outcome) return;
    setAttempt(null);
    if (!outcome.accepted) return setRefused([outcome.message, ...outcome.risk.reasons.filter((r) => r !== outcome.message)].join(" "));
    toast(outcome.duplicate ? "This order had already arrived. It was not placed twice." : outcome.message, "done");
    desk.setTicket(null);
  };
  useDeskKeys([
    { combo: "mod+enter", label: "Send the order in the ticket", group: "Desk", inFields: true, run: () => void send() },
    { combo: "escape", label: "Close the ticket", group: "Desk", inFields: true, run: () => desk.setTicket(null) },
  ]);

  const word = SIDE[ticket.side];
  const at = market ? "at market" : `at ${formatPrice(ticket.price, i.price_decimals)} ${ticket.kind}`;
  const from = market ? view.market.price : ticket.price;
  const reward = from != null && ticket.stop !== null && ticket.target !== null && ticket.stop !== from ? Math.abs(ticket.target - from) / Math.abs(from - ticket.stop) : null;
  const missing = !priced ? `Set the ${ticket.kind} price.` : ticket.qty === null ? (ticket.stop === null ? "Set a stop. The size follows from it." : null) : ticket.qty <= 0 ? "With no size there is nothing to send." : null;
  // The list of checks may be scrolled away, so what stops the order is also said beside the button.
  const stopper = draft && settled && decision && !decision.allowed ? (decision.checks.find((c) => c.status === "fail") ?? decision.checks.find((c) => c.status === "missing"))?.message : undefined;
  const allowed = draft !== null && settled && decision?.allowed === true;

  const priceField = (aim: Aim, label: string, value: number | null, change: (v: number | null) => void, optional?: boolean) => (
    <div className={s.price} data-first={aim === "stop" || undefined}>
      <Field label={label} optional={optional}>
        <NumberInput value={value} onChange={change} step={i.tick_size} min={0} />
      </Field>
      <IconButton
        size="sm"
        label={desk.aim === aim ? "Stop picking on the chart" : `Pick the ${label.toLowerCase()} on the chart`}
        aria-pressed={desk.aim === aim}
        icon={<Crosshair weight={desk.aim === aim ? "bold" : "light"} size={16} aria-hidden />}
        onClick={() => desk.setAim(desk.aim === aim ? null : aim)}
      />
    </div>
  );

  return (
    <form
      ref={box}
      className={s.form}
      aria-label="Order ticket"
      onSubmit={(e) => e.preventDefault()}
    >
      <div className={s.head}>
        <Segmented label="Side" value={ticket.side} onChange={onSide} options={[{ value: "buy", label: "Buy" }, { value: "sell", label: "Sell" }]} />
        <Segmented<OrderType>
          label="Order kind"
          value={ticket.kind}
          onChange={(kind) => {
            set({ kind, price: kind === "market" ? null : (ticket.price ?? view.market.price ?? null) });
            if (kind === "market" && desk.aim === "entry") desk.setAim(null);
          }}
          options={[{ value: "market", label: "Market" }, { value: "limit", label: "Limit" }, { value: "stop", label: "Stop" }]}
        />
        <span className={s.push} />
        <IconButton size="sm" label="Close the ticket" shortcut="escape" icon={<X weight="light" size={16} aria-hidden />} onClick={() => desk.setTicket(null)} />
      </div>

      <div className={s.scroll}>
        <div className={s.grid}>
          {!market && <div className={s.wide}>{priceField("entry", ticket.kind === "limit" ? "Limit price" : "Stop price", ticket.price, (price) => set({ price }))}</div>}
          {priceField("stop", market || ticket.kind === "limit" ? "Stop" : "Protective stop", ticket.stop, (stop) => set({ stop }))}
          {priceField("target", "Target", ticket.target, (target) => set({ target }), true)}
          <Field label="Risk">
            <NumberInput value={ticket.followRisk} onChange={(v) => set({ followRisk: v })} step={0.05} min={0.01} max={100} suffix="%" placeholder="By hand" />
          </Field>
          <Field label="Size">
            <NumberInput value={ticket.qty} onChange={(qty) => set({ qty, followRisk: null })} step={i.qty_step} min={0} max={i.max_qty} suffix={i.qty_label} />
          </Field>
        </div>

        <div className={cx(s.sizing, "num")} aria-live="polite">
          {ticket.followRisk === null ? (
            <Button size="sm" onClick={() => set({ followRisk: meta.config.risk_pct })}>
              Size for {formatQuantity(meta.config.risk_pct)}% risk
            </Button>
          ) : ticket.stop === null ? (
            <span>Set the stop to size this order for {formatQuantity(ticket.followRisk)}% risk.</span>
          ) : size.error ? (
            <span className={s.bad}>{errorText(size.error)}</span>
          ) : size.data ? (
            <>
              <span>
                {size.data.qty > 0
                  ? `Size decided by ${LIMITED_BY[size.data.limited_by] ?? size.data.limited_by}. Stop ${size.data.stop_ticks.toLocaleString("en-US")} ticks away.`
                  : "No size fits."}
              </span>{" "}
              <span>{size.data.note}</span>
              {size.data.qty <= 0 && (
                <>
                  {" "}
                  <button type="button" className={s.link} onClick={limits.open}>
                    {limits.label}
                  </button>
                </>
              )}
            </>
          ) : (
            <span>Working out the size.</span>
          )}
        </div>

        <details className={s.more}>
          <summary>Setup and note</summary>
          <div className={s.grid}>
            <Field label="Setup" optional>
              <TextInput value={setup} onChange={setSetup} />
            </Field>
            <Field label="Note" optional>
              <TextInput value={note} onChange={setNote} />
            </Field>
          </div>
        </details>

        {check.error && draft ? (
          <p className={s.bad} role="alert">
            The risk checks could not run, so nothing can be sent. {errorText(check.error)}{" "}
            <Button size="sm" onClick={check.refetch}>
              Try again
            </Button>
          </p>
        ) : decision ? (
          <div className={s.checks} aria-busy={!settled}>
            <RiskChecks decision={decision} />
          </div>
        ) : (
          <p className={s.hint}>{missing ?? "The risk checks run as soon as the order is complete."}</p>
        )}
      </div>

      <div className={s.foot}>
        {stopper && (
          <p className={s.bad} role="status">
            {stopper}
          </p>
        )}
        {decision && !stopper && (
          <dl className={cx(s.facts, "num")}>
            <div>
              <dt>Risk</dt>
              <dd>
                {money(decision.risk_micros)} <small>1R</small>
              </dd>
            </div>
            <div>
              <dt>Costs</dt>
              <dd>{money(decision.est_cost_micros)}</dd>
            </div>
            <div>
              <dt>Target</dt>
              <dd>{reward === null ? "None" : formatR(reward, 1)}</dd>
            </div>
          </dl>
        )}
        {(refused || lost || (desk.actionError && attempt)) && (
          <p className={s.bad} role="alert">
            {refused ?? (lost ? "The answer was lost, so this order may or may not have arrived. Sending it again cannot place it twice." : errorText(desk.actionError))}
          </p>
        )}
        {lost ? (
          <div className={s.again}>
            <Button variant="primary" busy={desk.busy} onClick={send}>
              Send the same order again
            </Button>
            <Button
              onClick={() => {
                setAttempt(null);
                desk.clearError();
              }}
            >
              Write a new one
            </Button>
          </div>
        ) : (
          <Button variant="primary" size="lg" busy={desk.busy} disabled={!allowed} aria-keyshortcuts="Control+Enter Meta+Enter" onClick={send}>
            {ticket.qty !== null && ticket.qty <= 0
              ? `${word} refused: no size fits`
              : draft && decision && !decision.allowed && settled
              ? `${word} refused: ${firstProblem(decision.checks)}`
              : `${word}${ticket.qty ? ` ${formatQuantity(ticket.qty, 4)}` : ""} ${at}${decision?.risk_micros != null ? `, risk ${money(decision.risk_micros)}` : ""}`}
          </Button>
        )}
      </div>
    </form>
  );
}

function firstProblem(checks: { status: string; label: string }[]): string {
  const bad = checks.filter((c) => c.status === "fail");
  const c = bad[0] ?? checks.find((x) => x.status === "missing");
  const more = checks.filter((x) => x.status !== "pass").length - 1;
  return `${c ? c.label.toLowerCase() : "see the checks"}${more > 0 ? ` and ${more} more` : ""}`;
}
