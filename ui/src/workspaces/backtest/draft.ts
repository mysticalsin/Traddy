import type { AmbiguousBar, DatasetMeta, ExperimentConfig, Instrument, SplitConfig, StrategySpec, SweepAxis } from "@/api";

/** One swept number: from, to and step make the list of values. */
export interface AxisDraft {
  path: string;
  label: string;
  from: number | null;
  to: number | null;
  step: number | null;
}

/** Everything on the form. Kept until the experiment is registered, so leaving the page loses nothing. */
export interface Draft {
  hypothesis: string;
  /** Empty until the trader types one: then the name follows the strategy and the market. */
  name: string;
  strategyId: string | null;
  version: number | null;
  datasetId: string | null;
  split: SplitConfig;
  balance: number | null;
  spread: number | null;
  slippage: number | null;
  latency: number | null;
  commission: number | null;
  volumePct: number | null;
  ambiguous: AmbiguousBar;
  folds: boolean;
  foldCount: number | null;
  foldRatio: number | null;
  anchored: boolean;
  sweep: AxisDraft[];
  ablation: boolean;
  stress: boolean;
  baselines: boolean;
  shuffle: boolean;
  runs: number | null;
  block: number | null;
  seed: number | null;
}

export const EMPTY: Draft = {
  hypothesis: "",
  name: "",
  strategyId: null,
  version: null,
  datasetId: null,
  split: { train_pct: 60, validation_pct: 20, holdout_pct: 20, embargo_bars: 60 },
  balance: 100_000,
  spread: null,
  slippage: 1,
  latency: 1,
  commission: 1,
  volumePct: null,
  ambiguous: "stop_first",
  folds: true,
  foldCount: 5,
  foldRatio: 3,
  anchored: false,
  sweep: [],
  ablation: true,
  stress: true,
  baselines: true,
  shuffle: true,
  runs: 1000,
  block: 5,
  seed: 1,
};

/** The engine refuses more than these; saying so while typing saves a round trip. */
export const MOST_AXES = 3;
export const MOST_COMBINATIONS = 400;

const tidy = (v: number) => Number(v.toPrecision(10));

/** The values between `from` and `to`. Null while the row is not complete or makes no sense. */
export function axisValues(a: AxisDraft): number[] | null {
  if (a.from === null || a.to === null || a.to < a.from) return null;
  if (a.from === a.to) return [a.from];
  if (a.step === null || a.step <= 0) return null;
  const n = Math.floor((a.to - a.from) / a.step + 1e-9) + 1;
  return n > MOST_COMBINATIONS ? null : Array.from({ length: n }, (_, i) => tidy(a.from! + i * a.step!));
}

/** Five values around the one the strategy has now. */
export function newAxis(axis: SweepAxis): AxisDraft {
  const now = axis.values[0] ?? 1;
  const size = Math.abs(now) || 1;
  const step = Number.isInteger(now) && size >= 5 ? Math.max(1, Math.round(size / 5)) : tidy(10 ** Math.floor(Math.log10(size)) * (size / 10 ** Math.floor(Math.log10(size)) >= 4 ? 1 : 0.5));
  const from = tidy(Math.max(step, now - 2 * step));
  return { path: axis.path, label: axis.label, from: Math.min(from, now), to: tidy(now + 2 * step), step };
}

export const combinations = (sweep: readonly AxisDraft[]): number | null =>
  sweep.reduce<number | null>((n, a) => {
    const v = axisValues(a);
    return n === null || v === null ? null : n * v.length;
  }, 1);

/** Follows the strategy and market, with a number when that name is taken, so repeated tries can be told apart. */
export function defaultName(s: StrategySpec | undefined, i: Instrument | undefined, taken: readonly string[]): string {
  if (!s) return "";
  const name = `${s.name}${i ? ` on ${i.symbol}` : ""}`;
  let n = 1;
  while (taken.includes(n === 1 ? name : `Try ${n}: ${name}`)) n++;
  return n === 1 ? name : `Try ${n}: ${name}`;
}

export interface Picked {
  strategy: StrategySpec | undefined;
  dataset: DatasetMeta | undefined;
  instrument: Instrument | undefined;
}

/** What still stands between the form and a run, in the order of the form. */
export function missing(d: Draft, p: Picked): string[] {
  const out: string[] = [];
  if (!d.hypothesis.trim()) out.push("Write the hypothesis first.");
  if (!p.strategy) out.push("Choose a strategy.");
  if (!p.dataset) out.push("Choose the data.");
  else if (p.dataset.verdict === "rejected") out.push("This data failed its quality checks. Choose other data.");
  if (!d.balance) out.push("Enter a starting balance.");
  if (d.slippage === null || d.latency === null || d.commission === null) out.push("Fill in every cost, or use 0.");
  if (d.folds && (d.foldCount === null || d.foldRatio === null)) out.push("Complete the walk-forward numbers.");
  if (d.shuffle && (d.runs === null || d.block === null)) out.push("Complete the numbers for the random redraw.");
  const n = combinations(d.sweep);
  if (n === null) out.push("Complete the sweep ranges.");
  else if (n > MOST_COMBINATIONS) out.push(`Reduce the sweep to ${MOST_COMBINATIONS} combinations or fewer.`);
  return out;
}

export function toConfig(d: Draft, strategy: StrategySpec, dataset: DatasetMeta, name: string): ExperimentConfig {
  return {
    name,
    hypothesis: d.hypothesis.trim(),
    strategy,
    dataset_id: dataset.id,
    starting_balance_micros: Math.round((d.balance ?? 0) * 1_000_000),
    costs: {
      spread_ticks: d.spread,
      slippage_ticks: d.slippage ?? 0,
      latency_bars: d.latency ?? 0,
      volume_share: d.volumePct === null ? null : d.volumePct / 100,
      commission_factor: d.commission ?? 1,
      ambiguous_bar: d.ambiguous,
      seed: d.seed ?? 1,
    },
    split: d.split,
    walk_forward: d.folds ? { folds: d.foldCount ?? 5, train_ratio: d.foldRatio ?? 3, anchored: d.anchored } : null,
    sweep: d.sweep.map((a) => ({ path: a.path, label: a.label, values: axisValues(a) ?? [] })),
    ablation: d.ablation,
    cost_stress: d.stress,
    baselines: d.baselines,
    monte_carlo: d.shuffle ? { runs: d.runs ?? 1000, block: d.block ?? 5 } : null,
    seed: d.seed ?? 1,
  };
}
