import { afterEach, describe, expect, it, vi } from "vitest";
import { readStored, removeStored, writeStored } from "./storage";

afterEach(() => vi.unstubAllGlobals());

describe("storage", () => {
  it("keeps values in memory when localStorage is missing", () => {
    vi.stubGlobal("localStorage", undefined);
    expect(readStored("a", 1)).toBe(1);
    writeStored("a", 2);
    expect(readStored("a", 1)).toBe(2);
    removeStored("a");
    expect(readStored("a", 1)).toBe(1);
  });
  it("survives a localStorage that throws", () => {
    const boom = () => {
      throw new Error("blocked");
    };
    vi.stubGlobal("localStorage", { getItem: boom, setItem: boom, removeItem: boom });
    writeStored("b", { x: 1 });
    expect(readStored("b", null)).toEqual({ x: 1 });
    expect(() => removeStored("b")).not.toThrow();
  });
  it("reads and writes the browser copy, and falls back on damaged text", () => {
    const m = new Map<string, string>();
    vi.stubGlobal("localStorage", {
      getItem: (k: string) => m.get(k) ?? null,
      setItem: (k: string, v: string) => m.set(k, v),
      removeItem: (k: string) => m.delete(k),
    });
    writeStored("c", [1]);
    expect(m.get("traddy:c")).toBe("[1]");
    m.set("traddy:c", "{broken");
    expect(readStored("c", "fallback")).toBe("fallback");
  });
});
