import { X } from "@phosphor-icons/react/X";
import { type ReactNode, useMemo } from "react";
import type { EntryRule } from "@/api/types/EntryRule";
import type { Management } from "@/api/types/Management";
import type { SideFilter } from "@/api/types/SideFilter";
import type { StopRule } from "@/api/types/StopRule";
import type { TargetRule } from "@/api/types/TargetRule";
import { Button, IconButton } from "@/kit";
import { AddCondition } from "./AddCondition";
import { editRule, placeOf, problemsOf, useStudio } from "./context";
import s from "./Document.module.css";
import { InlineChoice, InlineNumber } from "./Inline";
import { Issues, RuleLine } from "./RuleLine";
import { kidsOf, opOf, withOp } from "./tree";
import { type Choice, FILTER_FAMILIES, isFilter, TF_CHOICES } from "./vocabulary";

const SIDES: Choice<SideFilter>[] = [
  { value: "both", label: "longs and shorts" },
  { value: "long", label: "longs only" },
  { value: "short", label: "shorts only" },
];
const ROOT_OPS: Choice<"all" | "any" | "none">[] = [
  { value: "all", label: "all of these hold" },
  { value: "any", label: "at least one of these holds" },
  { value: "none", label: "none of these holds" },
];
const ENTRIES: Choice<EntryRule["type"]>[] = [
  { value: "market", label: "At the next bar's open" },
  { value: "limit", label: "With a limit order" },
  { value: "stop", label: "With a stop order" },
];
const STOPS: Choice<StopRule["type"]>[] = [
  { value: "atr", label: "A fixed distance" },
  { value: "swing", label: "Beyond the last swing" },
  { value: "wave_correction", label: "Beyond the wave's correction" },
];
const TARGETS: Choice<TargetRule["type"]>[] = [
  { value: "r_multiple", label: "A multiple of the risk" },
  { value: "next_level", label: "The next level in the way" },
];

/** One part of the strategy: its name in the margin, its sentences beside it. */
function Part({ id, title, note, children }: { id: string; title: string; note?: ReactNode; children: ReactNode }) {
  const { issues, spec } = useStudio();
  const mine = problemsOf(issues).filter((i) => {
    const p = placeOf(spec, i);
    // Side and bar length have no heading of their own: they stand in the entry sentence.
    const part = "part" in p ? ({ side: "entry_when", base_tf: "entry_when", name: "" }[p.part] ?? p.part) : "";
    return part === id;
  });
  return (
    <section className={s.part} id={`part-${id}`} aria-labelledby={`part-${id}-title`} tabIndex={-1}>
      <div className={s.margin}>
        <h2 id={`part-${id}-title`}>{title}</h2>
        {note && <p>{note}</p>}
      </div>
      <div className={s.body}>
        {children}
        {/* An empty page is a beginning, not a mistake. */}
        {!(id === "entry_when" && opOf(spec.entry_when) && kidsOf(spec.entry_when).length === 0) && <Issues list={mine} />}
      </div>
    </section>
  );
}

