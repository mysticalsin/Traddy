import { type KeyboardEvent, useEffect, useId, useMemo, useRef, useState } from "react";
import { TextInput } from "@/kit";
import { cx } from "@/lib/cx";
import { formatTime } from "@/lib/format";
import { useNow } from "@/lib/hooks";
import { cityOf, findZones, regionOf, utcOffset } from "./zones";
import s from "./preferences.module.css";

/** Rows drawn at once. Typing two letters narrows the list far below this. */
const SHOWN = 60;

/** A searchable list of time zones. An empty value follows the computer. */
export function ZonePicker({ value, onChange }: { value: string; onChange: (zone: string) => void }) {
  const [text, setText] = useState("");
  const [cursor, setCursor] = useState(0);
  const now = useNow(1000);
  const id = useId();
  const list = useRef<HTMLUListElement>(null);
  const own = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  const hits = useMemo(() => {
    const found = findZones(text);
    // Without a search the chosen zone leads, so it never has to be hunted for.
    return text.trim() ? found : ["", ...(value ? [value] : []), ...found.filter((z) => z !== value)];
  }, [text, value]);
  const shown = hits.slice(0, SHOWN);
  const at = Math.min(cursor, shown.length - 1);

  useEffect(() => {
    list.current?.querySelector(`[data-at="${at}"]`)?.scrollIntoView({ block: "nearest" });
  }, [at]);

  const pick = (zone: string) => {
    setText("");
    setCursor(0);
    onChange(zone);
  };
  const onKeyDown = (e: KeyboardEvent) => {
    const next = { ArrowDown: at + 1, ArrowUp: at - 1, PageDown: at + 8, PageUp: at - 8 }[e.key];
    if (next !== undefined) {
      e.preventDefault();
      setCursor(Math.max(0, Math.min(shown.length - 1, next)));
    } else if (e.key === "Enter" && shown[at] !== undefined) {
      e.preventDefault();
      pick(shown[at]);
    } else if (e.key === "Escape" && text) {
      e.stopPropagation();
      setText("");
    }
  };

  return (
    <div className={s.zones}>
      <TextInput
        label="Search time zones"
        placeholder="City, region or exchange"
        value={text}
        onChange={(t) => {
          setText(t);
          setCursor(0);
        }}
        onKeyDown={onKeyDown}
        role="combobox"
        aria-expanded
        aria-autocomplete="list"
        aria-controls={id}
        aria-activedescendant={at >= 0 ? `${id}-${at}` : undefined}
        autoComplete="off"
        spellCheck={false}
      />
      <ul ref={list} id={id} role="listbox" aria-label="Time zones" className={s.zoneList}>
        {shown.map((z, i) => {
          const real = z || own;
          return (
            <li key={z || "own"} id={`${id}-${i}`} data-at={i} role="option" aria-selected={z === value} className={cx(s.zone, i === at && s.zoneAt)} onClick={() => pick(z)}>
              <span className={s.zoneName}>{z ? cityOf(z) : `This computer's zone, ${cityOf(own)}`}</span>
              <span className={s.quiet}>{regionOf(z)}</span>
              <span className={cx(s.quiet, "num")}>{utcOffset(real, now)}</span>
              <span className="num">{formatTime(now, real)}</span>
            </li>
          );
        })}
      </ul>
      <p className={s.quiet} role="status">
        {hits.length === 0 ? `No zone matches "${text}". Try the nearest large city.` : hits.length > SHOWN ? `${SHOWN} of ${hits.length} shown. Type to narrow the list.` : text ? `${hits.length} found. Enter picks the marked one.` : ""}
      </p>
    </div>
  );
}
