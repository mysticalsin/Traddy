import { useMemo, useState } from "react";
import { useAction, useQuery } from "@/api";
import type { ExperimentSummary } from "@/api/types/ExperimentSummary";
import type { StrategySpec } from "@/api/types/StrategySpec";
import { Button, Checkbox, Dialog, EmptyState, ErrorState, errorText, Field, Select, SkeletonLines, Tag, TextArea, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDateTime, formatRelative } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useNow } from "@/lib/hooks";
import { readable } from "./changes";
import s from "./Versions.module.css";
import { STATUS } from "./vocabulary";
import { Empty, Failed } from "./States";

const EDITS = "edits";

/** Every saved version, what changed between any two, and the acts that fix or bring back a version. */
export function Versions({
  saved,
  live,
  dirty,
  experiments,
  zone,
  onReplaced,
  onStatus,
}: {
  saved: StrategySpec | null;
  live: StrategySpec;
  dirty: boolean;
  experiments: readonly ExperimentSummary[] | undefined;
  zone: string;
  /** The editor should show this saved strategy instead of what it holds. */
  onReplaced: (spec: StrategySpec) => void;
  onStatus: (what: "frozen" | "retired", of: StrategySpec) => void;
}) {
  const q = useQuery("strategy.versions", { id: saved?.id ?? "" }, { enabled: saved !== null });
  const now = useNow(60_000);
  const [pair, setPair] = useState<[string, string] | null>(null);
  const [restoring, setRestoring] = useState<StrategySpec | null>(null);
  const list = q.data;

  if (!saved) return <Empty title="No saved version yet" reason="Versions are kept from the first save on. Until then your work stays on this device." />;
  if (q.error) return <Failed title="The versions could not be read" detail={errorText(q.error)} onRetry={q.refetch} />;
  if (!list)
    return (
      <div className={s.wait}>
        <SkeletonLines lines={5} />
      </div>
    );

  const names = [...(dirty ? [{ value: EDITS, label: "Unsaved edits" }] : []), ...list.map((v) => ({ value: String(v.version), label: `Version ${v.version}` }))];
  const chosen = pair?.every((x) => names.some((n) => n.value === x)) ? pair : names.length > 1 ? ([names[1]!.value, names[0]!.value] as [string, string]) : null;
  const pick = (key: string) => (key === EDITS ? live : list.find((v) => String(v.version) === key));

  return (
    <div className={s.root}>
      <ol className={s.list} aria-label="Saved versions">
        {list.map((v) => {
          const tests = experiments?.filter((e) => e.strategy_hash === v.hash) ?? [];
          const latest = v.version === list[0]!.version;
          return (
            <li key={v.version} className={cx(s.version, latest && s.latest)}>
              <span className={cx(s.number, "num")}>{v.version}</span>
              <div className={s.facts}>
                <p>
                  <strong>{STATUS[v.status].word}</strong>
                  <span className={s.quiet}>. {STATUS[v.status].about}.</span>
                </p>
                <p className={s.quiet} title={formatDateTime(v.updated_at, zone)}>
                  Changed {formatRelative(v.updated_at, Math.max(now, v.updated_at))}
                  {experiments && <>. {tests.length === 0 ? "Not tested" : `Tested by ${tests.length === 1 ? "1 experiment" : `${tests.length} experiments`}`}</>}
                </p>
              </div>
              <div className={s.acts}>
                {tests[0] && (
                  <Button size="sm" variant="quiet" onClick={() => openWith("backtest", { tab: "experiments", experimentId: tests[0]!.id })}>
                    Open test
                  </Button>
                )}
                {v.status === "draft" && (
                  <Button size="sm" variant="quiet" onClick={() => onStatus("frozen", v)}>
                    Freeze
                  </Button>
                )}
                {v.status !== "retired" && (
                  <Button size="sm" variant="quiet" onClick={() => onStatus("retired", v)}>
                    Retire
                  </Button>
                )}
                {!latest && (
                  <Button size="sm" onClick={() => setRestoring(v)}>
                    Restore
                  </Button>
                )}
              </div>
            </li>
          );
        })}
      </ol>

      <section className={s.compare} aria-label="Compare two versions">
        {chosen ? (
          <>
            <div className={s.pickers}>
              <span>From</span>
              <Select label="Earlier version" value={chosen[0]} options={names} onChange={(v) => setPair([v, chosen[1]])} />
              <span>to</span>
              <Select label="Later version" value={chosen[1]} options={names} onChange={(v) => setPair([chosen[0], v])} />
            </div>
            {pick(chosen[0]) && pick(chosen[1]) && <Difference before={pick(chosen[0])!} after={pick(chosen[1])!} />}
          </>
        ) : (
          <EmptyState title="Only one version so far" reason="A draft is rewritten when you save it. Once it is frozen or tested, the next change becomes a new version, and the two can be compared here." />
        )}
      </section>
      {restoring && <Restore version={restoring} latest={list[0]!} dirty={dirty} onClose={() => setRestoring(null)} onDone={onReplaced} />}
    </div>
  );
}

