import { X } from "@phosphor-icons/react/X";
import { useEffect, useRef, useState } from "react";
import { type DocumentSummary, refreshAll, rpc, useAction, useQuery } from "@/api";
import { Button, errorText, Field, FileDrop, IconButton, Row, Segmented, Select, TextArea, TextInput, toast } from "@/kit";
import { formatBytes } from "@/lib/format";
import { pageId, plural, SOURCE_KINDS } from "../model";
import s from "./documents.module.css";

const KINDS: Record<string, string> = { md: "Markdown", markdown: "Markdown", txt: "Text", text: "Text", csv: "Table", tsv: "Table", srt: "Transcript", vtt: "Transcript" };
const ACCEPT = Object.keys(KINDS).map((k) => `.${k}`);
const PASTE = [
  { value: "txt", label: "Text or transcript" },
  { value: "md", label: "Markdown" },
  { value: "csv", label: "CSV table" },
] as const;

interface Item {
  id: string;
  name: string;
  content: string;
  title: string;
  done?: DocumentSummary;
  /** The same text by the same author was imported before, so nothing was added. */
  before?: boolean;
  failed?: string;
}
const ext = (name: string) => name.split(".").pop()?.toLowerCase() ?? "";
const stem = (name: string) => name.replace(/\.[^.]+$/, "").replace(/[_-]+/g, " ");
const size = (text: string) => new TextEncoder().encode(text).length;

