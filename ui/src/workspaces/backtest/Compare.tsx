import { ArrowLeft } from "@phosphor-icons/react/ArrowLeft";
import type { ReactNode } from "react";
import { type Estimate, type Experiment, type Instrument, type PerfStats, useQuery } from "@/api";
import { LineChart } from "@/charts";
import { Button, Panel, panelState, ProvenanceTag, Workspace } from "@/kit";
import { useDisplayZone } from "@/shell/status";
import { cx } from "@/lib/cx";
import { formatDateTime, formatMoney, formatPercent, formatQuantity, formatR, MISSING } from "@/lib/format";
import { useHotkeys } from "@/lib/hotkeys";
import { IntervalBar, scaleOf } from "./IntervalBar";
import { count, outOfSample, pct, shortHash, span, tally, trialsOf, verdictOf } from "./words";
import s from "./Compare.module.css";

interface Line {
  label: string;
  cells: [ReactNode, ReactNode];
  /** The plain text of both sides, to see whether they differ. */
  text: [string, string];
}

const NAMES = ["A", "B"] as const;

/** Two experiments side by side. Rows that are the same on both sides step back, so the differences stand out. */
export function Compare({ ids, instruments, onBack, onOpen }: { ids: readonly [string, string]; instruments: readonly Instrument[]; onBack: () => void; onOpen: (id: string) => void }) {
  const zone = useDisplayZone();
  const a = useQuery("research.get", { id: ids[0] });
  const b = useQuery("research.get", { id: ids[1] });
  const datasets = useQuery("data.list", {});
  useHotkeys([{ combo: "escape", label: "Back to all experiments", group: "Compare", run: onBack }]);
  const frame = (body: ReactNode) => (
    <Workspace
      title="Compare two experiments"
      actions={
        <Button icon={<ArrowLeft weight="light" size={16} />} onClick={onBack}>
          All experiments
        </Button>
      }
    >
      {body}
    </Workspace>
  );
  const waiting = panelState(a, { failed: "The first experiment could not be read", lines: 8 }) ?? panelState(b, { failed: "The second experiment could not be read", lines: 8 });
  if (waiting || !a.data || !b.data) return frame(<Panel state={waiting ?? { kind: "loading" }} />);

  const pair: [Experiment, Experiment] = [a.data, b.data];
  const both = <T,>(f: (e: Experiment) => T): [T, T] => [f(pair[0]), f(pair[1])];
  const line = (label: string, f: (e: Experiment) => string, loss?: (e: Experiment) => boolean): Line => {
    const text = both(f);
    return { label, text, cells: [<span key="a" className={cx(loss?.(pair[0]) && s.loss)}>{text[0]}</span>, <span key="b" className={cx(loss?.(pair[1]) && s.loss)}>{text[1]}</span>] };
  };
  const stat = (label: string, f: (p: PerfStats) => string, loss?: (p: PerfStats) => boolean) =>
    line(
      label,
      (e) => {
        const o = outOfSample(e);
        return o ? f(o.stats) : MISSING;
      },
      (e) => {
        const o = outOfSample(e);
        return Boolean(o && loss?.(o.stats));
      },
    );
  const r = both((e) => outOfSample(e)?.stats.expectancy_r);
  const scale = scaleOf(r);
  const interval = (e: Estimate | null | undefined) => (
    <span className={s.interval}>
      <IntervalBar estimate={e} scale={scale} />
      <span className={cx((e?.value ?? 0) < 0 && s.loss)}>{e ? `${formatR(e.value)} (${span(e)})` : MISSING}</span>
    </span>
  );
  const market = (e: Experiment) => {
    const d = datasets.data?.find((x) => x.id === e.config.dataset_id);
    return d ? `${d.name}, ${instruments.find((i) => i.id === d.instrument_id)?.symbol ?? d.instrument_id}` : e.config.dataset_id;
  };
  const c = (label: string, f: (e: Experiment) => string) => line(label, f);
  const groups: { title: string; lines: Line[] }[] = [
    {
      title: "Out of sample, after costs",
      lines: [
        { label: "Per trade, 95%", cells: [interval(r[0]), interval(r[1])], text: [JSON.stringify(r[0]), JSON.stringify(r[1])] },
        stat("Trades", (p) => p.n.toLocaleString("en-US")),
        stat("Won", (p) => pct(p.win_rate_pct)),
        stat("Net", (p) => formatMoney(p.net_micros, { decimals: 0 }), (p) => p.net_micros < 0),
        stat("Profit factor", (p) => formatQuantity(p.profit_factor)),
        stat("Deepest drawdown", (p) => pct(p.max_drawdown_pct, 1)),
        stat("Costs paid", (p) => formatMoney(p.costs_micros, { decimals: 0 })),
      ],
    },
    {
      title: "How far to trust it",
      lines: [
        line("Tries charged to it", (e) => trialsOf(e).toLocaleString("en-US")),
        line("Luck alone does this well", (e) => (e.report?.sweep?.adjusted_p === null || e.report?.sweep?.adjusted_p === undefined ? "Not measured" : formatPercent(e.report.sweep.adjusted_p))),
        line("Holdout", (e) => (e.holdout.sealed ? "Sealed" : `Opened, ${formatR(e.holdout.result?.expectancy_r?.value)}, n = ${e.holdout.result?.n ?? 0}`)),
        line("Checks", (e) => {
          const t = tally(e.gate.checks);
          return `${t.passed} passed, ${t.failed} failed, ${t.open} not measured`;
        }),
        line("Reproduced", (e) => (!e.reproduction ? "Not yet" : e.reproduction.equal ? "Yes, same hash" : "No, it did not match"), (e) => e.reproduction?.equal === false),
      ],
    },
    {
      title: "What was set",
      lines: [
        c("Strategy", (e) => `${e.config.strategy.name}, version ${e.config.strategy.version}`),
        c("Strategy hash", (e) => shortHash(e.strategy_hash)),
        c("Data", market),
        c("Split", (e) => `${formatQuantity(e.config.split.train_pct)} / ${formatQuantity(e.config.split.validation_pct)} / ${formatQuantity(e.config.split.holdout_pct)}, embargo ${e.config.split.embargo_bars}`),
        c("Slippage, delay", (e) => `${count(e.config.costs.slippage_ticks, "tick")}, ${count(e.config.costs.latency_bars, "bar")}`),
        c("Spread", (e) => (e.config.costs.spread_ticks === null || e.config.costs.spread_ticks === undefined ? "From the data" : count(e.config.costs.spread_ticks, "tick"))),
        c("Commission", (e) => `${formatQuantity(e.config.costs.commission_factor)} × quoted`),
        c("Walk-forward", (e) => (e.config.walk_forward ? `${count(e.config.walk_forward.folds, "fold")}, ${e.config.walk_forward.anchored ? "anchored" : "rolling"}, ${formatQuantity(e.config.walk_forward.train_ratio)} × training` : "Off")),
        c("Sweep", (e) => (e.config.sweep.length ? e.config.sweep.map((x) => `${x.label} (${x.values.length})`).join(", ") : "None")),
        c("Registered", (e) => formatDateTime(e.created_at, zone)),
      ],
    },
  ];
  const sameData = pair[0].dataset_hash === pair[1].dataset_hash;
  return frame(
    <div className={s.root}>
      {!sameData && <p className={s.warn}>These two ran on different data. Their figures describe different markets or periods, so a better number is not a better strategy.</p>}
      <table className={s.table}>
        <thead>
          <tr>
            <td />
            {pair.map((e, i) => {
              const v = verdictOf(e);
              return (
                <th key={e.id} scope="col">
                  <span className={s.side}>{NAMES[i]}</span>
                  <button type="button" className={s.name} onClick={() => onOpen(e.id)}>
                    {e.config.name}
                  </button>
                  <span className={s.sentence} data-tone={v.tone}>
                    {v.sentence}
                  </span>
                  <span className={s.hypothesis}>{e.config.hypothesis}</span>
                  <ProvenanceTag kind={e.provenance} />
                </th>
              );
            })}
          </tr>
        </thead>
        {groups.map((g) => (
          <tbody key={g.title}>
            <tr>
              <th scope="rowgroup" colSpan={3} className={s.group}>
                {g.title}
              </th>
            </tr>
            {g.lines.map((l) => (
              <tr key={l.label} className={cx(l.text[0] === l.text[1] && s.same)}>
                <th scope="row">{l.label}</th>
                <td>{l.cells[0]}</td>
                <td>{l.cells[1]}</td>
              </tr>
            ))}
          </tbody>
        ))}
      </table>
      <section className={s.chart}>
        <h2>Equity, change from the starting balance</h2>
        <Curves pair={pair} zone={zone} />
      </section>
    </div>,
  );
}

