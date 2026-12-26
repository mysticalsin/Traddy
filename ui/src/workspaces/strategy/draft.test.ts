import { afterEach, expect, it } from "vitest";
import { removeStored, writeStored } from "@/lib/storage";
import { asNew, blank, type Draft, NEW, opening } from "./draft";

const named = (name: string): Draft => ({ spec: { ...blank(), name }, off: [] });

afterEach(() => [NEW, "s-1"].forEach((k) => removeStored(`strategy:draft:${k}`)));

it("opens a new strategy as it was given, even while another unsaved one is still stored", () => {
  writeStored(`strategy:draft:${NEW}`, named("Old and unsaved"));
  expect(opening(NEW, null, named("Fresh")).spec.name).toBe("Fresh");
});

it("goes on with the edits left behind on a saved strategy", () => {
  const saved = { ...asNew(blank()), id: "s-1", name: "Saved" };
  expect(opening("s-1", saved, { spec: saved, off: [] }).spec.name).toBe("Saved");
  writeStored("strategy:draft:s-1", named("Edited"));
  expect(opening("s-1", saved, { spec: saved, off: [] }).spec.name).toBe("Edited");
});
