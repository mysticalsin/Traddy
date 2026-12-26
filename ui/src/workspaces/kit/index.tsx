import { DotsThree } from "@phosphor-icons/react/DotsThree";
import { Plus } from "@phosphor-icons/react/Plus";
import { Trash } from "@phosphor-icons/react/Trash";
import { type ReactNode, useMemo, useState } from "react";
import {
  Button,
  Checkbox,
  CodeBlock,
  type Column,
  ConfirmDialog,
  DataTable,
  DateTimeInput,
  Dialog,
  DiffView,
  Divider,
  Drawer,
  EmptyState,
  ExportDialog,
  Field,
  FileDrop,
  IconButton,
  Kbd,
  KeyValue,
  Ledger,
  Menu,
  Meter,
  NumberInput,
  Panel,
  Panels,
  Popover,
  Progress,
  ProvenanceTag,
  Row,
  SearchInput,
  Segmented,
  Select,
  Slider,
  Split,
  Stack,
  Stat,
  StatusWord,
  Switch,
  Tabs,
  Tag,
  TagInput,
  TextArea,
  TextInput,
  Timeline,
  toast,
  Toolbar,
  Tooltip,
  Workspace,
} from "@/kit";
import { formatDateTime, formatMoney, formatPercent, formatPrice, formatR } from "@/lib/format";

/** Component gallery at #kit. Every figure here is made up to exercise a component, and says so. */
type Section = "data" | "forms" | "states" | "overlays" | "table";

interface Sample {
  id: number;
  at: number;
  side: "Long" | "Short";
  entry: number;
  r: number;
  pnl: number | null;
  note: string;
}
const START = Date.UTC(2026, 0, 5, 8);
const SAMPLES: Sample[] = Array.from({ length: 10_000 }, (_, i) => {
  // A fixed arithmetic pattern: repeatable, and obviously not a market.
  const r = (((i * 37) % 71) - 30) / 20;
  return {
    id: i + 1,
    at: START + i * 900_000,
    side: i % 3 ? "Long" : "Short",
    entry: 1.08 + ((i * 13) % 400) / 100_000,
    r,
    pnl: i % 29 === 7 ? null : Math.round(r * 100_000_000),
    note: ["Second entry", "Range edge", "Late, spread wide", "Opening drive"][i % 4] ?? "",
  };
});

const COLUMNS: Column<Sample>[] = [
  { key: "id", header: "Row", numeric: true, width: 64, cell: (t) => t.id, value: (t) => t.id },
  { key: "at", header: "Opened", width: 176, grow: 0, cell: (t) => formatDateTime(t.at), value: (t) => t.at },
  { key: "side", header: "Side", width: 72, grow: 0, cell: (t) => t.side, value: (t) => t.side },
  { key: "entry", header: "Entry", numeric: true, cell: (t) => formatPrice(t.entry, 5), value: (t) => t.entry },
  { key: "r", header: "R", numeric: true, cell: (t) => <Loss when={t.r < 0}>{formatR(t.r)}</Loss>, value: (t) => t.r },
  { key: "pnl", header: "Net", numeric: true, width: 100, cell: (t) => <Loss when={(t.pnl ?? 0) < 0}>{formatMoney(t.pnl, { plus: true })}</Loss>, value: (t) => t.pnl },
  { key: "note", header: "Note", cell: (t) => t.note },
];

const Loss = ({ when, children }: { when: boolean; children: ReactNode }) => <span style={when ? { color: "var(--danger)" } : undefined}>{children}</span>;

const RULES_A = "name: Range edge\nsession: london\nrisk: 0.5%\nstop: below the last swing\ntarget: 2R\nskip news: 15 minutes\nmax trades: 3\nmanage: none\nreview: weekly";
const RULES_B = "name: Range edge\nsession: london\nrisk: 0.25%\nstop: below the last swing\ntarget: 2R\nskip news: 30 minutes\nmax trades: 3\nmanage: none\nreview: weekly\nclose: before 17:00";