/** The strategy as a page of plain sentences. */
export function Document() {
  const { spec, edit, marks } = useStudio();
  const root = spec.entry_when;
  const op = opOf(root);
  const kids = kidsOf(root);
  // Conditions about the moment stand under "Only while". They can only be split off when every one must hold.
  const split = op === "all";
  const setups = split ? kids.filter((r) => !isFilter(r)) : kids;
  const filters = split ? kids.filter(isFilter) : [];
  const notFilter = useMemo(() => (split ? (r: Parameters<typeof isFilter>[0]) => !isFilter(r) : undefined), [split]);

  return (
    <article className={s.page} aria-label="Strategy text">
      <header className={s.top}>
        <textarea
          className={s.name}
          aria-label="Strategy name"
          placeholder="Name this strategy"
          rows={1}
          maxLength={120}
          value={spec.name}
          onKeyDown={(e) => e.key === "Enter" && e.preventDefault()}
          onChange={(e) => edit((x) => ({ ...x, name: e.target.value.replace(/\s+/g, " ") }), "name")}
        />
        <textarea
          className={s.prose}
          aria-label="What this strategy is meant to catch"
          placeholder="What should this strategy catch, and why should that work?"
          rows={2}
          value={spec.description}
          onChange={(e) => edit((x) => ({ ...x, description: e.target.value }), "description")}
        />
      </header>

      <Part id="entry_when" title="Enter when" note={spec.side === "long" ? undefined : "Written for longs. Shorts use the mirror image."}>
        <p className={s.lead}>
          Look for <InlineChoice name="Direction" value={spec.side} options={SIDES} onChange={(side) => edit((x) => ({ ...x, side }))} /> each time a{" "}
          <InlineChoice name="Bar length the rules are checked on" value={spec.base_tf} options={TF_CHOICES} onChange={(base_tf) => edit((x) => ({ ...x, base_tf }))} /> bar closes, and enter when{" "}
          {op ? (
            <InlineChoice name="How the main list is read" value={op} options={ROOT_OPS} onChange={(to) => editRule(edit, root.id, (r) => withOp(r, to))} />
          ) : (
            "this holds"
          )}
          :
        </p>
        {marks && (
          <div className={s.marksHead} aria-hidden>
            {spec.side !== "short" && <span>Long</span>}
            {spec.side !== "long" && <span>Short</span>}
          </div>
        )}
        <ul className={s.rules}>
          {op ? setups.map((r) => <RuleLine key={r.id} rule={r} near={notFilter} siblings={setups} />) : <RuleLine rule={root} siblings={[]} />}
        </ul>
        {op && setups.length === 0 && <p className={s.quiet}>{filters.length ? "Nothing yet tells the strategy when to enter." : "No conditions yet. Start with the one thing that has to happen before you would trade."}</p>}
        {op ? (
          <AddCondition groupId={root.id} label={setups.length ? "Add a condition" : "Add the first condition"} triggerId="add-condition" />
        ) : (
          <Button size="sm" variant="quiet" onClick={() => edit((x) => ({ ...x, entry_when: { id: `${root.id}-all`, when: { type: "all", rules: [root] }, cite: null, note: null } }))}>
            Add more conditions
          </Button>
        )}
      </Part>

      {split && (
        <Part id="filters" title="Only while" note="Filters on time, news and the kind of market.">
          <ul className={s.rules}>
            {filters.map((r) => (
              <RuleLine key={r.id} rule={r} near={isFilter} siblings={filters} />
            ))}
          </ul>
          {filters.length === 0 && <p className={s.quiet}>No filters: every session, all news and any kind of market.</p>}
          <AddCondition groupId={root.id} label="Add a filter" families={FILTER_FAMILIES} />
        </Part>
      )}

      <Entry spec={spec} edit={edit} />
      <Stop spec={spec} edit={edit} />
      <Target spec={spec} edit={edit} />
      <Manage spec={spec} edit={edit} />

      <Part id="risk_pct" title="Risk">
        <p className={s.sentence}>
          Risk <InlineNumber name="Risk per trade in percent of equity" value={spec.risk_pct} step={0.05} onChange={(risk_pct) => edit((x) => ({ ...x, risk_pct }), "risk")} />% of equity on each trade.
        </p>
      </Part>

      <Part id="notes" title="Notes">
        <textarea
          className={s.prose}
          aria-label="Notes"
          placeholder="Open questions, things seen on charts, what would prove this wrong"
          rows={2}
          value={spec.notes}
          onChange={(e) => edit((x) => ({ ...x, notes: e.target.value }), "notes")}
        />
      </Part>
    </article>
  );
}

type Props = Pick<ReturnType<typeof useStudio>, "spec" | "edit">;

function Entry({ spec, edit }: Props) {
  const e = spec.entry;
  const set = (entry: EntryRule, tag?: string) => edit((x) => ({ ...x, entry }), tag);
  const pick = (type: EntryRule["type"]) =>
    set(type === "market" ? { type } : { type, offset_atr: e.type === "market" ? 0.25 : e.offset_atr, expires_bars: e.type === "market" ? 4 : e.expires_bars });
  return (
    <Part id="entry" title="Order">
      <p className={s.sentence}>
        <InlineChoice name="How to enter" value={e.type} options={ENTRIES} onChange={pick} />
        {e.type !== "market" && (
          <>
            {" "}
            <InlineNumber name="Distance in ATR" value={e.offset_atr} step={0.05} onChange={(offset_atr) => set({ ...e, offset_atr }, "offset")} /> ATR {e.type === "limit" ? "better than" : "beyond"} the close, cancelled after{" "}
            <InlineNumber whole name="Bars the order is kept" value={e.expires_bars} onChange={(expires_bars) => set({ ...e, expires_bars }, "expires")} /> bars
          </>
        )}
        .
      </p>
    </Part>
  );
}

