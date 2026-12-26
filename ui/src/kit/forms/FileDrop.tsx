import { FileArrowUp } from "@phosphor-icons/react/FileArrowUp";
import { type ReactNode, useState } from "react";
import { cx } from "@/lib/cx";
import { formatBytes } from "@/lib/format";
import { useFieldProps } from "./Field";
import s from "./FileDrop.module.css";

export interface DroppedFile<T> {
  name: string;
  size: number;
  content: T;
}

interface Base {
  /** What to drop, as an instruction: "Drop a CSV of candles, or choose a file". */
  label: string;
  hint?: ReactNode;
  /** File endings, for example [".csv", ".json"]. Anything else is refused with a reason. */
  accept?: readonly string[];
  maxBytes?: number;
  multiple?: boolean;
}
type FileDropProps = Base &
  ({ as?: "text"; onFiles: (files: DroppedFile<string>[]) => void } | { as: "bytes"; onFiles: (files: DroppedFile<Uint8Array>[]) => void });

/** Drop files here or click to pick them. Gives back their text, or their bytes with `as="bytes"`. */
export function FileDrop(props: FileDropProps) {
  const { label, hint, accept, maxBytes = 50_000_000, multiple } = props;
  const [over, setOver] = useState(false);
  const [last, setLast] = useState("");
  const [error, setError] = useState("");
  const wiring = useFieldProps({ label });

  const take = async (list: FileList | null) => {
    const files = [...(list ?? [])].slice(0, multiple ? undefined : 1);
    if (files.length === 0) return;
    setError("");
    for (const f of files) {
      if (accept && !accept.some((a) => f.name.toLowerCase().endsWith(a))) return setError(`${f.name} was not read. Use a file ending in ${accept.join(" or ")}.`);
      if (f.size > maxBytes) return setError(`${f.name} is ${formatBytes(f.size)}. The limit is ${formatBytes(maxBytes)}.`);
    }
    try {
      if (props.as === "bytes") {
        props.onFiles(await Promise.all(files.map(async (f) => ({ name: f.name, size: f.size, content: new Uint8Array(await f.arrayBuffer()) }))));
      } else {
        props.onFiles(await Promise.all(files.map(async (f) => ({ name: f.name, size: f.size, content: await f.text() }))));
      }
      setLast(files.map((f) => `${f.name}, ${formatBytes(f.size)}`).join("; "));
    } catch {
      setError("The browser could not read that file. Check that it still exists and try again.");
    }
  };

  return (
    <div
      className={cx(s.drop, over && s.over)}
      onDragOver={(e) => {
        e.preventDefault();
        setOver(true);
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        e.preventDefault();
        setOver(false);
        void take(e.dataTransfer.files);
      }}
    >
      <span className={s.title}>
        <FileArrowUp weight="light" size={18} aria-hidden />
        {label}
      </span>
      {hint && <span className={s.hint}>{hint}</span>}
      {error ? (
        <span className={s.error} role="alert">
          {error}
        </span>
      ) : (
        last && <span className={cx(s.hint, "num")}>Read {last}</span>
      )}
      <input
        type="file"
        className={s.input}
        accept={accept?.join(",")}
        multiple={multiple}
        onChange={(e) => {
          void take(e.target.files);
          // The same file picked twice must fire again.
          e.target.value = "";
        }}
        {...wiring}
      />
    </div>
  );
}
