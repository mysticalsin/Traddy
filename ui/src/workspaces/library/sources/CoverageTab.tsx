import { useMemo } from "react";
import { type CoverageRow, type RuleCard, type Source, useQuery } from "@/api";
import { Button, type Column, DataTable, EmptyState, ErrorState, errorText, SkeletonLines, StatusWord } from "@/kit";
import { MISSING } from "@/lib/format";
import { type DocumentSummary } from "@/api";
import { group, isExact, plural } from "../model";
import { StatusLabel } from "../rules/StatusMark";
import s from "./sources.module.css";

const AUTHORS: Column<CoverageRow>[] = [
  { key: "namespace", header: "Author", width: 110, cell: (r) => r.namespace, value: (r) => r.namespace },
  { key: "imported", header: "Here", numeric: true, width: 72, cell: (r) => r.imported, value: (r) => r.imported },
  { key: "missing", header: "Not here", numeric: true, width: 92, cell: (r) => <span className={r.missing > 0 ? s.warn : undefined}>{r.missing}</span>, value: (r) => r.missing },
  { key: "documents", header: "Documents", numeric: true, width: 104, cell: (r) => r.documents, value: (r) => r.documents },
  { key: "cards", header: "Rules", numeric: true, width: 72, cell: (r) => r.cards, value: (r) => r.cards },
  { key: "approved", header: "Approved", numeric: true, width: 96, cell: (r) => r.approved, value: (r) => r.approved },
  {
    key: "cited",
    header: "With a quote",
    numeric: true,
    width: 112,
    cell: (r) => (r.cited_pct == null ? MISSING : `${Math.round(r.cited_pct)}%`),
    value: (r) => r.cited_pct ?? null,
  },
  {
    key: "contradictions",
    header: "Contradictions",
    numeric: true,
    width: 122,
    cell: (r) => <span className={r.contradictions > 0 ? s.warn : undefined}>{r.contradictions}</span>,
    value: (r) => r.contradictions,
  },
];

/** Which rule has words behind it, and whose. A column per author, so agreement between authors is visible. */
function Topics({ cards, documents, onRule }: { cards: readonly RuleCard[]; documents: readonly DocumentSummary[]; onRule: (id: string) => void }) {
  const { rules, authors, count } = useMemo(() => {
    const author = new Map(documents.map((d) => [d.id, d.namespace]));
    const rules = group(cards).all.filter((c) => c.status !== "superseded");
    const tally = rules.map((c) => {
      const by = new Map<string, number>();
      for (const e of c.evidence.filter(isExact)) {
        const who = author.get(e.document_id ?? "");
        if (who) by.set(who, (by.get(who) ?? 0) + 1);
      }
      return by;
    });
    return { rules, authors: [...new Set(tally.flatMap((t) => [...t.keys()]))].sort(), count: tally };
  }, [cards, documents]);
  return (
    <div className={s.scroll} tabIndex={0} role="region" aria-label="Coverage by topic">
      <table className={s.topics}>
        <thead>
          <tr>
            <th scope="col">Topic</th>
            <th scope="col">Status</th>
            {authors.map((a) => (
              <th key={a} scope="col" className={s.figure}>
                {a}
              </th>
            ))}
            <th scope="col">{authors.length === 0 ? "Quotes" : "Reading"}</th>
          </tr>
        </thead>
        <tbody>
          {rules.map((c, i) => {
            const by = count[i] ?? new Map<string, number>();
            return (
              <tr key={c.id}>
                <th scope="row">
                  <button type="button" className={s.link} onClick={() => onRule(c.id)}>
                    {c.title}
                  </button>
                </th>
                <td>
                  <StatusLabel status={c.status} />
                </td>
                {authors.map((a) => (
                  <td key={a} className={`${s.figure} num`}>
                    {by.get(a) ?? MISSING}
                  </td>
                ))}
                <td className={s.muted}>
                  {c.contradicts.length > 0 ? (
                    <span className={s.warn}>Contradicted by {plural(c.contradicts.length, "rule")}</span>
                  ) : by.size === 0 ? (
                    "No source says this yet"
                  ) : by.size === 1 ? (
                    "One author only"
                  ) : (
                    `${by.size} authors`
                  )}
                </td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

export function CoverageTab({
  cards,
  sources,
  documents,
  onRule,
  onSource,
  onDocument,
  onPack,
}: {
  cards: readonly RuleCard[];
  sources: readonly Source[];
  documents: readonly DocumentSummary[];
  onRule: (id: string) => void;
  onSource: (id: string) => void;
  onDocument: (id: string) => void;
  onPack: () => void;
}) {
  const cover = useQuery("library.coverage", {});
  if (cover.error && !cover.data)
    return (
      <div className={s.pad}>
        <ErrorState title="Coverage could not be worked out" detail={errorText(cover.error)} onRetry={cover.refetch} />
      </div>
    );
  if (!cover.data)
    return (
      <div className={s.pad} aria-busy="true">
        <SkeletonLines lines={8} />
      </div>
    );
  const { rows, gaps, complete } = cover.data;
  if (rows.length === 0)
    return (
      <div className={s.pad}>
        <EmptyState
          title="Nothing to cover yet"
          reason="Coverage compares the sources you know of with what has been imported and turned into rules. List your sources first."
          action={<Button onClick={onPack}>Load a specification pack</Button>}
        />
      </div>
    );
  // The engine writes each gap as a sentence with the name in quotes, which is enough to offer the way to it.
  const target = (gap: string) => {
    const source = sources.find((x) => gap.includes(`"${x.title}"`) && gap.startsWith(`${x.namespace}: `));
    if (source) return { label: "Open source", run: () => onSource(source.id) };
    const card = cards.find((c) => gap.includes(`"${c.title}"`));
    if (card) return { label: "Open rule", run: () => onRule(card.id) };
    const by = gap.includes("documents are here") ? documents.find((d) => gap.startsWith(`${d.namespace}: `)) : undefined;
    return by ? { label: "Open document", run: () => onDocument(by.id) } : null;
  };
  return (
    <div className={s.coverage}>
      <div className={s.head}>
        <StatusWord
          size="md"
          word={complete ? "Complete" : "Not complete"}
          reason={
            complete
              ? "Every listed source is here, every approved rule has a quote that was found in its document, and no two rules contradict each other."
              : `${plural(gaps.length, "gap")} left. Nothing should be called covered while a source, a quote or an approval is missing.`
          }
        />
      </div>
      <div className={s.columns}>
        <section aria-label="What is covered">
          <h2 className={s.title}>By topic</h2>
          <Topics cards={cards} documents={documents} onRule={onRule} />
          <h2 className={s.title}>By author</h2>
          <DataTable label="Coverage by author" columns={AUTHORS} rows={rows} rowKey={(r) => r.namespace} />
        </section>
        <section aria-label="Gaps" className={s.gaps}>
          <h2 className={s.title}>
            Gaps <span className="num">{gaps.length}</span>
          </h2>
          {gaps.length === 0 ? (
            <p className={s.padText}>None.</p>
          ) : (
            <ul>
              {gaps.map((g) => {
                const t = target(g);
                return (
                  <li key={g}>
                    <span>{g}</span>
                    {t && (
                      <Button size="sm" variant="quiet" onClick={t.run} aria-label={`${t.label}: ${g}`}>
                        {t.label}
                      </Button>
                    )}
                  </li>
                );
              })}
            </ul>
          )}
        </section>
      </div>
    </div>
  );
}