/** Both equity lines on one time axis, in percent, so different starting balances can be compared. */
function Curves({ pair, zone }: { pair: [Experiment, Experiment]; zone: string }) {
  const curves = pair.map((e) => (e.report?.equity ?? []).map((p) => ({ t: p.t, v: (p.equity_micros / e.config.starting_balance_micros - 1) * 100 })));
  const x = [...new Set(curves.flatMap((c) => c.map((p) => p.t)))].sort((m, n) => m - n);
  if (x.length < 2) return <p className={s.quiet}>Neither run has an equity curve.</p>;
  const values = curves.map((c) => {
    let i = -1;
    // Each line holds its last known value between its own points and is absent outside them.
    return x.map((t) => {
      while (i + 1 < c.length && (c[i + 1]?.t ?? Infinity) <= t) i++;
      return i < 0 || t > (c[c.length - 1]?.t ?? 0) ? null : (c[i]?.v ?? null);
    });
  });
  return (
    <LineChart
      label="Equity of both experiments"
      height={280}
      xKind="time"
      timezone={zone}
      x={x}
      series={values.map((v, i) => ({ name: NAMES[i] ?? "", values: v }))}
      format={(v) => formatPercent(v / 100, 1, true)}
      reference={{ value: 0, label: "Start" }}
    />
  );
}
