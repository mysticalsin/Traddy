import { MagnifyingGlass } from "@phosphor-icons/react/MagnifyingGlass";
import { type KeyboardEvent, useDeferredValue, useEffect, useId, useMemo, useRef, useState } from "react";
import { Kbd } from "@/kit";
import { BareDialog } from "@/kit/overlays/Dialog";
import { cx } from "@/lib/cx";
import { fuzzyScore } from "@/lib/fuzzy";
import { useHotkeyList } from "@/lib/hotkeys";
import { type Command, useCommandSets } from "./commands";
import s from "./Palette.module.css";

interface Entry extends Command {
  group: string;
}

function search(entries: readonly Entry[], query: string): Entry[] {
  if (query.trim() === "") return [...entries];
  return entries
    .map((e) => {
      const direct = fuzzyScore(query, e.label);
      // A hit in the keywords counts for less than one in the name on screen.
      const extra = fuzzyScore(query, `${e.keywords ?? ""} ${e.hint ?? ""}`);
      const score = Math.max(direct ?? Number.NEGATIVE_INFINITY, extra === null ? Number.NEGATIVE_INFINITY : extra - 12);
      return { e, score };
    })
    .filter((x) => x.score > -10)
    .sort((a, b) => b.score - a.score)
    .map((x) => x.e);
}

function PaletteBody({ onClose }: { onClose: () => void }) {
  const sets = useCommandSets();
  const keys = useHotkeyList();
  const [query, setQuery] = useState("");
  const [at, setAt] = useState(0);
  const deferred = useDeferredValue(query);
  const id = useId();
  const list = useRef<HTMLDivElement>(null);
  const entries = useMemo(() => [...sets].reverse().flatMap((x) => x.commands.map((c) => ({ ...c, group: x.group }))), [sets]);
  const hits = useMemo(() => search(entries, deferred), [entries, deferred]);
  const current = Math.min(at, hits.length - 1);
  const grouped = deferred.trim() === "";

  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }, [current, hits]);

  const pick = (e: Entry | undefined) => {
    if (!e) return;
    onClose();
    // After the dialog has handed focus back, so a command may move it on.
    window.setTimeout(e.run, 0);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const next = { ArrowDown: current + 1, ArrowUp: current - 1, PageDown: current + 8, PageUp: current - 8 }[e.key];
    if (next !== undefined && hits.length > 0) {
      e.preventDefault();
      const paged = e.key.startsWith("Page");
      setAt(paged ? Math.max(0, Math.min(hits.length - 1, next)) : (next + hits.length) % hits.length);
    } else if (e.key === "Enter" && !e.nativeEvent.isComposing) {
      e.preventDefault();
      pick(hits[current]);
    }
  };

  return (
    <>
      <div className={s.search}>
        <MagnifyingGlass weight="light" size={18} aria-hidden />
        <input
          data-autofocus
          type="text"
          role="combobox"
          aria-expanded="true"
          aria-controls={`${id}-list`}
          aria-activedescendant={hits.length > 0 ? `${id}-${current}` : undefined}
          aria-label="Search places and commands"
          placeholder="Go to a place or run a command"
          autoComplete="off"
          spellCheck={false}
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setAt(0);
          }}
          onKeyDown={onKeyDown}
        />
        <Kbd combo="escape" />
      </div>
      <div ref={list} id={`${id}-list`} role="listbox" aria-label="Results" className={s.list}>
        {hits.map((h, i) => (
          <div key={`${h.group}/${h.id}`} role="presentation">
            {grouped && h.group !== hits[i - 1]?.group && (
              <div className={s.group} role="presentation">
                {h.group}
              </div>
            )}
            {/* The keyboard path is the input above; this row only answers the pointer. */}
            <div
              id={`${id}-${i}`}
              role="option"
              aria-selected={i === current}
              className={cx(s.item, i === current && s.current)}
              onPointerMove={() => i !== current && setAt(i)}
              onClick={() => pick(h)}
            >
              <span className={s.icon}>{h.icon}</span>
              <span className={s.label}>{h.label}</span>
              {h.hint && <span className={s.hint}>{h.hint}</span>}
              {/* The open place may use the key of another place for itself. */}
              {h.combo && (h.group !== "Places" || keys.findLast((k) => k.combo === h.combo)?.group === "Places") && <Kbd combo={h.combo} />}
            </div>
          </div>
        ))}
        {hits.length === 0 && <p className={s.none}>Nothing matches “{deferred.trim()}”. Try a place such as Journal, or a verb such as switch.</p>}
      </div>
    </>
  );
}

/** Search over places, actions and whatever the open workspace has registered. */
export function Palette({ open, onClose }: { open: boolean; onClose: () => void }) {
  return (
    <BareDialog open={open} onClose={onClose} title="Command palette">
      <PaletteBody onClose={onClose} />
    </BareDialog>
  );
}
