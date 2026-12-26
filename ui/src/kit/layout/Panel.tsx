import { type ReactNode, useId } from "react";
import { cx } from "@/lib/cx";
import { SkeletonLines } from "../data/Skeleton";
import { EmptyState, ErrorState, StaleNote } from "../states/States";
import s from "./Panel.module.css";

/** What a panel shows instead of, or above, its body. */
export type PanelState =
  | { kind: "loading"; lines?: number }
  | { kind: "empty"; title: string; reason: ReactNode; action?: ReactNode }
  | { kind: "error"; title: string; detail?: ReactNode; onRetry?: () => void }
  /** The body still renders; the note above it says how old it is. */
  | { kind: "stale"; asOf: number; reason?: string };

export interface PanelProps {
  title?: string;
  count?: number;
  /** Usually a ProvenanceTag. */
  tag?: ReactNode;
  actions?: ReactNode;
  footer?: ReactNode;
  state?: PanelState | null;
  /** No padding around the body: for tables and charts. */
  flush?: boolean;
  children?: ReactNode;
  className?: string;
}

/** A bounded area with a title, and one of four designed states when its content is not there. */
export function Panel({ title, count, tag, actions, footer, state, flush, children, className }: PanelProps) {
  const id = useId();
  const replaced = state && state.kind !== "stale";
  const head = title || actions || tag;
  return (
    <section className={cx(s.panel, className)} aria-labelledby={title ? id : undefined} aria-busy={state?.kind === "loading" || undefined}>
      {head && (
        <header className={s.head}>
          {title && (
            <h2 className={s.title} id={id}>
              {title}
            </h2>
          )}
          {count !== undefined && <span className={cx(s.count, "num")}>{count.toLocaleString("en-US")}</span>}
          {tag}
          {actions && <div className={s.actions}>{actions}</div>}
        </header>
      )}
      {state?.kind === "stale" && (
        <div className={s.stale}>
          <StaleNote asOf={state.asOf} reason={state.reason} />
        </div>
      )}
      <div className={cx(s.body, head ? s.withHead : s.bare, flush && !replaced && s.flush)}>
        {state?.kind === "loading" ? (
          <SkeletonLines lines={state.lines ?? 4} />
        ) : state?.kind === "empty" ? (
          <EmptyState title={state.title} reason={state.reason} action={state.action} />
        ) : state?.kind === "error" ? (
          <ErrorState title={state.title} detail={state.detail} onRetry={state.onRetry} />
        ) : (
          children
        )}
      </div>
      {footer && !replaced && <footer className={s.foot}>{footer}</footer>}
    </section>
  );
}

/** Turns a useQuery result into a panel state. Null means the body is ready to show. */
export function panelState<T>(
  query: { data: T | null | undefined; error: unknown; loading: boolean; refetch?: () => void },
  opts: {
    /** What failed, in words: "The journal could not be read". */
    failed: string;
    lines?: number;
    isEmpty?: (data: T) => boolean;
    empty?: { title: string; reason: ReactNode; action?: ReactNode };
  },
): PanelState | null {
  if (query.error) return { kind: "error", title: opts.failed, detail: errorText(query.error), onRetry: query.refetch };
  if (query.data === undefined || query.data === null) return { kind: "loading", lines: opts.lines };
  if (opts.empty && opts.isEmpty?.(query.data)) return { kind: "empty", ...opts.empty };
  return null;
}

/** The readable part of whatever was thrown, with the engine's hint about what to do when it gave one. */
export function errorText(error: unknown): string {
  if (typeof error === "string") return error;
  if (error && typeof error === "object" && "message" in error && typeof error.message === "string" && error.message)
    return "hint" in error && typeof error.hint === "string" && error.hint ? `${error.message} ${error.hint}` : error.message;
  return "No reason was given.";
}