function DataSection() {
  return (
    <Panels columns="minmax(0, 1.4fr) minmax(0, 1fr)">
      <Panel title="StatusWord" tag={<ProvenanceTag kind="synthetic" />}>
        <Stack gap={5}>
          <StatusWord size="lg" word="Wait" reason="The range has not closed. The next check is when the 14:15 candle closes." />
          <Row gap={6} wrap align="flex-start">
            <StatusWord size="sm" word="Paper proposal" reason="Two groups agree." />
            <StatusWord size="sm" tone="warn" word="Stale" reason="No bar for 12 minutes." />
            <StatusWord size="sm" tone="danger" word="Rejected" reason="Daily loss limit reached." />
          </Row>
        </Stack>
      </Panel>
      <Panel title="Timeline">
        <Timeline
          label="Example of wave states"
          entries={[
            { id: 1, time: "13:05", title: "Unknown", detail: "Not enough closed bars" },
            { id: 2, time: "13:40", title: "Impulse", detail: "Swing confirmed on the third bar" },
            { id: 3, time: "14:05", title: "Correction", detail: "Retraced 50%, still inside the zone", current: true },
            { id: 4, time: "Next", title: "Trigger", detail: "Needs a close above the last high", future: true },
          ]}
        />
      </Panel>
      <Panel title="Stat" tag={<ProvenanceTag kind="synthetic" />}>
        <Row gap={6} wrap align="flex-start">
          <Stat size="lg" label="Expectancy per trade" value={formatR(0.18)} sampleSize={124} provenance="synthetic" />
          <Stat label="Win rate" value={formatPercent(0.413)} sampleSize={124} delta={{ text: "2.1 points", direction: "up" }} />
          <Stat label="Worst drawdown" value={formatMoney(-1_840_000_000)} loss note="12 Mar to 02 Apr" />
          <Stat size="sm" label="Today" value={formatMoney(-212_500_000)} loss delta={{ text: "Below yesterday", direction: "down", bad: true }} />
        </Row>
      </Panel>
      <Panel title="Meter">
        <Stack gap={3}>
          <Meter label="Daily loss" used={180} limit={500} format={(v) => `$${v}`} />
          <Meter label="Open risk" used={0.88} limit={1} format={(v) => `${v.toFixed(2)}%`} />
          <Meter label="Total loss" used={2100} limit={2000} format={(v) => `$${v.toLocaleString("en-US")}`} />
          <Meter label="Trades today" used={2} limit={null} />
        </Stack>
      </Panel>
      <Panel title="Ledger" count={4}>
        <Ledger
          label="Example evidence"
          rows={[
            { group: "Structure", for: "Higher low held on 15m" },
            { group: "Volatility", for: "Range 1.2 times average", against: "Spread wider than usual" },
            { group: "News", against: "Rate decision in 40 minutes" },
            { group: "Session", for: "London and New York overlap" },
          ]}
        />
      </Panel>
      <Panel title="KeyValue">
        <KeyValue
          items={[
            { label: "Instrument", value: "EURUSD" },
            { label: "Entry", value: formatPrice(1.08432, 5) },
            { label: "Stop", value: formatPrice(1.08212, 5) },
            { label: "Size", value: "0.45 lots" },
            { label: "Source", value: <ProvenanceTag kind="paper" /> },
          ]}
        />
      </Panel>
      <Panel title="DiffView">
        <DiffView before={RULES_A} after={RULES_B} beforeLabel="Version 3" afterLabel="Version 4" />
      </Panel>
      <Panel title="CodeBlock">
        <CodeBlock title="rules.yaml" code={RULES_A} />
      </Panel>
      <Panel title="Tags and key caps">
        <Stack>
          <Row wrap>
            <ProvenanceTag kind="synthetic" />
            <ProvenanceTag kind="imported" />
            <ProvenanceTag kind="live_file" />
            <ProvenanceTag kind="paper" />
            <ProvenanceTag kind="reported" />
          </Row>
          <Row wrap>
            <Tag>Draft</Tag>
            <Tag tone="strong">Approved</Tag>
            <Tag tone="warn">Unverified</Tag>
            <Tag tone="danger">Breached</Tag>
            <Divider vertical />
            <Kbd combo="mod+k" />
            <Kbd combo="shift+arrowup" />
            <Kbd combo="?" />
          </Row>
        </Stack>
      </Panel>
      <Panel title="Progress">
        <Stack gap={5}>
          <Progress label="Example job, 62%" value={0.62} />
          <Progress label="Example job of unknown length" />
        </Stack>
      </Panel>
    </Panels>
  );
}

