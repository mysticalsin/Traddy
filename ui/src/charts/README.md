# Charts

Import from `@/charts`. All times are epoch milliseconds in UTC; `timezone` (an IANA name) only changes what is
written. All prices are real prices. Every chart measures its container, reads with the arrow keys, has a tooltip
and a "Show as table" view, and follows `data-theme`. `label` is required: it is the accessible name.

Losses are drawn in `--danger` with a minus sign, a hatch or a different shape. Everything else is ink. State the
data's origin (Synthetic, Imported, Paper) next to the chart: the charts cannot know it.

The live demo is `src/workspaces/charts` (`#charts`), with generated data.

## PriceChart

```tsx
const bars = useMemo(() => ({ t, o, h, l, c, v }), [version]); // t = open time of each bar
<PriceChart
  label="EURUSD, 5 minutes" bars={bars} decimals={5} timezone="Europe/London" height={480}
  overlays={{ levels, swings, waves, sessions, news, trades, orders, indicators }}
  layers={{ swings: false }}
  syncGroup="terminal" syncRange
  onCrosshair={(bar) => setBar(bar)}
  onOrderLineMove={(kind, price, done) => setOrder(kind, price)}
/>
```

- **New bars.** Pass a new `bars` object. The arrays inside may be the same ones with values pushed on. The chart
  compares them with its own copy and sends only the changed end.
- **Keep identities stable.** Memoize `bars`, `overlays`, `layers` and `curtain`, or overlays are prepared again on
  each render.
- **Following.** New bars scroll in while the newest bar is in view. Once the user scrolls away the view stays, and a
  "Go to latest bar" button appears. `ref.current.scrollToLatest()` does the same.
- **Order lines** are controlled: change `overlays.orders` in `onOrderLineMove` or the line jumps back. Drag them, or
  focus one and use the arrow keys (Shift for ten steps). Escape cancels a drag. Without the handler they are fixed.
- **Sizes.** `height`, or `fill` inside a parent that has a height.
- **Indicators** are matched to bars by time. A point without a bar is skipped.
- **Long histories.** Panning is cheap at 100,000 bars. Each new bar makes the library rebuild its whole series, so
  for fast replay pass a window of about 20,000 bars or fewer.

### Hidden future

```tsx
<PriceChart {...rest} curtain={{ time: replayClock }} />
```

A bar appears only once it has closed at `time`. Levels appear at `from`, swings at `confirmedAt`, wave parts at their
own `confirmedAt` or `from`, trades and news at `time`. Nothing later reaches the canvas, a tooltip or the table.
Two things the chart cannot check, so the caller must: `touched` on a level must be the count as known at that time,
and the order lines you pass are always drawn.

### Colours

```tsx
const { profile, used, ignored } = importProfile(JSON.parse(text), "My chart");
<PriceChart {...rest} profile={profile} />
```

`defaultProfile` is neutral and `provisional`; the legend says so until colours are imported.

## The others

```tsx
<MarketDial label="Market dial" now={now} timezone={tz} sessions={sessions} news={news} word="Wait" line="No setup." />
<WaveRail label="EURUSD wave" state="CORRECTION_PENDING" direction="long" reached={{ UNKNOWN: t0 }} timezone={tz} />
<WaveRail label="EURUSD wave" size="compact" state="ABSTAIN" reason="News soon" reached={reached} />
<EquityChart label="Equity" t={t} equity={equity} band={{ label: "Monte Carlo, 5 to 95 percent", lower, upper }}
  floor={{ value: 46000, label: "Loss limit" }} />
<LineChart label="Expectancy" xKind="time" x={t} series={[{ name: "London", values }]} reference={{ value: 0, label: "Zero" }} />
<BarChart label="Result by setup, R" orientation="horizontal" data={[{ label: "Failed high", value: -1.2, n: 31 }]} />
<Histogram label="Result per trade, R" values={results} marks={[{ value: mean, label: "Mean" }]} />
<CalendarHeat label="Daily result, March" month="2026-03" days={[{ date: "2026-03-02", value: -73, count: 2 }]} onDayClick={open} />
<Sparkline label="Thirty days, up 4.2%" values={values} />
<ScatterPlot label="Holding time against result" points={[{ x: 40, y: 1.2, label: "Trade 7" }]} xLabel="Minutes held" yLabel="Result, R" />
<IntervalPlot label="Expectancy by session" unit="R per trade" rows={[{ label: "Asia", estimate: 0.1, low: -0.1, high: 0.3, n: 96 }]} />
<HeatGrid label="Sweep" xLabel="Swing length" yLabel="Stop, ATR" x={[8, 12]} y={[1, 2]} values={[[0.1, 0.2], [null, -0.1]]} valueLabel="Expectancy, R" />
<GraphView label="Links" nodes={nodes} links={links} kinds={[{ id: "rule", label: "Rule" }]} onSelect={open} />
```

- `MarketDial` has no clock: pass `now`. Pass the spans for today and tomorrow, so the next session is known.
- `WaveRail` turns upright below 700 px. Pass in `reached` only the states of the current attempt.
- `Sparkline` has no tooltip or table: put the number beside it.
- `GraphView` zooms with the wheel only when focused or with Ctrl or Cmd held, so it does not trap page scrolling.
