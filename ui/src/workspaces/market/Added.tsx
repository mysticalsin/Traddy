import type { ImportedDataset } from "@/api/types/ImportedDataset";
import { Button, ProvenanceTag } from "@/kit";
import s from "./market.module.css";
import { Quality } from "./Quality";
import { Verdict } from "./Verdict";
import { count, period } from "./words";

/** The end of an import or a generation: what was stored and how good it is. */
export function Added({ result, zone, onOpen, again, onAgain }: { result: ImportedDataset; zone: string; onOpen: (id: string) => void; again: string; onAgain: () => void }) {
  const { meta, quality } = result;
  return (
    <section className={s.flow} aria-labelledby="added-title">
      <div className={s.flowDone} role="status">
        <h2 id="added-title">{count(meta.bars, "bar")} stored.</h2>
        <p className={s.headName}>
          <strong>{meta.name}</strong>
          <ProvenanceTag kind={meta.provenance} />
          <Verdict verdict={meta.verdict} />
        </p>
        <p className="num">{period(meta, zone)}</p>
      </div>
      <Quality report={quality} meta={meta} zone={zone} />
      <div className={s.flowActions}>
        <Button variant="primary" onClick={() => onOpen(meta.id)}>
          Open the chart
        </Button>
        <Button onClick={onAgain}>{again}</Button>
      </div>
    </section>
  );
}
