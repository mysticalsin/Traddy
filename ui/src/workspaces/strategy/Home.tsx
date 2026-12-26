import { useMemo, useState } from "react";
import { useQuery } from "@/api";
import type { ExperimentSummary } from "@/api/types/ExperimentSummary";
import type { StrategySpec } from "@/api/types/StrategySpec";
import { Button, type Column, ConfirmDialog, DataTable, errorText, Panel, Panels, panelState, SearchInput, SkeletonLines, Tag, TextArea, Workspace } from "@/kit";
import { cx } from "@/lib/cx";
import { formatRelative } from "@/lib/format";
import { useNow } from "@/lib/hooks";
import { useCommands } from "@/shell/commands";
import { asNew, blank, type Draft, NEW, storedDraft } from "./draft";
import s from "./Home.module.css";
import { STATUS, TF_LABEL } from "./vocabulary";

interface Row {
  spec: StrategySpec;
  tests: ExperimentSummary[] | null;
  edited: boolean;
  now: number;
}
const COLUMNS: Column<Row>[] = [
  { key: "name", header: "Strategy", width: 220, grow: 3, value: (r) => r.spec.name, cell: (r) => <span className={s.name}>{r.spec.name}</span> },
  { key: "status", header: "Status", width: 150, grow: 0, value: (r) => r.spec.status, cell: (r) => <span className={s.status}><Tag tone={r.spec.status === "champion" ? "strong" : undefined}>{STATUS[r.spec.status].word}</Tag>{r.edited && <span className={s.quiet}>Edited</span>}</span> },
  { key: "version", header: "Version", numeric: true, width: 74, value: (r) => r.spec.version, cell: (r) => r.spec.version },
  { key: "tf", header: "Bars", width: 74, grow: 0, value: (r) => r.spec.base_tf, cell: (r) => TF_LABEL[r.spec.base_tf] },
  { key: "tested", header: "Tested", width: 132, grow: 1, value: (r) => r.tests?.length ?? null, cell: (r) => (r.tests === null ? "–" : r.tests.length === 0 ? <span className={s.quiet}>Not yet</span> : r.tests.length === 1 ? "1 experiment" : `${r.tests.length} experiments`) },
  { key: "changed", header: "Last change", width: 112, grow: 0, value: (r) => r.spec.updated_at, cell: (r) => formatRelative(r.spec.updated_at, Math.max(r.now, r.spec.updated_at)) },
];

