import { ArrowLeft } from "@phosphor-icons/react/ArrowLeft";
import { type ReactNode, useId, useState } from "react";
import { useAction, useQuery } from "@/api";
import { Button, Checkbox, Field, NumberInput, panelState, Panel, ProvenanceTag, Segmented, Select, Stack, Switch, Tag, TextArea, TextInput, Workspace, errorText } from "@/kit";
import { useCommands } from "@/shell/commands";
import { useDisplayZone } from "@/shell/status";
import { cx } from "@/lib/cx";
import { formatDate, formatQuantity } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { combinations, defaultName, type Draft, EMPTY, missing, toConfig } from "./draft";
import { Luck } from "./Luck";
import { PeriodStrip } from "./PeriodStrip";
import { SweepBuilder } from "./SweepBuilder";
import { barsAsTime, count, familyOf, TF_WORD } from "./words";
import s from "./NewExperiment.module.css";

function Section({ title, about, children, lead }: { title: string; about: ReactNode; children: ReactNode; lead?: boolean }) {
  const id = useId();
  return (
    <section className={cx(s.section, lead && s.lead)} aria-labelledby={id}>
      <header>
        <h2 id={id}>{title}</h2>
        <p>{about}</p>
      </header>
      <div className={s.controls}>{children}</div>
    </section>
  );
}

