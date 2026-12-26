import { useMemo, useState } from "react";
import type { Estimate, Experiment, HistBin, Trade } from "@/api";
import { BarChart, LineChart } from "@/charts";
import { Button, type Column, DataTable, ExportDialog, KeyValue, ProvenanceTag, Segmented, Stat } from "@/kit";
import { useDisplayZone } from "@/shell/status";
import { cx } from "@/lib/cx";
import { toCsv } from "@/lib/exportText";
import { formatDateTime, formatDuration, formatMoney, formatPrice, formatQuantity, formatR } from "@/lib/format";
import { Folds } from "./Folds";
import { Part } from "./Part";
import { SweepMap } from "./SweepMap";
import { count, exitWord, partOf, partWord, pct, reproductionOf } from "./words";
import { Buckets, readAblation, readBaseline, readStress, Variants } from "./Variants";
import s from "./Report.module.css";

/** Only what was measured gets a place in the report. */
export function sectionsOf(e: Experiment): { id: string; label: string }[] {
  const r = e.report;
  if (!r) return [];
  const all: [boolean, string, string][] = [
    [true, "result", "Result"],
    [r.walk_forward.length > 0, "folds", "Folds"],
    [Boolean(r.sweep), "sweep", "Sweep"],
    [r.baselines.length > 0, "baselines", "Baselines"],
    [r.cost_stress.length > 0, "stress", "Costs"],
    [r.ablation.length > 0, "rules", "Rules"],
    [Boolean(r.monte_carlo), "range", "Range"],
    [true, "breakdown", "Breakdown"],
    [Boolean(r.false_wave_rate) || r.rejected_setups > 0, "setups", "Setups"],
    [true, "trades", "Trades"],
    [true, "record", "Record"],
  ];
  return all.filter(([on]) => on).map(([, id, label]) => ({ id, label }));
}

/** Everything behind the verdict, strongest evidence first. */
export function Evidence({ e, symbol, decimals }: { e: Experiment; symbol: string | undefined; decimals: number }) {
  const zone = useDisplayZone();
  const r = e.report!;
  // The alternatives ran on training and validation, so they are compared with the strategy's money from the same two.
  const net = r.segments.reduce((n, x) => (x.name === "holdout" ? n : n + x.stats.net_micros), 0);
  const has = new Set(sectionsOf(e).map((x) => x.id));
  return (
    <div className={s.evidence}>
      <Part id="result" title="Result after costs" about="Each part of the period on its own. A strategy that only worked in training has learned the past by heart.">
        <Segments e={e} />
        {r.warnings.length > 0 && (
          <ul className={s.warnings} aria-label="Read this first">
            {r.warnings.map((w) => (
              <li key={w}>{w}</li>
            ))}
          </ul>
        )}
      </Part>
      {has.has("folds") && (
        <Part id="folds" flush title="Walk-forward folds" about="Thin line: where each fold trained. Block: where it was then tested. An outlined block lost money.">
          <Folds report={r} zone={zone} />
        </Part>
      )}
      {r.sweep && (
        <Part id="sweep" title="Sweep" about="One cell per combination, on the training part. Look for a wide calm area. A single bright cell among dark ones is luck.">
          <SweepMap sweep={r.sweep} />
        </Part>
      )}
      {has.has("baselines") && (
        <Part id="baselines" flush title="Against simple alternatives" about="A strategy worth having beats these. Left of the line means the strategy did better.">
          <Variants label="Baselines" head="Alternative" rows={r.baselines} read={readBaseline(net)} />
        </Part>
      )}
      {has.has("stress") && (
        <Part id="stress" flush title="With higher costs" about="The same strategy when the broker is worse than you hope.">
          <Variants label="Cost stress" head="What changes" rows={r.cost_stress} read={readStress} />
        </Part>
      )}
      {has.has("rules") && (
        <Part id="rules" flush title="What each rule contributes" about="The strategy with one rule left out. An interval that lies left of the line means the rule earns its place.">
          <Variants label="Rules left out one at a time" head="Rule left out" rows={r.ablation} read={readAblation} />
        </Part>
      )}
      {r.monte_carlo && (
        <Part id="range" title="How differently it could have gone" about={`${count(r.monte_carlo.runs, "made-up history", "made-up histories")}, each drawn at random from these trades in blocks of ${r.monte_carlo.block}. What you got is only one of them.`}>
          <Shuffle e={e} />
        </Part>
      )}
      <Part id="breakdown" title="Where the result comes from" about="Training and validation together. Small groups have wide intervals: read those first.">
        <Breakdown e={e} />
      </Part>
      {has.has("setups") && (
        <Part id="setups" title="Setups taken and turned down" about="How often a confirmed wave failed, and what the engine's refusals would have done.">
          <div className={s.setups}>
            <Share label="Confirmed waves that failed" e={r.false_wave_rate} note="Reached the stop before one R" />
            <Stat size="sm" label="Setups turned down" value={r.rejected_setups.toLocaleString("en-US")} note="By the engine's own conditions" />
            <Share label="Refused setups that would have won" e={r.rejected_that_would_have_won} note="Reached one R before the stop" />
          </div>
        </Part>
      )}
      <Trades e={e} decimals={decimals} zone={zone} />
      <Record e={e} symbol={symbol} zone={zone} />
    </div>
  );
}

