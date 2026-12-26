import { type Ref, useEffect, useRef, useState } from "react";
import { type Query, useQuery } from "@/api";
import type { Instrument } from "@/api/types/Instrument";
import { Button, type Column, DataTable, errorText, KeyValue, Panel, panelState, SearchInput, Split, Tag } from "@/kit";
import { formatDate } from "@/lib/format";
import { useMedia } from "@/lib/hooks";
import { ContractForm } from "./ContractForm";
import { cash, contractRows } from "./contract";
import s from "./market.module.css";
import { KIND } from "./words";

const COLUMNS: ReadonlyArray<Column<Instrument>> = [
  { key: "symbol", header: "Symbol", width: 84, cell: (i) => <strong>{i.symbol}</strong>, value: (i) => i.symbol },
  { key: "name", header: "Name", width: 210, cell: (i) => <span className={s.name} title={i.name}>{i.name}</span>, value: (i) => i.name },
  { key: "kind", header: "Type", width: 72, cell: (i) => KIND[i.kind], value: (i) => i.kind },
  { key: "value", header: "Step worth", numeric: true, width: 96, cell: (i) => cash(i.tick_value_micros, i), value: (i) => i.tick_value_micros },
  { key: "checked", header: "Numbers", width: 116, cell: (i) => (i.verified_at == null ? <span className={s.dim}>Not confirmed</span> : "Confirmed"), value: (i) => (i.verified_at == null ? 0 : 1) },
];
const NARROW = [COLUMNS[0]!, COLUMNS[2]!, COLUMNS[4]!];

const Checked = ({ instrument: i }: { instrument: Instrument }) => (i.verified_at == null ? <Tag tone="warn">Not confirmed</Tag> : <Tag>Confirmed</Tag>);
const FOUND: Record<string, string> = { ok: "One match.", ambiguous: "More than one.", unknown: "Not known." };

/** How the engine reads a name, asked shortly after typing stops. */
function useResolve(text: string) {
  const [asked, setAsked] = useState("");
  useEffect(() => {
    const t = window.setTimeout(() => setAsked(text.trim()), 200);
    return () => window.clearTimeout(t);
  }, [text]);
  const query = useQuery("instruments.resolve", { query: asked }, { enabled: asked !== "" });
  return text.trim() ? query : null;
}

function Contract({ instrument: i, all, zone, onBack, onSelect }: { instrument: Instrument; all: readonly Instrument[]; zone: string; onBack?: () => void; onSelect: (id: string) => void }) {
  const [editing, setEditing] = useState(false);
  const twins = i.not_equivalent;
  const title = useRef<HTMLHeadingElement>(null);
  // The form is long. Leaving it goes back to the top, for the eye and for the keyboard.
  const leave = () => {
    setEditing(false);
    title.current?.focus();
  };
  // Chosen for good, so that a changing search does not take the form away.
  const edit = () => {
    onSelect(i.id);
    setEditing(true);
  };
  return (
    <div className={s.detail}>
      <header className={s.head}>
        {onBack && (
          <Button size="sm" variant="quiet" onClick={onBack}>
            All instruments
          </Button>
        )}
        <div className={s.headName}>
          <h2 ref={title} tabIndex={-1}>{i.symbol}</h2>
          <Checked instrument={i} />
        </div>
        <p>{i.name}</p>
        {!editing && (
          <>
            <p className={s.lead}>
              {i.verified_at == null
                ? "These are typical numbers, not your broker's. Until you confirm them, treat every money figure for this instrument as an estimate."
                : `You confirmed these numbers on ${formatDate(i.verified_at, zone)}.`}
            </p>
            <div className={s.headActions}>
              <Button variant={i.verified_at == null ? "primary" : "secondary"} onClick={edit}>
                {i.verified_at == null ? "Confirm against my broker" : "Correct the numbers"}
              </Button>
            </div>
          </>
        )}
      </header>
      {editing ? (
        <ContractForm instrument={i} onDone={leave} />
      ) : (
        <Panel title="Contract">
          <KeyValue items={contractRows(i)} />
          {i.note && <p className={s.note}>{i.note}</p>}
        </Panel>
      )}
      {twins.length > 0 && (
        <Panel title="Looks the same, is not">
          <p className={s.dim}>These follow the same thing, but a signal, a size or a stop cannot be carried over from one to the other.</p>
          <ul className={s.twins}>
            {twins.map((t) => {
              const other = all.find((x) => x.id === t.instrument_id);
              return (
                <li key={t.instrument_id}>
                  <button type="button" className={s.link} disabled={!other} onClick={() => onSelect(t.instrument_id)}>
                    {other?.symbol ?? t.instrument_id}
                  </button>
                  <span className={s.dim}>{other && KIND[other.kind]}</span>
                  <p>{t.why}</p>
                </li>
              );
            })}
          </ul>
        </Panel>
      )}
    </div>
  );
}

export function InstrumentsTab({ query, zone, searchRef }: { query: Query<Instrument[]>; zone: string; searchRef: Ref<HTMLInputElement> }) {
  const narrow = useMedia("(max-width: 900px)");
  const [text, setText] = useState("");
  const [picked, setPicked] = useState<string>();
  const found = useResolve(text);
  const all = query.data ?? [];
  // The rows come from the full list, which is the one refreshed after a change.
  const rows = found?.data ? found.data.matches.map((m) => all.find((i) => i.id === m.id) ?? m) : all;
  const instrument = all.find((i) => i.id === picked) ?? (narrow ? undefined : rows[0]);

  const list = (
    <Panel
      title="Instruments"
      count={query.data && rows.length}
      flush
      state={panelState(query, { failed: "The instruments could not be read", lines: 8, isEmpty: (d) => d.length === 0, empty: { title: "No instruments", reason: "The built-in instruments are missing from this installation." } })}
    >
      <div className={s.resolve}>
        <SearchInput ref={searchRef} label="Find an instrument by any name" placeholder="Any name, such as nasdaq or gold" value={text} onChange={setText} />
        <div role="status">
          {found?.error ? (
            <p className={s.loss}>{errorText(found.error)}</p>
          ) : found?.data ? (
            <p>
              <strong>{FOUND[found.data.status] ?? ""}</strong> {found.data.explanation}
            </p>
          ) : (
            <p className={s.dim}>One name can mean several contracts. Type one to see how Traddy reads it.</p>
          )}
        </div>
      </div>
      <DataTable label="Instruments" columns={narrow ? NARROW : COLUMNS} rows={rows} rowKey={(i) => i.id} maxHeight={2000} selected={instrument?.id} onSelect={(i) => setPicked(i.id)} empty="Nothing goes by that name. Try the symbol your broker uses, or the name of the market." />
    </Panel>
  );
  const pane = instrument ? <Contract key={instrument.id} instrument={instrument} all={all} zone={zone} onBack={narrow ? () => setPicked(undefined) : undefined} onSelect={setPicked} /> : null;
  if (narrow) return pane ?? list;
  return (
    <Split id="market-instruments" label="the list of instruments" initial={48} min={30} max={65}>
      {list}
      <div className={s.pane}>{pane}</div>
    </Split>
  );
}
