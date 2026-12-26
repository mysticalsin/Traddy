import { type ReactNode, useId } from "react";
import { cx } from "@/lib/cx";
import s from "./Report.module.css";

/** A titled part of the report. The heading takes focus when the contents list jumps to it. */
export function Part({ id, title, about, aside, children, flush }: { id: string; title: string; about?: ReactNode; aside?: ReactNode; children: ReactNode; flush?: boolean }) {
  const label = useId();
  return (
    <section id={id} className={s.part} aria-labelledby={label}>
      <header>
        <div>
          <h2 id={label} tabIndex={-1}>
            {title}
          </h2>
          {about && <p>{about}</p>}
        </div>
        {aside}
      </header>
      <div className={cx(!flush && s.inset)}>{children}</div>
    </section>
  );
}