/** Every strategy, and four ways to begin one. */
export function Home({ onOpen, onDescribe }: { onOpen: (saved: StrategySpec | null, initial: Draft) => void; onDescribe: (text: string) => void }) {
  const list = useQuery("strategy.list", {});
  const templates = useQuery("strategy.templates", {}, { live: false });
  const tests = useQuery("research.list", {});
  const now = useNow(60_000);
  const [query, setQuery] = useState("");
  const [text, setText] = useState("");
  const [unsaved, setUnsaved] = useState(() => storedDraft(NEW));
  const [replace, setReplace] = useState<StrategySpec | null>(null);

  // Only one strategy can be unsaved. Starting another would overwrite it, so ask.
  const start = (spec: StrategySpec) => (unsaved ? setReplace(spec) : onOpen(null, { spec, off: [] }));
  const rows = useMemo<Row[]>(
    () =>
      (list.data ?? [])
        .filter((x) => `${x.name} ${x.description} ${x.status}`.toLowerCase().includes(query.trim().toLowerCase()))
        .map((spec) => ({ spec, tests: tests.data ? tests.data.filter((t) => t.strategy_hash === spec.hash) : null, edited: storedDraft(spec.id) !== null, now })),
    [list.data, tests.data, query, now],
  );
  useCommands("Strategy", [
    { id: "new", label: "Start an empty strategy", keywords: "create blank new", run: () => start(blank()) },
    ...(list.data ?? []).slice(0, 12).map((x) => ({ id: `open-${x.id}`, label: `Open ${x.name}`, hint: `Version ${x.version}`, run: () => onOpen(x, { spec: x, off: [] }) })),
  ]);
  const ask = () => text.trim() && onDescribe(text);
  const none = list.data?.length === 0 && !unsaved;

  return (
    <Workspace title="Strategy" subtitle="Write rules, see at once where they fire and why">
      <div className={cx(s.layout, none && s.first)}>
        <section className={s.begin} aria-label="Start a strategy">
          <div className={s.describe}>
            <h2>Describe it</h2>
            <p className={s.quiet}>Say when to enter, where the stop goes and where to take profit. You see what was understood before anything is kept.</p>
            <TextArea
              label="Describe a strategy in your own words"
              rows={4}
              value={text}
              onChange={setText}
              placeholder="Buy when the 15 minute closes above the last swing high during London, and the 1 hour is above the 50 EMA. Stop 2 ATR, target 3R."
              onKeyDown={(e) => {
                if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) ask();
              }}
            />
            <Button variant="primary" disabled={!text.trim()} onClick={ask}>
              Read it back to me
            </Button>
          </div>
          <div className={s.templates}>
            <h2>Start from an example</h2>
            {templates.error ? (
              <p className={s.fail} role="alert">
                {errorText(templates.error)}{" "}
                <Button size="sm" onClick={templates.refetch}>
                  Try again
                </Button>
              </p>
            ) : !templates.data ? (
              <SkeletonLines lines={5} />
            ) : (
              <ul>
                {templates.data.map((t) => (
                  <li key={t.id}>
                    <button type="button" className={s.template} onClick={() => start(asNew(t, list.data?.some((x) => x.name === t.name) ? `${t.name}, copy` : t.name))}>
                      <span className={s.templateName}>
                        {t.name}
                        <span className="num">{TF_LABEL[t.base_tf]}</span>
                      </span>
                      <span className={s.about}>{t.description}</span>
                    </button>
                  </li>
                ))}
              </ul>
            )}
          </div>
          <div className={s.blank}>
            <Button onClick={() => start(blank())}>Start from nothing</Button>
          </div>
        </section>

        {!none && (
          <div className={s.saved}>
            {unsaved && (
              <div className={s.unsaved}>
                <p>
                  <strong>{unsaved.spec.name || "A strategy without a name"}</strong> was never saved. It is kept on this device only.
                </p>
                <Button size="sm" variant="primary" onClick={() => onOpen(null, unsaved)}>
                  Go on writing
                </Button>
              </div>
            )}
            <Panels columns="minmax(0, 1fr)">
              <Panel
                title="Your strategies"
                count={list.data?.length}
                flush
                actions={(list.data?.length ?? 0) > 6 && <SearchInput label="Search strategies" placeholder="Search" value={query} onChange={setQuery} />}
                state={panelState(list, {
                  failed: "The strategies could not be read",
                  isEmpty: (x) => x.length === 0,
                  empty: { title: "Nothing saved yet", reason: "A strategy appears here once you save it. Go on with the unsaved one above, or start another." },
                })}
              >
                <DataTable
                  label="Strategies"
                  columns={COLUMNS}
                  rows={rows}
                  rowKey={(r) => r.spec.id}
                  maxHeight={680}
                  initialSort={{ key: "changed", dir: "desc" }}
                  onSelect={(r) => onOpen(r.spec, { spec: r.spec, off: [] })}
                  empty={<p className={s.nothing}>No strategy matches “{query}”.</p>}
                />
              </Panel>
            </Panels>
          </div>
        )}
      </div>
      <ConfirmDialog
        open={replace !== null}
        onClose={() => setReplace(null)}
        danger
        title={`Replace ${unsaved?.spec.name || "the unsaved strategy"}?`}
        confirmLabel="Replace it"
        cancelLabel="Keep it"
        onConfirm={() => {
          const spec = replace;
          setReplace(null);
          setUnsaved(null);
          if (spec) onOpen(null, { spec, off: [] });
        }}
      >
        <p>It was never saved, and only one unsaved strategy can be kept. Open it and save it first if you want both.</p>
      </ConfirmDialog>
    </Workspace>
  );
}
