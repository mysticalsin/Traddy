import { Info } from "@phosphor-icons/react/Info";
import { useQuery } from "@/api";
import type { CoachFinding } from "@/api/types/CoachFinding";
import type { Estimate } from "@/api/types/Estimate";
import { Button, EmptyState, Panel, panelState, Panels } from "@/kit";
import { cx } from "@/lib/cx";
import { formatMoney, formatR } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import s from "./Coach.module.css";
import { domain, Interval, useJournal, useKept } from "./shared";
import { trades, whole } from "./words";

/** Below this many trades the engine calls everything a first impression. */
const EARLY = 20;

/** The coach's reading of the same trades: what repeats, what it cost, and what trains it away. */
export function Coach() {
  const { filter, list } = useJournal();
  const report = useKept(useQuery("coach.report", filter));
  const d = report.data;
  if (!d) return <Panel state={panelState(report, { failed: "The coach could not read these trades", lines: 8 })} />;

  const findings = [...d.findings].sort((a, b) => (b.cost_micros ?? 0) - (a.cost_micros ?? 0));
  const first = findings[0];
  const tests = (list.data?.trades.length ?? 0) - d.trades;
  return (
    <div className={s.page} data-waiting={report.waiting || undefined}>
      <Panels columns="minmax(0, 1.7fr) minmax(0, 1fr)">
        <Panel>
          <div className={s.lead}>
            <p className={s.word}>
              {findings.length === 0 ? (d.trades < EARLY ? "Too early to say" : "No repeated habit found") : `${findings.length} ${findings.length === 1 ? "habit repeats" : "habits repeat"}${first?.cost_micros ? "" : ", none at a cost so far"}`}
            </p>
            <p className={s.sub}>
              {`Read from ${trades(d.trades)}.`}
              {first?.cost_micros && ` The most expensive cost about ${formatMoney(first.cost_micros, { decimals: 0 })}: ${first.title.charAt(0).toLowerCase()}${first.title.slice(1)}.`}
              {tests > 0 && ` ${trades(tests)} from strategy tests ${tests === 1 ? "is" : "are"} left out, because a test has no habits.`}
            </p>
          </div>
        </Panel>
        <Panel title="Before you act on this">
          <ul className={s.caveats}>
            {d.caveats.map((c) => (
              <li key={c}>
                <Info weight="light" size={15} aria-hidden />
                {c}
              </li>
            ))}
            {d.caveats.length === 0 && <li>Nothing to add.</li>}
          </ul>
        </Panel>
      </Panels>
      <Panels>
        <Panel title="Findings, most expensive first" count={findings.length} flush>
          {findings.length > 0 ? (
            <ol>
              {findings.map((f) => (
                <Finding key={f.id} f={f} />
              ))}
            </ol>
          ) : (
            <div className={s.none}>
              <EmptyState title="Nothing repeats" reason="A habit is named once it shows in at least five trades. A missing stop is named from the first one." />
            </div>
          )}
        </Panel>
        <Panel title="What is going well">
          {d.strengths.length > 0 ? (
            <ul className={s.strengths}>
              {d.strengths.map((x) => (
                <li key={x}>{x}</li>
              ))}
            </ul>
          ) : (
            <p className={s.dim}>{d.trades < EARLY ? "Too early to say. Strengths need as much evidence as faults." : "No strength stands out clearly enough in the figures to name it."}</p>
          )}
        </Panel>
      </Panels>
    </div>
  );
}

function Finding({ f }: { f: CoachFinding }) {
  const { showOnly } = useJournal();
  const [from, to] = domain([f.r_with, f.r_without]);
  return (
    <li className={s.finding}>
      <div className={s.cost}>
        <span className={cx(s.amount, "num", Boolean(f.cost_micros) && s.loss)}>{f.cost_micros ? formatMoney(-f.cost_micros, { decimals: 0 }) : "No measured cost"}</span>
        <span className={cx("num", s.dim)}>
          {whole(f.affected)} of {trades(f.of)}
        </span>
      </div>
      <div className={s.main}>
        <h3>{f.title}</h3>
        <div className={s.columns}>
          <div>
            <h4>Seen in your records</h4>
            <p className="num">{f.observed}</p>
          </div>
          <div className={s.maybe}>
            <h4>What it might mean</h4>
            <p>{f.inference}</p>
          </div>
        </div>
        <div className={s.actions}>
          <Button size="sm" onClick={() => showOnly(f.title, f.trade_ids)}>
            Show {trades(f.affected)}
          </Button>
          {f.drill && (
            <Button size="sm" onClick={() => openWith("replay", { tab: "practice", drillKind: f.drill ?? undefined })}>
              Practise this
            </Button>
          )}
        </div>
      </div>
      <div className={s.compare}>
        {f.r_with && f.r_without ? (
          <>
            <h4>Average per trade</h4>
            <Row label="These" e={f.r_with} from={from} to={to} />
            <Row label="Others" e={f.r_without} from={from} to={to} />
            <p className={s.dim}>Lines are 95% intervals, the tick is zero.</p>
          </>
        ) : (
          <p className={s.dim}>{f.affected === f.of ? "This is true of every trade, so there are no others to compare with." : "One side has no R, so these trades cannot be compared with the others."}</p>
        )}
      </div>
    </li>
  );
}

function Row({ label, e, from, to }: { label: string; e: Estimate; from: number; to: number }) {
  return (
    <div className={cx(s.row, "num")}>
      <span>
        {label} <span className={s.dim}>n = {whole(e.n)}</span>
      </span>
      <Interval {...e} from={from} to={to} />
      <span className={cx(Math.round(e.value * 100) < 0 && s.loss)}>{formatR(e.value)}</span>
    </div>
  );
}
