import type { Order, OrderOutcome, OrderRequest, OrderType, Position, RpcError, SessionModifyParams, SessionView, Side, StopOn, Tf } from "@/api";

/** The order being written. It lives on the desk because the ticket, the chart lines and the keyboard all edit it. */
export interface Ticket {
  side: Side;
  kind: OrderType;
  qty: number | null;
  /** Limit or stop price. Unused for market orders. */
  price: number | null;
  stop: number | null;
  target: number | null;
  /** Share of equity to risk, in percent. While set, the size follows the stop. Empty means a size typed by hand. */
  followRisk: number | null;
}

/** Which price the next click on the chart sets. */
export type Aim = "entry" | "stop" | "target";

/** One paper session on screen, and everything a trader can do to it. Made by `useDesk`. */
export interface Desk {
  id: string | undefined;
  /** The session as it stands. Parts that did not change keep their identity between steps. */
  view: SessionView | undefined;
  /** The session could not be read. */
  error: RpcError | undefined;
  loading: boolean;
  /** Reads the session again after `error`. */
  retry: () => void;

  playing: boolean;
  /** Base bars per second while playing. */
  speed: number;
  setSpeed: (barsPerSecond: number) => void;
  play: () => void;
  pause: () => void;
  /** Moves forward this many base bars. */
  step: (bars: number) => void;
  /** Runs forward until something happens. `pause` stops the search. */
  nextEvent: () => void;
  seek: (to: number) => void;
  stopOn: StopOn;
  setStopOn: (s: StopOn) => void;
  /** The zone times are shown in. */
  zone: string;
  /** Bar length of the stored data, once known. */
  baseTf: Tf | undefined;
  /** Finished and halted sessions can be read, not traded. */
  readOnly: boolean;
  /** The replay clock has reached the last bar. */
  atEnd: boolean;

  /** Resolves to the outcome, or undefined when the request failed; the failure is in `actionError`. */
  order: (req: OrderRequest) => Promise<OrderOutcome | undefined>;
  cancel: (orderId: string) => Promise<boolean>;
  modify: (p: Omit<SessionModifyParams, "id">) => Promise<boolean>;
  close: (positionId: string, qty?: number) => Promise<boolean>;
  flatten: () => Promise<boolean>;
  decide: (proposalId: string, approve: boolean, reason?: string) => Promise<boolean>;
  finish: () => Promise<boolean>;

  /** A change the trader asked for is on its way. Playing alone does not set it. */
  busy: boolean;
  /** The last change that failed. Cleared by the next one. */
  actionError: RpcError | undefined;
  clearError: () => void;

  /** The open order ticket, or null when it is closed. */
  ticket: Ticket | null;
  setTicket: (t: Ticket | null) => void;
  aim: Aim | null;
  setAim: (a: Aim | null) => void;
  /** The order, position or trade the trader picked in the blotter. */
  picked: string | null;
  pick: (id: string | null) => void;
  /** What the chart lines and the shortcuts act on: the picked item while it is open, else the first open one. */
  focus: { position?: Position; order?: Order };
}
