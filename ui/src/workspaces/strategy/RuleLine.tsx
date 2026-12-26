import { CaretDown } from "@phosphor-icons/react/CaretDown";
import { CaretRight } from "@phosphor-icons/react/CaretRight";
import { Warning } from "@phosphor-icons/react/Warning";
import { WarningOctagon } from "@phosphor-icons/react/WarningOctagon";
import type { KeyboardEvent } from "react";
import type { Rule } from "@/api/types/Rule";
import type { SpecIssue } from "@/api/types/SpecIssue";
import { Checkbox, IconButton } from "@/kit";
import { cx } from "@/lib/cx";
import { AddCondition } from "./AddCondition";
import { editRule, placeOf, problemsOf, useStudio } from "./context";
import s from "./Document.module.css";
import { InlineChoice, InlineField } from "./Inline";
import { RuleDetail } from "./RuleDetail";
import { type Part, parts, valuesOf } from "./sentence";
import { kidsOf, moveRule, opOf, withOp } from "./tree";
import { kindOf, OP_CHOICES } from "./vocabulary";

/** What clings to the value before it, as "-bar" does in "20-bar". It must not start a new line. */
const tail = (p: Part | undefined) => (p && "text" in p && p.text.length < 40 ? (/^[^\s]+/.exec(p.text)?.[0] ?? "") : "");

/** A condition in the engine's words, with every number and choice editable where it stands. */
function Sentence({ rule }: { rule: Rule }) {
  const { words, edit } = useStudio();
  const kind = kindOf(rule.when);
  const told = words.get(rule.id);
  const change = (key: string) => (v: unknown) => editRule(edit, rule.id, (r) => ({ ...r, when: { ...r.when, [key]: v } as Rule["when"] }), `${rule.id}.${key}`);
  const values = valuesOf(rule.when);
  // Until the engine has described a new rule, its name and parts stand in for the sentence.
  const cut = told && told.when.type === rule.when.type ? parts(told.label, told.when) : { parts: [{ text: kind?.name ?? rule.when.type }], rest: (kind?.fields ?? []).filter((f, i, all) => all.findIndex((g) => g.key === f.key) === i) };
  const was = told ? valuesOf(told.when) : {};
  const of = kind?.name ?? rule.id;
  return (
    <p className={s.sentence}>
      {cut.parts.map((p, i) => {
        if ("text" in p) return <span key={i}>{cut.parts[i - 1] ? p.text.slice(tail(p).length) : p.text}</span>;
        // The engine's phrase counts only while it still says the current value.
        const field = <InlineField key={i} field={p.field} of={of} values={values} phrase={was[p.field.key] === values[p.field.key] ? p.phrase : undefined} onChange={change(p.field.key)} />;
        const end = tail(cut.parts[i + 1]);
        return end ? (
          <span key={i} className={s.together}>
            {field}
            {end}
          </span>
        ) : (
          field
        );
      })}
      {cut.rest.map((f) => (
        <span key={f.key} className={s.extra}>
          {" "}
          {f.name.toLowerCase()} <InlineField field={f} of={of} values={values} onChange={change(f.key)} />
        </span>
      ))}
    </p>
  );
}

function Marks({ id }: { id: string }) {
  const { marks, off, spec } = useStudio();
  if (!marks) return null;
  const m = marks.get(id);
  const cell = (side: "long" | "short", held: boolean | null | undefined) =>
    spec.side !== "both" && spec.side !== side ? null : (
      <span className={cx(s.mark, held && s.held)}>
        <span className="visually-hidden">{side === "long" ? "Long: " : "Short: "}</span>
        {held === undefined || held === null ? "–" : held ? "held" : "no"}
      </span>
    );
  return (
    <span className={s.marks}>
      {cell("long", off.includes(id) ? null : m?.long)}
      {cell("short", off.includes(id) ? null : m?.short)}
    </span>
  );
}

export function Issues({ list }: { list: readonly SpecIssue[] }) {
  return list.map((i) => (
    <p key={i.message} className={cx(s.issue, i.level === "error" ? s.error : s.warning)}>
      {i.level === "error" ? <WarningOctagon size={14} aria-label="Problem" /> : <Warning size={14} aria-label="Warning" />}
      {i.message}
    </p>
  ));
}

/** One rule or group. `near` says which siblings it may trade places with. */
export function RuleLine({ rule, near, siblings }: { rule: Rule; near?: (r: Rule) => boolean; siblings: readonly Rule[] }) {
  const st = useStudio();
  const { spec, off, issues, cards, open, setOpen, edit, setOff, reveal } = st;
  const op = opOf(rule);
  const isOff = off.includes(rule.id);
  const expanded = open === rule.id;
  const kind = op ? (OP_CHOICES.find((o) => o.value === op)?.label ?? "Group") : (kindOf(rule.when)?.name ?? "Rule");
  const at = siblings.findIndex((r) => r.id === rule.id);
  const canMove = { up: at > 0, down: at < siblings.length - 1 };
  const move = (by: -1 | 1) => {
    if (by < 0 ? !canMove.up : !canMove.down) return;
    edit((x) => ({ ...x, entry_when: moveRule(x.entry_when, rule.id, by, near) }));
    reveal(rule.id);
  };
  const mine = isOff ? [] : problemsOf(issues).filter((i) => {
    const p = placeOf(spec, i);
    return "rule" in p && p.rule === rule.id;
  });
  const card = cards?.find((c) => c.id === rule.cite);
  const onKeyDown = (e: KeyboardEvent) => {
    if (!e.altKey || e.defaultPrevented || (e.key !== "ArrowUp" && e.key !== "ArrowDown")) return;
    e.preventDefault();
    e.stopPropagation();
    move(e.key === "ArrowUp" ? -1 : 1);
  };
  const kids = kidsOf(rule);
  return (
    <li className={cx(s.rule, isOff && s.off, expanded && s.expanded)} id={`rule-${rule.id}`} onKeyDown={onKeyDown}>
      <div className={s.line}>
        <Checkbox checked={!isOff} onChange={(on) => setOff(rule.id, !on)} label={<span className="visually-hidden">Use this {op ? "group" : "rule"}: {kind}</span>} />
        <div className={s.said}>
          {op ? (
            <p className={s.sentence}>
              <InlineChoice name="How the group is read" value={op} options={OP_CHOICES} onChange={(to) => editRule(edit, rule.id, (r) => withOp(r, to))} />:
            </p>
          ) : (
            <Sentence rule={rule} />
          )}
          {(isOff || !op) && (
            <p className={s.meta}>
              {isOff && <strong>Off. </strong>}
              {!op && (rule.cite ? `From ${card ? `“${card.title}”` : rule.cite}` : "Engineering hypothesis")}
              {rule.note && <span className={s.note}> {rule.note}</span>}
            </p>
          )}
          <Issues list={mine} />
        </div>
        <Marks id={rule.id} />
        <IconButton
          size="sm"
          label={expanded ? "Close details" : `Details: ${kind}`}
          aria-expanded={expanded}
          data-reveal
          icon={expanded ? <CaretDown size={14} /> : <CaretRight size={14} />}
          onClick={() => setOpen(expanded ? null : rule.id)}
        />
      </div>
      {expanded && <RuleDetail rule={rule} move={move} canMove={canMove} />}
      {op && (
        <div className={s.group}>
          <ul>
            {kids.map((k) => (
              <RuleLine key={k.id} rule={k} siblings={kids} />
            ))}
          </ul>
          <AddCondition groupId={rule.id} label={kids.length ? "Add to this group" : "Add the first condition"} />
        </div>
      )}
    </li>
  );
}