/** The plan of one experiment. The hypothesis comes first because it cannot be written honestly afterwards. */
export function NewExperiment({ draft: d, setDraft, onBack, onCreated }: { draft: Draft; setDraft: (d: Draft) => void; onBack: () => void; onCreated: (id: string, name: string) => void }) {
  const zone = useDisplayZone();
  const strategies = useQuery("strategy.list", {});
  const datasets = useQuery("data.list", {});
  const instruments = useQuery("instruments.list", {});
  const past = useQuery("research.list", {});
  const versions = useQuery("strategy.versions", { id: d.strategyId ?? "" }, { enabled: d.strategyId !== null });
  const create = useAction("research.create");
  const [tried, setTried] = useState(false);

  const set = (part: Partial<Draft>) => {
    if (create.error) create.clear();
    setDraft({ ...d, ...part });
  };
  const newest = strategies.data?.find((x) => x.id === d.strategyId);
  const strategy = (d.version === null ? undefined : versions.data?.find((x) => x.version === d.version)) ?? newest;
  const dataset = datasets.data?.find((x) => x.id === d.datasetId);
  const instrument = instruments.data?.find((x) => x.id === dataset?.instrument_id);
  const name = d.name.trim() || defaultName(strategy, instrument, (past.data ?? []).map((x) => x.name));
  const gaps = missing(d, { strategy, dataset, instrument });
  const cells = combinations(d.sweep) ?? 1;
  const family = strategy && dataset ? (past.data ?? []).filter((x) => familyOf(x) === familyOf({ strategy_name: strategy.name, dataset_id: dataset.id })).length : 0;

  const submit = async () => {
    setTried(true);
    if (gaps.length || !strategy || !dataset || create.busy) return;
    const e = await create.run(toConfig(d, strategy, dataset, name));
    if (!e) return;
    // The next plan starts with the same setup but never with an old hypothesis.
    setDraft({ ...d, hypothesis: "", name: "" });
    onCreated(e.id, e.config.name);
  };
  useHotkeys([
    { combo: "mod+enter", label: "Register and run", group: "New experiment", run: () => void submit() },
    { combo: "escape", label: "Back to all experiments", group: "New experiment", run: onBack },
  ]);
  useCommands("New experiment", [
    { id: "submit", label: "Register and run this experiment", combo: "mod+enter", run: () => void submit() },
    { id: "reset", label: "Reset the experiment form", run: () => setDraft(EMPTY) },
  ]);

  const waiting =
    panelState(strategies, {
      failed: "Your strategies could not be read",
      isEmpty: (x) => x.length === 0,
      empty: {
        title: "Write a strategy first",
        reason: "An experiment tests one saved strategy. There is none yet.",
        action: (
          <Button variant="primary" onClick={() => openWith("strategy", {})}>
            Open Strategy
          </Button>
        ),
      },
    }) ??
    panelState(datasets, {
      failed: "The list of price data could not be read",
      isEmpty: (x) => x.length === 0,
      empty: {
        title: "Load price data first",
        reason: "An experiment needs history to run on. Import a file from your broker or charting program, or generate a labelled synthetic market to try the lab.",
        action: (
          <>
            <Button variant="primary" onClick={() => openWith("market", { tab: "data", action: "import" })}>
              Import data
            </Button>
            <Button onClick={() => openWith("market", { tab: "data", action: "generate" })}>Generate a market</Button>
          </>
        ),
      },
    });

  return (
    <Workspace
      title="New experiment"
      subtitle="Decide everything now. Nothing here can be changed once it runs"
      actions={
        <Button icon={<ArrowLeft weight="light" size={16} />} onClick={onBack}>
          All experiments
        </Button>
      }
    >
      {waiting ? (
        <Panel state={waiting} />
      ) : (
        <div className={s.layout}>
          <div className={s.form}>
            <Section lead title="Hypothesis" about="What should happen, why, and what result would prove you wrong. It is stamped with the time and locked when you register.">
              <Field label="In your own words" error={tried && !d.hypothesis.trim() ? "Write one or two sentences before anything runs." : null}>
                <TextArea rows={4} autoFocus value={d.hypothesis} onChange={(hypothesis) => set({ hypothesis })} placeholder="When price sweeps the Asia range and closes back inside during London, it travels at least one more R, because…" />
              </Field>
            </Section>

            <Section title="Strategy and data" about="One saved version of one strategy, on one set of prices.">
              <div className={s.pair}>
                <Field label="Strategy" error={tried && !strategy ? "Choose the strategy to test." : null}>
                  <Select
                    value={d.strategyId}
                    placeholder="Choose a strategy"
                    options={(strategies.data ?? []).map((x) => ({ value: x.id, label: x.name }))}
                    onChange={(strategyId) => set({ strategyId, version: null, sweep: [] })}
                  />
                </Field>
                <Field label="Version">
                  <Select
                    value={strategy ? String(strategy.version) : null}
                    placeholder="Newest"
                    disabled={!strategy}
                    options={(versions.data?.length ? versions.data : newest ? [newest] : []).map((x) => ({ value: String(x.version), label: `Version ${x.version}, ${x.status}` }))}
                    onChange={(v) => set({ version: Number(v), sweep: [] })}
                  />
                </Field>
              </div>
              {strategy?.description && <p className={s.note}>{strategy.description}</p>}
              <Field label="Price data" error={tried && !dataset ? "Choose the prices to test on." : null}>
                <Select
                  value={dataset ? d.datasetId : null}
                  placeholder="Choose a dataset"
                  options={(datasets.data ?? []).map((x) => ({
                    value: x.id,
                    label: `${x.name} · ${instruments.data?.find((i) => i.id === x.instrument_id)?.symbol ?? x.instrument_id}${x.provenance === "synthetic" ? " · synthetic" : ""}`,
                  }))}
                  onChange={(datasetId) => set({ datasetId })}
                />
              </Field>
              {dataset && (
                <p className={cx(s.facts, "num")}>
                  <ProvenanceTag kind={dataset.provenance} />
                  {dataset.verdict !== "usable" && <Tag tone={dataset.verdict === "rejected" ? "danger" : "warn"}>Quality {dataset.verdict}</Tag>}
                  <span>
                    {count(dataset.bars, `${TF_WORD[dataset.base_tf]} bar`)}, {formatDate(dataset.from, zone)} to {formatDate(dataset.to, zone)}
                  </span>
                  <Button size="sm" variant="quiet" onClick={() => openWith("market", { tab: "data", datasetId: dataset.id })}>
                    Quality report
                  </Button>
                </p>
              )}
              {dataset?.provenance === "synthetic" && <p className={s.warn}>This market was generated by Traddy. A run on it shows that the machinery works. It can never count as evidence for the strategy.</p>}
            </Section>

            <Section title="Period" about="Drag the markers, or focus one and use the arrow keys. The holdout is sealed when you register and stays unread until you open it.">
              {dataset ? (
                <>
                  <PeriodStrip split={d.split} data={dataset} zone={zone} onChange={(split) => set({ split })} />
                  <div className={s.numbers}>
                    <Field label="Training">
                      <NumberInput
                        value={d.split.train_pct}
                        min={5}
                        max={95 - d.split.validation_pct}
                        suffix="%"
                        onChange={(v) => v !== null && set({ split: { ...d.split, train_pct: v, holdout_pct: 100 - v - d.split.validation_pct } })}
                      />
                    </Field>
                    <Field label="Validation">
                      <NumberInput
                        value={d.split.validation_pct}
                        min={5}
                        max={95 - d.split.train_pct}
                        suffix="%"
                        onChange={(v) => v !== null && set({ split: { ...d.split, validation_pct: v, holdout_pct: 100 - v - d.split.train_pct } })}
                      />
                    </Field>
                    <Field label="Embargo" hint={`${barsAsTime(d.split.embargo_bars, dataset.base_tf)} dropped before each boundary, so no trade spans two parts`}>
                      <NumberInput value={d.split.embargo_bars} min={0} step={10} suffix="bars" onChange={(v) => set({ split: { ...d.split, embargo_bars: Math.round(v ?? 0) } })} />
                    </Field>
                    <p className={s.rest}>
                      <span>Sealed holdout</span>
                      <b className="num">{formatQuantity(d.split.holdout_pct)}%</b>
                      <span>whatever is left</span>
                    </p>
                  </div>
                </>
              ) : (
                <p className={s.note}>Choose the price data to see its period.</p>
              )}
            </Section>

            <Section title="Costs" about="Charged on every fill. They can only make a result worse than the raw prices, never better.">
              <div className={s.numbers}>
                <Field label="Spread" hint={instrument ? `Empty uses each bar's own spread, or ${instrument.symbol}'s typical ${count(instrument.typical_spread_ticks, "tick")}` : "Empty uses each bar's own spread"}>
                  <NumberInput value={d.spread} min={0} suffix="ticks" placeholder="From the data" onChange={(v) => set({ spread: v === null ? null : Math.round(v) })} />
                </Field>
                <Field label="Slippage" hint="Extra ticks on market and stop fills">
                  <NumberInput value={d.slippage} min={0} suffix="ticks" onChange={(v) => set({ slippage: v === null ? null : Math.round(v) })} />
                </Field>
                <Field label="Delay" hint="Bars before an order can fill">
                  <NumberInput value={d.latency} min={0} max={100} suffix="bars" onChange={(v) => set({ latency: v === null ? null : Math.round(v) })} />
                </Field>
                <Field label="Commission" hint="1 is the instrument's quoted rate">
                  <NumberInput value={d.commission} min={0} step={0.1} suffix="×" onChange={(commission) => set({ commission })} />
                </Field>
                <Field label="Starting balance">
                  <NumberInput value={d.balance} min={1} step={1000} suffix="USD" onChange={(balance) => set({ balance })} />
                </Field>
                <Field label="Share of volume" optional hint="Largest part of a bar one order may take">
                  <NumberInput value={d.volumePct} min={0.1} max={100} suffix="%" placeholder="No limit" onChange={(volumePct) => set({ volumePct })} />
                </Field>
              </div>
              <Field label="When one bar touches both the stop and the target" hint={d.ambiguous === "stop_first" ? "The cautious reading: the loss counts." : "The best case. Results will look better than you could have traded."}>
                <Segmented
                  value={d.ambiguous}
                  onChange={(ambiguous) => set({ ambiguous })}
                  options={[
                    { value: "stop_first", label: "Count the stop" },
                    { value: "target_first", label: "Count the target" },
                  ]}
                />
              </Field>
              {instrument && !instrument.verified_at && (
                <p className={s.warn}>
                  The tick value and commission of {instrument.symbol} have not been checked against your broker.{" "}
                  <Button size="sm" variant="quiet" onClick={() => openWith("market", { tab: "instruments" })}>
                    Check them
                  </Button>
                </p>
              )}
            </Section>

            <Section title="Sweep" about="Optional. Tries many settings on the training part and reports the best. The strategy you registered is still the one that is judged.">
              {strategy ? <SweepBuilder key={strategy.hash} strategy={strategy} sweep={d.sweep} onChange={(sweep) => set({ sweep })} /> : <p className={s.note}>Choose a strategy to see its numbers.</p>}
            </Section>

            <Section title="Walk-forward" about="Trains on one window and tests on the next, again and again. Their joined result is what the promotion checks read.">
              <Switch label="Run walk-forward folds" checked={d.folds} onChange={(folds) => set({ folds })} hint={d.folds ? undefined : "Without folds one promotion check stays unmeasured."} />
              {d.folds && (
                <div className={s.numbers}>
                  <Field label="Folds" hint="2 to 20">
                    <NumberInput value={d.foldCount} min={2} max={20} onChange={(v) => set({ foldCount: v === null ? null : Math.round(v) })} />
                  </Field>
                  <Field label="Training window" hint="Times the length of the test window">
                    <NumberInput value={d.foldRatio} min={0.5} max={20} step={0.5} suffix="×" onChange={(foldRatio) => set({ foldRatio })} />
                  </Field>
                  <Field label="Window start" hint={d.anchored ? "Every fold trains from the first bar" : "The window moves with each fold"}>
                    <Segmented
                      value={d.anchored ? "anchored" : "rolling"}
                      onChange={(v) => set({ anchored: v === "anchored" })}
                      options={[
                        { value: "rolling", label: "Rolling" },
                        { value: "anchored", label: "Anchored" },
                      ]}
                    />
                  </Field>
                </div>
              )}
            </Section>

            <Section title="Try to break it" about="Each of these looks for a boring reason behind a good result.">
              <Stack gap={3}>
                <Checkbox label="Leave out one rule at a time" hint="Shows which rules earn their place." checked={d.ablation} onChange={(ablation) => set({ ablation })} />
                <Checkbox label="Raise the costs" hint="Double spread, triple slippage, later fills. Needed for promotion." checked={d.stress} onChange={(stress) => set({ stress })} />
                <Checkbox label="Compare with simple alternatives" hint="No trades, buy and hold, trend, random entries. Needed for promotion." checked={d.baselines} onChange={(baselines) => set({ baselines })} />
                <Checkbox label="Redraw the trades at random" hint="How differently the same trades could have turned out (Monte Carlo)." checked={d.shuffle} onChange={(shuffle) => set({ shuffle })} />
              </Stack>
              <div className={s.numbers}>
                {d.shuffle && (
                  <>
                    <Field label="Histories" hint="100 to 5,000">
                      <NumberInput value={d.runs} min={100} max={5000} step={100} onChange={(v) => set({ runs: v === null ? null : Math.round(v) })} />
                    </Field>
                    <Field label="Trades drawn together" hint="Keeps winning and losing streaks intact">
                      <NumberInput value={d.block} min={1} max={1000} onChange={(v) => set({ block: v === null ? null : Math.round(v) })} />
                    </Field>
                  </>
                )}
                <Field label="Random seed" hint="The same seed gives the same result">
                  <NumberInput value={d.seed} min={0} max={4_294_967_295} onChange={(v) => set({ seed: v === null ? null : Math.round(v) })} />
                </Field>
              </div>
            </Section>
          </div>

          <aside className={s.aside} aria-label="Before you run">
            <div className={s.sticky}>
              <Field label="Name">
                <TextInput value={d.name} placeholder={name || "Follows the strategy and market"} onChange={(v) => set({ name: v })} />
              </Field>
              <Luck tries={cells} />
              {family > 0 && (
                <p className={s.note}>
                  You have already registered {count(family, "experiment")} with this strategy on this data. Those tries count against this one too.
                </p>
              )}
              <div className={s.go}>
                {gaps.length > 0 && (
                  <ul className={cx(s.gaps, tried && s.gapsLoud)} aria-label="Still needed">
                    {gaps.map((g) => (
                      <li key={g}>{g}</li>
                    ))}
                  </ul>
                )}
                {create.error && (
                  <p className={s.problem} role="alert">
                    {errorText(create.error)}
                  </p>
                )}
                <Button variant="primary" size="lg" busy={create.busy} disabled={gaps.length > 0} onClick={() => void submit()}>
                  Register and run
                </Button>
                <p className={s.note}>Registering locks this plan and seals the holdout. The experiment stays in the list for good, whatever comes out.</p>
              </div>
            </div>
          </aside>
        </div>
      )}
    </Workspace>
  );
}
