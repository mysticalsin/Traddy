import type { Query } from "@/api";
import type { DatasetMeta } from "@/api/types/DatasetMeta";
import type { Instrument } from "@/api/types/Instrument";
import { Button, EmptyState, SkeletonLines, Split } from "@/kit";
import { useMedia } from "@/lib/hooks";
import { DatasetList } from "./DatasetList";
import { Detail } from "./Detail";
import { Generate } from "./Generate";
import { Import } from "./Import";
import s from "./market.module.css";

export type DataView = { kind: "open"; id?: string } | { kind: "import" } | { kind: "generate" };

export function DataTab({ datasets, instruments, zone, view, onView }: { datasets: Query<DatasetMeta[]>; instruments: readonly Instrument[] | undefined; zone: string; view: DataView; onView: (v: DataView) => void }) {
  // A narrow screen shows the list or one market, not both.
  const narrow = useMedia("(max-width: 900px)");
  const all = datasets.data ?? [];
  const wanted = view.kind === "open" ? all.find((d) => d.id === view.id) : undefined;
  const meta = view.kind === "open" ? (wanted ?? (narrow ? undefined : all[0])) : undefined;
  const instrument = instruments?.find((i) => i.id === meta?.instrument_id);
  const list = <DatasetList query={datasets} selected={meta?.id} zone={zone} onSelect={(id) => onView({ kind: "open", id })} onImport={narrow ? () => onView({ kind: "import" }) : undefined} />;
  const back = () => onView({ kind: "open" });
  const open = (id: string) => onView({ kind: "open", id });

  const pane =
    view.kind !== "open" ? (
      !instruments ? (
        <div className={s.pad}>
          <SkeletonLines lines={5} />
        </div>
      ) : view.kind === "import" ? (
        <Import instruments={instruments} zone={zone} onClose={back} onOpen={open} />
      ) : (
        <Generate instruments={instruments} zone={zone} onClose={back} onOpen={open} />
      )
    ) : meta && instrument ? (
      <Detail key={meta.id} meta={meta} instrument={instrument} zone={zone} onBack={narrow ? back : undefined} onDeleted={back} />
    ) : datasets.data?.length === 0 ? (
      <div className={s.pad}>
        <EmptyState
          title="No market to look at"
          reason="Import prices you have, or generate a synthetic market to learn with. Its chart, levels, evidence and quality open here."
          action={
            <>
              <Button variant="primary" onClick={() => onView({ kind: "import" })}>
                Import a price file
              </Button>
              <Button onClick={() => onView({ kind: "generate" })}>Generate a market</Button>
            </>
          }
        />
      </div>
    ) : datasets.error ? null : (
      <div className={s.pad}>
        <SkeletonLines lines={8} />
      </div>
    );

  if (narrow) return view.kind === "open" && !meta ? list : <div className={s.pane}>{pane}</div>;
  return (
    <Split id="market-data" label="the list of stored markets" initial={27} min={20} max={45}>
      {list}
      <div className={s.pane}>{pane}</div>
    </Split>
  );
}