/** Text comes in by file or by paste, always with an author, and with a source that says what may be done with it. */
export function ImportForm({ sourceId, namespaces, onOpen, onClose }: { sourceId?: string; namespaces: readonly string[]; onOpen: (id: string) => void; onClose?: () => void }) {
  const sources = useQuery("library.sources", {});
  const saveSource = useAction("library.save_source", { quiet: true });
  const [items, setItems] = useState<Item[]>([]);
  const [way, setWay] = useState<"files" | "paste">("files");
  const [pasted, setPasted] = useState("");
  const [format, setFormat] = useState<(typeof PASTE)[number]["value"]>("txt");
  const [pasteTitle, setPasteTitle] = useState("");
  const [namespace, setNamespace] = useState("");
  const [source, setSource] = useState<string>(sourceId ?? "new");
  const [kind, setKind] = useState("notes");
  const [licence, setLicence] = useState("");
  const [sourceTitle, setSourceTitle] = useState("");
  const [missing, setMissing] = useState(false);
  const [running, setRunning] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);
  useEffect(() => setSource(sourceId ?? "new"), [sourceId]);

  const documents = useQuery("library.documents", {});
  const known = sources.data?.find((x) => x.id === source);
  // A document always belongs to the author of its source.
  const author = known ? known.namespace : namespace;
  const open = way === "paste" ? (pasted.trim() ? 1 : 0) : items.filter((i) => !i.done).length;
  const patch = (id: string, p: Partial<Item>) => setItems((all) => all.map((i) => (i.id === id ? { ...i, ...p } : i)));

  const submit = async () => {
    const list: Item[] =
      way === "paste"
        ? pasted.trim()
          ? [{ id: pageId(), name: `pasted.${format}`, content: pasted, title: pasteTitle.trim() || "Pasted text" }]
          : []
        : items.filter((i) => !i.done);
    if (!author.trim() || list.length === 0) return setMissing(true);
    setMissing(false);
    setRunning(true);
    if (way === "paste") setItems((all) => [...all.filter((i) => i.done), ...list]);
    const here = new Set(documents.data?.map((d) => d.id));
    let sourceRef = known?.id ?? null;
    if (source === "new") {
      const made = await saveSource.run({
        id: "",
        namespace: author.trim(),
        title: sourceTitle.trim() || list[0]?.title || "Untitled source",
        kind,
        status: "located",
        location: null,
        document_ids: [],
        note: licence.trim() ? `Licence: ${licence.trim()}` : "",
        updated_at: 0,
      });
      if (!made) return setRunning(false);
      sourceRef = made.id;
    }
    const good: DocumentSummary[] = [];
    let added = 0;
    for (const i of list) {
      patch(i.id, { failed: undefined });
      // Called directly and not through useAction, because each file needs an answer of its own.
      try {
        const done = await rpc("library.import", { file_name: i.name, content: i.content, namespace: author.trim(), title: i.title.trim() || null, source_id: sourceRef });
        const before = here.has(done.id);
        good.push(done);
        here.add(done.id);
        if (!before) added++;
        patch(i.id, { done, before });
      } catch (e) {
        patch(i.id, { failed: errorText(e) });
      }
    }
    if (source === "new" && sourceRef) {
      // A source that received nothing would only stand in the way of the next try.
      if (good.some((d) => d.source_id === sourceRef)) setSource(sourceRef);
      else await rpc("library.delete_source", { id: sourceRef }).catch(() => undefined);
    }
    refreshAll();
    setRunning(false);
    if (way === "paste" && good.length > 0) {
      setPasted("");
      setPasteTitle("");
      setWay("files");
    }
    if (good.length === list.length)
      toast(added > 0 ? `${plural(added, "document")} imported.` : "Nothing new. This text was already in the library.", added > 0 ? "done" : "info");
    if (good.length === 1 && list.length === 1 && good[0]) onOpen(good[0].id);
  };

  return (
    <div className={s.import}>
      <header className={s.importHead}>
        <h2 ref={heading} tabIndex={-1}>
          Import text
        </h2>
        <p>
          Notes, manuals, tables and transcripts, cut into passages that a rule can quote. Everything stays on this machine. Recordings and PDFs have to be turned into text first.
        </p>
      </header>

      <Segmented
        label="How the text comes in"
        value={way}
        onChange={setWay}
        options={[
          { value: "files", label: "From files" },
          { value: "paste", label: "By pasting" },
        ]}
      />
      {way === "files" ? (
        <FileDrop
          label="Drop files here, or choose them"
          hint="Text, Markdown, CSV, SRT or VTT. Up to 20 MB each."
          accept={ACCEPT}
          maxBytes={20_000_000}
          multiple
          onFiles={(files) => setItems((all) => [...all, ...files.map((f) => ({ id: pageId(), name: f.name, content: f.content, title: stem(f.name) }))])}
        />
      ) : (
        <div className={s.paste}>
          <Field
            label="Text"
            hint="Lines that begin with a time, such as 00:12:31, are read as a transcript."
            error={missing && !pasted.trim() ? "Paste the text to import." : null}
          >
            <TextArea rows={9} value={pasted} onChange={setPasted} />
          </Field>
          <div className={s.pair}>
            <Field label="Title">
              <TextInput value={pasteTitle} onChange={setPasteTitle} placeholder="Pasted text" />
            </Field>
            <Field label="Read it as">
              <Select value={format} onChange={setFormat} options={PASTE} />
            </Field>
          </div>
        </div>
      )}
      {missing && way === "files" && open === 0 && (
        <p className={s.failed} role="alert">
          Choose at least one file.
        </p>
      )}

      {items.length > 0 && (
        <ul className={s.queue} aria-label="Files to import">
          {items.map((i) => (
            <li key={i.id}>
              <div className={s.queueName}>
                {i.done ? <strong>{i.done.title}</strong> : <TextInput label={`Title of ${i.name}`} value={i.title} onChange={(title) => patch(i.id, { title })} />}
                <span className={`${s.muted} num`}>
                  {i.name}, {KINDS[ext(i.name)] ?? "Text"}, {formatBytes(size(i.content))}
                </span>
              </div>
              {i.done ? (
                <span className={s.queueState}>
                  <span className="num">
                    {i.before && "Already here, "}
                    {plural(i.done.passages, "passage")}
                    {i.done.redactions > 0 && `, ${plural(i.done.redactions, "credential")} blanked`}
                  </span>
                  <Button size="sm" onClick={() => i.done && onOpen(i.done.id)}>
                    Read it
                  </Button>
                </span>
              ) : (
                <IconButton
                  size="sm"
                  label={`Remove ${i.name}`}
                  icon={<X weight="light" size={14} />}
                  disabled={running}
                  onClick={() => setItems((all) => all.filter((x) => x.id !== i.id))}
                />
              )}
              {i.failed && (
                <p className={s.failed} role="alert">
                  Not imported. {i.failed}
                </p>
              )}
            </li>
          ))}
        </ul>
      )}

      <div className={s.pair}>
        <Field label="Source" hint={known?.note || (source === "none" ? "Without a source, coverage cannot count it." : undefined)}>
          <Select
            value={source}
            onChange={setSource}
            options={[
              { value: "new", label: "A new source" },
              { value: "none", label: "No source" },
              ...(sources.data ?? []).map((x) => ({ value: x.id, label: `${x.title} (${x.namespace})` })),
            ]}
          />
        </Field>
        <Field
          label="Author or school"
          hint={known ? "Taken from the source." : "Teachings of different authors are never mixed."}
          error={missing && !author.trim() ? "Say whose teaching this is." : null}
        >
          <TextInput value={author} disabled={Boolean(known)} onChange={setNamespace} list="library-authors" autoComplete="off" />
        </Field>
      </div>
      <datalist id="library-authors">
        {namespaces.map((n) => (
          <option key={n} value={n} />
        ))}
      </datalist>
      {source === "new" && (
        <div className={s.pair}>
          <Field label="Name of the source" optional hint="The course, book or channel. Left empty, it takes the title of the first document.">
            <TextInput value={sourceTitle} onChange={setSourceTitle} />
          </Field>
          <Field label="Kind of source">
            <Select value={kind} onChange={setKind} options={SOURCE_KINDS} />
          </Field>
          <div className={s.wide}>
            <Field label="Licence" optional hint="What you may do with it, for example “bought course, private use only”.">
              <TextInput value={licence} onChange={setLicence} />
            </Field>
          </div>
        </div>
      )}
      {saveSource.error && (
        <p className={s.failed} role="alert">
          The source was not saved. {errorText(saveSource.error)}
        </p>
      )}
      <Row gap={2}>
        <Button variant="primary" busy={running} disabled={open === 0 && way === "files" && items.length > 0} onClick={submit}>
          {open > 1 ? `Import ${open} documents` : "Import the document"}
        </Button>
        {onClose && <Button onClick={onClose}>{items.some((i) => i.done) ? "Close" : "Cancel"}</Button>}
      </Row>
    </div>
  );
}
