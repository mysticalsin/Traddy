import { type FormEvent, type RefObject, useState } from "react";
import { type Bank, type Instrument, type RecallHit, type RecallResult, useQuery } from "@/api";
import { Button, EmptyState, Field, Panel, panelState, SearchInput, Segmented, Select, DateTimeInput, Tag } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDateTime, formatR, formatRelative } from "@/lib/format";
import { BANKS, bankName, context, fromTool, plural } from "./labels";
import s from "./memory.module.css";
import { TimeStrip } from "./TimeStrip";

function Outcome({ hit, zone }: { hit: RecallHit; zone: string }) {
  const { item: i } = hit;
  if (hit.outcome_hidden)
    return (
      <div className={s.outcome}>
        <span className={s.sealed}>Outcome hidden</span>
        <span className={s.note}>It was not known at this moment</span>
      </div>
    );
  if (i.outcome_r == null) return <div className={cx(s.outcome, s.note)}>No outcome recorded</div>;
  return (
    <div className={s.outcome}>
      <strong className={cx("num", s.result, i.outcome_r < 0 && s.loss)}>{formatR(i.outcome_r)}</strong>
      <span className={cx(s.note, "num")}>Known {formatDateTime(i.outcome_known_at, zone)}</span>
    </div>
  );
}

function Hit({ hit, asOf, zone, symbol, onOpen }: { hit: RecallHit; asOf: number; zone: string; symbol: (id: string) => string; onOpen: (id: string) => void }) {
  const { item: i } = hit;
  return (
    <li className={s.hit}>
      <div className={cx(s.score, "num")}>
        <strong>{hit.score.toFixed(2)}</strong>
        <span className={s.note}>match</span>
      </div>
      <div className={s.hitBody}>
        <p className={s.hitText}>{i.text}</p>
        <p className={s.why}>
          <b>Why:</b> {hit.why}
        </p>
        <p className={cx(s.facts, "num")}>
          <Tag>{bankName(i.bank)}</Tag>
          <span>
            Known since {formatDateTime(i.known_at, zone)}, {formatRelative(i.known_at, asOf).replace(" ago", " earlier")}
          </span>
          {[...(fromTool(i) ? ["Written by a tool"] : []), ...context(i, symbol)].map((c) => (
            <span key={c}>{c}</span>
          ))}
          <span>
            Same words {hit.lexical.toFixed(2)}, similar wording {hit.vector.toFixed(2)}, recent {hit.freshness.toFixed(2)}
          </span>
        </p>
      </div>
      <div className={s.hitSide}>
        <Outcome hit={hit} zone={zone} />
        <Button size="sm" variant="quiet" onClick={() => onOpen(i.id)}>
          {hit.outcome_hidden ? "Open with its outcome" : "Open item"}
        </Button>
      </div>
    </li>
  );
}

function Results({ r, atNow, asked, ...rest }: { r: RecallResult; atNow: boolean; asked: boolean; zone: string; symbol: (id: string) => string; onOpen: (id: string) => void }) {
  const hidden = r.hits.filter((h) => h.outcome_hidden).length;
  const when = atNow ? "now" : "then";
  return (
    <>
      <div className={s.honest} role="status">
        <h2 className={s.big}>
          {asked ? `${r.hits.length} found` : `Newest ${plural(r.hits.length, "item")}`}, {r.withheld_future} withheld
        </h2>
        <p className="num">
          {formatDateTime(r.as_of, rest.zone)}. Traddy searched the {plural(r.searched, "item")} known by {when}.{" "}
          {r.withheld_future > 0
            ? `${plural(r.withheld_future, "more item matches", "more items match")}, but became known later, so nobody could have used ${r.withheld_future === 1 ? "it" : "them"}.`
            : atNow
              ? "Ask as of an earlier moment and you get only what was known then: later matches are counted, never shown."
              : "Nothing that became known later matches."}{" "}
          {hidden > 0 && `${plural(hidden, "result")} had an outcome that was not known yet. It has been removed.`}
        </p>
      </div>
      <TimeStrip result={r} zone={rest.zone} />
      {r.hits.length === 0 ? (
        <div className={s.inset}>
          <EmptyState title="Nothing known by then matches" reason={r.withheld_future > 0 ? "Ask as of a later moment to see what was withheld, or use other words." : "Use other words, or search every bank."} />
        </div>
      ) : (
        <ol className={s.hits} aria-label="Results, best match first">
          {r.hits.map((h) => (
            <Hit key={h.item.id} hit={h} asOf={r.as_of} {...rest} />
          ))}
        </ol>
      )}
    </>
  );
}

