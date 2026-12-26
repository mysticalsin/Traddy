/** Candles with switchable overlays, a crosshair legend, draggable order lines, hidden future and a table view. */
export { PriceChart, type CrosshairInfo, type PriceChartHandle, type PriceChartProps } from "./PriceChart.tsx";
/** Price chart colours: the built-in neutral profile and the importer for common setting names. */
export { defaultProfile, importProfile, type ChartColors, type ChartProfile, type ImportResult } from "./profile.ts";
/** One to four lines on one axis, told apart by weight and dash. */
export { LineChart, type LineChartProps, type LineSeriesData } from "./LineChart.tsx";
/** Equity with drawdown below it, on one time axis, with an optional range band. */
export { EquityChart, drawdown, type EquityBand, type EquityChartProps } from "./EquityChart.tsx";
/** Bars from a zero line, upright or lying. Losses are hatched and signed. */
export { BarChart, type BarChartProps, type BarDatum } from "./BarChart.tsx";
/** How often each size of result occurred. */
export { Histogram, binValues, type HistogramProps } from "./Histogram.tsx";
/** A month of daily results with the figure in each day. */
export { CalendarHeat, type CalendarDay, type CalendarHeatProps } from "./CalendarHeat.tsx";
/** A word-sized line to stand beside a number. */
export { Sparkline, type SparklineProps } from "./Sparkline.tsx";
/** Two measures against each other, one dot per item. */
export { ScatterPlot, type ScatterPlotProps, type ScatterPoint } from "./ScatterPlot.tsx";
/** An estimate with its confidence interval and sample size per row. */
export { IntervalPlot, type IntervalPlotProps, type IntervalRow } from "./IntervalPlot.tsx";
/** A parameter sweep, one cell per pair of settings. */
export { HeatGrid, type HeatGridProps } from "./HeatGrid.tsx";
/** A node and link graph to pan, zoom and walk. Kinds differ by shape. */
export { GraphView, type GraphLink, type GraphNode, type GraphViewProps } from "./GraphView.tsx";
/** 24-hour ring with sessions, news, one hand for now and the decision word in the centre. */
export { MarketDial, type MarketDialProps } from "./MarketDial.tsx";
/** Scale of the wave states with the time each was reached. */
export { WAVE_LABELS, WAVE_STATES, WaveRail, type WaveRailProps, type WaveState, type WaveStep } from "./WaveRail.tsx";
/** Number and time formats the charts use, so text beside a chart matches it. */
export { fmtCompact, fmtDate, fmtDateTime, fmtNum, fmtSigned, fmtTime } from "./format.ts";
/** Seeded random numbers for repeatable demo data. */
export { seeded } from "./math.ts";
export type { ChartProps } from "./Frame.tsx";
export type * from "./types.ts";
