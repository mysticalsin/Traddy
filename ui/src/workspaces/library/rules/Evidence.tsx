import { useState } from "react";
import { type Citation, type DocumentSummary, useQuery } from "@/api";
import { Button, ErrorState, errorText, SkeletonLines, Tag } from "@/kit";
import { findQuote, PassageText } from "../text";
import s from "./rules.module.css";

/** A quote with its address. Opening it shows the whole passage, so the words can be read where they stand. */
function Quote({ cite, doc, onOpen }: { cite: Citation; doc: DocumentSummary | undefined; onOpen: (documentId: string, passageId: string | null) => void }) {
  const [open, setOpen] = useState(false);
  const full = useQuery("library.document", { id: cite.document_id ?? "" }, { enabled: open && Boolean(cite.document_id) });
  const passage = full.data?.passages.find((p) => (cite.passage_id ? p.id === cite.passage_id : p.locator === cite.locator));
  return (
    <li className={s.cite}>
      <blockquote>{cite.quote || "No words quoted."}</blockquote>
      <p className={s.citeFrom}>
        <span>{doc ? `${doc.title}, ${doc.namespace}` : cite.document_id ? "A document that is no longer here" : "Not linked to an imported document"}</span>
        <span className="num">{cite.locator}</span>
      </p>
      {doc && (
        <div className={s.citeActions}>
          <Button size="sm" variant="quiet" aria-expanded={open} onClick={() => setOpen(!open)}>
            {open ? "Hide the passage" : "Show the passage"}
          </Button>
          <Button size="sm" variant="quiet" onClick={() => onOpen(doc.id, cite.passage_id ?? null)}>
            Open the document
          </Button>
        </div>
      )}
      {open &&
        (full.error ? (
          <ErrorState title="The document could not be read" detail={errorText(full.error)} onRetry={full.refetch} />
        ) : !full.data ? (
          <SkeletonLines lines={3} />
        ) : passage ? (
          <>
            <p className={s.passage}>
              <PassageText text={passage.text} quote={cite.quote} />
            </p>
            {!findQuote(passage.text, cite.quote) && <Tag tone="warn">These words are not in the passage</Tag>}
          </>
        ) : (
          <Tag tone="warn">This passage is no longer in the document</Tag>
        ))}
    </li>
  );
}

export function Evidence({
  evidence,
  documents,
  onOpen,
  onRead,
}: {
  evidence: Citation[];
  documents: DocumentSummary[] | undefined;
  onOpen: (documentId: string, passageId: string | null) => void;
  onRead: () => void;
}) {
  if (evidence.length === 0)
    return (
      <>
        <p className={s.muted}>
          No source is quoted, so this is an engineering rule and not something you were taught. To add a quote, open a document and choose “Add to a rule” beside the passage.
        </p>
        <div className={s.citeActions}>
          <Button size="sm" variant="quiet" onClick={onRead}>
            Open documents
          </Button>
        </div>
      </>
    );
  return (
    <ul className={s.cites}>
      {evidence.map((c, i) => (
        <Quote key={`${c.passage_id ?? c.locator}${i}`} cite={c} doc={documents?.find((d) => d.id === c.document_id)} onOpen={onOpen} />
      ))}
    </ul>
  );
}