function Share({ label, e, note }: { label: string; e: Estimate | null | undefined; note: string }) {
  return <Stat size="sm" label={label} value={e ? pct(e.value) : "Not measured"} sampleSize={e?.n} note={e ? `${pct(e.low)} to ${pct(e.high)}. ${note}` : note} />;
}

function Segments({ e }: { e: Experiment }) {
  const rows = e.report?.segments ?? [];
  return (
    <div className={s.scroll} tabIndex={0} role="region" aria-label="Figures for each part of the period">
      <table className={cx(s.segments, "num")}>
        <thead>
          <tr>
            <th scope="col">Part</th>
            {["Per trade", "95% interval", "n", "Won", "Net", "Profit factor", "Drawdown", "Under water", "Sharpe", "Worst 5%", "Average hold"].map((h) => (
              <th key={h} scope="col">
                {h}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((x) => {
            const p = x.stats;
            const v = p.expectancy_r;
            return (
              <tr key={x.name}>
                <th scope="row">{partWord(x.name)}</th>
                <td className={cx((v?.value ?? 0) < 0 && s.loss)}>{formatR(v?.value)}</td>
                <td>{v ? `${formatR(v.low)} to ${formatR(v.high)}` : "–"}</td>
                <td>{p.n.toLocaleString("en-US")}</td>
                <td>{pct(p.win_rate_pct)}</td>
                <td className={cx(p.net_micros < 0 && s.loss)}>{formatMoney(p.net_micros, { decimals: 0 })}</td>
                <td>{formatQuantity(p.profit_factor)}</td>
                <td>{pct(p.max_drawdown_pct, 1)}</td>
                <td>{pct(p.underwater_pct)}</td>
                <td className={cx((p.sharpe ?? 0) < 0 && s.loss)}>{p.sharpe === null || p.sharpe === undefined ? "–" : formatQuantity(p.sharpe)}</td>
                <td className={cx((p.tail_loss_micros ?? 0) < 0 && s.loss)}>{formatMoney(p.tail_loss_micros, { decimals: 0 })}</td>
                <td>{formatDuration(p.avg_hold_ms)}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}

function Shuffle({ e }: { e: Experiment }) {
  const m = e.report!.monte_carlo!;
  const trades = e.report!.segments.filter((x) => x.name !== "holdout").reduce((n, x) => n + x.stats.n, 0);
  // The engine keeps at most 500 evenly spaced points, whatever the number of trades.
  const x = m.p50.map((_, i) => Math.round((i / Math.max(1, m.p50.length - 1)) * trades));
  const money = (v: number) => formatMoney(v, { decimals: 0 });
  return (
    <div className={s.shuffle}>
      <LineChart
        label="Range of equity over the made-up histories"
        height={260}
        x={x}
        series={[
          { name: "Lucky 5%", values: m.p95 },
          { name: "Middle", values: m.p50 },
          { name: "Unlucky 5%", values: m.p5 },
        ]}
        format={money}
        formatX={(v) => `Trade ${v}`}
        reference={{ value: e.config.starting_balance_micros, label: "Start" }}
      />
      <div className={s.shuffleSide}>
        <Stat size="sm" label="Chance of ending below the start" value={pct(m.loss_probability_pct, 1)} sampleSize={trades} />
        <Stat size="sm" label="Usual drawdown" value={pct(m.drawdown_p50_pct, 1)} note="Half of them fell deeper" />
        <Stat size="sm" label="Bad-luck drawdown" value={pct(m.drawdown_p95_pct, 1)} note="One in twenty fell deeper" />
      </div>
    </div>
  );
}

const bin = (b: HistBin) => `${formatQuantity(b.from)}R`;

function Breakdown({ e }: { e: Experiment }) {
  const r = e.report!;
  const [cut, setCut] = useState<"session" | "regime" | "month">("session");
  const rows = cut === "session" ? r.by_session : cut === "regime" ? r.by_regime : r.by_month;
  const total = r.r_histogram.reduce((n, b) => n + b.n, 0);
  return (
    <div className={s.breakdown}>
      <div>
        <Segmented
          size="sm"
          label="Group trades by"
          value={cut}
          onChange={setCut}
          options={[
            { value: "session", label: "Session" },
            { value: "regime", label: "Volatility" },
            { value: "month", label: "Month" },
          ]}
        />
        {rows.length ? <Buckets label={`Result by ${cut}`} head={cut === "session" ? "Session" : cut === "regime" ? "Volatility" : "Month"} rows={rows} short={cut === "month"} /> : <p className={s.note}>No trades to group.</p>}
      </div>
      <div>
        <h3 className={s.sub}>
          Trades by result in steps of half an R, named by where each step starts. <span className="num">n = {total.toLocaleString("en-US")}</span>
        </h3>
        {total > 0 ? <BarChart label="Number of trades by result in R, half an R per bar" height={250} data={r.r_histogram.map((b) => ({ label: bin(b), value: b.n }))} format={(v) => String(v)} /> : <p className={s.note}>No trades with a planned risk.</p>}
      </div>
    </div>
  );
}

/** The engine gives the furthest move against a trade as a positive distance. */
const against = (t: Trade) => (t.mae_r === null || t.mae_r === undefined ? null : -t.mae_r);

function Trades({ e, decimals, zone }: { e: Experiment; decimals: number; zone: string }) {
  const [saving, setSaving] = useState(false);
  const trades = e.report!.trades;
  const columns = useMemo<Column<Trade>[]>(
    () => [
      { key: "in", header: "Entered", width: 176, grow: 0, cell: (t) => formatDateTime(t.entry_at, zone), value: (t) => t.entry_at },
      { key: "part", header: "Part", width: 92, grow: 1, cell: (t) => partWord(partOf(t.id)), value: (t) => partOf(t.id) },
      { key: "side", header: "Side", width: 64, grow: 0, cell: (t) => (t.direction === "long" ? "Long" : "Short"), value: (t) => t.direction },
      { key: "entry", header: "Entry", numeric: true, cell: (t) => formatPrice(t.entry_price, decimals), value: (t) => t.entry_price },
      { key: "exit", header: "Exit", numeric: true, cell: (t) => formatPrice(t.exit_price, decimals), value: (t) => t.exit_price },
      { key: "why", header: "Closed by", width: 104, grow: 1, cell: (t) => exitWord(t.exit_reason), value: (t) => t.exit_reason },
      { key: "hold", header: "Held", numeric: true, cell: (t) => formatDuration(t.exit_at - t.entry_at), value: (t) => t.exit_at - t.entry_at },
      { key: "best", header: "Best", numeric: true, width: 72, cell: (t) => formatR(t.mfe_r), value: (t) => t.mfe_r ?? null },
      { key: "worst", header: "Worst", numeric: true, width: 72, cell: (t) => formatR(against(t)), value: against },
      { key: "r", header: "R", numeric: true, width: 76, cell: (t) => <span className={cx((t.r ?? 0) < 0 && s.loss)}>{formatR(t.r)}</span>, value: (t) => t.r ?? null },
      { key: "net", header: "Net", numeric: true, width: 96, cell: (t) => <span className={cx(t.net_micros < 0 && s.loss)}>{formatMoney(t.net_micros)}</span>, value: (t) => t.net_micros },
    ],
    [decimals, zone],
  );
  const csv = () =>
    toCsv([
      ["id", "direction", "qty", "entry_utc", "entry_price", "exit_utc", "exit_price", "exit_reason", "r", "gross", "commission", "net"],
      ...trades.map((t) => [t.id, t.direction, t.qty, new Date(t.entry_at).toISOString(), t.entry_price, new Date(t.exit_at).toISOString(), t.exit_price, t.exit_reason, t.r ?? null, t.gross_micros / 1e6, t.commission_micros / 1e6, t.net_micros / 1e6]),
    ]);
  return (
    <Part
      id="trades"
      flush
      title="Trades"
      about={`${count(trades.length, "simulated trade")}. ${e.holdout.sealed ? "Trades of the sealed holdout are not in this list, because nobody has made them yet." : "Holdout trades are included."}`}
      aside={
        trades.length > 0 && (
          <Button size="sm" onClick={() => setSaving(true)}>
            Export trades
          </Button>
        )
      }
    >
      {trades.length > 0 ? <DataTable label="Simulated trades" columns={columns} rows={trades} rowKey={(t) => t.id} initialSort={{ key: "in", dir: "asc" }} maxHeight={440} /> : <p className={s.none}>The strategy never traded in this period. Its rules may ask for more than the data offers.</p>}
      {saving && <ExportDialog open onClose={() => setSaving(false)} title="Export trades" filename={`${e.id}-trades.csv`} mime="text/csv" text={csv()} />}
    </Part>
  );
}

function Record({ e, symbol, zone }: { e: Experiment; symbol: string | undefined; zone: string }) {
  const c = e.config;
  const hash = (h: string | null | undefined) => <span className={s.hash}>{h ?? "None"}</span>;
  return (
    <Part id="record" title="Record" about="What someone else needs to get the same numbers. Export the manifest for all of it." aside={<ProvenanceTag kind={e.provenance} />}>
      <div className={s.record}>
        <KeyValue
          items={[
            { label: "Registered", value: formatDateTime(e.created_at, zone) },
            { label: "Finished", value: formatDateTime(e.finished_at, zone) },
            { label: "Market", value: symbol ?? "Unknown" },
            { label: "Bars processed", value: e.bars_processed.toLocaleString("en-US") },
            { label: "Earlier tries on this data", value: (e.prior_trials ?? 0).toLocaleString("en-US") },
            { label: "Engine version", value: e.code_version },
            { label: "Seed", value: String(c.seed) },
          ]}
        />
        <KeyValue
          items={[
            { label: "Spread", value: c.costs.spread_ticks === null || c.costs.spread_ticks === undefined ? "From the data" : count(c.costs.spread_ticks, "tick") },
            { label: "Slippage", value: count(c.costs.slippage_ticks, "tick") },
            { label: "Delay", value: count(c.costs.latency_bars, "bar") },
            { label: "Commission", value: `${formatQuantity(c.costs.commission_factor)} × quoted` },
            { label: "Stop and target in one bar", value: c.costs.ambiguous_bar === "stop_first" ? "Stop counts" : "Target counts" },
            { label: "Split", value: `${formatQuantity(c.split.train_pct)} / ${formatQuantity(c.split.validation_pct)} / ${formatQuantity(c.split.holdout_pct)}, embargo ${count(c.split.embargo_bars, "bar")}` },
            { label: "Starting balance", value: formatMoney(c.starting_balance_micros, { decimals: 0 }) },
          ]}
        />
        <div className={s.hashes}>
          <KeyValue
            items={[
              { label: "Configuration", value: hash(e.config_hash) },
              { label: "Strategy", value: hash(e.strategy_hash) },
              { label: "Data", value: hash(e.dataset_hash) },
              { label: "Result, now", value: hash(e.result_hash) },
              ...(e.reproduction
                ? [
                    { label: "First run", value: hash(e.reproduction.first_hash) },
                    { label: "Second run", value: hash(e.reproduction.second_hash) },
                    { label: "Do they match?", value: e.reproduction.equal ? <b>Yes, every byte of the result</b> : <b className={s.loss}>{reproductionOf(e.reproduction)}</b> },
                  ]
                : [{ label: "Reproduced", value: "Not yet. Use Reproduce at the top." }]),
            ]}
          />
        </div>
      </div>
    </Part>
  );
}