function FormsSection() {
  const [name, setName] = useState("Range edge");
  const [risk, setRisk] = useState<number | null>(0.5);
  const [firm, setFirm] = useState<"a" | "b" | "c" | null>(null);
  const [tf, setTf] = useState<"m5" | "m15" | "h1">("m15");
  const [ticked, setTicked] = useState(true);
  const [on, setOn] = useState(true);
  const [speed, setSpeed] = useState(4);
  const [when, setWhen] = useState<number | null>(Date.UTC(2026, 6, 1, 13, 30));
  const [tags, setTags] = useState(["london", "second entry"]);
  const [find, setFind] = useState("swing");
  const [notes, setNotes] = useState("Waited for the close. Entered one bar late.");
  const [read, setRead] = useState("");
  return (
    <Panels columns="repeat(2, minmax(0, 1fr))">
      <Panel title="Button">
        <Stack>
          <Row wrap>
            <Button variant="primary">Approve rule</Button>
            <Button icon={<Plus size={16} />}>Add condition</Button>
            <Button variant="quiet">Cancel</Button>
            <Button variant="danger">Cancel order</Button>
          </Row>
          <Row wrap>
            <Button variant="primary" busy>
              Running test
            </Button>
            <Button busy>Loading data</Button>
            <Button disabled>Approve rule</Button>
            <Button variant="primary" disabled>
              Run test
            </Button>
          </Row>
          <Row wrap>
            <Button size="sm">Small</Button>
            <Button>Medium</Button>
            <Button size="lg" variant="primary">
              Large
            </Button>
            <IconButton label="Add" icon={<Plus size={16} />} />
            <IconButton label="Delete" variant="secondary" icon={<Trash size={16} />} />
            <IconButton size="sm" label="Add, small" icon={<Plus size={14} />} />
          </Row>
        </Stack>
      </Panel>
      <Panel title="Choices">
        <Stack gap={4}>
          <Row wrap gap={4}>
            <Segmented
              label="Timeframe"
              value={tf}
              onChange={setTf}
              options={[
                { value: "m5", label: "5m" },
                { value: "m15", label: "15m" },
                { value: "h1", label: "1h" },
              ]}
            />
            <Segmented
              size="sm"
              label="Timeframe, small"
              value={tf}
              onChange={setTf}
              options={[
                { value: "m5", label: "5m" },
                { value: "m15", label: "15m" },
                { value: "h1", label: "1h", disabled: true },
              ]}
            />
          </Row>
          <Row gap={6} wrap align="flex-start">
            <Stack>
              <Checkbox checked={ticked} onChange={setTicked} label="Skip high-impact news" hint="From 15 minutes before to 15 after" />
              <Checkbox checked={false} mixed onChange={() => setTicked(true)} label="All sessions" />
              <Checkbox checked={false} onChange={setTicked} disabled label="Weekends" />
            </Stack>
            <Stack>
              <Switch checked={on} onChange={setOn} label="Sound on fill" />
              <Switch checked={false} onChange={setOn} label="Blind mode" hint="Hides the instrument and the dates" />
              <Switch checked disabled onChange={setOn} label="Paper only" />
            </Stack>
          </Row>
          <Field label="Replay speed">
            <Slider min={1} max={20} value={speed} onChange={setSpeed} format={(v) => `${v} bars/s`} />
          </Field>
        </Stack>
      </Panel>
      <Panel title="Fields">
        <Stack gap={4}>
          <Field label="Name">
            <TextInput value={name} onChange={setName} />
          </Field>
          <Field label="Risk per trade" hint="Arrow keys step by 0.05, with Shift by 0.5">
            <NumberInput value={risk} onChange={setRisk} step={0.05} min={0} max={2} suffix="%" />
          </Field>
          <Field label="Stop distance" error="Enter a stop. Orders without one are refused.">
            <NumberInput value={null} onChange={setRisk} suffix="points" />
          </Field>
          <Field label="Firm">
            <Select
              value={firm}
              onChange={setFirm}
              placeholder="Choose a firm"
              options={[
                { value: "a", label: "Example firm A" },
                { value: "b", label: "Example firm B" },
                { value: "c", label: "Example firm C, retired", disabled: true },
              ]}
            />
          </Field>
          <Field label="Locked field">
            <TextInput value="Set by the firm" onChange={setName} disabled />
          </Field>
        </Stack>
      </Panel>
      <Panel title="More fields">
        <Stack gap={4}>
          <Field label="Start of the test" hint="Typed as London time">
            <DateTimeInput value={when} onChange={setWhen} zone="Europe/London" />
          </Field>
          <Field label="Tags" optional>
            <TagInput value={tags} onChange={setTags} suggestions={["asia", "late"]} />
          </Field>
          <SearchInput label="Search rules" placeholder="Search rules" value={find} onChange={setFind} />
          <Field label="What happened">
            <TextArea value={notes} onChange={setNotes} rows={3} />
          </Field>
          <FileDrop
            label="Drop a CSV of candles, or choose a file"
            hint={read || "Time, open, high, low, close. Up to 50 MB."}
            accept={[".csv", ".txt"]}
            onFiles={(f) => setRead(`${f[0]?.content.split("\n").length ?? 0} lines`)}
          />
        </Stack>
      </Panel>
    </Panels>
  );
}

