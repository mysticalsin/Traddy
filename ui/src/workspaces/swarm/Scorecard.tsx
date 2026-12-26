import { useState } from "react";
import { type DatasetMeta, type SwarmEvaluation, useAction, useQuery } from "@/api";
import { LineChart } from "@/charts";
import { Button, EmptyState, errorText, Field, NumberInput, Panel, panelState, Panels, Progress, ProvenanceTag, Select, Stat, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatDateTime, formatPercent, formatQuantity } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { plural, ROLE, ROLES } from "./labels";
import { formatShare, Rates } from "./Rates";
import s from "./swarm.module.css";

function summary(e: SwarmEvaluation): string {
  const no = e.false_waves_rejected;
  const yes = e.true_waves_kept;
  if (!no && !yes) return "Too few finished waves to score the reviewers.";
  const parts = [no && `turned down ${formatShare(no.value)} of failed waves`, yes && `let through ${formatShare(yes.value)} of those that worked`].filter(Boolean);
  return `The reviewers ${parts.join(" and ")}.`;
}

function Calibration({ e }: { e: SwarmEvaluation }) {
  const bins = e.calibration.filter((b) => b.n > 0);
  if (bins.length === 0) return <EmptyState title="Not enough cases" reason="Calibration compares the chance of success the votes implied with how often waves worked. It needs finished waves." />;
  return (
    <div className={s.calibration}>
      <div className={s.brier}>
        <Stat label="Brier score" value={e.brier == null ? "–" : e.brier.toFixed(3)} sampleSize={e.cases} />
        <p className={s.quietText}>The average squared miss. 0 is perfect, and always saying 50% scores 0.250.</p>
      </div>
      {bins.length > 1 && (
        <LineChart
          label="Chance of success implied by the votes against how often waves worked"
          height={220}
          x={bins.map((b) => b.predicted)}
          formatX={(v) => formatPercent(v, 0)}
          format={(v) => formatPercent(v, 0)}
          series={[
            { name: "Worked", values: bins.map((b) => b.observed) },
            { name: "Perfect", values: bins.map((b) => b.predicted) },
          ]}
        />
      )}
      <table className={cx(s.bins, "num")} aria-label="Calibration by implied chance of success">
        <thead>
          <tr>
            <th scope="col">Votes implied</th>
            <th scope="col">Average</th>
            <th scope="col">Worked</th>
            <th scope="col">n</th>
          </tr>
        </thead>
        <tbody>
          {bins.map((b) => (
            <tr key={b.from}>
              <th scope="row">
                {formatPercent(b.from, 0)} to {formatPercent(b.to, 0)}
              </th>
              <td>{formatPercent(b.predicted, 0)}</td>
              <td>{formatPercent(b.observed, 0)}</td>
              <td>{b.n}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Report({ e, name }: { e: SwarmEvaluation; name: string }) {
  return (
    <>
      <Panel>
        <p className={cx(s.caseLine, "num")}>
          <span>{name}</span>
          <span>
            {formatDate(e.from)} to {formatDate(e.to)}, UTC
          </span>
          <ProvenanceTag kind={e.provenance} />
        </p>
        <h2 className={s.sentence}>{summary(e)}</h2>
        {e.provenance === "synthetic" && (
          <p className={s.synthetic}>
            <strong>Synthetic data.</strong> This says how the reviewers read a generated market. It is no evidence about a real one.
          </p>
        )}
        <div className={s.counts}>
          <Stat size="sm" label="Waves judged" value={formatQuantity(e.cases)} />
          <Stat size="sm" label="Proceed" value={formatQuantity(e.proceeded)} />
          <Stat size="sm" label="Wait" value={formatQuantity(e.waited)} />
          <Stat size="sm" label="Reject" value={formatQuantity(e.rejected)} />
        </div>
      </Panel>
      <Panel title="Did they choose well?">
        <Rates
          label="Shares with 95 percent intervals"
          first="Of these waves"
          rows={[
            { key: "false", name: "Failed, and were turned down", estimate: e.false_waves_rejected, missing: "No failed wave in this period" },
            { key: "true", name: "Worked, and were let through", estimate: e.true_waves_kept, missing: "No working wave in this period" },
            { key: "all", name: "Won, taking every wave", estimate: e.win_rate_all, missing: "No finished wave" },
            { key: "go", name: "Won, taking only those let through", estimate: e.win_rate_proceeded, missing: "None was let through" },
          ]}
        />
        <p className={s.footnote}>A verdict of Wait counts as turned down, like Reject.</p>
      </Panel>
      <Panel title="Were they as sure as they should be?">
        <Calibration e={e} />
      </Panel>
      {e.roles.length > 0 && (
        <Panel title="Each reviewer">
          <Rates
            label="How often each reviewer was right"
            first="Reviewer"
            extra="Abstained"
            rows={ROLES.flatMap((role) => {
              const r = e.roles.find((x) => x.role === role);
              return r ? [{ key: role, name: ROLE[role].name, estimate: r.right_pct, missing: "Never voted for or against", extra: formatQuantity(r.abstained) }] : [];
            })}
          />
        </Panel>
      )}
      {e.notes.length > 0 && (
        <Panel title="Limits of this scorecard">
          <ul className={s.limits}>
            {e.notes.map((n, i) => (
              <li key={i}>{n}</li>
            ))}
          </ul>
        </Panel>
      )}
    </>
  );
}

function RunForm({ datasets, onDone }: { datasets: readonly DatasetMeta[]; onDone: (id: string) => void }) {
  const evaluate = useAction("swarm.evaluate");
  const [picked, setPicked] = useState<string | null>(null);
  const [share, setShare] = useState<number | null>(30);
  const dataset = datasets.find((d) => d.id === picked) ?? datasets[0];
  if (!dataset) return null;
  const run = async () => {
    const e = await evaluate.run({ dataset_id: dataset.id, holdout_pct: share });
    if (!e) return;
    onDone(e.id);
    toast(`Scored on ${plural(e.cases, "wave")}`, "done");
  };
  return (
    <div className={s.form}>
      <Field label="Price data" hint={`${dataset.provenance === "synthetic" ? "Synthetic. " : ""}${formatQuantity(dataset.bars)} bars, ${formatDate(dataset.from)} to ${formatDate(dataset.to)}`}>
        <Select value={dataset.id} onChange={setPicked} options={datasets.map((d) => ({ value: d.id, label: d.name }))} />
      </Field>
      <Field label="Held-back part" hint="Only the last part of the data is scored">
        <NumberInput value={share} onChange={setShare} min={5} max={100} step={5} suffix="%" />
      </Field>
      <Button variant="primary" busy={evaluate.busy} disabled={share === null} onClick={() => void run()}>
        Score the reviewers
      </Button>
      {evaluate.busy && <Progress label="Scoring the reviewers" />}
      {evaluate.error && (
        <p className={s.problem} role="alert">
          <strong>Not scored.</strong> {errorText(evaluate.error)}
        </p>
      )}
    </div>
  );
}

export function Scorecard({ zone }: { zone: string }) {
  const evaluations = useQuery("swarm.evaluations", {});
  const datasets = useQuery("data.list", {});
  const [picked, setPicked] = useState<string | null>(null);
  const list = [...(evaluations.data ?? [])].sort((a, b) => b.at - a.at);
  const current = list.find((e) => e.id === picked) ?? list[0];
  const nameOf = (id: string) => datasets.data?.find((d) => d.id === id)?.name ?? "Deleted dataset";
  const usable = (datasets.data ?? []).filter((d) => d.verdict !== "rejected");
  const none = panelState(evaluations, {
    failed: "The scorecards could not be read",
    lines: 8,
    isEmpty: (d) => d.length === 0,
    empty: { title: "The reviewers have not been scored", reason: "A scorecard replays every confirmed wave in the last part of a dataset and compares each vote with what happened next. Pick the data beside this and score them." },
  });
  return (
    <Panels fill columns="minmax(0, 1fr) 300px">
      <div className={s.scroll}>{none ? <Panel state={none} /> : current && <Report e={current} name={nameOf(current.dataset_id)} />}</div>
      <div className={cx(s.scroll, s.rail)}>
        <Panel
          title="New scorecard"
          state={panelState(datasets, {
            failed: "The datasets could not be read",
            lines: 3,
            isEmpty: () => usable.length === 0,
            empty: { title: "No price data", reason: "Scoring needs a stored dataset.", action: <Button onClick={() => openWith("market", { tab: "data" })}>Add price data</Button> },
          })}
        >
          <RunForm datasets={usable} onDone={setPicked} />
        </Panel>
        {list.length > 0 && (
          <Panel title="Past scorecards" count={list.length} flush>
            <ol className={s.docket}>
              {list.map((e) => (
                <li key={e.id}>
                  <button type="button" className={s.docketRow} aria-current={e.id === current?.id || undefined} onClick={() => setPicked(e.id)}>
                    <span className={s.docketName}>{nameOf(e.dataset_id)}</span>
                    <span className={cx(s.docketNote, "num")}>
                      {formatDateTime(e.at, zone)}
                      <br />
                      {plural(e.cases, "wave")}, {e.provenance === "synthetic" ? "synthetic" : e.provenance.replace("_", " ")}
                    </span>
                  </button>
                </li>
              ))}
            </ol>
          </Panel>
        )}
      </div>
    </Panels>
  );
}
