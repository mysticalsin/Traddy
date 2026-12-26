import { expect, it } from "vitest";
import { placeCard, ringAround } from "./place";

const card = { width: 340, height: 240 };
const screen = { width: 1440, height: 900 };
const overlaps = (a: { x: number; y: number; width: number; height: number }, at: { left: number; top: number }) =>
  at.left < a.x + a.width && at.left + card.width > a.x && at.top < a.y + a.height && at.top + card.height > a.y;

it("sits beside its target without covering it", () => {
  for (const target of [
    { x: 0, y: 110, width: 207, height: 32 }, // the menu
    { x: 1320, y: 8, width: 107, height: 32 }, // the top bar
    { x: 208, y: 754, width: 1232, height: 146 }, // a strip at the bottom
    { x: 208, y: 104, width: 831, height: 649 }, // a large area on the left
  ]) {
    const at = placeCard(target, card, screen);
    expect(overlaps(target, at)).toBe(false);
    expect(at.left).toBeGreaterThanOrEqual(12);
    expect(at.left + card.width).toBeLessThanOrEqual(screen.width - 12);
    expect(at.top + card.height).toBeLessThanOrEqual(screen.height - 12);
  }
});

it("rests in the corner without a target, and stays on a small screen", () => {
  expect(placeCard(null, card, screen)).toEqual({ left: 1088, top: 648 });
  expect(placeCard({ x: 0, y: 0, width: 390, height: 300 }, card, { width: 390, height: 300 })).toEqual({ left: 38, top: 48 });
});

it("keeps all four sides of the frame on the screen", () => {
  expect(ringAround({ x: 0, y: 0, width: 1440, height: 900 }, 1440, 900)).toEqual({ left: 2, top: 2, width: 1436, height: 896 });
});
