import type { CSSProperties, HTMLAttributes, ReactNode } from "react";
import { cx } from "@/lib/cx";
import s from "./Flow.module.css";

type Gap = 0 | 1 | 2 | 3 | 4 | 5 | 6;
interface FlowProps extends HTMLAttributes<HTMLDivElement> {
  /** Step on the spacing scale: 1 is 4px, 2 is 8px, 3 is 12px, 4 is 16px, 5 is 24px, 6 is 32px. */
  gap?: Gap;
  align?: CSSProperties["alignItems"];
  justify?: CSSProperties["justifyContent"];
}

/** Children on top of each other with an even gap. */
export function Stack({ gap = 3, align, justify, className, style, ...rest }: FlowProps) {
  return <div className={cx(s.stack, s[`g${gap}`], className)} style={{ alignItems: align, justifyContent: justify, ...style }} {...rest} />;
}

/** Children side by side, centred on one line. */
export function Row({ gap = 2, align = "center", justify, wrap, className, style, ...rest }: FlowProps & { wrap?: boolean }) {
  return (
    <div
      className={cx(s.row, s[`g${gap}`], wrap && s.wrap, className)}
      style={{ alignItems: align, justifyContent: justify, ...style }}
      {...rest}
    />
  );
}

/** A hairline between things. */
export function Divider({ vertical }: { vertical?: boolean }) {
  return <hr className={cx(s.divider, vertical ? s.v : s.h)} aria-orientation={vertical ? "vertical" : "horizontal"} />;
}

/** A named strip of controls. */
export function Toolbar({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className={s.toolbar} role="group" aria-label={label}>
      {children}
    </div>
  );
}

/** Grid of Panels that share one hairline. Collapses to one column when the workspace is narrow. */
export function Panels({
  columns = "minmax(0, 1fr)",
  rows,
  fill,
  children,
}: {
  /** grid-template-columns, for example "2fr 1fr". */
  columns?: string;
  /** grid-template-rows, used with `fill`. */
  rows?: string;
  /** Take the full height of the parent, so each panel scrolls inside itself. */
  fill?: boolean;
  children: ReactNode;
}) {
  const style = { "--cols": columns, "--rows": rows ?? "minmax(0, 1fr)" } as CSSProperties;
  return (
    <div className={cx(s.panels, fill && s.fill)} style={style}>
      {children}
    </div>
  );
}
