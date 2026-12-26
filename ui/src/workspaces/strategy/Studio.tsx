import { ArrowLeft } from "@phosphor-icons/react/ArrowLeft";
import { ArrowUUpLeft } from "@phosphor-icons/react/ArrowUUpLeft";
import { ArrowUUpRight } from "@phosphor-icons/react/ArrowUUpRight";
import { useCallback, useEffect, useMemo, useState } from "react";
import { useAction, useQuery } from "@/api";
import type { StrategySpec } from "@/api/types/StrategySpec";
import { Button, ConfirmDialog, errorText, IconButton, Menu, type MenuItem, SkeletonLines, Split, Tabs, toast, Workspace } from "@/kit";
import { cx } from "@/lib/cx";
import { formatRelative } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { useNow } from "@/lib/hooks";
import { useStored } from "@/lib/storage";
import { useCommands } from "@/shell/commands";
import { useDisplayZone } from "@/shell/status";
import { placeOf, StudioContext, type Studio as StudioValue } from "./context";
import { Document } from "./Document";
import docCss from "./Document.module.css";
import { asNew, type Draft, dropDraft, NEW, storedDraft, useDraft } from "./draft";
import { Fires, type Lower } from "./Fires";
import { useHeld, usePaced, useWords } from "./live";
import { Pine } from "./Pine";
import { useRuns } from "./runs";
import s from "./Studio.module.css";
import { each, kidsOf, opOf, parentOf } from "./tree";
import { STATUS } from "./vocabulary";
import { StatusDialog, Versions } from "./Versions";
import { Empty, Failed, ReplaceUnsaved } from "./States";

type Side = "fires" | "versions" | "pine";
type Asking = { status: "frozen" | "retired"; of: StrategySpec } | "duplicate" | "discard" | "delete" | null;

