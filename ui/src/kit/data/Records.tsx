import { Check } from "@phosphor-icons/react/Check";
import { Copy } from "@phosphor-icons/react/Copy";
import { type ReactNode, useMemo, useState } from "react";
import { cx } from "@/lib/cx";
import { copyText } from "@/lib/exportText";
import { IconButton } from "../forms/Button";
import { toast } from "../overlays/Toast";
import { diffLines } from "./diff";
import s from "./Records.module.css";

export interface TimelineEntry {
  id: string | number;
  /** Already formatted. */
  time: string;
  title: ReactNode;
  detail?: ReactNode;
  /** Gets the hand. At most one entry. */
  current?: boolean;
  /** Not reached yet. */
  future?: boolean;
  tone?: "warn" | "danger";
}

/** Things in the order they happened, as ticks on one line. */
export function Timeline({ label, entries }: { label: string; entries: readonly TimelineEntry[] }) {
  return (
    <ol className={s.timeline} aria-label={label}>
      {entries.map((e) => (
        <li key={e.id} className={cx(s.entry, e.current && s.current, e.future && s.future, e.tone && s[e.tone])} aria-current={e.current ? "step" : undefined}>
          <span className={cx(s.time, "num")}>{e.time}</span>
          <div className={s.what}>
            <div className={s.title}>{e.title}</div>
            {e.detail && <div className={s.detail}>{e.detail}</div>}
          </div>
        </li>
      ))}
    </ol>
  );
}

export interface LedgerRow {
  /** One independent kind of evidence. Two signals from the same source belong in one row. */
  group: string;
  for?: ReactNode;
  against?: ReactNode;
}

/** Evidence for and against, one row per independent group. */
export function Ledger({ label, rows }: { label: string; rows: readonly LedgerRow[] }) {
  const count = (side: "for" | "against") => rows.filter((r) => r[side]).length;
  const cell = (node: ReactNode) => <td>{node || <span className={s.none}>Nothing</span>}</td>;
  return (
    <table className={s.ledger} aria-label={label}>
      <thead>
        <tr>
          <th scope="col">Evidence</th>
          <th scope="col">
            For<span className={cx(s.tally, "num")}>{count("for")}</span>
          </th>
          <th scope="col">
            Against<span className={cx(s.tally, "num")}>{count("against")}</span>
          </th>
        </tr>
      </thead>
      <tbody>
        {rows.map((r) => (
          <tr key={r.group}>
            <th scope="row">{r.group}</th>
            {cell(r.for)}
            {cell(r.against)}
          </tr>
        ))}
      </tbody>
    </table>
  );
}

/** Copies `text` and confirms with a tick. */
export function CopyButton({ text, label = "Copy" }: { text: string; label?: string }) {
  const [done, setDone] = useState(false);
  return (
    <IconButton
      size="sm"
      label={done ? "Copied" : label}
      icon={done ? <Check weight="light" size={16} /> : <Copy weight="light" size={16} />}
      onClick={async () => {
        if (!(await copyText(text))) return toast("The browser blocked copying. Select the text and copy it by hand.", "warn");
        setDone(true);
        window.setTimeout(() => setDone(false), 1500);
      }}
    />
  );
}

/** Code or raw text, with a copy button. */
export function CodeBlock({ code, title = "Text" }: { code: string; title?: string }) {
  return (
    <div className={s.code}>
      <div className={s.codeHead}>
        <span>{title}</span>
        <CopyButton text={code} label={`Copy ${title}`} />
      </div>
      <pre tabIndex={0} aria-label={title}>
        <code>{code}</code>
      </pre>
    </div>
  );
}

const CONTEXT = 3;

/** What changed between two texts, line by line. Long unchanged stretches are folded. */
export function DiffView({ before, after, beforeLabel = "Before", afterLabel = "After" }: { before: string; after: string; beforeLabel?: string; afterLabel?: string }) {
  const lines = useMemo(() => diffLines(before, after), [before, after]);
  const count = (kind: string) => lines.filter((l) => l.kind === kind).length;
  const near = lines.map((_, i) => lines.slice(Math.max(0, i - CONTEXT), i + CONTEXT + 1).some((l) => l.kind !== "same"));
  const changed = near.some(Boolean);
  const out: ReactNode[] = [];
  for (let i = 0; i < lines.length && changed; i++) {
    const l = lines[i]!;
    if (!near[i]) {
      let end = i;
      while (end < lines.length && !near[end]) end++;
      out.push(
        <div key={i} className={s.gap}>
          {end - i} unchanged {end - i === 1 ? "line" : "lines"}
        </div>,
      );
      i = end - 1;
      continue;
    }
    out.push(
      <div key={i} className={cx(s.line, s[l.kind])}>
        <span aria-hidden>{l.kind === "added" ? "+" : l.kind === "removed" ? "\u2212" : ""}</span>
        <span>
          {l.kind !== "same" && <span className="visually-hidden">{l.kind}: </span>}
          {l.text || " "}
        </span>
      </div>,
    );
  }
  return (
    <div className={s.diff} role="group" aria-label={`Changes from ${beforeLabel} to ${afterLabel}`}>
      <div className={cx(s.diffHead, "num")}>
        <span>
          {beforeLabel} to {afterLabel}
        </span>
        <span>{changed ? `${count("added")} added, ${count("removed")} removed` : "No changes"}</span>
      </div>
      {changed && (
        <div className={s.diffBody} tabIndex={0} role="region" aria-label="Changed lines">
          {out}
        </div>
      )}
    </div>
  );
}
