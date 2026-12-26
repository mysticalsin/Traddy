import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { COVERED } from "./States";

test("the engine still says it in the words the interface looks for", () => {
  const engine = readFileSync(new URL("../../../../crates/app/src/market.rs", import.meta.url), "utf8");
  expect(engine).toContain(COVERED);
});
