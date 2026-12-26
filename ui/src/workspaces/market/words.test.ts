import { expect, it } from "vitest";
import { suggestion } from "./words";

it("names an instrument only when the file does", () => {
  const gold = ["XAUUSD", "GC", "MGC", "MNQ"];
  expect(suggestion("XAUUSD1.csv", gold)).toBe("XAUUSD");
  expect(suggestion("xauusdm M5.csv", gold)).toBe("XAUUSD");
  expect(suggestion("MGCZ4.csv", gold)).toBe("MGC");
  expect(suggestion("COMEX_GC, 5.csv", gold)).toBe("GC");
  // Three contracts are called gold, so the trader has to say which.
  expect(suggestion("gold.csv", gold)).toBeNull();
  expect(suggestion("silver.csv", ["SI", "SIL", "XAGUSD"])).toBeNull();
  expect(suggestion("export.csv", ["USDJPY"])).toBe("USDJPY");
  expect(suggestion("export.csv", [])).toBeNull();
});
