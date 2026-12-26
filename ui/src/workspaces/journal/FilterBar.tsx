import { CaretDown } from "@phosphor-icons/react/CaretDown";
import { SlidersHorizontal } from "@phosphor-icons/react/SlidersHorizontal";
import { X } from "@phosphor-icons/react/X";
import { type ReactNode, type Ref, useEffect, useId, useRef, useState } from "react";
import type { Direction } from "@/api/types/Direction";
import type { Outcome } from "@/api/types/Outcome";
import type { SessionName } from "@/api/types/SessionName";
import type { TradeSource } from "@/api/types/TradeSource";
import { Button, Checkbox, Field, Popover, SearchInput, TextInput } from "@/kit";
import { cx } from "@/lib/cx";
import s from "./FilterBar.module.css";
import { isFiltered, NONE, type Period, type Preset } from "./model";
import { useJournal } from "./shared";
import { OUTCOME, PERIOD, SESSION, shortDay, SIDE, SOURCE } from "./words";

const keys = <K extends string>(o: Record<K, string>) => Object.keys(o) as K[];

/** One question of the filter. Closed it is a word; answered it becomes a chip that shows the answer and can be removed. */
function Facet({ name, answer, onClear, children }: { name: string; answer: string | null; onClear: () => void; children: ReactNode | ((close: () => void) => ReactNode) }) {
  return (
    <span className={cx(s.facet, answer !== null && s.on)}>
      <Popover
        label={`Filter by ${name.toLowerCase()}`}
        width={264}
        trigger={
          <button type="button" className={s.open} aria-label={answer === null ? `${name}: any` : `${name}: ${answer}`}>
            <span className={s.name}>{name}</span>
            {answer === null ? <CaretDown weight="light" size={12} aria-hidden /> : <span className={s.answer}>{answer}</span>}
          </button>
        }
      >
        {children}
      </Popover>
      {answer !== null && (
        <button type="button" className={s.remove} aria-label={`Remove the ${name.toLowerCase()} filter`} onClick={onClear}>
          <X weight="light" size={13} aria-hidden />
        </button>
      )}
    </span>
  );
}

interface Choice<K extends string> {
  value: K;
  label: string;
}

function Many<K extends string>({ name, plural, value, options, onChange }: { name: string; plural: string; value: readonly K[]; options: ReadonlyArray<Choice<K>>; onChange: (v: K[]) => void }) {
  const [query, setQuery] = useState("");
  const label = (k: K) => options.find((o) => o.value === k)?.label ?? k;
  // A remembered answer stays in the list, even when no trade has it any more.
  const all = [...options, ...value.filter((k) => !options.some((o) => o.value === k)).map((k) => ({ value: k, label: k }))];
  const shown = all.filter((o) => o.label.toLowerCase().includes(query.trim().toLowerCase()));
  const answer = value.length === 0 ? null : value.length <= 2 ? value.map(label).join(", ") : `${value.length} ${plural}`;
  return (
    <Facet name={name} answer={answer} onClear={() => onChange([])}>
      {all.length > 9 && (
        <div className={s.find}>
          <SearchInput label={`Search ${plural}`} placeholder={`Search ${plural}`} value={query} onChange={setQuery} />
        </div>
      )}
      <div className={s.options} role="group" aria-label={name}>
        {shown.map((o) => (
          <Checkbox key={o.value} label={o.label} checked={value.includes(o.value)} onChange={(on) => onChange(on ? [...value, o.value] : value.filter((x) => x !== o.value))} />
        ))}
        {shown.length === 0 && <p className={s.none}>{query ? "Nothing matches that." : `No trade has ${plural} yet. Add them in a trade's review.`}</p>}
      </div>
    </Facet>
  );
}

function One<K extends string>({ name, value, options, onChange }: { name: string; value: K | null; options: ReadonlyArray<Choice<K>>; onChange: (v: K | null) => void }) {
  const group = useId();
  return (
    <Facet name={name} answer={value === null ? null : (options.find((o) => o.value === value)?.label ?? value)} onClear={() => onChange(null)}>
      {(close) => (
        <div className={s.options} role="radiogroup" aria-label={name}>
          {[{ value: null, label: "Any" }, ...options].map((o) => (
            <label key={o.value ?? "any"} className={s.radio}>
              <input type="radio" name={group} checked={o.value === value} onChange={() => onChange(o.value)} onClick={(e) => e.detail > 0 && close()} />
              {o.label}
            </label>
          ))}
        </div>
      )}
    </Facet>
  );
}

export function periodWords(p: Period): string {
  if (typeof p !== "object") return PERIOD[p];
  if (p.from && p.to) return p.from === p.to ? shortDay(p.from) : `${shortDay(p.from)} to ${shortDay(p.to)}`;
  return p.from ? `From ${shortDay(p.from)}` : p.to ? `Up to ${shortDay(p.to)}` : PERIOD.all;
}

