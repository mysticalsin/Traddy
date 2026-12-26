import { useMemo, useRef, useState } from "react";
import { type BenchResult, rpc, RpcError, type StageLatency, useQuery } from "@/api";
import { type BarColumns, PriceChart } from "@/charts";
import { Button, type Column, DataTable, KeyValue, Panel, panelState, Stat } from "@/kit";
import { formatDateTime, formatQuantity } from "@/lib/format";
import { useDisplayZone } from "@/shell/status";
import { collectFrames, formatMicros, type Frames, lateFrames, refreshNote, summarise } from "./frames";
import { Lead, why } from "./parts";
import s from "./preferences.module.css";
import { grower, testPattern } from "./testBars";

const STAGES: Record<string, [string, string]> = {
  features: ["Features", "Indicators, swings and levels"],
  wave: ["Wave", "Where the wave stands"],
  evidence: ["Evidence", "What speaks for and against"],
  review: ["Review", "The eight reviewers"],
  risk: ["Risk", "Every limit, checked"],
  execution: ["Execution", "Simulated orders and fills"],
  storage: ["Storage", "Writing to disk"],
  total: ["All together", "One new bar from start to end"],
};
const ORDER = Object.keys(STAGES);

function Range({ row, max }: { row: StageLatency; max: number }) {
  // A square-root scale keeps the fastest stages visible beside the slowest.
  const x = (us: number) => `${Math.sqrt(Math.max(0, us) / max) * 100}%`;
  return (
    <span className={s.range} aria-hidden>
      <i className={s.rangeLine} style={{ left: x(row.p50_us), right: `calc(100% - ${x(row.p99_us)})` }} />
      <i className={s.rangeTick} style={{ left: x(row.p50_us) }} />
      <i className={s.rangeEnd} style={{ left: x(row.p95_us) }} />
    </span>
  );
}

const columns = (max: number): Column<StageLatency>[] => [
  { key: "stage", header: "Stage", width: 104, grow: 0, cell: (r) => STAGES[r.stage]?.[0] ?? r.stage },
  { key: "what", header: "What it does", width: 160, grow: 1, cell: (r) => STAGES[r.stage]?.[1] ?? "" },
  { key: "p50", header: "Typical (p50)", numeric: true, width: 104, cell: (r) => formatMicros(r.p50_us) },
  { key: "p95", header: "p95", numeric: true, width: 84, cell: (r) => formatMicros(r.p95_us) },
  { key: "p99", header: "p99", numeric: true, width: 84, cell: (r) => formatMicros(r.p99_us) },
  { key: "range", header: "p50 to p99", width: 140, grow: 1, cell: (r) => <Range row={r} max={max} /> },
  { key: "n", header: "Samples", numeric: true, width: 84, cell: (r) => formatQuantity(r.samples) },
];

interface Measured {
  at: number;
  bench: BenchResult;
  /** Timed from this page, including the way to the engine and back. */
  tripMs: number;
  still: Frames;
  moving: Frames;
  late: number;
}

/** The last measurement of this visit. It is not stored, because it describes this moment only. */
let last: Measured | null = null;

/** Doubles the workload until it runs long enough to time well. */
async function timeEngine(): Promise<Pick<Measured, "bench" | "tripMs">> {
  let best: Pick<Measured, "bench" | "tripMs"> | null = null;
  for (let units = 1; units <= 256; units *= 2) {
    try {
      const t0 = performance.now();
      const bench = await rpc("system.bench", { units });
      best = { bench, tripMs: performance.now() - t0 };
    } catch (e) {
      // The engine may cap the workload. What was measured below the cap still counts.
      if (best) break;
      throw e;
    }
    if (best.tripMs > 700) break;
  }
  if (!best) throw new Error("The engine returned no measurement.");
  return best;
}

type Step = "engine" | "display" | "chart";
const STEP_WORDS: Record<Step, string> = { engine: "Timing the engine", display: "Reading the display", chart: "Drawing a moving chart" };

