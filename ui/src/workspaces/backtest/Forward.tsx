import { ArrowsClockwise } from "@phosphor-icons/react/ArrowsClockwise";
import { Eye } from "@phosphor-icons/react/Eye";
import { EyeSlash } from "@phosphor-icons/react/EyeSlash";
import { useMemo, useState } from "react";
import { type ForwardAlert, type ForwardReport, type Instrument, type StrategySpec, useAction, useQuery } from "@/api";
import { Button, CodeBlock, type Column, ConfirmDialog, CopyButton, DataTable, EmptyState, errorText, Field, IconButton, KeyValue, Panel, panelState, Panels, ProvenanceTag, Segmented, Select, StatusWord, TextArea, TextInput, toast } from "@/kit";
import { useCommands } from "@/shell/commands";
import { useDisplayZone } from "@/shell/status";
import { cx } from "@/lib/cx";
import { formatDateTime, formatDuration, formatPrice, MISSING } from "@/lib/format";
import { useStored } from "@/lib/storage";
import { count } from "./words";
import s from "./Forward.module.css";

const KINDS = ["accepted", "duplicate", "stale", "malformed", "rejected"] as const;
type Kind = (typeof KINDS)[number];
const WORD: Record<Kind, string> = { accepted: "Accepted", duplicate: "Duplicate", stale: "Stale", malformed: "Malformed", rejected: "Rejected" };
const MEANING: Record<Kind, string> = {
  accepted: "On time, understood and new",
  duplicate: "Sent more than once, counted once",
  stale: "Arrived too long after its bar closed",
  malformed: "Could not be read as an alert",
  rejected: "Understood, but refused",
};
const wordOf = (status: string) => WORD[status as Kind] ?? status;

/** Alerts from TradingView, written to a paper ledger as they arrive. Nothing here ever becomes an order. */
export function Forward({ instruments }: { instruments: readonly Instrument[] }) {
  const zone = useDisplayZone();
  const report = useQuery("forward.report", {}, { every: 5000 });
  const strategies = useQuery("strategy.list", {});
  const [kind, setKind] = useState<Kind | "all">("all");
  const [chosen, setChosen] = useState<string | null>(null);
  const d = report.data;
  const columns = useMemo<Column<ForwardAlert>[]>(() => {
    const at = (a: ForwardAlert) => instruments.find((i) => i.id === a.instrument_id);
    // An unreadable message is filled in only as far as it could be read.
    const known = (a: ForwardAlert) => a.bar_time > 0 && a.price > 0;
    const price = (a: ForwardAlert, v: number | null | undefined) => (known(a) ? formatPrice(v, at(a)?.price_decimals ?? 2) : MISSING);
    return [
      { key: "arrived", header: "Arrived", width: 160, grow: 0, cell: (a) => <span title={formatDateTime(a.arrived_at, zone, true)}>{formatDateTime(a.arrived_at, zone)}</span>, value: (a) => a.arrived_at },
      { key: "status", header: "Outcome", width: 84, grow: 0, cell: (a) => <span className={cx(a.status !== "accepted" && s.warn)}>{wordOf(a.status)}</span>, value: (a) => a.status },
      { key: "strategy", header: "Strategy", width: 116, grow: 1, cell: (a) => (strategies.data?.find((x) => x.id === a.strategy_id)?.name ?? a.strategy_id) || MISSING, value: (a) => a.strategy_id },
      { key: "market", header: "Market", width: 72, grow: 0, cell: (a) => (at(a)?.symbol ?? a.instrument_id) || MISSING, value: (a) => a.instrument_id },
      { key: "side", header: "Side", width: 52, grow: 0, cell: (a) => (known(a) ? (a.direction === "long" ? "Long" : "Short") : MISSING) },
      { key: "price", header: "Price", numeric: true, width: 76, cell: (a) => price(a, a.price), value: (a) => a.price },
      { key: "fill", header: "Fill", numeric: true, width: 76, cell: (a) => price(a, a.hypothetical_fill), value: (a) => a.hypothetical_fill ?? null },
      { key: "late", header: "Delay", numeric: true, width: 68, cell: (a) => (known(a) ? formatDuration(a.latency_ms) : MISSING), value: (a) => a.latency_ms },
      { key: "why", header: "Why", width: 128, grow: 2, cell: (a) => a.reason },
    ];
  }, [zone, instruments, strategies.data]);

  const state = panelState(report, { failed: "The alert ledger could not be read", lines: 6 });
  if (state || !d) return <Panel state={state ?? { kind: "loading" }} />;
  const rows = kind === "all" ? d.alerts : d.alerts.filter((a) => a.status === kind);
  const total = KINDS.reduce((n, k) => n + d[k], 0);
  const alert = d.alerts.find((a) => a.id === chosen);
  const bad = total - d.accepted;
  return (
    <Panels fill columns="minmax(0, 1fr) 380px">
      <div className={s.ledger}>
        <div className={s.head}>
          <StatusWord
            size="md"
            word={total === 0 ? "No alert has arrived" : `${count(d.accepted, "alert")} accepted`}
            reason={
              total === 0
                ? "A forward test compares the backtest with what the strategy does on prices that did not exist when it was written."
                : bad === 0
                  ? "None was repeated, late or unreadable."
                  : `${count(bad, "other")} arrived and ${bad === 1 ? "was" : "were"} not counted. Each one is listed with its reason.`
            }
          />
          <dl className={cx(s.latency, "num")}>
            <div>
              <dt>Half arrive within</dt>
              <dd>{formatDuration(d.latency_p50_ms)}</dd>
            </div>
            <div>
              <dt>95% within</dt>
              <dd>{formatDuration(d.latency_p95_ms)}</dd>
            </div>
            <div>
              <dt>99% within</dt>
              <dd>{formatDuration(d.latency_p99_ms)}</dd>
            </div>
          </dl>
        </div>
        <div className={s.filter}>
          <div className={s.kinds}>
            <Segmented size="sm" label="Outcome" value={kind} onChange={setKind} options={[{ value: "all", label: `All ${total}` }, ...KINDS.map((k) => ({ value: k, label: `${WORD[k]} ${d[k]}` }))]} />
          </div>
          <span className={s.note}>{total > d.alerts.length && `The latest ${d.alerts.length} of ${total} are listed. `}{kind === "all" ? <ProvenanceTag kind="paper" /> : MEANING[kind]}</span>
        </div>
        <div className={s.table}>
          <DataTable
            fill
            label="Alert ledger"
            columns={columns}
            rows={rows}
            rowKey={(a) => a.id}
            selected={chosen}
            onSelect={(a) => setChosen(a.id === chosen ? null : a.id)}
            initialSort={{ key: "arrived", dir: "desc" }}
            empty={
              kind === "all" ? (
                <EmptyState
                  title="The ledger is empty"
                  reason={d.endpoint ? "Follow the steps to connect a TradingView alert. Every message that reaches Traddy is written here, the broken ones too." : "It stays empty in this copy, because alerts can only reach the Traddy server on your own computer."}
                />
              ) : (
                <EmptyState title={`No ${WORD[kind].toLowerCase()} alert`} reason={`${MEANING[kind]}. None so far.`} action={<Button onClick={() => setKind("all")}>Show all alerts</Button>} />
              )
            }
          />
        </div>
        {alert && (
          <div className={s.detail}>
            <KeyValue
              columns={2}
              items={[
                { label: "Outcome", value: `${wordOf(alert.status)}. ${alert.reason}` },
                { label: "Event id", value: alert.event_id || MISSING },
                { label: "Bar", value: alert.bar_time ? formatDateTime(alert.bar_time, zone) : MISSING },
                { label: "Strategy hash", value: alert.strategy_hash ? alert.strategy_hash.slice(0, 16) : MISSING },
                { label: "Stop", value: formatPrice(alert.stop, instruments.find((i) => i.id === alert.instrument_id)?.price_decimals ?? 2) },
                { label: "Target", value: formatPrice(alert.target, instruments.find((i) => i.id === alert.instrument_id)?.price_decimals ?? 2) },
              ]}
            />
          </div>
        )}
      </div>
      <Connect d={d} instruments={instruments} />
    </Panels>
  );
}

