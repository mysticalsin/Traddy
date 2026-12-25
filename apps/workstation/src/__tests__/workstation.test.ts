import { describe, expect, it } from "vitest";
import fs from "node:fs";
import path from "node:path";

describe("Neon Swarm V8 Design & Provenance Invariants", () => {
  it("preserves exact luxury monochrome dark and light shell tokens", () => {
    const css = fs.readFileSync(path.resolve(__dirname, "../styles/theme.css"), "utf8");
    expect(css).toContain("#101010");
    expect(css).toContain("#191919");
    expect(css).toContain("#f5f5f5");
    expect(css).toContain("#fafafa");
    expect(css).toContain("#ffffff");
    expect(css).toContain("#151515");
    expect(css).toContain("prefers-reduced-motion");
  });

  it("includes all 12 mandated V8 workspaces", () => {
    const app = fs.readFileSync(path.resolve(__dirname, "../App.tsx"), "utf8");
    for (const ws of [
      "command-center",
      "terminal",
      "market",
      "news",
      "strategy-ide",
      "backtest",
      "replay",
      "journal",
      "funded-accounts",
      "library",
      "swarm",
      "memory",
    ]) {
      expect(app).toContain(`"${ws}"`);
    }
  });
});