function StatesSection() {
  return (
    <Panels columns="repeat(2, minmax(0, 1fr))">
      <Panel title="Loading" state={{ kind: "loading", lines: 5 }} />
      <Panel
        title="Empty"
        state={{
          kind: "empty",
          title: "No trades yet",
          reason: "Trades you take in a replay or live file session are recorded here by themselves.",
          action: <Button variant="primary">Start a replay</Button>,
        }}
      />
      <Panel
        title="Error"
        state={{
          kind: "error",
          title: "The journal could not be read",
          detail: "The database file is locked by another program. Close it, then try again.",
          onRetry: () => toast("Tried again", "done"),
        }}
      />
      <Panel title="Stale" state={{ kind: "stale", asOf: START, reason: "The source file has stopped growing." }} footer="The body stays readable under the note.">
        <KeyValue
          items={[
            { label: "Last price", value: formatPrice(1.08432) },
            { label: "Spread", value: "0.8 pips" },
          ]}
        />
      </Panel>
    </Panels>
  );
}

function OverlaysSection() {
  const [open, setOpen] = useState<"dialog" | "confirm" | "drawer" | "nested" | "export" | null>(null);
  const [text, setText] = useState("");
  const close = () => setOpen(null);
  return (
    <Panels columns="repeat(2, minmax(0, 1fr))">
      <Panel title="Dialogs">
        <Row wrap>
          <Button onClick={() => setOpen("dialog")}>Open dialog</Button>
          <Button variant="danger" onClick={() => setOpen("confirm")}>
            Delete strategy
          </Button>
          <Button onClick={() => setOpen("drawer")}>Open drawer</Button>
          <Button onClick={() => setOpen("export")}>Export rules</Button>
        </Row>
      </Panel>
      <Panel title="Anchored">
        <Row wrap>
          <Popover label="Filter" trigger={<Button>Filter</Button>}>
            <Stack>
              <Field label="Smallest R">
                <NumberInput value={1} onChange={() => {}} step={0.5} />
              </Field>
              <Checkbox checked onChange={() => {}} label="Only reviewed trades" />
            </Stack>
          </Popover>
          <Menu
            label="Trade actions"
            side="bottom-start"
            trigger={<IconButton label="Trade actions" variant="secondary" icon={<DotsThree size={18} />} />}
            items={[
              { label: "Open in replay", hint: "R", onSelect: () => toast("Opened in replay") },
              { label: "Copy as text", onSelect: () => toast("Copied", "done") },
              { label: "Send to broker", disabled: true, onSelect: () => {} },
              "divider",
              { label: "Delete trade", danger: true, icon: <Trash size={16} />, onSelect: () => toast("Trade deleted", "info", { label: "Undo", run: () => toast("Trade restored", "done") }) },
            ]}
          />
          <Tooltip text="Bars close at the end of the minute" shortcut="mod+k">
            <Button>Hover or focus me</Button>
          </Tooltip>
        </Row>
      </Panel>
      <Panel title="Toasts">
        <Row wrap>
          <Button onClick={() => toast("Replay moved to 14:15")}>Info</Button>
          <Button onClick={() => toast("Rule approved", "done")}>Done</Button>
          <Button onClick={() => toast("Spread is three times its average", "warn")}>Warning</Button>
          <Button onClick={() => toast("The file could not be read. Check that it is a CSV and try again.", "error")}>Error</Button>
        </Row>
      </Panel>
      <Dialog
        open={open === "dialog" || open === "nested"}
        onClose={close}
        title="Name this strategy"
        footer={
          <>
            <Button onClick={() => setOpen("nested")}>Discard</Button>
            <Button variant="primary" onClick={close}>
              Save strategy
            </Button>
          </>
        }
      >
        <Field label="Name" hint="Shown in reports and in the journal">
          <TextInput data-autofocus value={text} onChange={setText} />
        </Field>
      </Dialog>
      <ConfirmDialog
        open={open === "confirm" || open === "nested"}
        onClose={() => setOpen(open === "nested" ? "dialog" : null)}
        onConfirm={close}
        danger
        title={open === "nested" ? "Discard this name?" : "Delete Range edge?"}
        confirmLabel={open === "nested" ? "Discard name" : "Delete strategy"}
      >
        <p>Its three versions and their test reports go with it. The trades it produced stay in the journal.</p>
      </ConfirmDialog>
      <Drawer open={open === "drawer"} onClose={close} title="Trade 41" footer={<Button onClick={close}>Close trade</Button>}>
        <KeyValue
          items={[
            { label: "Entry", value: formatPrice(1.08432) },
            { label: "Exit", value: formatPrice(1.08212) },
            { label: "Result", value: formatR(-1) },
          ]}
        />
      </Drawer>
      <ExportDialog open={open === "export"} onClose={close} title="Export rules" filename="rules.yaml" text={RULES_A} />
    </Panels>
  );
}

