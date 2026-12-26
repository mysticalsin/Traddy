import { type ReactNode, useMemo, useRef, useState } from "react";
import {
  BarChart, CalendarHeat, EquityChart, fmtNum, GraphView, HeatGrid, Histogram, IntervalPlot, type LayerId, LineChart, MarketDial, type OrderLine,
  PriceChart, type PriceChartHandle, ScatterPlot, Sparkline, WaveRail,
} from "@/charts";
import css from "./charts.module.css";
import { appendBar, DAY, graph, HOUR, makeBars, MIN, news, NOW, overlaysFor, results, sessionsOn, today, TZ } from "./data.ts";

const LAYERS: LayerId[] = ["levels", "swings", "waves", "sessions", "news", "trades", "orders", "indicators", "volume"];

function Block({ id, title, wide, children }: { id: string; title: string; wide?: boolean; children: ReactNode }) {
  return (
    <section id={`chart-${id}`} className={css.block} data-wide={wide}>
      <h2>{title}</h2>
      {children}
    </section>
  );
}

/** Kept apart so that appending a bar renders this chart only. */
function LongHistory() {
  const big = useRef<ReturnType<typeof makeBars> | null>(null);
  const [bigView, setBigView] = useState<ReturnType<typeof makeBars> | null>(null);
  const bigRef = useRef<PriceChartHandle>(null);
  const append = () => {
    if (!big.current) return;
    appendBar(big.current, big.current.t.length);
    setBigView({ ...big.current });
  };
  return (
      <Block id="big" title="PriceChart with 100,000 bars, Synthetic" wide>
        <div className={css.controls}>
          <button type="button" onClick={() => { big.current = makeBars(100_000, NOW, 5); setBigView({ ...big.current }); }}>Load 100,000 bars</button>
          <button type="button" onClick={append} disabled={!bigView}>Append a bar</button>
          <button type="button" onClick={() => bigRef.current?.fitAll()} disabled={!bigView}>Fit all</button>
        </div>
        {bigView && <PriceChart ref={bigRef} label="Synthetic pair, long history" bars={bigView} decimals={5} timezone={TZ} height={420} />}
      </Block>
  );
}

