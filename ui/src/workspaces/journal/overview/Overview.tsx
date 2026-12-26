import { useMemo } from "react";
import { useQuery } from "@/api";
import { EquityChart, Histogram, ScatterPlot } from "@/charts";
import { Panel, panelState, Panels, Segmented } from "@/kit";
import { formatDate, formatMoney, formatR } from "@/lib/format";
import { useStored } from "@/lib/storage";
import { useJournal, useKept } from "../shared";
import { Breakdown } from "./Breakdown";
import { Diary } from "./Diary";
import { Headline } from "./Headline";
import s from "./Overview.module.css";

/** What the filtered trades add up to. */
export function Overview() {
  const { filter, list, zone, openTrade, instrument } = useJournal();
  const report = useKept(useQuery("journal.report", filter));
  const [against, setAgainst] = useStored<"against" | "for">("journal:excursion", "against");
  const d = report.data;
  const trades = list.data?.trades;

  const equity = useMemo(() => ({ t: d?.equity.map((p) => p.t) ?? [], v: d?.equity.map((p) => p.equity_micros / 1e6) ?? [] }), [d]);
  const results = useMemo(() => (trades ?? []).flatMap((t) => (typeof t.r === "number" ? [t.r] : [])), [trades]);
  const points = useMemo(() => {
    const byId = new Map((trades ?? []).map((t) => [t.id, t]));
    return (d?.excursions ?? []).map((e) => {
      const t = byId.get(e.trade_id);
      return { x: against === "against" ? e.mae_r : e.mfe_r, y: e.r, label: t ? `${instrument(t.instrument_id)?.symbol ?? t.instrument_id}, ${formatDate(t.exit_at, zone)}` : undefined };
    });
  }, [d, trades, against, instrument, zone]);

  if (!d) return <Panel state={panelState(report, { failed: "The figures could not be worked out", lines: 10 })} />;
  const mean = d.stats.expectancy_r;

  return (
    <div className={s.page} data-waiting={report.waiting || undefined}>
      <Panels>
        <Headline report={d} />
      </Panels>
      <Panels columns="minmax(0, 1.35fr) minmax(0, 1fr)">
        <Panel title="Equity" footer={d.stats.assumptions[0]}>
          <EquityChart label="Account equity after each trade" t={equity.t} equity={equity.v} timezone={zone} format={(v) => formatMoney(v * 1e6, { decimals: 0 })} height={280} />
        </Panel>
        <Panel title="How results are spread" footer={mean ? `The dashed line is the average, ${formatR(mean.value)}. Trades without a stop have no R and are not here.` : undefined}>
          <Histogram label="Trades by result in R" values={results} bins={16} marks={mean ? [{ value: mean.value, label: "Average", text: `Average ${formatR(mean.value)}` }] : []} format={(v) => formatR(v, 1)} height={262} />
        </Panel>
      </Panels>
      <Diary daily={d.daily} />
      <Panels columns="minmax(0, 1.35fr) minmax(0, 1fr)">
        <Breakdown report={d} />
        <Panel
          title="Before it closed"
          actions={
            <Segmented
              size="sm"
              label="Excursion shown"
              value={against}
              onChange={setAgainst}
              options={[
                { value: "against", label: "Went against" },
                { value: "for", label: "Went for" },
              ]}
            />
          }
          footer={
            against === "against"
              ? "Each mark is a trade. Winners far to the right survived a deep move against you first."
              : "Each mark is a trade. Marks far to the right and low gave most of an open profit back."
          }
        >
          <ScatterPlot
            label={against === "against" ? "Worst open loss against final result" : "Best open profit against final result"}
            points={points}
            xLabel={against === "against" ? "Furthest against, R" : "Furthest in favour, R"}
            yLabel="Result, R"
            height={300}
            onSelect={(i) => {
              const e = d.excursions[i];
              if (e) openTrade(e.trade_id);
            }}
          />
        </Panel>
      </Panels>
    </div>
  );
}