/** The template with the trader's choices in place of its capital-letter blanks. TradingView fills in the braces. */
function fill(template: string, with_: { strategy: StrategySpec | undefined; instrumentId: string; direction: "long" | "short" }): string {
  let text = template;
  if (with_.strategy) text = text.replace("ID OF YOUR STRATEGY", with_.strategy.id).replace("HASH OF YOUR STRATEGY", with_.strategy.hash);
  if (with_.instrumentId) text = text.replace("ID OF THE INSTRUMENT", with_.instrumentId);
  if (with_.direction === "short") text = text.replace('"direction": "long"', '"direction": "short"').replace("-long", "-short");
  return text;
}

function Connect({ d, instruments }: { d: ForwardReport; instruments: readonly Instrument[] }) {
  const rotate = useAction("forward.rotate_secret");
  const write = useAction("forward.ingest");
  const [pasted, setPasted] = useState("");
  const [asking, setAsking] = useState(false);
  const [shown, setShown] = useState(false);
  const [host, setHost] = useStored("backtest.publicAddress", "");
  const strategies = useQuery("strategy.list", {});
  const [strategyId, setStrategyId] = useState("");
  const [instrumentId, setInstrumentId] = useState("");
  const [direction, setDirection] = useState<"long" | "short">("long");
  // The server gives its address on this computer. From outside only its path stays the same.
  const path = d.endpoint?.replace(/^https?:\/\/[^/]+/, "") ?? null;
  const strategy = strategies.data?.find((x) => x.id === strategyId);
  const message = fill(d.template, { strategy, instrumentId, direction });
  const base = host.trim().replace(/\/+$/, "");
  const wrong = base !== "" && !/^https?:\/\/[^\s/]+/.test(base);
  const local = /^https?:\/\/(localhost|127\.|0\.0\.0\.0|10\.|192\.168\.|172\.(1[6-9]|2\d|3[01])\.)/.test(base);
  const full = path && base && !wrong ? `${base}${path}` : null;
  // The last part of the path is the secret.
  const hide = (text: string) => (shown ? text : text.replace(/[^/=]+$/, "••••••••"));
  const bringIn = async () => {
    const a = await write.run({ secret: path?.split("/").pop() ?? "", body: pasted });
    if (!a) return;
    setPasted("");
    toast(`${wordOf(a.status)}. ${a.reason}`, a.status === "accepted" ? "done" : "warn");
  };
  useCommands("Forward test", path ? [{ id: "rotate", label: "Replace the alert secret", run: () => setAsking(true) }] : []);
  return (
    <Panel title="Connect TradingView">
      {path === null ? (
        <div className={s.steps}>
          <p>
            <b>Alerts need the Traddy server.</b> This copy runs entirely inside the browser, and a web page cannot receive messages from outside. Start the Traddy server on your computer and open this page from it.
          </p>
          <h3>The message TradingView will send</h3>
          <CodeBlock title="Alert message" code={message} />
        </div>
      ) : (
        <ol className={s.steps}>
          <li>
            <h3>Give this computer a public address</h3>
            <p>TradingView sends alerts from its own servers, so it can only reach an address on the internet, on port 80 or 443. Traddy listens on this computer alone. A tunnel service gives it an outside address.</p>
            <p className={s.warn}>Publish only the path below, not the whole port. Anyone who can reach the whole port can read everything Traddy holds.</p>
            <Field
              label="Your public address"
              optional
              hint="Kept in this browser, only to build the line below"
              error={wrong ? "Start with https:// and the name your tunnel gave you." : local ? "This address exists only on your own network. TradingView cannot reach it." : null}
            >
              <TextInput value={host} onChange={setHost} placeholder="https://name.example.com" inputMode="url" autoComplete="off" spellCheck={false} />
            </Field>
          </li>
          <li>
            <h3>Paste this as the webhook URL</h3>
            <div className={s.url}>
              <code>{hide(full ?? path)}</code>
              <IconButton size="sm" label={shown ? "Hide the secret" : "Show the secret"} icon={shown ? <EyeSlash weight="light" size={16} /> : <Eye weight="light" size={16} />} onClick={() => setShown(!shown)} />
              <CopyButton text={full ?? path} label={full ? "Copy webhook URL" : "Copy path"} />
            </div>
            <p className={s.note}>{full ? "It holds the secret. Treat it like a password." : "This is only the path. Put your public address in front of it."}</p>
          </li>
          <li>
            <h3>Use this as the alert message</h3>
            <div className={s.choices}>
              <Field label="Strategy">
                <Select value={strategyId} onChange={setStrategyId} options={[{ value: "", label: "Choose one" }, ...(strategies.data ?? []).map((x) => ({ value: x.id, label: x.name }))]} />
              </Field>
              <Field label="Market">
                <Select value={instrumentId} onChange={setInstrumentId} options={[{ value: "", label: "Choose one" }, ...instruments.map((x) => ({ value: x.id, label: x.symbol }))]} />
              </Field>
              <Segmented label="Direction" value={direction} onChange={setDirection} options={[{ value: "long", label: "Long" }, { value: "short", label: "Short" }]} />
            </div>
            <CodeBlock title="Alert message" code={message} />
            <p className={s.note}>{strategy && instrumentId ? "" : "The words in capitals are blanks. Choose a strategy and a market to fill them. "}TradingView fills in the words in double braces. Long and short need an alert each. Set the alert to trigger once per bar close, so it cannot fire on a candle that is still moving.</p>
          </li>
          <li>
            <h3>Or bring a message in by hand</h3>
            <p className={s.note}>Without a public address, paste the message of an alert here as soon as it fires. It is judged like any other, so one that comes too late counts as stale.</p>
            <TextArea code label="Message of the alert" rows={4} value={pasted} onChange={setPasted} />
            <Button busy={write.busy} disabled={!pasted.trim()} onClick={() => void bringIn()}>
              Write it into the ledger
            </Button>
            {write.error && (
              <p className={s.error} role="alert">
                {errorText(write.error)}
              </p>
            )}
          </li>
          <li>
            <h3>If the secret gets out</h3>
            <p className={s.note}>Whoever has it can write false entries into this paper ledger, and nothing more. Replace it, then paste the new URL into your alerts.</p>
            <Button icon={<ArrowsClockwise weight="light" size={16} />} onClick={() => setAsking(true)}>
              Replace secret
            </Button>
            {rotate.error && (
              <p className={s.error} role="alert">
                {errorText(rotate.error)}
              </p>
            )}
          </li>
        </ol>
      )}
      <ConfirmDialog
        open={asking}
        onClose={() => setAsking(false)}
        danger
        busy={rotate.busy}
        title="Replace the alert secret?"
        confirmLabel="Replace secret"
        cancelLabel="Keep the old one"
        onConfirm={() =>
          void rotate.run({}).then((r) => {
            setAsking(false);
            if (r) toast("The secret is replaced. Update the webhook URL in every TradingView alert.", "done");
          })
        }
      >
        <p>Alerts that still use the old address stop arriving at once. You will have to paste the new URL into each of them.</p>
      </ConfirmDialog>
    </Panel>
  );
}
