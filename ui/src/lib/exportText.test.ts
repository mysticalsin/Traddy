import { describe, expect, it } from "vitest";
import { toCsv } from "./exportText";

describe("toCsv", () => {
  it("quotes commas, quotes and line breaks", () => {
    expect(toCsv([["a,b", 'say "x"', "l1\nl2", 1.5, null]])).toBe('"a,b","say ""x""","l1\nl2",1.5,');
  });
  it("disarms spreadsheet formulas but leaves numbers alone", () => {
    expect(toCsv([["=1+1", "@x", "-5", -5]])).toBe("'=1+1,'@x,-5,-5");
  });
});