function PeriodFacet({ value, onChange }: { value: Period; onChange: (p: Period) => void }) {
  const group = useId();
  const own = typeof value === "object" ? value : { from: null, to: null };
  const set = (patch: Partial<typeof own>) => {
    const next = { ...own, ...patch };
    onChange(next.from || next.to ? next : "all");
  };
  const wrong = own.from && own.to && own.from > own.to;
  return (
    <Facet name="Period" answer={value === "all" ? null : periodWords(value)} onClear={() => onChange("all")}>
      {(close) => (
        <>
          <div className={s.options} role="radiogroup" aria-label="Period">
            {keys(PERIOD).map((k: Preset) => (
              <label key={k} className={s.radio}>
                <input type="radio" name={group} checked={value === k} onChange={() => onChange(k)} onClick={(e) => e.detail > 0 && close()} />
                {PERIOD[k]}
              </label>
            ))}
          </div>
          <div className={s.dates}>
            <Field label="From">
              <TextInput type="date" value={own.from ?? ""} onChange={(v) => set({ from: v || null })} />
            </Field>
            <Field label="To" error={wrong ? "This is before the first day." : null}>
              <TextInput type="date" value={own.to ?? ""} onChange={(v) => set({ to: v || null })} />
            </Field>
          </div>
          <p className={s.hint}>Days are trading days: 17:00 to 17:00 in New York, by the time a trade closed.</p>
        </>
      )}
    </Facet>
  );
}

const plain = (list: readonly string[], none?: string): Choice<string>[] => [...list.map((v) => ({ value: v, label: v })), ...(none && list.length > 0 ? [{ value: NONE, label: none }] : [])];
const of = <K extends string>(words: Record<K, string>): Choice<K>[] => keys(words).map((value) => ({ value, label: words[value] }));

export function FilterBar({ search, extra }: { search: Ref<HTMLInputElement>; extra?: ReactNode }) {
  const { view, setView, clearView, list, playbooks, accounts, instrument } = useJournal();
  const [open, setOpen] = useState(false);
  const [text, setText] = useState(view.text);
  const latest = useRef(setView);
  latest.current = setView;
  const typing = useRef(0);
  const sent = useRef(view.text);
  // Whatever changes the filter from outside also ends a search that is still waiting, so a cleared text cannot come back.
  // The bar's own search comes back here too. More may have been typed by then, and that must stay.
  useEffect(() => {
    if (view.text === sent.current) return;
    sent.current = view.text;
    window.clearTimeout(typing.current);
    setText(view.text);
  }, [view.text]);
  useEffect(() => () => window.clearTimeout(typing.current), []);
  const type = (next: string) => {
    setText(next);
    window.clearTimeout(typing.current);
    typing.current = window.setTimeout(() => {
      sent.current = next;
      latest.current({ text: next });
    }, 220);
  };
  const known = list.data;
  const filtered = isFiltered(view);

  return (
    <div className={cx(s.bar, open && s.opened)} role="group" aria-label="Filters">
      <button type="button" className={s.more} aria-expanded={open} onClick={() => setOpen((o) => !o)}>
        <SlidersHorizontal weight="light" size={15} aria-hidden />
        {open ? "Fewer filters" : "Filters"}
      </button>
      <PeriodFacet value={view.period} onChange={(period) => setView({ period })} />
      <Many name="Market" plural="markets" value={view.instruments} onChange={(instruments) => setView({ instruments })} options={(known?.instruments ?? []).map((id) => ({ value: id, label: instrument(id)?.symbol ?? id }))} />
      <One<Direction> name="Side" value={view.direction} onChange={(direction) => setView({ direction })} options={of(SIDE)} />
      <Many name="Setup" plural="setups" value={view.setups} onChange={(setups) => setView({ setups })} options={plain(known?.setups ?? [], "No setup recorded")} />
      <Many<SessionName> name="Session" plural="sessions" value={view.sessions} onChange={(sessions) => setView({ sessions })} options={of(SESSION)} />
      <Many<TradeSource> name="Source" plural="sources" value={view.sources} onChange={(sources) => setView({ sources })} options={of(SOURCE)} />
      <Many name="Tag" plural="tags" value={view.tags} onChange={(tags) => setView({ tags })} options={plain(known?.tags ?? [], "No tag")} />
      <Many name="Mistake" plural="mistakes" value={view.mistakes} onChange={(mistakes) => setView({ mistakes })} options={plain(known?.mistakes ?? [], "No mistake noted")} />
      <Many name="Playbook" plural="playbooks" value={view.playbooks} onChange={(v) => setView({ playbooks: v })} options={[...playbooks.map((p) => ({ value: p.id, label: p.name })), ...(playbooks.length > 0 ? [{ value: NONE, label: "No playbook" }] : [])]} />
      <One<Outcome> name="Result" value={view.outcome} onChange={(outcome) => setView({ outcome })} options={of(OUTCOME)} />
      <One<"open" | "done"> name="Review" value={view.review} onChange={(review) => setView({ review })} options={[{ value: "open", label: "Not reviewed" }, { value: "done", label: "Reviewed" }]} />
      {((known?.accounts.length ?? 0) > 0 || view.account) && (
        <One name="Account" value={view.account} onChange={(account) => setView({ account })} options={(known?.accounts ?? []).map((id) => ({ value: id, label: accounts.find((a) => a.id === id)?.alias ?? "Removed account" }))} />
      )}
      {extra}
      {filtered && (
        <Button
          size="sm"
          variant="quiet"
          onClick={() => {
            window.clearTimeout(typing.current);
            setText("");
            clearView();
          }}
        >
          Clear filters
        </Button>
      )}
      <span className={s.search}>
        <SearchInput ref={search} label="Search trades" placeholder="Search notes and tags" value={text} onChange={type} />
      </span>
    </div>
  );
}
