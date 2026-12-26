import { useState } from "react";
import { type Query, useAction, useQuery } from "@/api";
import type { AccountSimResult } from "@/api/types/AccountSimResult";
import type { FirmPolicy } from "@/api/types/FirmPolicy";
import type { Provenance } from "@/api/types/Provenance";
import { type IntervalRow, IntervalPlot } from "@/charts";
import { Button, EmptyState, Field, NumberInput, Panel, Panels, panelState, ProvenanceTag, Select, StatusWord } from "@/kit";
import { cx } from "@/lib/cx";
import { formatPercent } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import s from "./accounts.module.css";
import { missingFigures, policyName } from "./model";
import { Failure } from "./parts";

const JOURNAL = "journal";
const share = (pct: number) => formatPercent(pct / 100);

function Result({ result: r, source }: { result: AccountSimResult; source: string }) {
  const { value, low, high } = r.pass_pct;
  const split = [
    { name: "Passed", pct: value, note: r.median_days_to_pass == null ? "No run passed." : `Half of these took ${r.median_days_to_pass} trading days or fewer.` },
    { name: "Broke the daily limit", pct: r.fail_daily_pct, note: "The run ended there." },
    { name: "Broke the overall limit", pct: r.fail_total_pct, note: "The run ended there." },
    { name: "Ran out of days", pct: r.unfinished_pct, note: "Neither passed nor failed in the days given." },
  ];
  return (
    <div className={s.result} aria-live="polite">
      <StatusWord
        size="lg"
        word={`${share(value)} would pass`}
        reason={
          <span className="num">
            Between {share(low)} and {share(high)} in {r.runs.toLocaleString("en-US")} runs that reshuffle {r.source_trades.toLocaleString("en-US")} trades from {source}.
          </span>
        }
      />
      <ul className={s.split}>
        {split.map((x) => (
          <li key={x.name}>
            <span>{x.name}</span>
            <b className="num">{share(x.pct)}</b>
            <span className={s.goalBar} aria-hidden>
              <i style={{ transform: `scaleX(${x.pct / 100})` }} />
            </span>
            <p>{x.note}</p>
          </li>
        ))}
      </ul>
      <ul className={s.notes}>
        {r.notes.map((n) => (
          <li key={n}>{n}</li>
        ))}
      </ul>
    </div>
  );
}

/** "How often would these trades pass?": the engine replays reshuffled trades against one set of rules. */
export function PassRate({ policies, onRules }: { policies: Query<FirmPolicy[]>; onRules: (id: string) => void }) {
  const research = useQuery("research.list", {});
  const sim = useAction("accounts.simulate", { quiet: true });
  const [policyId, setPolicyId] = useState<string | null>(null);
  const [source, setSource] = useState(JOURNAL);
  const [perDay, setPerDay] = useState<number | null>(null);
  const [runs, setRuns] = useState<number | null>(2000);
  const [days, setDays] = useState<number | null>(60);
  const [latest, setLatest] = useState<{ result: AccountSimResult; source: string; tag?: Provenance } | null>(null);
  const [past, setPast] = useState<IntervalRow[]>([]);

  const state = panelState(policies, {
    failed: "The firm rules could not be read",
    isEmpty: (p) => p.length === 0,
    empty: { title: "No firm rules on file", reason: "The question needs a target and limits to test against.", action: <Button onClick={() => onRules("")}>Go to firm rules</Button> },
  });
  if (state) return <Panel state={state} />;
  const all = policies.data ?? [];
  // The set with the most numbers is the likeliest to answer, so it is offered first.
  const policy = all.find((p) => p.id === policyId) ?? [...all].sort((a, b) => missingFigures(a).length - missingFigures(b).length)[0];
  const experiments = (research.data ?? []).filter((e) => e.status === "done" && e.n > 0);
  const from = source === JOURNAL ? "your journal" : (experiments.find((e) => e.id === source)?.name ?? "an experiment");

  return (
    <Panels columns="minmax(260px, 320px) minmax(0, 1fr)">
      <Panel title="How often would these trades pass?">
        <form
          className={s.form}
          onSubmit={async (e) => {
            e.preventDefault();
            if (!policy || !runs || !days || sim.busy) return;
            const result = await sim.run({ policy_id: policy.id, experiment_id: source === JOURNAL ? null : source, runs, max_days: days, trades_per_day: perDay, seed: 1 });
            if (!result) return;
            setLatest({ result, source: from, tag: experiments.find((e) => e.id === source)?.provenance });
            const label = `${policy.firm}, ${from}, ${days} days${perDay === null ? "" : `, ${perDay} a day`}`;
            setPast((rows) => [{ label, estimate: result.pass_pct.value, low: result.pass_pct.low, high: result.pass_pct.high, n: result.runs }, ...rows.filter((x) => x.label !== label)].slice(0, 8));
          }}
        >
          <Field label="Rules">
            <Select value={policy?.id ?? null} options={all.map((p) => ({ value: p.id, label: policyName(p) }))} onChange={setPolicyId} />
          </Field>
          <Field label="Trades" hint={research.error ? "Experiments could not be read, so only the journal is offered." : undefined}>
            <Select value={source} onChange={setSource} options={[{ value: JOURNAL, label: "All trades in my journal" }, ...experiments.map((e) => ({ value: e.id, label: e.name }))]} />
          </Field>
          <Field label="Trades a day" hint="Empty keeps each day as it was traded." optional>
            <NumberInput value={perDay} onChange={(v) => setPerDay(v === 0 ? null : v)} min={0} max={100} step={0.5} placeholder="As traded" />
          </Field>
          <div className={s.pair}>
            <Field label="Days given">
              <NumberInput value={days} onChange={(v) => setDays(v === null ? null : Math.round(v))} min={1} max={1000} />
            </Field>
            <Field label="Runs">
              <NumberInput value={runs} onChange={(v) => setRuns(v === null ? null : Math.round(v))} min={100} max={20000} step={500} />
            </Field>
          </div>
          <Failure error={sim.error} />
          <div className={s.actions}>
            {sim.error?.code === "unavailable" && <Button onClick={() => openWith("journal", { action: "import" })}>Import a statement</Button>}
            {sim.error?.code === "refused" && policy && <Button onClick={() => onRules(policy.id)}>Open these rules</Button>}
            <Button type="submit" variant="primary" busy={sim.busy} disabled={!policy || !runs || !days}>
              Run the test
            </Button>
          </div>
        </form>
      </Panel>
      <div className={cx(s.stackedPanels, sim.busy && s.dim)}>
        <Panel title={latest ? "Latest run" : undefined} tag={latest?.tag && <ProvenanceTag kind={latest.tag} />}>
          {latest ? (
            <Result result={latest.result} source={latest.source} />
          ) : (
            <div className={s.blank}>
              <EmptyState
                title="Nothing run yet"
                reason="Traddy reshuffles whole days of past trades and walks each run through the firm's rules until it passes, breaks a limit or runs out of days. It says how these trades would have fared, not how the next ones will."
              />
            </div>
          )}
        </Panel>
        {past.length > 1 && (
          <Panel title="Runs since you opened this page">
            <IntervalPlot label="Share of runs that pass" rows={past} unit="share of runs that pass" format={(v) => share(v)} />
          </Panel>
        )}
      </div>
    </Panels>
  );
}
