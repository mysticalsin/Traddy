import { useQuery } from "@/api";
import type { JournalReport } from "@/api/types/JournalReport";
import { Button, Panel, panelState, Stat } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatMoney, zonedParts, zonedToMs } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import s from "./command.module.css";

const DAY = 86_400_000;

/** Midnight in the trader's zone, `back` days before the day of `now`. */
function midnight(now: number, zone: string, back = 0): number {
  const p = zonedParts(now, zone);
  const d = new Date(Date.UTC(p.year, p.month - 1, p.day - back)).toISOString().slice(0, 10);
  return zonedToMs(`${d}T00:00`, zone) ?? now - back * DAY;
}

function Days({ report }: { report: JournalReport }) {
  const largest = Math.max(1, ...report.daily.map((d) => Math.abs(d.net_micros)));
  return (
    <ol className={s.days} aria-label="Result per trading day">
      {report.daily.map((d) => {
        const loss = d.net_micros < 0;
        const name = new Date(`${d.date}T12:00:00Z`).toLocaleDateString("en-GB", { weekday: "short", timeZone: "UTC" });
        return (
          <li key={d.date} title={`${d.date}, ${d.trades} ${d.trades === 1 ? "trade" : "trades"}`}>
            <span>{name}</span>
            <span className={s.dayScale} aria-hidden>
              <i className={cx(loss && s.dayLoss)} style={{ transform: `scaleX(${d.net_micros / largest})` }} />
            </span>
            <span className={cx("num", loss && s.loss)}>{formatMoney(d.net_micros, { plus: true, decimals: 0 })}</span>
          </li>
        );
      })}
    </ol>
  );
}

/** Today and this week from the journal, both counted in market time. */
export function Results({ now, zone, blind }: { now: number; zone: string; blind: boolean }) {
  const weekday = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].indexOf(zonedParts(now, zone).weekday);
  const monday = midnight(now, zone, Math.max(0, weekday));
  const until = midnight(now, zone, -1);
  const week = useQuery("journal.report", { from: monday, to: until });
  const today = useQuery("journal.report", { from: midnight(now, zone), to: until });
  const w = week.data;
  const t = today.data;
  const sources = w?.sources.filter((b) => b.n > 0).map((b) => `${b.n} ${b.label.toLowerCase()}`) ?? [];
  return (
    <Panel
      title="Result"
      actions={
        <Button size="sm" variant="quiet" onClick={() => openWith("journal", { tab: "report" })}>
          Full report
        </Button>
      }
      footer={w && w.stats.n > 0 ? <span className="num">Closed trades by source: {sources.join(", ")}</span> : undefined}
      state={panelState(week.error ? week : { ...today, data: w && t }, {
        failed: "The journal could not be read",
        lines: 4,
        isEmpty: () => w?.stats.n === 0,
        empty: {
          title: "No closed trades this week",
          reason: blind ? "Results of trades closed since Monday of market time appear here." : `Results of trades closed since ${formatDate(monday, zone)}, market time, appear here.`,
          action: <Button onClick={() => openWith("journal", { tab: "trades" })}>Open the journal</Button>,
        },
      })}
    >
      {w && t && (
        <>
          <div className={s.stats}>
            <Stat size="sm" label={blind ? "Today" : `Today, ${formatDate(now, zone).slice(0, 6)}`} value={t.stats.n ? formatMoney(t.stats.net_micros, { plus: true }) : "No trades"} loss={t.stats.net_micros < 0} sampleSize={t.stats.n} />
            <Stat size="sm" label={blind ? "This week" : `Since Monday, ${formatDate(monday, zone).slice(0, 6)}`} value={formatMoney(w.stats.net_micros, { plus: true })} loss={w.stats.net_micros < 0} sampleSize={w.stats.n} />
          </div>
          {!blind && <Days report={w} />}
        </>
      )}
    </Panel>
  );
}
