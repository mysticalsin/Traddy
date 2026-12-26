import { readFileSync } from "node:fs";
import { expect, test } from "vitest";

const page = readFileSync(new URL("../index.html", import.meta.url), "utf8");

test("the page is never blank, not even where a host refuses its program", () => {
  const root = /<div id="root">([\s\S]*?)<\/div>/.exec(page)?.[1] ?? "";
  expect(root).toContain("Traddy is starting.");
  expect(root).toContain("not allowed to load its own files");
  // The local server refuses scripts written inside the page, so the words cannot depend on one.
  expect(page).not.toMatch(/<script(?![^>]*\ssrc=)/);
});