function TableSection() {
  const [selected, setSelected] = useState<number | null>(3);
  const [find, setFind] = useState("");
  const rows = useMemo(() => SAMPLES.filter((t) => t.note.toLowerCase().includes(find.toLowerCase())), [find]);
  const hit = SAMPLES.find((t) => t.id === selected);
  const total = rows.reduce((sum, t) => sum + (t.pnl ?? 0), 0);
  return (
    <Split id="kit" label="the example table" initial={68} min={30} max={85}>
      <Panel title="DataTable" count={rows.length} tag={<ProvenanceTag kind="synthetic" />} flush actions={<SearchInput label="Search notes" placeholder="Search notes" value={find} onChange={setFind} />}>
        <DataTable
          fill
          label="Example rows"
          columns={COLUMNS}
          rows={rows}
          rowKey={(t) => t.id}
          selected={selected}
          onSelect={(t) => setSelected(t.id)}
          footer={{ at: "Total", pnl: <Loss when={total < 0}>{formatMoney(total, { decimals: 0, plus: true })}</Loss> }}
          empty={<EmptyState title="No row matches" reason={`No note contains "${find}".`} action={<Button onClick={() => setFind("")}>Clear search</Button>} />}
        />
      </Panel>
      <Panel title="Selected row">
        {hit ? (
          <KeyValue
            items={[
              { label: "Row", value: hit.id },
              { label: "Opened", value: formatDateTime(hit.at) },
              { label: "Result", value: formatR(hit.r) },
            ]}
          />
        ) : (
          <EmptyState title="Nothing selected" reason="Choose a row on the left." />
        )}
      </Panel>
    </Split>
  );
}

export default function KitGallery() {
  const [section, setSection] = useState<Section>("data");
  const [broken, setBroken] = useState(false);
  if (broken) throw new Error("This crash was asked for from the gallery");
  return (
    <Workspace
      title="Interface kit"
      subtitle="Every component in every state"
      actions={<Button onClick={() => setBroken(true)}>Crash this workspace</Button>}
      toolbar={
        <Tabs
          label="Component groups"
          value={section}
          onChange={setSection}
          items={[
            { key: "data", label: "Data" },
            { key: "table", label: "Table", count: SAMPLES.length },
            { key: "forms", label: "Forms" },
            { key: "states", label: "States" },
            { key: "overlays", label: "Overlays" },
          ]}
        />
      }
    >
      {section === "data" && <DataSection />}
      {section === "table" && <TableSection />}
      {section === "forms" && <FormsSection />}
      {section === "states" && <StatesSection />}
      {section === "overlays" && <OverlaysSection />}
      {section !== "table" && (
        <Toolbar label="About this page">
          <span style={{ color: "var(--ink-2)" }}>All figures on this page are made up to exercise the components.</span>
        </Toolbar>
      )}
    </Workspace>
  );
}
