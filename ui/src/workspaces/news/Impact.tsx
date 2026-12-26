import { useMemo, useState } from "react";
import { useQuery } from "@/api";
import type { EventName } from "@/api/types/EventName";
import { Button, type Column, DataTable, EmptyState, ErrorState, errorText, Panel, panelState, SearchInput, Select } from "@/kit";
import { openWith } from "@/lib/handoff";
import { useMedia } from "@/lib/hooks";
import { IMPACT_LEVEL, TF_WORD } from "./model";
import s from "./news.module.css";
import { ImpactMark, LoadSample } from "./parts";
import { Study } from "./Study";

const NAMES: Column<EventName>[] = [
  { key: "impact", header: "Impact", width: 62, grow: 0, cell: (n) => <ImpactMark impact={n.impact} /> },
  { key: "title", header: "Release", width: 130, cell: (n) => n.title, value: (n) => n.title },
  { key: "ccy", header: "For", width: 62, grow: 0, cell: (n) => n.currency, value: (n) => n.currency },
  { key: "n", header: "Times", numeric: true, width: 74, cell: (n) => n.n.toLocaleString("en-US"), value: (n) => n.n },
];
const keyOf = (n: EventName) => `${n.title}|${n.currency}`;

/** Choose a release and a market, see what price did afterwards. */
export function Impact({
  zone,
  asOf,
  event,
  dataset,
  onEvent,
  onDataset,
  onOpen,
  onImport,
}: {
  zone: string;
  asOf: number | null;
  event: string | null;
  dataset: string | null;
  onEvent: (event: string) => void;
  onDataset: (id: string) => void;
  onOpen: (at: number, id: string) => void;
  onImport: () => void;
}) {
  const [query, setQuery] = useState("");
  const [overlaps, setOverlaps] = useState(true);
  const narrow = useMedia("(max-width: 1180px)");
  const names = useQuery("news.names", {});
  const data = useQuery("data.list", {});
  const instruments = useQuery("instruments.list", {});

  const symbol = (id: string) => instruments.data?.find((i) => i.id === id)?.symbol ?? id;
  // Something is on screen at once: the most frequent high-impact release on the first market with short bars.
  const chosenEvent = event ?? names.data?.filter((n) => n.impact === "high" && n.currency === "USD")[0]?.title ?? names.data?.[0]?.title ?? null;
  const chosenData = data.data?.find((d) => d.id === dataset) ?? data.data?.find((d) => ["M1", "M5", "M15"].includes(d.base_tf)) ?? data.data?.[0] ?? null;
  const study = useQuery(
    "news.study",
    { event: chosenEvent ?? "", dataset_id: chosenData?.id ?? "", exclude_overlaps: overlaps, as_of: asOf },
    { enabled: chosenEvent !== null && chosenData !== null },
  );
  const rows = useMemo(() => {
    const t = query.trim().toLowerCase();
    return (names.data ?? []).filter((n) => !t || n.title.toLowerCase().includes(t) || n.currency.toLowerCase() === t).sort((a, b) => IMPACT_LEVEL[b.impact] - IMPACT_LEVEL[a.impact] || b.n - a.n);
  }, [names.data, query]);

  if (names.error) return <Panel state={panelState(names, { failed: "The releases could not be read" })} />;
  if (names.data?.length === 0 || data.data?.length === 0) {
    const noNews = names.data?.length === 0;
    return (
      <Panel>
        <div className={s.blank}>
          <EmptyState
            title={noNews ? "No releases to study" : "No prices to study"}
            reason={
              noNews
                ? "A study lines up past releases with the prices that followed. Import a calendar that covers a period you also have prices for."
                : "A study needs prices around the releases, in bars of 15 minutes or less. Import a price file, or generate the labelled sample."
            }
            action={
              <>
                {noNews ? (
                  <Button variant="primary" onClick={onImport}>
                    Import calendar
                  </Button>
                ) : (
                  <Button variant="primary" onClick={() => openWith("market", { tab: "data", action: "import" })}>
                    Import prices
                  </Button>
                )}
                <LoadSample />
              </>
            }
          />
        </div>
      </Panel>
    );
  }

  const picker = narrow ? (
    <Select
      label="Release"
      value={chosenEvent}
      onChange={onEvent}
      placeholder="Choose a release"
      options={[...new Map(rows.map((n) => [n.title, { value: n.title, label: `${n.title}, ${n.currency}, ${n.n} times` }])).values()]}
    />
  ) : null;

  return (
    <div className={s.impactLayout}>
      {!narrow && (
        <Panel title="Releases" count={names.data?.length} flush state={panelState(names, { failed: "The releases could not be read", lines: 12 })}>
          <div className={s.names}>
            <div className={s.namesSearch}>
              <SearchInput label="Find a release" placeholder="Find a release" value={query} onChange={setQuery} />
            </div>
            <DataTable
              fill
              label="Releases in the calendar"
              columns={NAMES}
              rows={rows}
              rowKey={keyOf}
              selected={rows.filter((n) => n.title === chosenEvent).map(keyOf)[0] ?? null}
              onSelect={(n) => onEvent(n.title)}
              empty={<EmptyState title="No release has that name" reason="Try part of the name, or a currency." />}
            />
          </div>
        </Panel>
      )}
      <div className={s.studyPane}>
        {study.error || data.error ? (
          <Panel>
            <div className={s.studyBar}>
              {picker}
              <Select
                label="Market"
                value={chosenData?.id ?? null}
                onChange={onDataset}
                options={(data.data ?? []).map((d) => ({ value: d.id, label: `${symbol(d.instrument_id)}, ${d.name}, ${TF_WORD[d.base_tf]}` }))}
              />
            </div>
            <ErrorState
              title={data.error ? "The price data could not be read" : "This pair cannot be studied"}
              detail={errorText(data.error ?? study.error)}
              onRetry={() => {
                data.refetch();
                study.refetch();
              }}
            />
          </Panel>
        ) : (
          <Study
            study={study.data}
            zone={zone}
            overlaps={overlaps}
            onOverlaps={setOverlaps}
            onOpen={onOpen}
            controls={
              <>
                {picker}
                <Select
                  label="Market"
                  value={chosenData?.id ?? null}
                  onChange={onDataset}
                  options={(data.data ?? []).map((d) => ({ value: d.id, label: `${symbol(d.instrument_id)}, ${d.name}, ${TF_WORD[d.base_tf]}` }))}
                />
              </>
            }
            event={chosenEvent ?? ""}
            market={chosenData ? symbol(chosenData.instrument_id) : ""}
          />
        )}
      </div>
    </div>
  );
}