/** Every chart in the library on one page, with generated data. Not in the navigation. */
export default function ChartsWorkspace() {
  const bars = useMemo(() => makeBars(3000, NOW, 42), []);
  const overlays = useMemo(() => overlaysFor(bars), [bars]);
  const last = bars.c[bars.c.length - 1]!;
  const [orders, setOrders] = useState<OrderLine[]>([
    { kind: "entry", price: Number((last + 0.0004).toFixed(5)) },
    { kind: "stop", price: Number((last - 0.0006).toFixed(5)), note: "\u22121.0 R" },
    { kind: "target", price: Number((last + 0.0022).toFixed(5)), note: "+1.8 R" },
  ]);
  const [off, setOff] = useState<Partial<Record<LayerId, boolean>>>({});
  const all = useMemo(() => ({ ...overlays, orders }), [overlays, orders]);
  const [cut, setCut] = useState(today + 10.75 * HOUR);
  const curtain = useMemo(() => ({ time: cut }), [cut]);

  const d = useMemo(results, []);
  const g = useMemo(graph, []);
  const [day, setDay] = useState<string>();
  const [node, setNode] = useState<string | null>(null);
  const reached = { UNKNOWN: today + 7 * HOUR, RANGE_OR_NOISE: today + 7.5 * HOUR, INDICATION_CANDIDATE: today + 9.25 * HOUR, INDICATION_CONFIRMED: today + 10 * HOUR, CORRECTION_PENDING: today + 10.2 * HOUR, CORRECTION_OBSERVED: today + 12 * HOUR, CONTINUATION_PENDING: today + 13.1 * HOUR };

  return (
    <div className={css.page}>
      <header className={css.top}>
        <h1>Chart library</h1>
        <p>Synthetic. Every figure on this page is generated from a fixed seed.</p>
      </header>

      <Block id="price" title="PriceChart, Synthetic" wide>
        <div className={css.controls}>
          {LAYERS.map((l) => (
            <label key={l}>
              <input type="checkbox" checked={off[l] !== false} onChange={(e) => setOff({ ...off, [l]: e.target.checked })} /> {l}
            </label>
          ))}
        </div>
        <PriceChart
          label="Synthetic pair, 5 minutes" bars={bars} decimals={5} timezone={TZ} overlays={all} layers={off} height={560} initialBars={170} syncGroup="demo"
          onOrderLineMove={(kind, price) => setOrders((o) => o.map((x) => (x.kind === kind ? { ...x, price } : x)))}
        />
      </Block>

      <Block id="curtain" title="PriceChart with the future hidden, Synthetic" wide>
        <div className={css.controls}>
          <button type="button" onClick={() => setCut(cut - 5 * MIN)}>Step back</button>
          <button type="button" onClick={() => setCut(cut + 5 * MIN)}>Step forward</button>
        </div>
        <PriceChart label="Synthetic pair, replay" bars={bars} decimals={5} timezone={TZ} overlays={overlays} curtain={curtain} height={420} initialBars={120} syncGroup="demo" />
      </Block>

      <LongHistory />

      <Block id="dial" title="MarketDial, Synthetic">
        <MarketDial label="Market dial" now={NOW} timezone={TZ} sessions={[...sessionsOn(today), ...sessionsOn(today + DAY)]} news={news} word="Wait" line="Correction is not complete. Next news in 55 min." />
      </Block>
      <Block id="dial-small" title="MarketDial, small, Synthetic">
        <MarketDial label="Small market dial" now={today + 20.6 * HOUR} timezone="America/New_York" sessions={[...sessionsOn(today), ...sessionsOn(today + DAY)]} news={news} word="Rejected" line="Daily loss limit reached." size={280} />
      </Block>

      <Block id="rail" title="WaveRail, Synthetic" wide>
        <WaveRail label="Synthetic pair wave" state="CONTINUATION_PENDING" direction="long" timezone={TZ} reached={reached} />
        <hr />
        <WaveRail label="Synthetic pair wave, given up" state="ABSTAIN" direction="short" timezone={TZ} reason="News within 10 minutes, so this wave is not read further." reached={{ UNKNOWN: today + 7 * HOUR, RANGE_OR_NOISE: today + 7.5 * HOUR, INDICATION_CANDIDATE: today + 9.25 * HOUR, INDICATION_CONFIRMED: today + 10 * HOUR, ABSTAIN: today + 12.4 * HOUR }} />
        <hr />
        <div className={css.pair}>
          <WaveRail label="Compact wave" size="compact" state="CONTINUATION_PENDING" direction="long" timezone={TZ} reached={reached} />
          <WaveRail label="Compact wave, given up" size="compact" state="ABSTAIN" direction="short" timezone={TZ} reached={{ INDICATION_CANDIDATE: today, ABSTAIN: today + 12.4 * HOUR }} />
        </div>
      </Block>
      <Block id="rail-upright" title="WaveRail in a narrow column, Synthetic">
        <WaveRail label="Upright wave" state="CONTINUATION_PENDING" direction="short" timezone={TZ} reached={reached} />
      </Block>
      <Block id="calendar" title="CalendarHeat, Synthetic">
        <CalendarHeat label="Daily result, March 2026, in dollars" month="2026-03" days={d.days} selected={day} onDayClick={setDay} />
        <p>{day ? `Selected ${day}.` : "Choose a day."}</p>
      </Block>

      <Block id="equity" title="EquityChart, Synthetic" wide>
        <EquityChart label="Equity and drawdown over 220 trades" t={d.t} equity={d.equity} band={{ label: "Monte Carlo, 5 to 95 percent", lower: d.lower, upper: d.upper }} floor={{ value: 46_000, label: "Loss limit" }} />
      </Block>

      <Block id="lines" title="LineChart, Synthetic">
        <LineChart label="Result by session, R" x={d.lines[0]!.map((_, i) => today - (90 - i) * DAY)} xKind="time" series={["London", "New York", "Asia", "All hours"].map((name, i) => ({ name, values: d.lines[i]! }))} />
      </Block>
      <Block id="line-one" title="LineChart, one series, Synthetic">
        <LineChart label="Rolling expectancy, R" x={d.lines[0]!.map((_, i) => i + 1)} series={[{ name: "Expectancy", values: d.lines[1]!.map((v, i) => (i > 30 && i < 38 ? null : v / 4)) }]} reference={{ value: 0.2, label: "Goal" }} />
      </Block>
      <Block id="bars" title="BarChart, Synthetic">
        <BarChart label="Result by weekday, R" data={[3.2, -1.6, 4.8, 0.9, -2.7].map((value, i) => ({ label: ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday"][i]!, value, n: 30 + i * 7 }))} format={(v) => `${v > 0 ? "+" : ""}${fmtNum(v, 1)}`} />
      </Block>
      <Block id="bars-flat" title="BarChart, horizontal, Synthetic">
        <BarChart orientation="horizontal" label="Result by setup, R" data={[["Break and return", 8.4], ["Failed high", 3.1], ["Range edge", -0.4], ["Late session", -4.2], ["News fade", -6.9]].map(([label, value]) => ({ label: label as string, value: value as number, n: 24 }))} format={(v) => `${v > 0 ? "+" : ""}${fmtNum(v, 1)}`} />
      </Block>
      <Block id="histogram" title="Histogram, Synthetic">
        <Histogram label="Result per trade, R" values={d.R} marks={[{ value: d.R.reduce((a, b) => a + b, 0) / d.R.length, label: "Mean" }]} />
      </Block>
      <Block id="scatter" title="ScatterPlot, Synthetic">
        <ScatterPlot label="Holding time against result" points={d.scatter} xLabel="Minutes held" yLabel="Result, R" />
      </Block>
      <Block id="interval" title="IntervalPlot, Synthetic">
        <IntervalPlot label="Expectancy by session" unit="R per trade" rows={[
          { label: "London", estimate: 0.21, low: 0.06, high: 0.36, n: 214 },
          { label: "New York", estimate: 0.09, low: -0.08, high: 0.26, n: 173 },
          { label: "Overlap", estimate: 0.31, low: -0.04, high: 0.66, n: 41 },
          { label: "Asia", estimate: -0.24, low: -0.41, high: -0.07, n: 96 },
        ]} />
      </Block>
      <Block id="heat" title="HeatGrid, Synthetic">
        <HeatGrid label="Expectancy by swing length and stop distance" xLabel="Swing length, bars" yLabel="Stop, ATR" x={d.xs} y={d.ys} values={d.heat} valueLabel="Expectancy, R" marked={{ x: 4, y: 2, label: "Chosen" }} />
      </Block>
      <Block id="graph" title="GraphView, Synthetic" wide>
        <GraphView label="Links between trades, rules and lessons" nodes={g.nodes} links={g.links} kinds={g.kinds} seed={3} selected={node} onSelect={setNode} />
      </Block>
      <Block id="spark" title="Sparkline, Synthetic">
        <p className={css.spark}>+4.2% <Sparkline values={d.lines[0]!.slice(0, 40)} label="Thirty days, up" baseline={0} /></p>
      </Block>
    </div>
  );
}
