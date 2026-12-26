# Interface kit

Import everything from `@/kit`. See every component in every state at `#kit`.
Numbers and times come from `@/lib/format`; colours, sizes and durations from `styles/tokens.css`.

## A workspace in one screen

`src/workspaces/<route id>/index.tsx` default-exports a component. The shell finds it by its folder.

```tsx
import { Button, Panel, panelState, Panels, Workspace } from "@/kit";
import { useQuery } from "@/api";

export default function Journal() {
  const trades = useQuery("journal.list", filter);
  return (
    <Workspace title="Journal" subtitle="Every trade, and what it taught" actions={<Button>Add note</Button>}>
      <Panels columns="2fr 1fr">
        <Panel
          title="Trades"
          flush
          state={panelState(trades, {
            failed: "The journal could not be read",
            isEmpty: (d) => d.trades.length === 0,
            empty: { title: "No trades yet", reason: "Trades from a replay are recorded here.", action: <Button variant="primary">Start a replay</Button> },
          })}
        >
          {trades.data && <TradeTable list={trades.data} />}
        </Panel>
        <Panel title="Notes">...</Panel>
      </Panels>
    </Workspace>
  );
}
```

House style, so thirteen workspaces read as one:

- `Workspace` has no padding by default: put `Panels`, a `Split` or one `Panel` straight in it and the lines meet the
  frame. Use `padded` for loose content.
- Panels share hairlines. Never put a panel inside a panel, and never draw a card.
- Losses and breaches use `var(--danger)` with a minus sign or a word. Stale and unverified use `var(--warn)` with a
  word. Gains are plain ink.
- Loose figures get `className="num"`. DataTable, Stat, KeyValue, Meter and the inputs do it themselves.
- Titles use `font-stretch: var(--stretch-title)`, not `--wdth-title`, which is a bare number.
- Icons: `import { Plus } from "@phosphor-icons/react/Plus"`, one path per icon. The shell sets the light cut at 16px.
- Under 860px of workspace width `Panels` and horizontal `Split` stack by themselves. For your own rules use
  `@container workspace (max-width: 860px)`, not a media query.
- `alert`, `confirm` and `prompt` do nothing where this runs. Use `toast`, `ConfirmDialog` and `Dialog`.

## Layout

```tsx
<Workspace title="Replay" subtitle="Practise with the future hidden" toolbar={<Toolbar label="Replay controls">...</Toolbar>}>...</Workspace>

<Panels columns="minmax(0, 2fr) minmax(0, 1fr)">...</Panels>   // rows scroll with the page
<Panels fill columns="1fr 320px" rows="2fr 1fr">...</Panels>   // fills the height, each panel scrolls

<Panel title="Open orders" count={3} tag={<ProvenanceTag kind="paper" />} footer="As of 14:05">...</Panel>
<Panel title="Bars" flush>...</Panel>                           // no padding: tables and charts
<Panel title="Feed" state={{ kind: "stale", asOf: lastBarMs, reason: "The file stopped growing." }}>...</Panel>
<Panel title="Rules" state={{ kind: "loading", lines: 5 }} />   // also "empty" and "error"

<Split id="terminal-main" label="chart" initial={70}>           // exactly two children
  <Panel title="Chart" flush>...</Panel>
  <Panel title="Orders">...</Panel>
</Split>                                                        // direction="vertical" stacks them

<Stack gap={3}>...</Stack>                                      // 1=4px 2=8 3=12 4=16 5=24 6=32
<Row gap={2} wrap justify="space-between">...</Row>
<Divider />
<Divider vertical />

<Tabs label="Report" value={tab} onChange={setTab} items={[{ key: "summary", label: "Summary" }, { key: "trades", label: "Trades", count: 41 }]} />
```

Give `Tabs` children to have it wire the tab panel. Leave them out when it sits in `toolbar`.

## Data

```tsx
const COLUMNS: Column<Trade>[] = [ // outside the component, so rows stay memoised
  { key: "at", header: "Closed", width: 176, grow: 0, cell: (t) => formatDateTime(t.at), value: (t) => t.at },
  { key: "r", header: "R", numeric: true, cell: (t) => formatR(t.r), value: (t) => t.r }, // `value` makes it sortable
  { key: "note", header: "Note", cell: (t) => t.note },
];
<DataTable
  fill
  label="Closed trades"
  columns={COLUMNS}
  rows={trades}
  rowKey={(t) => t.id}
  selected={id}
  onSelect={(t) => setId(t.id)}
  initialSort={{ key: "at", dir: "desc" }}
  footer={{ at: "Total", r: formatR(sum) }}
  empty={<EmptyState title="No trade matches" reason="Try a wider range." />}
/>
```

`fill` takes the parent's height (inside `Split` or `Panels fill`). Without it the table grows to `maxHeight`, 420px.
Every row is one line high. Cells are cut with an ellipsis when they hold plain text.

