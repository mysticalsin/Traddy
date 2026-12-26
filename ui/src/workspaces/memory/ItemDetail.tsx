import type { MemoryItem } from "@/api";
import { Button, KeyValue, Row, Tag } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDateTime, formatPercent, formatR } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { bankName, context, statusWord } from "./labels";
import s from "./memory.module.css";

/** Everything stored about one item. */
export function ItemDetail({ item: i, zone, symbol, onGraph, onForget }: { item: MemoryItem; zone: string; symbol: (id: string) => string; onGraph: (id: string) => void; onForget: () => void }) {
  const about = context(i, symbol);
  return (
    <div className={s.detail}>
      <p className={s.detailText}>{i.text}</p>
      <KeyValue
        items={[
          { label: "Bank", value: bankName(i.bank) },
          ...(i.bank === "hypotheses" ? [{ label: "Status", value: statusWord(i.status) }] : []),
          { label: "Known since", value: formatDateTime(i.known_at, zone) },
          { label: "Written down", value: formatDateTime(i.created_at, zone) },
          { label: "About", value: about.length > 0 ? about.join(", ") : "Nothing in particular" },
          { label: "Result", value: i.outcome_r == null ? "None recorded" : <span className={cx(i.outcome_r < 0 && s.loss)}>{formatR(i.outcome_r)}</span> },
          ...(i.outcome_r == null ? [] : [{ label: "Result known", value: formatDateTime(i.outcome_known_at, zone) }]),
          { label: "Confidence", value: formatPercent(i.confidence, 0) },
          ...(i.rule ? [{ label: "Rule in force", value: i.rule }] : []),
          ...(i.source_ref ? [{ label: "Came from", value: i.source_ref }] : []),
        ]}
      />
      {i.tags.length > 0 && (
        <Row gap={1} wrap>
          {i.tags.map((t) => (
            <Tag key={t}>{t}</Tag>
          ))}
        </Row>
      )}
      <Row gap={2} wrap>
        {i.bank === "paper_trades" && i.source_ref && <Button onClick={() => openWith("journal", { tradeId: i.source_ref! })}>Open trade</Button>}
        {i.bank === "course_evidence" && i.source_ref && <Button onClick={() => openWith("library", { tab: "documents", documentId: i.source_ref! })}>Open document</Button>}
        {i.rule && <Button onClick={() => openWith("library", { tab: "cards", cardId: i.rule!.split("@")[0] })}>Open rule</Button>}
        <Button onClick={() => onGraph(i.id)}>Show in graph</Button>
        <Button variant="danger" onClick={onForget}>
          Forget item
        </Button>
      </Row>
    </div>
  );
}
