import { describe, expect, it } from "vitest";
import type { Rule } from "@/api/types/Rule";
import { blank } from "./draft";
import { parts } from "./sentence";
import { copyOf, each, freshId, insertRule, kidsOf, moveRule, opOf, rehome, removeRule, update, withKids, withOp, withoutOff } from "./tree";

const leaf = (id: string): Rule => ({ id, when: { type: "channel", tf: "M15", length: 20 }, cite: null, note: null });
const group = (id: string, rules: Rule[]): Rule => ({ id, when: { type: "all", rules }, cite: null, note: null });
const ids = (r: Rule) => {
  const out: string[] = [];
  each(r, (x) => void out.push(x.id));
  return out;
};

describe("rule tree", () => {
  it("keeps a none-of group readable with one member and with several", () => {
    const one = withOp(group("g", [leaf("a")]), "none");
    expect(one.when).toEqual({ type: "not", rule: leaf("a") });
    const two = withKids(one, [leaf("a"), leaf("b")]);
    expect(opOf(two)).toBe("none");
    expect(kidsOf(two).map((r) => r.id)).toEqual(["a", "b"]);
    expect(two.when).toMatchObject({ type: "not", rule: { when: { type: "any" } } });
    expect(kidsOf(withOp(two, "all")).map((r) => r.id)).toEqual(["a", "b"]);
  });

  it("does not dissolve a single any-of group placed inside none-of", () => {
    const inner: Rule = { id: "x", when: { type: "any", rules: [leaf("a"), leaf("b")] }, cite: null, note: null };
    const g = withKids(withOp(group("g", []), "none"), [inner]);
    expect(kidsOf(g).map((r) => r.id)).toEqual(["x"]);
  });

  it("moves only among accepted neighbours and never past the end", () => {
    const root = group("root", [leaf("a"), leaf("skip"), leaf("b")]);
    const near = (r: Rule) => r.id !== "skip";
    expect(ids(moveRule(root, "a", 1, near))).toEqual(["root", "b", "skip", "a"]);
    expect(moveRule(root, "b", 1, near)).toBe(root);
  });

  it("never moves a group into itself", () => {
    const root = group("root", [group("g", [group("h", [])])]);
    expect(rehome(root, "g", "h")).toBe(root);
    expect(ids(rehome(insertRule(root, "root", leaf("a")), "a", "h"))).toEqual(["root", "g", "h", "a"]);
  });

  it("gives copies new ids", () => {
    const root = group("root", [group("g", [leaf("a"), leaf("a-2")])]);
    const all = [...ids(root), ...ids(copyOf(root, kidsOf(root)[0]!))];
    expect(new Set(all).size).toBe(all.length);
    expect(freshId(root, "a")).toBe("a-3");
  });

  it("leaves rules that are off out of what the engine sees, and an emptied group with them", () => {
    const spec = { ...blank(), entry_when: group("root", [leaf("a"), group("g", [leaf("b")])]) };
    expect(ids(withoutOff(spec, ["b"]).entry_when)).toEqual(["root", "a"]);
    expect(ids(withoutOff(spec, ["a", "b"]).entry_when)).toEqual(["root"]);
    expect(withoutOff(spec, [])).toBe(spec);
  });

  it("changes nothing else when one rule is edited or removed", () => {
    const root = group("root", [leaf("a"), leaf("b")]);
    expect(kidsOf(update(root, "a", (r) => ({ ...r, note: "x" })))[1]).toBe(kidsOf(root)[1]);
    expect(ids(removeRule(root, "a"))).toEqual(["root", "b"]);
  });
});

describe("sentences", () => {
  const fields = (s: string, w: Rule["when"]) => {
    const p = parts(s, w);
    return { found: p.parts.flatMap((x) => ("field" in x ? [`${x.field.key}=${x.phrase}`] : [])), rest: p.rest.map((f) => f.key), text: p.parts.map((x) => ("field" in x ? x.phrase : x.text)).join("") };
  };
  it("finds every number and choice in the engine's words", () => {
    expect(fields("The 15-bar EMA crosses above the 50-bar EMA on 15 min", { type: "ma_cross", tf: "M15", kind: "ema", fast: 15, slow: 50 }).found).toEqual(["fast=15", "kind=EMA", "slow=50", "kind=EMA", "tf=15 min"]);
    expect(fields("RSI over 14 bars is below 30 on 1 hour", { type: "rsi", tf: "H1", length: 14, is: "below", value: 30 }).rest).toEqual([]);
    expect(fields("Price has given back 30% to 70% of the last leg up on 5 min", { type: "retrace", tf: "M5", min_frac: 0.3, max_frac: 0.7 }).found).toEqual(["min_frac=30", "max_frac=70", "tf=5 min"]);
  });
  it("does not take a digit out of a longer number", () => {
    expect(fields("Close above the 5-bar EMA on 15 min", { type: "ma_side", tf: "M15", kind: "ema", length: 5 }).found[0]).toBe("length=5");
    expect(fields("Something about 15 min", { type: "channel", tf: "M15", length: 5 }).rest).toEqual(["length"]);
  });
  it("offers a field the sentence does not mention", () => {
    expect(fields("RSI over 14 bars is above 70 on 15 min", { type: "rsi", tf: "M15", length: 14, is: "below", value: 30 }).rest).toEqual(["is", "value"]);
  });
});