```tsx
<StatusWord size="lg" word="Wait" reason="The 14:15 candle has not closed." /> // tone="warn" or "danger"
<Stat label="Expectancy per trade" value={formatR(0.18)} sampleSize={124} provenance="paper" />
<Stat label="Drawdown" value={formatMoney(-1_840_000_000)} loss delta={{ text: "2%", direction: "down", bad: true }} />
<Meter label="Daily loss" used={180} limit={500} format={(v) => `$${v}`} /> // a null limit reads "No limit set"
<KeyValue columns={2} items={[{ label: "Entry", value: formatPrice(1.08432, 5) }]} />
<Ledger label="Evidence" rows={[{ group: "Structure", for: "Higher low held" }, { group: "News", against: "Rate decision soon" }]} />
<Timeline label="Wave states" entries={[{ id: 1, time: "14:05", title: "Correction", detail: "50% retraced", current: true }]} />
<DiffView before={v3} after={v4} beforeLabel="Version 3" afterLabel="Version 4" />
<CodeBlock title="rules.yaml" code={text} />
<CopyButton text={text} label="Copy rules" />
<Tag>Draft</Tag>
<Tag tone="warn">Unverified</Tag>
<ProvenanceTag kind="synthetic" /> // takes the engine's Provenance value as it is
<Kbd combo="mod+k" />
<Progress label="Running test" value={0.6} />
<Skeleton width={120} />
```

## Forms

`Field` wires its label, hint and error to the one control inside it. Outside a `Field`, give the control a `label`.

```tsx
<Field label="Risk per trade" hint="Share of equity" error={problem}>
  <NumberInput value={risk} onChange={setRisk} step={0.05} min={0} max={2} suffix="%" />
</Field>
<Field label="Name" optional><TextInput value={name} onChange={setName} /></Field>
<Field label="Firm"><Select value={firm} onChange={setFirm} options={[{ value: "a", label: "Firm A" }]} /></Field>
<Field label="Start"><DateTimeInput value={ms} onChange={setMs} zone="Europe/London" /></Field>
<Field label="Tags"><TagInput value={tags} onChange={setTags} suggestions={known} /></Field>
<Field label="Notes"><TextArea rows={4} value={notes} onChange={setNotes} /></Field>
<Field label="Speed"><Slider min={1} max={20} value={speed} onChange={setSpeed} format={(v) => `${v} bars/s`} /></Field>
<Segmented label="Timeframe" value={tf} onChange={setTf} options={[{ value: "m5", label: "5m" }, { value: "h1", label: "1h" }]} />
<Checkbox label="Skip news" checked={skip} onChange={setSkip} />
<Switch label="Sound on fill" checked={on} onChange={setOn} />
<SearchInput label="Search rules" value={query} onChange={setQuery} />
<FileDrop label="Drop a CSV, or choose a file" accept={[".csv"]} onFiles={([f]) => f && load(f.name, f.content)} />
<Button variant="primary" busy={action.busy} onClick={save}>Save strategy</Button>
<IconButton label="Close trade" icon={<X />} onClick={close} />
```

- `NumberInput` gives `number | null`, and only ever a value inside `min` and `max`.
- `DateTimeInput` gives UTC milliseconds or null, whatever the zone on screen.
- `FileDrop` gives text, or a `Uint8Array` with `as="bytes"`.
- Button variants: primary, secondary (default), quiet, danger. Sizes: sm, md, lg. One primary per view.

## Overlays

```tsx
<Dialog open={open} onClose={close} title="Name this strategy" footer={<Button variant="primary" onClick={save}>Save strategy</Button>}>
  <Field label="Name"><TextInput data-autofocus value={name} onChange={setName} /></Field>
</Dialog>
<ConfirmDialog open={open} onClose={close} onConfirm={discard} danger title="Discard these changes?" confirmLabel="Discard changes">
  <p>The saved version stays as it was.</p>
</ConfirmDialog>
<Drawer open={open} onClose={close} title="Trade 41">...</Drawer>
<ExportDialog open={open} onClose={close} title="Export trades" filename="trades.csv" mime="text/csv" text={toCsv(rows)} />
<Popover label="Filter" trigger={<Button>Filter</Button>}>{(close) => <Button onClick={close}>Apply filter</Button>}</Popover>
<Menu label="Trade actions" trigger={<Button>Actions</Button>} items={[{ label: "Open in replay", onSelect: openReplay }, "divider", { label: "Copy as text", onSelect: copy }]} />
<Tooltip text="Bars close on the minute"><Button>Step</Button></Tooltip>
```

`toast("Rule approved", "done")` reports what just happened. Kinds: info, done, warn, error. A third argument
`{ label: "Undo", run }` adds one action. Warnings and errors stay until dismissed.

## States

`Panel` draws these from its `state`. Use them alone only outside a panel.

```tsx
<EmptyState title="No trades yet" reason="Trades from a replay appear here." action={<Button>Start a replay</Button>} />
<ErrorState title="The file could not be read" detail={errorText(error)} onRetry={refetch} />
<StaleNote asOf={ms} reason="The feed stopped." />
```

## Around the kit

```tsx
import { useCommands } from "@/shell/commands"; // adds to the command palette while mounted
useCommands("Replay", [{ id: "step", label: "Step one bar", combo: "arrowright", run: step }]);

import { useHotkeys } from "@/lib/hotkeys"; // listed in the "?" sheet; ignored in text fields and dialogs
useHotkeys([{ combo: "arrowright", label: "Step one bar", group: "Replay", run: step }]);

import { useDisplayZone } from "@/shell/status"; // the zone chosen in Preferences
import { go } from "@/shell/router"; // go("journal")
import { setTheme, useTheme } from "@/lib/theme"; // "dark" or "light", for charts
import { useStored } from "@/lib/storage"; // useState that survives a reload and never throws
```

Digits, `s`, `m`, `,` and `?` belong to the shell. The newest registration of a key wins, so avoid them.
