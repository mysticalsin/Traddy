import { type Ref, useEffect, useMemo, useState } from "react";
import { type DocumentSummary, type Query, type RuleCard, type Source, useQuery } from "@/api";
import { Button, EmptyState, ErrorState, errorText, SearchInput, Select, SkeletonLines } from "@/kit";
import { cx } from "@/lib/cx";
import { plural } from "../model";
import { markWords } from "../text";
import { ImportForm } from "./ImportForm";
import { Reader } from "./Reader";
import s from "./documents.module.css";

export type DocView = { kind: "none" } | { kind: "import"; sourceId?: string } | { kind: "read"; id: string; passageId: string | null };

function useSettled(value: string, ms: number): string {
  const [settled, set] = useState(value);
  useEffect(() => {
    const t = setTimeout(() => set(value), ms);
    return () => clearTimeout(t);
  }, [value, ms]);
  return settled;
}

const LIMIT = 60;

export function DocumentsTab({
  documents,
  cards,
  sources,
  view,
  onView,
  query,
  onQuery,
  searchRef,
  onRule,
  onPack,
}: {
  documents: Query<DocumentSummary[]>;
  cards: readonly RuleCard[];
  sources: readonly Source[];
  view: DocView;
  onView: (v: DocView) => void;
  query: string;
  onQuery: (q: string) => void;
  searchRef: Ref<HTMLInputElement>;
  onRule: (id: string) => void;
  onPack: () => void;
}) {
  const [author, setAuthor] = useState("");
  const asked = useSettled(query.trim(), 180);
  const hits = useQuery("library.search", { query: asked, namespace: author || null, limit: LIMIT }, { enabled: asked.length > 0 });
  const list = documents.data ?? [];
  const authors = useMemo(() => [...new Set([...list.map((d) => d.namespace), ...sources.map((x) => x.namespace)])].sort(), [documents.data, sources]);
  const shown = list.filter((d) => !author || d.namespace === author);
  const empty = documents.data?.length === 0;
  // With nothing to read, the form to add something is the content.
  const main: DocView = view.kind === "none" && empty ? { kind: "import" } : view;

  let results = null;
  if (asked) {
    results = hits.error ? (
      <ErrorState title="The search failed" detail={errorText(hits.error)} onRetry={hits.refetch} />
    ) : !hits.data ? (
      <div className={s.listNote}>
        <SkeletonLines lines={5} />
      </div>
    ) : hits.data.length === 0 ? (
      <EmptyState title="No passage matches" reason={author ? `Nothing by ${author} contains these words. Try all authors, or fewer words.` : "No document contains these words. Try fewer or simpler ones."} action={<Button onClick={() => onQuery("")}>Clear the search</Button>} />
    ) : (
      <ol className={s.hits} aria-label="Passages found">
        {hits.data.map((h) => (
          <li key={h.passage_id}>
            <button type="button" className={s.hit} aria-current={main.kind === "read" && main.passageId === h.passage_id ? "true" : undefined} onClick={() => onView({ kind: "read", id: h.document_id, passageId: h.passage_id })}>
              <span className={s.hitFrom}>
                <strong>{h.title}</strong> <span className="num">{h.locator}</span>
              </span>
              <span className={s.snippet}>{markWords(h.snippet, asked)}</span>
              <span className={s.muted}>{h.namespace}</span>
            </button>
          </li>
        ))}
      </ol>
    );
  }

  return (
    <div className={cx(s.root, view.kind !== "none" && s.opened, main.kind === "none" && s.listOnly)}>
      <nav className={s.list} aria-label="Documents">
        <div className={s.find}>
          <SearchInput ref={searchRef} label="Search all passages" placeholder="Search all passages" value={query} onChange={onQuery} />
          {authors.length > 1 && <Select label="Author" value={author} onChange={setAuthor} options={[{ value: "", label: "All authors" }, ...authors.map((a) => ({ value: a, label: a }))]} />}
          <span className={cx(s.muted, "num")} role="status">
            {asked && hits.data ? (hits.data.length >= LIMIT ? `The best ${LIMIT} passages` : plural(hits.data.length, "passage")) : documents.data ? plural(shown.length, "document") : ""}
          </span>
        </div>
        {results ??
          (documents.error && !documents.data ? (
            <ErrorState title="The documents could not be read" detail={errorText(documents.error)} onRetry={documents.refetch} />
          ) : !documents.data ? (
            <div className={s.listNote}>
              <SkeletonLines lines={6} />
            </div>
          ) : empty ? (
            <EmptyState
              title="No documents yet"
              reason="Course notes, manuals and transcripts belong here. Rules can only quote what has been imported."
              action={<Button onClick={onPack}>Load a specification pack</Button>}
            />
          ) : (
            <ul className={s.docs}>
              {shown.map((d) => (
                <li key={d.id}>
                  <button type="button" className={s.doc} aria-current={main.kind === "read" && main.id === d.id ? "true" : undefined} onClick={() => onView({ kind: "read", id: d.id, passageId: null })}>
                    <strong>{d.title}</strong>
                    <span className={s.muted}>{d.namespace}</span>
                    <span className={cx(s.docFigures, "num")}>
                      {plural(d.passages, "passage")}, {d.cards === 0 ? "not quoted" : `quoted by ${plural(d.cards, "rule")}`}
                      {d.redactions > 0 && `, ${d.redactions} blanked`}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          ))}
      </nav>
      <div className={s.main}>
        {main.kind === "import" ? (
          <ImportForm sourceId={main.sourceId} namespaces={authors} onOpen={(id) => onView({ kind: "read", id, passageId: null })} onClose={empty ? undefined : () => onView({ kind: "none" })} />
        ) : main.kind === "read" ? (
          <Reader
            key={main.id}
            id={main.id}
            passageId={main.passageId}
            query={asked}
            cards={cards}
            sourceTitle={(id) => sources.find((x) => x.id === id)?.title}
            onBack={() => onView({ kind: "none" })}
            onDeleted={() => onView({ kind: "none" })}
            onRule={onRule}
          />
        ) : (
          !documents.error && (
            <EmptyState title="Choose a document to read" reason="Every passage has an address: a heading, a page, a row or a time. A rule quotes the passage by that address." action={<Button onClick={() => onView({ kind: "import" })}>Import text</Button>} />
          )
        )}
      </div>
    </div>
  );
}
