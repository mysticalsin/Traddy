import type { Trouble } from "./vault";

/** From the page to the worker. */
export type ToWorker = { start: WebAssembly.Module } | { id: number; request: string } | "flush" | "close";

/** From the worker to the page. */
export type FromWorker = "hello" | "ownWork" | "takenOver" | "closed" | { ready: Trouble | null } | { id: number; answer: string };
