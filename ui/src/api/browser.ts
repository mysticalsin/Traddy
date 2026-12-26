import type { Transport } from "./client";

/** Runs the same engine inside this page, in a worker, with its data kept in this browser. */
export async function connectBrowser(): Promise<Transport> {
  throw new Error("The in-page engine is being connected.");
}