export function Performance() {
  const zone = useDisplayZone();
  const latency = useQuery("system.latency", {}, { every: 5000 });
  const [result, setResult] = useState(last);
  const [step, setStep] = useState<Step | null>(null);
  const [error, setError] = useState("");
  const pattern = useRef(testPattern(600));
  const [bars, setBars] = useState<BarColumns>(() => ({ ...pattern.current }));
  const rows = useMemo(() => [...(latency.data ?? [])].sort((a, b) => (ORDER.indexOf(a.stage) + 99) % 99 - ((ORDER.indexOf(b.stage) + 99) % 99)), [latency.data]);
  const table = useMemo(() => columns(Math.max(1, ...rows.map((r) => r.p99_us))), [rows]);
  const total = rows.find((r) => r.stage === "total");

  const measure = async () => {
    setError("");
    try {
      setStep("engine");
      const engine = await timeEngine();
      setStep("display");
      await new Promise((r) => setTimeout(r, 150)); // lets the page settle after the state change
      const still = summarise(await collectFrames(1000));
      setStep("chart");
      pattern.current = testPattern(600);
      const grow = grower(pattern.current, 11);
      const gaps = await collectFrames(3000, () => {
        grow();
        setBars({ ...pattern.current });
      });
      const moving = summarise(gaps);
      if (!still || !moving) throw new Error("The browser drew too few frames to measure. Close other heavy pages and try again.");
      last = { at: Date.now(), ...engine, still, moving, late: lateFrames(gaps, still.typical) };
      setResult(last);
      latency.refetch();
    } catch (e) {
      setError(e instanceof RpcError ? why(e) : e instanceof Error ? e.message : String(e));
    } finally {
      setStep(null);
    }
  };

  const engineMs = result ? (result.bench.elapsed_ms ?? result.tripMs) : 0;
  const hz = result ? 1000 / result.still.typical : 0;

  return (
    <>
      <Lead
        section="Performance"
        word={total ? `${formatMicros(total.p50_us)} per bar` : "Not measured yet"}
        reason={
          total
            ? `Typical time from a new bar to a decision, over ${formatQuantity(total.samples)} bars since Traddy started. One bar in twenty takes longer than ${formatMicros(total.p95_us)}.`
            : "Traddy times every stage of the engine while it works. Nothing has run since it started, so there is nothing to show."
        }
      >
        <Button variant="primary" busy={step !== null} onClick={() => void measure()}>
          {step ? STEP_WORDS[step] : result ? "Measure again" : "Measure this computer"}
        </Button>
        <span className={s.quiet}>Takes about six seconds and draws a moving chart.</span>
      </Lead>
      <p className="visually-hidden" role="status">
        {step ? STEP_WORDS[step] : result ? "Measurement finished" : ""}
      </p>
      {error && (
        <p className={s.failure} role="alert">
          <b>The measurement stopped.</b> {error}
        </p>
      )}
      <div className={s.panels}>
        <Panel
          title="Engine stages"
          flush
          state={panelState(latency, {
            failed: "The timings could not be read",
            isEmpty: (d) => d.length === 0,
            empty: {
              title: "No stage has run yet",
              reason: "Step a replay, or measure this computer. Timings start at zero each time Traddy starts.",
              action: (
                <Button busy={step !== null} onClick={() => void measure()}>
                  Measure this computer
                </Button>
              ),
            },
          })}
          footer="Measured in this run, over the last 2,000 passes of each stage. p95 means 95 of 100 were at least this fast."
        >
          <DataTable label="Time per engine stage" columns={table} rows={rows} rowKey={(r) => r.stage} />
        </Panel>
        <div className={s.pair}>
          <Panel
            title="This computer"
            state={
              result
                ? null
                : {
                    kind: "empty",
                    title: step ? STEP_WORDS[step] : "Not measured on this visit",
                    reason: "The test runs the engine over a fixed made-up workload, then counts the frames this display really shows.",
                  }
            }
            footer={result && `Measured ${formatDateTime(result.at, zone, true)}. ${result.bench.note}`}
          >
            {result && (
              <>
                <div className={s.stats}>
                  <Stat label="Engine speed" value={`${formatQuantity(Math.round((result.bench.bars / engineMs) * 1000))} bars a second`} note={`${formatQuantity(result.bench.bars)} bars in ${formatQuantity(engineMs, 1)} ms`} />
                  <Stat label="Moving chart" value={`${formatQuantity(result.moving.rate, 1)} frames a second`} note={refreshNote(hz)} />
                </div>
                <KeyValue
                  items={[
                    { label: "Workload", value: result.bench.label },
                    { label: "Timed by", value: result.bench.elapsed_ms != null ? `the engine's own clock; ${formatQuantity(result.tripMs, 1)} ms seen from this page` : "this page, including the way to the engine" },
                    { label: "Display, page at rest", value: `${formatQuantity(result.still.rate, 1)} frames a second, n = ${formatQuantity(result.still.count)}` },
                    { label: "Time between frames, chart moving", value: `${result.moving.typical.toFixed(1)} ms typical, ${result.moving.slow.toFixed(1)} ms at p95, ${result.moving.longest.toFixed(1)} ms longest` },
                    { label: "Late frames", value: `${formatQuantity(result.late)} of ${formatQuantity(result.moving.count)} in ${result.moving.seconds.toFixed(1)} s` },
                  ]}
                />
              </>
            )}
          </Panel>
          <Panel title="Drawing test">
            <PriceChart label="Test pattern" bars={bars} decimals={2} height={300} initialBars={110} />
            <p className={s.fine}>Made-up candles that move only while measuring. Not a market.</p>
          </Panel>
        </div>
      </div>
    </>
  );
}
