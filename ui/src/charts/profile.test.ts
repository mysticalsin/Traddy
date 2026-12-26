import { describe, expect, it } from "vitest";
import { defaultProfile, importProfile, overlayInks, parseColor } from "./profile.ts";

describe("importProfile", () => {
  it("reads nested and flat keys and names what it used and ignored", () => {
    const r = importProfile({
      mainSeriesProperties: { candleStyle: { upColor: "#089981", downColor: "#F23645", drawWick: true } },
      "paneProperties.background": "rgba( 19, 23, 34, 1)",
      "mainSeriesProperties.haStyle.upColor": "#00ff00",
      symbolWatermarkProperties: { transparency: 90 },
    }, "Mine");
    expect(r.used.sort()).toEqual([
      "mainSeriesProperties.candleStyle.downColor", "mainSeriesProperties.candleStyle.drawWick",
      "mainSeriesProperties.candleStyle.upColor", "paneProperties.background",
    ]);
    expect(r.ignored.map((i) => i.key).sort()).toEqual(["mainSeriesProperties.haStyle.upColor", "symbolWatermarkProperties.transparency"]);
    expect(r.profile).toMatchObject({ name: "Mine", provisional: false });
    expect(r.profile.dark).toMatchObject({ upBody: "#089981", downBody: "#f23645", background: "rgb(19, 23, 34)" });
  });

  it("colours border and wick like the body unless they are given", () => {
    const { dark } = importProfile({ "mainSeriesProperties.candleStyle.upColor": "#0a0", "mainSeriesProperties.candleStyle.wickUpColor": "#fff" }).profile;
    expect(dark.upBorder).toBe("#0a0");
    expect(dark.upWick).toBe("#fff");
    expect(dark.downBorder).toBe(defaultProfile.dark.downBorder);
  });

  it("uses a dark base in both themes when the imported background is dark", () => {
    const { dark, light } = importProfile({ paneProperties: { background: "#000000" } }).profile;
    expect(light).toEqual(dark);
    expect(light.text).toBe(defaultProfile.dark.text);
    expect(overlayInks(light).ink).toBe("#f5f5f5");
  });

  it("finds keys inside a wrapper", () => {
    expect(importProfile({ overrides: { "paneProperties.background": "#ffffff" } }).used).toEqual(["overrides.paneProperties.background"]);
  });

  it("rejects values that are not colours and never throws on odd input", () => {
    const r = importProfile({ "paneProperties.background": "url(x)", "scalesProperties.textColor": 7, "mainSeriesProperties.candleStyle.drawBorder": "no" });
    expect(r.used).toEqual([]);
    expect(r.ignored).toHaveLength(3);
    expect(r.profile).toEqual(defaultProfile);
    for (const x of [null, 3, "x", [], { a: null }]) expect(importProfile(x).profile.provisional).toBe(true);
  });

  it("hides wicks and borders when the settings say so", () => {
    const { dark } = importProfile({ mainSeriesProperties: { candleStyle: { upColor: "#111111", borderUpColor: "#222222", drawBorder: false, drawWick: false } } }).profile;
    expect(dark.upBorder).toBe("#111111");
    expect(dark.upWick).toBe("transparent");
  });

  it("stays provisional when no candle colour was imported", () => {
    expect(importProfile({ "scalesProperties.textColor": "#888888" }).profile.provisional).toBe(true);
  });
});

it("parseColor accepts only complete colours", () => {
  expect(parseColor("#12")).toBeNull();
  expect(parseColor("rgb(300,0,0)")).toBeNull();
  expect(parseColor("rgba(1,2,3,.5)")?.css).toBe("rgba(1, 2, 3, 0.5)");
});