function Difference({ before, after }: { before: StrategySpec; after: StrategySpec }) {
  const diff = useQuery("strategy.diff", { before, after }, { live: false });
  const old = useQuery("strategy.describe", { spec: before }, { live: false });
  const next = useQuery("strategy.describe", { spec: after }, { live: false });
  const groups = useMemo(() => {
    const words = new Map<string, string>();
    // The later wording wins; rules that are gone keep the words they had.
    for (const l of [...(old.data ?? []), ...(next.data ?? [])]) words.set(l.rule_id, l.label);
    return diff.data && readable(diff.data, words);
  }, [diff.data, old.data, next.data]);
  if (diff.error) return <ErrorState title="These versions could not be compared" detail={errorText(diff.error)} onRetry={diff.refetch} />;
  if (!groups) return <SkeletonLines lines={4} />;
  if (groups.length === 0) return <p className={s.same}>These two are the same.</p>;
  return (
    <dl className={s.changes}>
      {groups.map((g) => (
        <div key={g.title} className={s.change}>
          <dt>
            {g.whole && <Tag tone={g.whole === "added" ? "strong" : undefined}>{g.whole === "added" ? "Added" : "Removed"}</Tag>} <span className={g.whole === "removed" ? s.gone : undefined}>{g.title}</span>
          </dt>
          {g.lines.map((l) => (
            <dd key={l.what}>
              {l.what && <span className={s.what}>{l.what}</span>}
              <span className={s.was}>{l.before ?? "not set"}</span>
              <span aria-hidden>→</span>
              <span className="visually-hidden">became</span>
              <span className={s.is}>{l.after ?? "not set"}</span>
            </dd>
          ))}
        </div>
      ))}
    </dl>
  );
}

function Restore({ version, latest, dirty, onClose, onDone }: { version: StrategySpec; latest: StrategySpec; dirty: boolean; onClose: () => void; onDone: (spec: StrategySpec) => void }) {
  const save = useAction("strategy.save");
  const freeze = useAction("strategy.set_status", { quiet: true });
  const draft = latest.status === "draft";
  const [keep, setKeep] = useState(true);
  const run = async () => {
    // Saving over a draft rewrites it. Freezing it first makes the restored rules a version of their own.
    if (draft && keep && !(await freeze.run({ id: latest.id, status: "frozen", note: `Kept before version ${version.version} was restored.` }))) return;
    const r = await save.run({ spec: version });
    if (!r) return;
    toast(`Version ${version.version} is back as version ${r.spec.version}`, "done");
    onDone(r.spec);
    onClose();
  };
  const error = freeze.error ?? save.error;
  return (
    <Dialog
      open
      onClose={onClose}
      title={`Restore version ${version.version}?`}
      footer={
        <>
          <Button onClick={onClose}>Keep as is</Button>
          <Button variant="primary" busy={save.busy || freeze.busy} onClick={run}>
            Restore version {version.version}
          </Button>
        </>
      }
    >
      <div className={s.dialog}>
        <p>Its rules are saved again as the newest version.{(!draft || keep) && " Nothing older is lost."}</p>
        {draft && <Checkbox checked={keep} onChange={setKeep} label={`Freeze version ${latest.version} first, so it is kept`} hint={`Version ${latest.version} is still a draft. Without this, the restored rules replace it.`} />}
        {dirty && <p className={s.warn}>Your unsaved edits are dropped.</p>}
        {error && <p className={s.fail} role="alert">{errorText(error)}</p>}
      </div>
    </Dialog>
  );
}

const EXPLAIN = {
  frozen: {
    title: "Freeze",
    does: ["Its rules can never change again, so results always point at the rules that made them.", "You can keep editing. The next save becomes a new version.", "It cannot go back to being a draft."],
    note: "Why now",
  },
  retired: { title: "Retire", does: ["It is marked as no longer in use. Nothing is deleted.", "Its experiments and trades stay readable.", "You can still open it, edit it and save a new version."], note: "Why it is retired" },
} as const;

/** Freezing and retiring, with what each one does. */
export function StatusDialog({ what, of, onClose, onDone }: { what: "frozen" | "retired"; of: StrategySpec; onClose: () => void; onDone: (spec: StrategySpec) => void }) {
  const act = useAction("strategy.set_status");
  const [note, setNote] = useState("");
  const e = EXPLAIN[what];
  return (
    <Dialog
      open
      onClose={onClose}
      title={`${e.title} version ${of.version} of ${of.name}?`}
      footer={
        <>
          <Button onClick={onClose}>Keep as is</Button>
          <Button
            variant="primary"
            busy={act.busy}
            onClick={async () => {
              const r = await act.run({ id: `${of.id}@${of.version}`, status: what, note: note.trim() || null });
              if (!r) return;
              toast(`Version ${r.version} is ${what}`, "done");
              onDone(r);
              onClose();
            }}
          >
            {e.title} version {of.version}
          </Button>
        </>
      }
    >
      <div className={s.dialog}>
        <ul className={s.does}>
          {e.does.map((d) => (
            <li key={d}>{d}</li>
          ))}
        </ul>
        <Field label={e.note} optional hint="Kept in the audit log.">
          <TextArea rows={2} value={note} onChange={setNote} maxLength={500} />
        </Field>
        {act.error && <p className={s.fail} role="alert">{errorText(act.error)}</p>}
      </div>
    </Dialog>
  );
}
