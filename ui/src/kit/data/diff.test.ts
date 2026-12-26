import { expect, it } from "vitest";
import { diffLines } from "./diff";

const show = (a: string, b: string) => diffLines(a, b).map((l) => ({ same: " ", added: "+", removed: "-" })[l.kind] + l.text);

it("marks changed lines and keeps the rest", () => {
  expect(show("a\nb\nc\nd", "a\nx\nc\nd\ne")).toEqual([" a", "-b", "+x", " c", " d", "+e"]);
});
it("handles empty sides and equal texts", () => {
  expect(show("", "a")).toEqual(["+a"]);
  expect(show("a", "")).toEqual(["-a"]);
  expect(show("a\na", "a\na")).toEqual([" a", " a"]);
  expect(show("a\na", "a")).toEqual([" a", "-a"]);
});
it("rebuilds both texts", () => {
  const a = "q\nw\ne\nr\nt\ny";
  const b = "w\nq\ne\nt\nr\ny\nu";
  const d = diffLines(a, b);
  expect(d.filter((l) => l.kind !== "added").map((l) => l.text).join("\n")).toBe(a);
  expect(d.filter((l) => l.kind !== "removed").map((l) => l.text).join("\n")).toBe(b);
});
