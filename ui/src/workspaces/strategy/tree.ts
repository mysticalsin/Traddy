/** Pure edits of the rule tree. A "none of" group is stored as Not, with an Any inside once it has several members;
 *  the editor always sees it as one group with a list of members. */
import type { Rule } from "@/api/types/Rule";
import type { StrategySpec } from "@/api/types/StrategySpec";

export type Op = "all" | "any" | "none";

export function opOf(r: Rule): Op | null {
  const t = r.when.type;
  return t === "all" || t === "any" ? t : t === "not" ? "none" : null;
}

export function kidsOf(r: Rule): Rule[] {
  const w = r.when;
  if (w.type === "all" || w.type === "any") return w.rules;
  if (w.type !== "not") return [];
  return w.rule.when.type === "any" ? w.rule.when.rules : [w.rule];
}

export function withKids(r: Rule, kids: Rule[]): Rule {
  const w = r.when;
  if (w.type === "all" || w.type === "any") return { ...r, when: { type: w.type, rules: kids } };
  if (w.type !== "not") return r;
  const only = kids.length === 1 ? kids[0] : undefined;
  if (only && only.when.type !== "any") return { ...r, when: { type: "not", rule: only } };
  const id = w.rule.when.type === "any" ? w.rule.id : `${r.id}-any`;
  return { ...r, when: { type: "not", rule: { id, when: { type: "any", rules: kids }, cite: null, note: null } } };
}

export function withOp(r: Rule, op: Op): Rule {
  const kids = kidsOf(r);
  if (op !== "none") return { ...r, when: { type: op, rules: kids } };
  return withKids({ ...r, when: { type: "not", rule: { id: `${r.id}-any`, when: { type: "any", rules: [] }, cite: null, note: null } } }, kids);
}

export function each(root: Rule, f: (r: Rule, parent: Rule | null) => void, parent: Rule | null = null): void {
  f(root, parent);
  for (const k of kidsOf(root)) each(k, f, root);
}

export function find(root: Rule, id: string): Rule | undefined {
  let hit: Rule | undefined;
  each(root, (r) => void (hit ??= r.id === id ? r : undefined));
  return hit;
}

export function parentOf(root: Rule, id: string): Rule | undefined {
  let hit: Rule | undefined;
  each(root, (r, p) => void (hit ??= r.id === id && p ? p : undefined));
  return hit;
}

export function update(root: Rule, id: string, f: (r: Rule) => Rule): Rule {
  if (root.id === id) return f(root);
  const kids = kidsOf(root);
  const next = kids.map((k) => update(k, id, f));
  return next.some((k, i) => k !== kids[i]) ? withKids(root, next) : root;
}

export const removeRule = (root: Rule, id: string): Rule => {
  const p = parentOf(root, id);
  return p ? update(root, p.id, (r) => withKids(r, kidsOf(r).filter((k) => k.id !== id))) : root;
};

export const insertRule = (root: Rule, parentId: string, rule: Rule, at = Number.POSITIVE_INFINITY): Rule =>
  update(root, parentId, (r) => withKids(r, kidsOf(r).toSpliced(at, 0, rule)));

/** Swaps a rule with its neighbour among the siblings that `near` accepts. Unchanged at either end. */
export function moveRule(root: Rule, id: string, by: -1 | 1, near: (r: Rule) => boolean = () => true): Rule {
  const p = parentOf(root, id);
  if (!p) return root;
  const kids = [...kidsOf(p)];
  const from = kids.findIndex((k) => k.id === id);
  let to = from + by;
  while (kids[to] && !near(kids[to]!)) to += by;
  if (!kids[to]) return root;
  [kids[from], kids[to]] = [kids[to]!, kids[from]!];
  return update(root, p.id, (r) => withKids(r, kids));
}

/** Takes a rule out of its group and puts it at the end of another. Never into itself. */
export function rehome(root: Rule, id: string, groupId: string): Rule {
  const rule = find(root, id);
  if (!rule || find(rule, groupId) || parentOf(root, id)?.id === groupId) return root;
  return insertRule(removeRule(root, id), groupId, rule);
}

/** Ids already used, including the hidden member lists of "none of" groups. */
function idsIn(root: Rule): Set<string> {
  const ids = new Set<string>();
  each(root, (r) => {
    ids.add(r.id);
    if (r.when.type === "not") ids.add(r.when.rule.id);
  });
  return ids;
}

export function freshId(root: Rule, stem: string): string {
  const ids = idsIn(root);
  if (!ids.has(stem)) return stem;
  let n = 2;
  while (ids.has(`${stem}-${n}`)) n += 1;
  return `${stem}-${n}`;
}

/** The same rule with new ids all the way down, ready to stand beside the original. */
export function copyOf(root: Rule, rule: Rule): Rule {
  let seen = root;
  const go = (r: Rule): Rule => {
    const id = freshId(seen, r.id.replace(/-\d+$/, ""));
    seen = { ...seen, when: { type: "all", rules: [seen, { ...r, id }] } };
    const copy = { ...r, id };
    return opOf(r) ? withKids(r.when.type === "not" ? withOp({ ...copy, when: { type: "all", rules: [] } }, "none") : copy, kidsOf(r).map(go)) : copy;
  };
  return go(rule);
}

/** The strategy without the rules that are switched off. A group whose members are all off goes with them. */
export function withoutOff(spec: StrategySpec, off: readonly string[]): StrategySpec {
  if (off.length === 0) return spec;
  const go = (r: Rule, top: boolean): Rule | null => {
    if (off.includes(r.id) && !top) return null;
    const kids = kidsOf(r);
    if (kids.length === 0) return r;
    const left = kids.map((k) => go(k, false)).filter((k) => k !== null);
    if (left.length === 0 && !top) return null;
    return left.every((k, i) => k === kids[i]) && left.length === kids.length ? r : withKids(r, left);
  };
  return { ...spec, entry_when: go(spec.entry_when, true) ?? spec.entry_when };
}

/** The rule on screen that stands for an id: the hidden list inside a "none of" group belongs to the group. */
export function shownId(root: Rule, id: string): string | undefined {
  let hit: string | undefined;
  each(root, (r) => {
    if (r.id === id || (r.when.type === "not" && r.when.rule.id === id && r.when.rule.when.type === "any")) hit ??= r.id;
  });
  return hit;
}
