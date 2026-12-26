import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { connectServer } from "./http";

const health = () => new Response('{"ok":true,"name":"traddy"}');
let answers: Array<() => Response | Promise<Response>>;
const asked = vi.fn(() => (answers.length > 1 ? answers.shift()! : answers[0]!)());

beforeEach(() => {
  vi.useFakeTimers();
  asked.mockClear();
  vi.stubGlobal("fetch", asked);
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.unstubAllEnvs();
});

const refuse = () => Promise.reject(new TypeError("Failed to fetch"));

async function open(hostname: string, protocol = "http:") {
  vi.stubGlobal("location", { hostname, protocol });
  const result = connectServer().then(
    (t) => t?.host ?? null,
    (e: Error) => e.message,
  );
  await vi.runAllTimersAsync();
  return result;
}

test("the page of a busy server waits for it, and never shows an empty Traddy instead", async () => {
  answers = [refuse, refuse, health];
  expect(await open("127.0.0.1")).toBe("server");
  expect(asked).toHaveBeenCalledTimes(3);
  answers = [refuse];
  expect(await open("localhost")).toBe("The Traddy server does not answer.");
});

test("a page from elsewhere uses the engine it carries when no server answers", async () => {
  answers = [refuse];
  expect(await open("example.com", "https:")).toBeNull();
  expect(asked).toHaveBeenCalledTimes(1);
  expect(await open("", "file:")).toBeNull();
  expect(asked).toHaveBeenCalledTimes(1);
});

test("a page that carries its engine as text never looks for a server, not even on this computer", async () => {
  vi.stubEnv("VITE_EMBED_ENGINE", "1");
  answers = [refuse];
  expect(await open("localhost")).toBeNull();
  expect(asked).not.toHaveBeenCalled();
});

test("another program on the same address is not mistaken for Traddy", async () => {
  answers = [() => new Response("<html>", { status: 404 })];
  expect(await open("localhost")).toBeNull();
  answers = [() => new Response("<html>hello</html>")];
  expect(await open("localhost")).toBeNull();
});
