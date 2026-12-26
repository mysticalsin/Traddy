import { type SessionView, type Tf, useQuery } from "@/api";
import { type Desk, DeskChart } from "@/desk";
import { Select } from "@/kit";
import { cx } from "@/lib/cx";
import { useStored } from "@/lib/storage";
import { useNames } from "../lookups";
import { isHidden } from "../words";
import s from "./Room.module.css";

export type Layout = "1" | "2" | "4";
const START: readonly Tf[] = ["M15", "M5", "H1", "H4"];

/** One, two or four charts on one clock. Each keeps its own bar length and may show a companion market. */
export function ChartGrid({ desk, view, layout }: { desk: Desk; view: SessionView; layout: Layout }) {
  const { meta } = view;
  const names = useNames();
  const datasets = useQuery("data.list", {});
  const [tfs, setTfs] = useStored<readonly Tf[]>("replay:tfs", START);
  // Remembered per session, because the companions belong to it. Empty is the main market.
  const [markets, setMarkets] = useStored<readonly string[]>(`replay:markets:${meta.id}`, []);
  const n = Number(layout);
  const companions = meta.config.companions;
  const nameOf = (id: string, i: number) => {
    if (isHidden(meta)) return `Companion ${i + 1}`;
    const d = datasets.data?.find((x) => x.id === id);
    return d ? names.market(d.instrument_id) : `Companion ${i + 1}`;
  };
  const options = [{ value: "", label: isHidden(meta) ? "Main market" : view.instrument.symbol }, ...companions.map((id, i) => ({ value: id, label: nameOf(id, i) }))];
  // With companions, two or four charts start on different markets.
  const marketAt = (i: number) => {
    const picked = markets[i];
    if (picked !== undefined && (picked === "" || companions.includes(picked))) return picked;
    return companions.length && i > 0 ? (companions[(i - 1) % (companions.length + 1)] ?? "") : "";
  };
  const put = <T,>(list: readonly T[], i: number, value: T, fill: (k: number) => T) => Array.from({ length: Math.max(4, list.length) }, (_, k) => (k === i ? value : (list[k] ?? fill(k))));

  return (
    <div className={cx(s.grid, s[`grid${n}`])}>
      {Array.from({ length: n }, (_, i) => {
        const tf = tfs[i] ?? START[i]!;
        const market = marketAt(i);
        return (
          <section key={i} className={s.pane} aria-label={`Chart ${i + 1}`}>
            <DeskChart
              key={market}
              desk={desk}
              tf={tf}
              onTf={(next) => setTfs(put(tfs, i, next, (k) => START[k]!))}
              datasetId={market || undefined}
              syncId={`replay-${meta.id}`}
              compact={n > 1}
              actions={
                companions.length > 0 && (
                  <span className={s.market}>
                    <Select label={`Market of chart ${i + 1}`} value={market} onChange={(v) => setMarkets(put(markets, i, v, marketAt))} options={options} />
                  </span>
                )
              }
            />
          </section>
        );
      })}
    </div>
  );
}