/** One strategy: its text on the left, what the text does on the right. */
export function Studio({ saved: opened, initial, datasetId, onClose, onOpen }: { saved: StrategySpec | null; initial: Draft; datasetId?: string; onClose: () => void; onOpen: (saved: StrategySpec | null, initial: Draft) => void }) {
  const [saved, setSaved] = useState(opened);
  const d = useDraft(saved?.id ?? NEW, saved, initial);
  const { draft, live, dirty, edit, setOff } = d;
  const { spec } = draft;
  const zone = useDisplayZone();
  const now = useNow(30_000);

  /* What the engine says about the text. */
  const { words, error: wordsError, refetch: askWords } = useWords(spec);
  const liveText = useMemo(() => JSON.stringify(live), [live]);
  const checked = usePaced(liveText, 90);
  const checkedSpec = useMemo(() => JSON.parse(checked) as StrategySpec, [checked]);
  const check = useQuery("strategy.validate", { spec: checkedSpec }, { live: false });
  const issues = useHeld(check, liveText !== checked, spec.id);
  const problems = useMemo(() => (issues.data ?? []).filter((i) => i.level === "error"), [issues.data]);
  const warnings = useMemo(() => (issues.data ?? []).filter((i) => i.level === "warning"), [issues.data]);
  const blank = kidsOf(spec.entry_when).length === 0 && opOf(spec.entry_when) !== null;
  const cards = useQuery("library.cards", {});
  const tests = useQuery("research.list", {});

  /* What it does on a dataset. */
  const datasets = useQuery("data.list", {});
  const instruments = useQuery("instruments.list", {});
  const [remembered, remember] = useStored<string | null>("strategy:dataset", null);
  const [picked, setPicked] = useState(datasetId);
  const dataset = datasets.data?.find((x) => x.id === (picked ?? remembered)) ?? datasets.data?.[0];
  const [at, setAt] = useState<number | null>(null);
  const [side, setSide] = useState<Side>("fires");
  const [lower, setLower] = useState<Lower>("result");
  const checking = issues.data === undefined;
  const runs = useRuns(live, dataset?.id ?? null, checking || problems.length > 0, side === "fires" ? at : null);

  /* Moving about in the text. */
  const [open, setOpen] = useState<string | null>(null);
  const [target, setTarget] = useState<{ id: string; n: number } | null>(null);
  const reveal = useCallback((id: string) => setTarget((t) => ({ id: `rule-${id}`, n: (t?.n ?? 0) + 1 })), []);
  useEffect(() => {
    if (!target) return;
    const el = document.getElementById(target.id) ?? document.getElementById("part-entry_when");
    if (!el) return;
    el.scrollIntoView({ block: "nearest" });
    // For a rule the first control after the switch is its first number, which is what one wants to change next.
    const first = el.id.startsWith("rule-") ? el.querySelector<HTMLElement>("input[role=spinbutton], select, [role=button], [data-reveal]") : el;
    first?.focus({ preventScroll: true });
    el.classList.remove(docCss.found ?? "");
    void el.offsetWidth;
    el.classList.add(docCss.found ?? "");
  }, [target]);
  const goToProblem = (i: number) => {
    const all = [...problems, ...warnings];
    const issue = all[i];
    if (!issue) return;
    const place = placeOf(spec, issue);
    const id = "rule" in place ? `rule-${place.rule}` : `part-${{ side: "entry_when", base_tf: "entry_when", name: "entry_when" }[place.part] ?? place.part}`;
    setTarget((t) => ({ id, n: (t?.n ?? 0) + 1 }));
  };

  /* Saving and its consequences. */
  const save = useAction("strategy.save");
  const remove = useAction("strategy.delete");
  const [asking, setAsking] = useState<Asking>(null);
  const why = blank ? "Add a condition first" : problems.length > 0 ? "Fix the problems in the rules first" : !spec.name.trim() ? "Give the strategy a name first" : null;
  const keep = async (): Promise<StrategySpec | undefined> => {
    if (why) {
      toast(why, "warn");
      if (problems.length > 0) goToProblem(0);
      else document.querySelector<HTMLElement>('[aria-label="Strategy name"]')?.focus();
      return undefined;
    }
    const r = await save.run({ spec: live });
    if (!r) return undefined;
    if (!saved) dropDraft(NEW);
    toast(saved && r.spec.version > saved.version ? `Saved as version ${r.spec.version}. Version ${saved.version} is unchanged.` : `Saved version ${r.spec.version}`, "done");
    setSaved(r.spec);
    d.saved(r.spec);
    return r.spec;
  };
  const test = async () => {
    const ready = dirty ? await keep() : saved;
    if (ready) openWith("backtest", { tab: "experiments", strategyId: ready.id, datasetId: dataset?.id });
  };
  const duplicate = () => onOpen(null, { spec: { ...asNew(live, `${spec.name || "Strategy"}, copy`), parent: saved ? `${saved.id}@${saved.version}` : null }, off: [] });

  const busyDialog = asking !== null;
  useHotkeys(
    busyDialog
      ? []
      : [
          { combo: "mod+z", label: "Undo", group: "Strategy", run: d.undo },
          { combo: "mod+shift+z", label: "Redo", group: "Strategy", run: d.redo },
          { combo: "mod+s", label: "Save", group: "Strategy", run: () => void (dirty && keep()) },
          { combo: "a", label: "Add a condition", group: "Strategy", run: () => document.getElementById("add-condition")?.click() },
          { combo: "e", label: "Go to the first problem", group: "Strategy", run: () => goToProblem(0) },
        ],
  );
  useCommands("Strategy", [
    { id: "save", label: "Save this strategy", combo: "mod+s", run: () => void keep() },
    { id: "add", label: "Add a condition", combo: "a", run: () => document.getElementById("add-condition")?.click() },
    { id: "test", label: "Test this strategy properly", keywords: "backtest experiment holdout", run: () => void test() },
    { id: "pine", label: "Show the TradingView scripts", keywords: "pine export alert", run: () => setSide("pine") },
    { id: "versions", label: "Compare versions of this strategy", keywords: "diff restore history", run: () => setSide("versions") },
    { id: "list", label: "Back to all strategies", run: onClose },
  ]);

  const context = useMemo<StudioValue>(
    () => ({ spec, off: draft.off, words, issues: issues.data ?? [], cards: cards.data, marks: runs.marks, open, setOpen, edit, setOff, reveal }),
    [spec, draft.off, words, issues.data, cards.data, runs.marks, open, edit, setOff, reveal],
  );

  const more: MenuItem[] = [
    { label: "Duplicate as a new strategy", onSelect: () => (storedDraft(NEW) ? setAsking("duplicate") : duplicate()) },
    ...(saved?.status === "draft" ? [{ label: `Freeze version ${saved.version}`, onSelect: () => setAsking({ status: "frozen" as const, of: saved }) }] : []),
    ...(saved && saved.status !== "retired" ? [{ label: `Retire version ${saved.version}`, onSelect: () => setAsking({ status: "retired" as const, of: saved }) }] : []),
    "divider",
    ...(dirty ? [{ label: "Discard unsaved edits", danger: true, onSelect: () => setAsking("discard") }] : []),
    ...(saved ? [{ label: "Delete strategy", danger: true, onSelect: () => setAsking("delete") }] : []),
  ];
  const tested = tests.data?.filter((t) => t.strategy_hash === saved?.hash).length ?? 0;
  const state = saved ? `${STATUS[saved.status].word}, version ${saved.version}` : "Not saved yet";

  return (
    <StudioContext value={context}>
      <Workspace
        title="Strategy"
        subtitle={
          <span className={s.crumbs}>
            <Button size="sm" variant="quiet" icon={<ArrowLeft size={14} />} onClick={onClose}>
              All strategies
            </Button>
            <span>
              {state}
              {saved && (dirty ? <>, <strong>edited</strong></> : `, saved ${formatRelative(saved.updated_at, Math.max(now, saved.updated_at))}`)}
              {saved && tested > 0 && !dirty && `, tested ${tested === 1 ? "once" : `${tested} times`}`}
            </span>
          </span>
        }
        actions={
          <>
            <IconButton label="Undo" shortcut="mod+z" icon={<ArrowUUpLeft />} disabled={!d.canUndo} onClick={d.undo} />
            <IconButton label="Redo" shortcut="mod+shift+z" icon={<ArrowUUpRight />} disabled={!d.canRedo} onClick={d.redo} />
            <Menu label="More actions" trigger={<Button variant="quiet">More</Button>} items={more.filter((m, i) => m !== "divider" || i < more.length - 1)} />
            <Button variant={dirty ? "primary" : "secondary"} busy={save.busy} disabled={!dirty} onClick={() => void keep()}>
              {dirty ? "Save" : "Saved"}
            </Button>
            <Button variant={dirty ? "secondary" : "primary"} disabled={why !== null} onClick={() => void test()}>
              {dirty ? "Save and test" : "Test it properly"}
            </Button>
          </>
        }
      >
        <Split id="strategy" label="the strategy text" initial={45} min={30} max={65}>
          <div className={s.text}>
            {save.error && (
              <p className={s.failed} role="alert">
                {errorText(save.error)}
              </p>
            )}
            <Verdict blank={blank} checking={checking} error={check.error} retry={check.refetch} errors={problems} warnings={warnings} off={draft.off.filter((id) => parentOf(spec.entry_when, id)).length} uncited={uncited(live)} onGo={goToProblem} />
            {wordsError && <Failed title="The rules could not be put into words" detail={errorText(wordsError)} onRetry={askWords} />}
            <Document />
          </div>
          <div className={s.right}>
            <div className={s.tabs}>
              <Tabs
                label="Beside the text"
                value={side}
                onChange={setSide}
                items={[
                  { key: "fires", label: "On the chart" },
                  { key: "versions", label: "Versions", count: saved?.version },
                  { key: "pine", label: "TradingView" },
                ]}
              />
            </div>
            <div className={s.view}>
              {side === "versions" ? (
                <Versions
                  saved={saved}
                  live={live}
                  dirty={dirty}
                  experiments={tests.data}
                  zone={zone}
                  onReplaced={(x) => {
                    dropDraft(x.id);
                    onOpen(x, { spec: x, off: [] });
                  }}
                  onStatus={(status, of) => setAsking({ status, of })}
                />
              ) : side === "pine" ? (
                <Pine spec={live} blocked={problems.length > 0} instruments={instruments.data} instrumentId={dataset?.instrument_id} dirty={dirty} />
              ) : datasets.error ? (
                <Failed title="The price data could not be listed" detail={errorText(datasets.error)} onRetry={datasets.refetch} />
              ) : !datasets.data ? (
                <div className={s.wait}>
                  <SkeletonLines lines={8} />
                </div>
              ) : !dataset ? (
                <Empty
                  title="No price data to try it on"
                  reason="With a dataset loaded, every signal of this strategy appears on its chart, and each edit shows its effect at once. You can go on writing without it."
                  action={
                    <>
                      <Button onClick={() => openWith("market", { tab: "data", action: "import" })}>Import prices</Button>
                      <Button onClick={() => openWith("market", { tab: "data", action: "generate" })}>Generate a practice market</Button>
                    </>
                  }
                />
              ) : (
                <Fires
                  key={dataset.id}
                  spec={live}
                  runs={runs}
                  errors={problems.length}
                  blank={blank}
                  datasets={datasets.data}
                  instruments={instruments.data}
                  dataset={dataset}
                  onDataset={(id) => {
                    setPicked(id);
                    remember(id);
                    setAt(null);
                  }}
                  at={at}
                  onAt={setAt}
                  zone={zone}
                  lower={lower}
                  onLower={setLower}
                  onFirstProblem={() => goToProblem(0)}
                />
              )}
            </div>
          </div>
        </Split>
      </Workspace>

      {asking && typeof asking === "object" && (
        <StatusDialog
          what={asking.status}
          of={asking.of}
          onClose={() => setAsking(null)}
          onDone={(x) => {
            if (x.version !== saved?.version) return;
            setSaved(x);
            d.saved(x);
          }}
        />
      )}
      <ReplaceUnsaved open={asking === "duplicate"} onClose={() => setAsking(null)} onConfirm={duplicate} />
      <ConfirmDialog
        open={asking === "discard"}
        onClose={() => setAsking(null)}
        danger
        title="Discard unsaved edits?"
        confirmLabel="Discard edits"
        onConfirm={() => {
          setAsking(null);
          if (saved) d.discard();
          else {
            dropDraft(NEW);
            onClose();
          }
        }}
      >
        <p>{saved ? `The text goes back to version ${saved.version} as it was saved.` : "This strategy was never saved, so it is gone for good."}</p>
      </ConfirmDialog>
      <ConfirmDialog
        open={asking === "delete"}
        onClose={() => {
          setAsking(null);
          remove.clear();
        }}
        danger
        busy={remove.busy}
        title={`Delete ${saved?.name ?? "this strategy"}?`}
        confirmLabel="Delete strategy"
        onConfirm={async () => {
          if (!saved || !(await remove.run({ id: saved.id }))) return;
          dropDraft(saved.id);
          toast(`${saved.name} was deleted`, "done");
          onClose();
        }}
      >
        <p>All its versions go with it. This cannot be undone. A strategy that an experiment has used cannot be deleted, only retired.</p>
        {remove.error && (
          <p className={s.refused} role="alert">
            {errorText(remove.error)}
          </p>
        )}
      </ConfirmDialog>
    </StudioContext>
  );
}

