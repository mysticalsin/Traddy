import type { ReactNode } from "react";
import { cx } from "@/lib/cx";
import s from "./Workspace.module.css";

export interface WorkspaceProps {
  title: string;
  /** One line that says what this place is for. */
  subtitle?: ReactNode;
  actions?: ReactNode;
  /** Usually a Toolbar or Tabs. */
  toolbar?: ReactNode;
  /** Space around the body. Leave it off when the body is Panels, so their lines meet the frame. */
  padded?: boolean;
  children: ReactNode;
}

/** The frame of every place in Traddy: title line, optional toolbar and a body that scrolls inside. */
export function Workspace({ title, subtitle, actions, toolbar, padded, children }: WorkspaceProps) {
  return (
    <section className={s.root} aria-label={title}>
      <header className={s.head}>
        <div className={s.titles}>
          <h1 className={s.title}>{title}</h1>
          {subtitle && <p className={s.subtitle}>{subtitle}</p>}
        </div>
        {actions && <div className={s.actions}>{actions}</div>}
      </header>
      {toolbar && <div className={s.toolbar}>{toolbar}</div>}
      <div className={cx(s.body, padded && s.padded)}>{children}</div>
    </section>
  );
}