const ALL = "all";
const ANY = "any";

/** Ask what was known at a moment. The engine never returns anything that became known later; it only counts it. */
export function Recall({
  zone,
  instruments,
  symbol,
  total,
  sessionClock,
  onOpen,
  onAdd,
  input,
}: {
  zone: string;
  instruments: readonly Instrument[];
  symbol: (id: string) => string;
  total: number | undefined;
  /** The clock of the replay in the top bar, when there is one. */
  sessionClock: number | null;
  onOpen: (id: string) => void;
  onAdd: () => void;
  input: RefObject<HTMLInputElement | null>;
}) {
  const [draft, setDraft] = useState("");
  const [query, setQuery] = useState("");
  const [bank, setBank] = useState<Bank | typeof ALL>(ALL);
  const [instrument, setInstrument] = useState(ANY);
  const [mode, setMode] = useState<"now" | "then">("now");
  const [then, setThen] = useState<number | null>(sessionClock);
  const timeless = mode === "then" && then === null;
  const result = useQuery(
    "memory.recall",
    { query, banks: bank === ALL ? null : [bank], instrument_id: instrument === ANY ? null : instrument, as_of: mode === "then" ? then : null, limit: 25 },
    { enabled: !timeless && total !== 0 },
  );
  const ask = (e: FormEvent) => {
    e.preventDefault();
    setQuery(draft.trim());
  };
  return (
    <div className={s.recall}>
      <form className={s.ask} onSubmit={ask}>
        <div className={s.question}>
          <SearchInput ref={input} label="What do you want to remember?" placeholder="For example: retest of the London low" value={draft} onChange={setDraft} />
          <Button variant="primary" type="submit" busy={result.fetching}>
            Recall
          </Button>
        </div>
        <div className={s.filters}>
          <Field label="Bank">
            <Select value={bank} onChange={setBank} options={[{ value: ALL, label: "All banks" }, ...BANKS.map((b) => ({ value: b.id, label: b.name }))]} />
          </Field>
          <Field label="Rank first" hint="Items from this market move up. Others stay.">
            <Select value={instrument} onChange={setInstrument} options={[{ value: ANY, label: "No market" }, ...instruments.map((i) => ({ value: i.id, label: i.symbol }))]} />
          </Field>
          <Field label="As of">
            <Segmented value={mode} onChange={setMode} options={[{ value: "now", label: "Now" }, { value: "then", label: "An earlier moment" }]} />
          </Field>
          {mode === "then" && (
            <Field label="What was known at" error={timeless ? "Choose a date and time." : null}>
              <DateTimeInput value={then} onChange={setThen} zone={zone} />
            </Field>
          )}
          {mode === "then" && sessionClock !== null && then !== sessionClock && (
            <div className={s.preset}>
              <Button size="sm" onClick={() => setThen(sessionClock)}>
                Use the replay's clock
              </Button>
            </div>
          )}
        </div>
      </form>
      {total === 0 ? (
        <div className={s.inset}>
          <EmptyState title="Memory is empty" reason="Paper trades, turned-down setups and your own notes are remembered here, each with the moment it became known." action={<Button onClick={onAdd}>Add an observation</Button>} />
        </div>
      ) : timeless ? null : result.data ? (
        <Results r={result.data} atNow={mode === "now"} asked={query !== ""} zone={zone} symbol={symbol} onOpen={onOpen} />
      ) : (
        <Panel state={panelState(result, { failed: "Memory could not be searched", lines: 8 })} />
      )}
    </div>
  );
}
