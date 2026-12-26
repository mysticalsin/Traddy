import { describe, expect, it } from "vitest";
import * as f from "./format";

describe("numbers", () => {
  it("prints prices with the instrument's decimals", () => {
    expect(f.formatPrice(1.084, 5)).toBe("1.08400");
    expect(f.formatPrice(20415.5, 2)).toBe("20,415.50");
    expect(f.formatPrice(-3.5, 1)).toBe("−3.5");
  });
  it("shows a dash, never a zero, for missing values", () => {
    for (const g of [f.formatPrice, f.formatR, f.formatPercent, f.formatQuantity, f.formatDuration, f.formatRelative, f.formatDate, f.formatTime, f.formatDateTime, f.formatMoney])
      for (const v of [null, undefined, Number.NaN]) expect(g(v)).toBe("–");
  });
  it("converts integer micros to money", () => {
    expect(f.formatMoney(1_234_560_000)).toBe("$1,234.56");
    expect(f.formatMoney(-250_000_000)).toBe("−$250.00");
    expect(f.formatMoney(250_000_000, { plus: true })).toBe("+$250.00");
    expect(f.formatMoney(5_000_000n, { currency: "EUR", decimals: 0 })).toBe("€5");
    expect(f.formatMoney(5_000_000, { currency: "CHF" })).toBe("CHF\u00a05.00");
  });
  it("never puts a sign on something that prints as zero", () => {
    expect(f.formatMoney(-1000)).toBe("$0.00");
    expect(f.formatR(0)).toBe("0.00R");
    expect(f.formatR(-0.001)).toBe("0.00R");
  });
  it("signs R multiples and percents", () => {
    expect(f.formatR(1.8, 1)).toBe("+1.8R");
    expect(f.formatR(-1, 1)).toBe("−1.0R");
    expect(f.formatPercent(0.1234)).toBe("12.3%");
    expect(f.formatPercent(-0.05, 0)).toBe("−5%");
    expect(f.formatPercent(0.05, 0, true)).toBe("+5%");
  });
  it("trims quantities", () => {
    expect(f.formatQuantity(10000)).toBe("10,000");
    expect(f.formatQuantity(0.1)).toBe("0.1");
  });
  it("prints file sizes", () => {
    expect(f.formatBytes(900)).toBe("900 B");
    expect(f.formatBytes(1_400_000)).toBe("1.4 MB");
  });
});

describe("time", () => {
  const summer = Date.UTC(2026, 6, 1, 13, 5, 9);
  it("prints durations with two units", () => {
    expect(f.formatDuration(340)).toBe("340ms");
    expect(f.formatDuration(12_000)).toBe("12s");
    expect(f.formatDuration(249_000)).toBe("4m 09s");
    expect(f.formatDuration(3 * 3_600_000 + 300_000)).toBe("3h 05m");
    expect(f.formatDuration(52 * 3_600_000)).toBe("2d 4h");
  });
  it("prints ages both ways", () => {
    expect(f.formatRelative(1000, 3000)).toBe("just now");
    expect(f.formatRelative(0, 240_000)).toBe("4m ago");
    expect(f.formatRelative(7_200_000, 0)).toBe("in 2h");
  });
  it("prints an instant in the chosen zone and names it", () => {
    expect(f.formatDateTime(summer)).toBe("01 Jul 2026 13:05 UTC");
    expect(f.formatTime(summer, "Europe/London")).toBe("14:05");
    expect(f.formatTime(summer, "America/New_York", true)).toBe("09:05:09");
    expect(f.formatDate(Date.UTC(2026, 6, 1, 23), "Asia/Tokyo")).toBe("02 Jul 2026");
  });
  it("prints midnight as 00:00", () => {
    expect(f.formatTime(Date.UTC(2026, 0, 1), "UTC")).toBe("00:00");
  });
  it("round-trips wall time through a zone, on both sides of a clock change", () => {
    for (const zone of ["UTC", "Europe/London", "America/New_York", "Asia/Kolkata"])
      for (const at of [Date.UTC(2026, 0, 15, 12, 30), Date.UTC(2026, 6, 15, 12, 30), Date.UTC(2026, 2, 29, 3, 0), Date.UTC(2026, 9, 25, 4, 0)])
        expect(f.zonedToMs(f.msToZonedInput(at, zone), zone)).toBe(at);
  });
  it("moves forward through the skipped hour and takes the first repeated hour", () => {
    // London skips 01:00 to 02:00 on 29 March 2026 and repeats it on 25 October 2026.
    expect(f.zonedToMs("2026-03-29T01:30", "Europe/London")).toBe(Date.UTC(2026, 2, 29, 1, 30));
    expect(f.zonedToMs("2026-10-25T01:30", "Europe/London")).toBe(Date.UTC(2026, 9, 25, 0, 30));
  });
  it("rejects text that is not a date", () => {
    expect(f.zonedToMs("tomorrow")).toBeNull();
  });
});
