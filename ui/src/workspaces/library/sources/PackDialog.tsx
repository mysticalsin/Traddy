import { FolderOpen } from "@phosphor-icons/react/FolderOpen";
import { type DragEvent, useEffect, useRef, useState } from "react";
import { type PackFile, type PackImport, useAction } from "@/api";
import { Button, Dialog, errorText, Row } from "@/kit";
import { cx } from "@/lib/cx";
import { formatBytes } from "@/lib/format";
import { plural } from "../model";
import s from "./sources.module.css";

/** Only these are opened. Everything else is sent by name alone, so the engine can list it with its reason. */
const READ = /\.(md|markdown|txt|text|csv|tsv|srt|vtt)$/i;
const MOST_FILES = 400;
const MOST_BYTES = 20_000_000;

interface Chosen {
  file: File;
  path: string;
}
const pathOf = (f: File) => f.webkitRelativePath || f.name;

async function walkEntry(entry: FileSystemEntry, out: Chosen[]): Promise<void> {
  if (out.length > MOST_FILES) return;
  if (entry.isFile) {
    const file = await new Promise<File>((ok, no) => (entry as FileSystemFileEntry).file(ok, no));
    out.push({ file, path: entry.fullPath.replace(/^\//, "") });
    return;
  }
  const reader = (entry as FileSystemDirectoryEntry).createReader();
  // A directory hands out its entries in portions until one comes back empty.
  for (;;) {
    const part = await new Promise<FileSystemEntry[]>((ok, no) => reader.readEntries(ok, no));
    if (part.length === 0) return;
    for (const e of part) await walkEntry(e, out);
  }
}

/** Reads a folder of notes from the trader's own disk and says what became of every file. */
export function PackDialog({ open, onClose, onSources, onDocuments }: { open: boolean; onClose: () => void; onSources: () => void; onDocuments: () => void }) {
  const load = useAction("library.import_pack");
  const folder = useRef<HTMLInputElement>(null);
  const several = useRef<HTMLInputElement>(null);
  const [chosen, setChosen] = useState<Chosen[]>([]);
  const [result, setResult] = useState<PackImport | null>(null);
  const [over, setOver] = useState(false);
  const [problem, setProblem] = useState("");
  const [reading, setReading] = useState(false);
  useEffect(() => {
    if (!open) return;
    setChosen([]);
    setResult(null);
    setProblem("");
    load.clear();
  }, [open]);

  const take = (files: Chosen[]) => {
    load.clear();
    if (files.length === 0) return setProblem("Nothing was chosen, or the folder is empty.");
    if (files.length > MOST_FILES) return setProblem(`That is more than ${MOST_FILES} files. Choose the folder that holds the notes themselves.`);
    setProblem("");
    setChosen([...files].sort((a, b) => Number(READ.test(b.path)) - Number(READ.test(a.path)) || a.path.localeCompare(b.path)));
  };
  const drop = async (e: DragEvent) => {
    e.preventDefault();
    setOver(false);
    // Entries have to be taken before the first await, or the browser empties the list.
    const entries = [...e.dataTransfer.items].map((i) => i.webkitGetAsEntry()).filter((x) => x !== null);
    // Some programs hand over files without an entry. Those are plain files, never folders.
    const out: Chosen[] = entries.length > 0 ? [] : [...e.dataTransfer.files].map((file) => ({ file, path: file.name }));
    try {
      for (const x of entries) await walkEntry(x, out);
      take(out);
    } catch {
      setProblem("The browser could not read what was dropped. Use “Choose a folder” instead.");
    }
  };
  const send = async () => {
    setReading(true);
    setProblem("");
    let files: PackFile[];
    try {
      files = await Promise.all(chosen.map(async ({ file, path }) => ({ name: path, content: READ.test(path) && file.size <= MOST_BYTES ? await file.text() : "" })));
    } catch {
      setReading(false);
      return setProblem("A file could not be read. Check that it still exists and choose the folder again.");
    }
    setReading(false);
    const done = await load.run({ files });
    if (done) setResult(done);
  };
  const readable = chosen.filter((c) => READ.test(c.path)).length;
  const found: [string, number][] = result
    ? [
        ["Sources listed", result.sources],
        ["Documents imported", result.documents],
        ["News ideas to test", result.hypotheses],
        ["Firm notes updated", result.policies],
      ]
    : [];

  return (
    <Dialog
      open={open}
      onClose={onClose}
      width={620}
      title={result ? "What was in the pack" : "Load a specification pack"}
      footer={
        result ? (
          <>
            <Button onClick={onClose}>Close</Button>
            {result.documents > 0 && <Button onClick={onDocuments}>Open documents</Button>}
            {result.sources > 0 && (
              <Button variant="primary" onClick={onSources}>
                Open sources
              </Button>
            )}
          </>
        ) : (
          <>
            <Button onClick={onClose}>Cancel</Button>
            <Button variant="primary" busy={reading || load.busy} disabled={readable === 0} onClick={send}>
              {readable > 0 ? `Load ${plural(readable, "file")}` : "Load the pack"}
            </Button>
          </>
        )
      }
    >
      {result ? (
        <div className={s.pack} role="status">
          <dl className={s.found}>
            {found.map(([label, n]) => (
              <div key={label}>
                <dt>{label}</dt>
                <dd className="num">{n}</dd>
              </div>
            ))}
          </dl>
          {result.notes.length > 0 && (
            <section aria-label="Notes">
              <h3>Notes</h3>
              <ul className={s.files}>
                {result.notes.map((n) => (
                  <li key={n}>
                    <span>{n}</span>
                  </li>
                ))}
              </ul>
            </section>
          )}
          <section aria-label="Skipped">
            <h3>{result.ignored.length === 0 ? "Nothing was skipped" : `Skipped, ${plural(result.ignored.length, "file")}`}</h3>
            {result.ignored.length > 0 && (
              <ul className={s.files} tabIndex={0} aria-label="Skipped files">
                {result.ignored.map((n) => (
                  <li key={n}>
                    <span>{n}</span>
                  </li>
                ))}
              </ul>
            )}
          </section>
        </div>
      ) : (
        <div className={s.pack}>
          <p>
            A pack is a folder of your own notes in Markdown: lists of sources, lesson notes, news observations and firm rules. Traddy reads the text and stores it on this machine.
            Nothing in it is run, and nothing in it is approved.
          </p>
          <div
            className={cx(s.drop, over && s.over)}
            onDragOver={(e) => {
              e.preventDefault();
              setOver(true);
            }}
            onDragLeave={() => setOver(false)}
            onDrop={drop}
          >
            <span>Drop a folder or several files here</span>
            <Row gap={2} wrap justify="center">
              <Button data-autofocus icon={<FolderOpen weight="light" size={16} />} onClick={() => folder.current?.click()}>
                Choose a folder
              </Button>
              <Button onClick={() => several.current?.click()}>Choose files</Button>
            </Row>
          </div>
          <input
            ref={folder}
            type="file"
            hidden
            aria-label="Folder of the specification pack"
            multiple
            {...{ webkitdirectory: "" }}
            onChange={(e) => {
              take([...(e.target.files ?? [])].map((file) => ({ file, path: pathOf(file) })));
              e.target.value = "";
            }}
          />
          <input
            ref={several}
            type="file"
            hidden
            aria-label="Files of the specification pack"
            multiple
            onChange={(e) => {
              take([...(e.target.files ?? [])].map((file) => ({ file, path: pathOf(file) })));
              e.target.value = "";
            }}
          />
          {chosen.length > 0 && (
            <section aria-label="Chosen files">
              <h3>
                {plural(readable, "text file")} to read{chosen.length > readable && `, ${chosen.length - readable} that will not be opened`}
              </h3>
              <ul className={s.files} tabIndex={0} aria-label="Chosen files">
                {chosen.map((c) => (
                  <li key={c.path}>
                    <span className={READ.test(c.path) ? undefined : s.muted}>{c.path}</span>
                    <span className="num">{READ.test(c.path) ? formatBytes(c.file.size) : "Not opened"}</span>
                  </li>
                ))}
              </ul>
            </section>
          )}
          {(problem || load.error) && (
            <p className={s.failed} role="alert">
              {problem || `The pack was not loaded. ${errorText(load.error)}`}
            </p>
          )}
        </div>
      )}
    </Dialog>
  );
}
