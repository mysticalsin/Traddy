import { expect, it } from "vitest";
import { fuzzyScore } from "./fuzzy";

const rank = (q: string, items: string[]) =>
  items
    .map((t) => [t, fuzzyScore(q, t)] as const)
    .filter((x): x is readonly [string, number] => x[1] !== null)
    .sort((a, b) => b[1] - a[1])
    .map((x) => x[0]);

it("needs every letter in order", () => {
  expect(fuzzyScore("xyz", "Journal")).toBeNull();
  expect(fuzzyScore("lj", "Journal")).toBeNull();
  expect(fuzzyScore("", "Journal")).toBe(0);
});
it("prefers word starts and runs", () => {
  expect(rank("fund", ["Find unsaved drafts", "Funded accounts"])[0]).toBe("Funded accounts");
  expect(rank("ma", ["Command center", "Market", "Memory"])[0]).toBe("Market");
  expect(rank("fa", ["Funded accounts", "Default sizes"])[0]).toBe("Funded accounts");
});