function uncited(spec: StrategySpec): number {
  let n = 0;
  each(spec.entry_when, (r) => void (n += r.when.type !== "all" && r.when.type !== "any" && r.when.type !== "not" && !r.cite ? 1 : 0));
  return n;
}

/** One line at the head of the text: whether it can run, and every problem as a way to its place. */
function Verdict({
  blank,
  checking,
  error,
  retry,
  errors,
  warnings,
  off,
  uncited,
  onGo,
}: {
  blank: boolean;
  checking: boolean;
  error: unknown;
  retry: () => void;
  errors: ReadonlyArray<{ message: string }>;
  warnings: ReadonlyArray<{ message: string }>;
  off: number;
  uncited: number;
  onGo: (i: number) => void;
}) {
  if (error)
    return (
      <p className={cx(s.verdict, s.bad)} role="alert">
        The rules could not be checked. {errorText(error)}{" "}
        <button type="button" className={s.jump} onClick={retry}>
          Try again
        </button>
      </p>
    );
  if (checking) return <p className={s.verdict}>Checking the rules</p>;
  if (blank)
    return (
      <p className={s.verdict} role="status">
        <strong>Nothing written yet</strong>
        <span className={s.aside}>press A to add a condition</span>
      </p>
    );
  const lines = [...errors, ...warnings];
  return (
    <div className={cx(s.verdict, errors.length > 0 && s.bad)} role="status">
      <p>
        <strong>{errors.length > 0 ? (errors.length === 1 ? "One problem stops this from running" : `${errors.length} problems stop this from running`) : "Ready to run"}</strong>
        {uncited > 0 && <span className={s.aside}>{uncited === 1 ? "1 condition has no source yet" : `${uncited} conditions have no source yet`}</span>}
        {off > 0 && <span className={s.aside}>{off === 1 ? "1 rule is off" : `${off} rules are off`} and stay{off === 1 ? "s" : ""} on this device, outside the saved version</span>}
      </p>
      {lines.length > 0 && (
        <ul>
          {lines.map((l, i) => (
            <li key={`${i}${l.message}`}>
              <button type="button" className={cx(s.jump, i >= errors.length && s.soft)} onClick={() => onGo(i)}>
                {l.message}
              </button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
