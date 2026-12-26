import { expect, test } from "vitest";
import { share } from "./share";

const copy = <T,>(v: T) => JSON.parse(JSON.stringify(v)) as T;

test("an equal answer keeps the old object", () => {
  const a = { orders: [{ id: "1", price: 2 }], meta: { clock: 5 } };
  expect(share(a, copy(a))).toBe(a);
});

test("only the changed branch is new", () => {
  const a = { orders: [{ id: "1" }, { id: "2" }], meta: { clock: 5 } };
  const b = copy(a);
  b.meta.clock = 6;
  const c = share(a, b);
  expect(c).not.toBe(a);
  expect(c.orders).toBe(a.orders);
  expect(c.meta).toEqual({ clock: 6 });
});

test("added, removed and emptied values are seen", () => {
  expect(share([1, 2], [1])).toEqual([1]);
  expect(share<number[]>([1], [1, 2])).toEqual([1, 2]);
  expect(share<unknown>({ a: null }, {})).toEqual({});
  expect(share<unknown>({ a: 1 }, { a: undefined })).toEqual({ a: undefined });
  expect(share<unknown>({ a: undefined }, { b: undefined })).toEqual({ b: undefined });
  expect(share<unknown>([], {})).toEqual({});
});
