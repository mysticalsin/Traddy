import { type AdapterInfo, type AdapterStatus, type SystemStatus, useQuery } from "@/api";
import { Button, type Column, DataTable, KeyValue, Panel, panelState, Tag } from "@/kit";
import { MISSING } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { startTour } from "@/tour";
import { ENGINE_PARTS, INTERFACE_PARTS, type Part } from "./licences";
import { Lead } from "./parts";
import s from "./preferences.module.css";

const ADAPTER: Record<AdapterStatus, string> = { working: "Works", not_built: "Not built", prohibited: "Never" };

const PART_COLUMNS: Column<Part>[] = [
  {
    key: "name",
    header: "Name",
    width: 200,
    grow: 1,
    cell: (p) => (
      <a href={p.link} target="_blank" rel="noreferrer">
        {p.name}
      </a>
    ),
  },
  { key: "use", header: "Used for", width: 180, grow: 1, cell: (p) => p.use },
  { key: "version", header: "Version", width: 84, grow: 0, cell: (p) => <span className="num">{p.version}</span> },
  { key: "licence", header: "Licence", width: 200, grow: 0, cell: (p) => p.licence },
];

function Adapter({ a }: { a: AdapterInfo }) {
  return (
    <li className={s.adapter}>
      <div className={s.modelHead}>
        <h3 className={s.settingName}>{a.name}</h3>
        <Tag tone={a.status === "working" ? "strong" : undefined}>{ADAPTER[a.status]}</Tag>
      </div>
      <p className={s.quiet}>{[a.note, a.evidence].filter(Boolean).join(" ")}</p>
      {a.capabilities.length > 0 && <p className={s.quiet}>Can: {a.capabilities.join(", ").replaceAll("_", " ")}.</p>}
    </li>
  );
}

export function About({ status }: { status: SystemStatus | undefined }) {
  const adapters = useQuery("accounts.adapters", {});
  const rank: AdapterStatus[] = ["working", "prohibited", "not_built"];
  return (
    <>
      <Lead
        section="About"
        word="Paper only"
        reason="Every order in Traddy is simulated. No part of it can send, prepare or route an order to a broker, and there is no setting that changes that."
      >
        <Button onClick={() => startTour()}>Take the short tour</Button>
        <Button onClick={() => openWith("terminal", {})}>Open the terminal</Button>
      </Lead>
      <div className={s.panels}>
        <div className={s.pair}>
          <Panel title="What paper only means">
            <ul className={s.points}>
              <li>Fills are worked out from price data with a spread, slippage and a delay. A real market can be kinder or harsher.</li>
              <li>Balances, profits and losses are not money. Good paper results do not promise good real ones.</li>
              <li>Traddy says what its own rules say about a chart. It does not know your situation and gives no financial advice.</li>
            </ul>
          </Panel>
          <Panel title="This version">
            <KeyValue
              items={[
                { label: "Traddy", value: status?.version ?? MISSING },
                { label: "Runs", value: status ? (status.host === "browser" ? "Inside this browser" : "As a program on this computer") : MISSING },
                { label: "Mode", value: status ? (status.mode === "paper" ? "Paper" : status.mode) : MISSING },
                { label: "Engine", value: "Rust, the same code in both versions" },
              ]}
            />
          </Panel>
        </div>
        <Panel title="What Traddy connects to" state={panelState(adapters, { failed: "The list of connections could not be read" })}>
          <ul className={s.adapters}>
            {[...(adapters.data ?? [])]
              .sort((a, b) => rank.indexOf(a.status) - rank.indexOf(b.status))
              .map((a) => (
                <Adapter key={a.id} a={a} />
              ))}
          </ul>
        </Panel>
        <Panel title="Open-source parts in the interface" count={INTERFACE_PARTS.length} flush footer={<ChartNotice />}>
          <DataTable label="Open-source parts in the interface" columns={PART_COLUMNS} rows={INTERFACE_PARTS} rowKey={(p) => p.name} />
        </Panel>
        <Panel title="Open-source parts in the engine" count={ENGINE_PARTS.length} flush footer={<Texts />}>
          <DataTable label="Open-source parts in the engine" columns={PART_COLUMNS} rows={ENGINE_PARTS} rowKey={(p) => p.name} maxHeight={900} />
        </Panel>
      </div>
    </>
  );
}

function Texts() {
  return (
    <span>
      Each licence allows use, change and redistribution as long as its text and copyright notice travel along.{" "}
      <a href="licences.txt" target="_blank" rel="noreferrer">
        Read all the texts
      </a>
      .
    </span>
  );
}

function ChartNotice() {
  return (
    <span>
      Charts are drawn with Lightweight Charts, copyright TradingView, Inc.{" "}
      <a href="https://www.tradingview.com/" target="_blank" rel="noreferrer">
        tradingview.com
      </a>
      . Traddy is not connected with TradingView.
    </span>
  );
}