function Stop({ spec, edit }: Props) {
  const x = spec.stop;
  const set = (stop: StopRule, tag?: string) => edit((d) => ({ ...d, stop }), tag);
  const tf = x.type === "wave_correction" ? spec.base_tf : x.tf;
  const buffer = x.type === "atr" ? 0.1 : x.buffer_atr;
  const pick = (type: StopRule["type"]) => set(type === "atr" ? { type, tf, multiple: 1.5 } : type === "swing" ? { type, tf, buffer_atr: buffer } : { type, buffer_atr: buffer });
  return (
    <Part id="stop" title="Stop">
      <p className={s.sentence}>
        <InlineChoice name="Where the stop goes" value={x.type} options={STOPS} onChange={pick} />
        {x.type === "atr" && (
          <>
            {" "}
            of <InlineNumber name="Stop distance in ATR" value={x.multiple} step={0.1} onChange={(multiple) => set({ ...x, multiple }, "multiple")} /> ATR
          </>
        )}
        {x.type !== "wave_correction" && (
          <>
            {" "}
            on <InlineChoice name="Bar length for the stop" value={x.tf} options={TF_CHOICES} onChange={(v) => set({ ...x, tf: v })} />
          </>
        )}
        {x.type !== "atr" && (
          <>
            , plus <InlineNumber name="Stop buffer in ATR" value={x.buffer_atr} step={0.05} onChange={(buffer_atr) => set({ ...x, buffer_atr }, "buffer")} /> ATR of room
          </>
        )}
        .
      </p>
    </Part>
  );
}

function Target({ spec, edit }: Props) {
  const x = spec.target;
  const r = x.type === "r_multiple" ? x.r : x.min_r;
  const set = (type: TargetRule["type"], v: number, tag?: string) => edit((d) => ({ ...d, target: type === "r_multiple" ? { type, r: v } : { type, min_r: v } }), tag);
  const number = <InlineNumber name="Target in multiples of the risk" value={r} step={0.25} onChange={(v) => set(x.type, v, "target")} />;
  return (
    <Part id="target" title="Target">
      <p className={s.sentence}>
        <InlineChoice name="Where the target goes" value={x.type} options={TARGETS} onChange={(t) => set(t, r)} />
        {x.type === "r_multiple" ? <>: {number}R.</> : <> that is at least {number}R away. Without one, {r}R.</>}
      </p>
    </Part>
  );
}

type Managed = keyof Management;
const MANAGE: Array<{ key: Managed; add: string; start: number; step: number; whole?: boolean; name: string; say: (n: ReactNode) => ReactNode }> = [
  { key: "breakeven_at_r", add: "Breakeven", start: 1, step: 0.25, name: "Move to breakeven at R", say: (n) => <>Move the stop to breakeven once the trade is {n}R ahead.</> },
  { key: "trail_atr", add: "Trailing stop", start: 3, step: 0.25, name: "Trailing distance in ATR", say: (n) => <>Trail the stop {n} ATR behind price.</> },
  { key: "time_stop_bars", add: "Time stop", start: 24, step: 1, whole: true, name: "Bars until the trade is closed", say: (n) => <>Close the trade after {n} bars.</> },
  { key: "max_trades_per_day", add: "Daily limit", start: 3, step: 1, whole: true, name: "Most trades per day", say: (n) => <>Take at most {n} trades a day.</> },
];

function Manage({ spec, edit }: Props) {
  const set = (key: Managed, v: number | null, tag?: string) => edit((x) => ({ ...x, management: { ...x.management, [key]: v } }), tag);
  const missing = MANAGE.filter((m) => spec.management[m.key] == null);
  return (
    <Part id="management" title="Manage">
      {missing.length === MANAGE.length && <p className={s.quiet}>Leave the trade alone until it reaches its stop or target.</p>}
      <ul>
        {MANAGE.map((m) => {
          const v = spec.management[m.key];
          return (
            v != null && (
              <li key={m.key} className={s.managed}>
                <p className={s.sentence}>{m.say(<InlineNumber name={m.name} value={v} step={m.step} whole={m.whole} onChange={(n) => set(m.key, n, m.key)} />)}</p>
                <IconButton size="sm" label={`Remove: ${m.add.toLowerCase()}`} icon={<X size={14} />} onClick={() => set(m.key, null)} />
              </li>
            )
          );
        })}
      </ul>
      {missing.length > 0 && (
        <div className={s.adds}>
          <span>Add</span>
          {missing.map((m) => (
            <Button key={m.key} size="sm" variant="quiet" aria-label={`Add ${m.add.toLowerCase()}`} onClick={() => set(m.key, m.start)}>
              {m.add}
            </Button>
          ))}
        </div>
      )}
    </Part>
  );
}
