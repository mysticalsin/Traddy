import { describe, expect, it } from "vitest";
import { comboCaps, matches } from "./hotkeys";

const key = (k: string, mods: Partial<Record<"ctrlKey" | "metaKey" | "altKey" | "shiftKey", boolean>> = {}) => ({
  key: k,
  ctrlKey: false,
  metaKey: false,
  altKey: false,
  shiftKey: false,
  ...mods,
});

describe("matches", () => {
  it("maps mod to Cmd on a Mac and Ctrl elsewhere", () => {
    expect(matches("mod+k", key("k", { metaKey: true }), true)).toBe(true);
    expect(matches("mod+k", key("k", { ctrlKey: true }), false)).toBe(true);
    expect(matches("mod+k", key("k", { ctrlKey: true }), true)).toBe(false);
    expect(matches("mod+k", key("k"), false)).toBe(false);
  });
  it("does not steal browser combos for plain keys", () => {
    expect(matches("s", key("s"), false)).toBe(true);
    expect(matches("s", key("s", { ctrlKey: true }), false)).toBe(false);
    expect(matches("s", key("S", { shiftKey: true }), false)).toBe(false);
  });
  it("accepts shifted punctuation and named keys", () => {
    expect(matches("?", key("?", { shiftKey: true }), false)).toBe(true);
    expect(matches("+", key("+", { shiftKey: true }), false)).toBe(true);
    expect(matches("space", key(" "), false)).toBe(true);
    expect(matches("arrowleft", key("ArrowLeft", { shiftKey: true }), false)).toBe(false);
    expect(matches("shift+arrowleft", key("ArrowLeft", { shiftKey: true }), false)).toBe(true);
  });
});

it("draws key caps", () => {
  expect(comboCaps("mod+k", true)).toEqual(["⌘", "K"]);
  expect(comboCaps("mod+shift+arrowup", false)).toEqual(["Ctrl", "Shift", "↑"]);
  expect(comboCaps(",", false)).toEqual([","]);
});
