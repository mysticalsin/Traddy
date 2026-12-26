import { useEffect, useState } from "react";
import { type DocumentSummary, type Source, useAction } from "@/api";
import { Button, ConfirmDialog, CopyButton, Drawer, errorText, Field, Row, Segmented, Select, Stack, TextArea, TextInput, toast } from "@/kit";
import { absent, plural, SOURCE_KINDS, sourceIsHere } from "../model";
import s from "./sources.module.css";

export const blankSource = (): Source => ({ id: "", namespace: "", title: "", kind: "course", status: "missing", location: null, document_ids: [], note: "", updated_at: 0 });

/** One source: what is absent, what to do, and everything that is known about it. */
export function SourceDrawer({
  source,
  documents,
  namespaces,
  onClose,
  onImport,
  onDocument,
}: {
  source: Source | null;
  documents: readonly DocumentSummary[];
  namespaces: readonly string[];
  onClose: () => void;
  onImport: (sourceId: string) => void;
  onDocument: (id: string) => void;
}) {
  const save = useAction("library.save_source");
  const remove = useAction("library.delete_source");
  const [draft, setDraft] = useState<Source | null>(null);
  const [missing, setMissing] = useState(false);
  const [deleting, setDeleting] = useState(false);
  useEffect(() => {
    setDraft(source);
    setMissing(false);
    setDeleting(false);
    save.clear();
    remove.clear();
  }, [source]);
  if (!source || !draft) return null;
  const fresh = !source.id;
  const set = (p: Partial<Source>) => setDraft({ ...draft, ...p });
  const mine = documents.filter((d) => d.source_id === source.id || source.document_ids.includes(d.id));
  const here = sourceIsHere(source, documents);
  const submit = async () => {
    if (!draft.title.trim() || !draft.namespace.trim()) return setMissing(true);
    const location = draft.location?.trim() || null;
    const done = await save.run({ ...draft, title: draft.title.trim(), namespace: draft.namespace.trim(), location, note: draft.note.trim() });
    if (!done) return;
    toast(fresh ? `“${done.title}” is on the list.` : "The source is saved.", "done");
    onClose();
  };
  return (
    <>
      <Drawer
        open
        onClose={onClose}
        width={480}
        title={fresh ? "Add a source" : source.title}
        footer={
          <>
            {!fresh && (
              <Button variant="danger" disabled={mine.length > 0} title={mine.length > 0 ? "Delete its documents first" : undefined} onClick={() => setDeleting(true)}>
                Delete source
              </Button>
            )}
            <span className={s.push} />
            <Button onClick={onClose}>Cancel</Button>
            <Button variant="primary" busy={save.busy} onClick={submit}>
              {fresh ? "Add source" : "Save source"}
            </Button>
          </>
        }
      >
        <Stack gap={4}>
          {!fresh && (
            <div className={s.about}>
              <p>{absent(source, here)}</p>
              {mine.length > 0 && (
                <ul>
                  {mine.map((d) => (
                    <li key={d.id}>
                      <button type="button" className={s.link} onClick={() => onDocument(d.id)}>
                        {d.title}
                      </button>{" "}
                      <span className={`${s.muted} num`}>{plural(d.passages, "passage")}</span>
                    </li>
                  ))}
                </ul>
              )}
              <Row>
                <Button size="sm" onClick={() => onImport(source.id)}>
                  {here ? "Import more text" : "Import its text"}
                </Button>
              </Row>
              {mine.length > 0 && <p className={s.muted}>While it has documents it keeps its author and cannot be deleted.</p>}
            </div>
          )}
          <Field label="Title" error={missing && !draft.title.trim() ? "Name the source." : null}>
            <TextInput data-autofocus={fresh || undefined} value={draft.title} onChange={(title) => set({ title })} />
          </Field>
          <Field label="Author or school" hint="Teachings of different authors are never mixed." error={missing && !draft.namespace.trim() ? "Say whose teaching this is." : null}>
            <TextInput value={draft.namespace} disabled={mine.length > 0} onChange={(namespace) => set({ namespace })} list="source-authors" autoComplete="off" />
          </Field>
          <datalist id="source-authors">
            {namespaces.map((n) => (
              <option key={n} value={n} />
            ))}
          </datalist>
          <Field label="Kind">
            <Select value={SOURCE_KINDS.some((k) => k.value === draft.kind) ? draft.kind : "other"} onChange={(kind) => set({ kind })} options={SOURCE_KINDS} />
          </Field>
          {mine.length === 0 && (
            <Field label="What you know">
              <Segmented
                value={draft.status}
                onChange={(status) => set({ status })}
                options={[
                  { value: "missing", label: "Missing" },
                  { value: "located", label: "Place known" },
                ]}
              />
            </Field>
          )}
          <Field label="Where the original is" optional hint="A folder, a link or a shelf. It stays on this machine, so leave out passwords.">
            <TextInput
              value={draft.location ?? ""}
              onChange={(location) => set({ location })}
              suffix={draft.location ? <CopyButton text={draft.location} label="Copy the place" /> : undefined}
            />
          </Field>
          <Field label="Licence and notes" optional hint="What you may do with it, and what is odd about it.">
            <TextArea rows={4} value={draft.note} onChange={(note) => set({ note })} />
          </Field>
          {save.error && (
            <p className={s.failed} role="alert">
              The source was not saved. {errorText(save.error)}
            </p>
          )}
        </Stack>
      </Drawer>
      <ConfirmDialog
        open={deleting}
        danger
        busy={remove.busy}
        title={`Delete “${source.title}”?`}
        confirmLabel="Delete source"
        onClose={() => {
          setDeleting(false);
          remove.clear();
        }}
        onConfirm={async () => {
          if (!(await remove.run({ id: source.id }))) return;
          toast("The source is deleted.", "done");
          onClose();
        }}
      >
        <p>Coverage will stop reporting it as absent. If it exists somewhere, keep it on the list.</p>
        {remove.error && (
          <p className={s.failed} role="alert">
            {errorText(remove.error)}
          </p>
        )}
      </ConfirmDialog>
    </>
  );
}
