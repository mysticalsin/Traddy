import { CaretLeft } from "@phosphor-icons/react/CaretLeft";
import { CaretRight } from "@phosphor-icons/react/CaretRight";
import { useMemo, useState } from "react";
import { useAction, useQuery } from "@/api";
import type { DayPnl } from "@/api/types/DayPnl";
import { CalendarHeat } from "@/charts";
import { errorText, IconButton, Panel, panelState, Panels, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatMoney, formatTime, zoneName } from "@/lib/format";
import { addDays, addMonths, span } from "../model";
import { Ruled } from "../Ruled";
import { Money, R, SaveNote, useAutosave, useJournal, useKept } from "../shared";
import { dayInMonth, longDay, monthName, SIDE, trades } from "../words";
import s from "./Overview.module.css";

/** The month and the page of the chosen day, side by side like an open notebook. */
export function Diary({ daily }: { daily: DayPnl[] }) {
  const { today } = useJournal();
  const latest = daily.reduce((at, d) => (d.trades > 0 && d.date > at ? d.date : at), "") || today;
  const [chosen, setChosen] = useState<string | null>(null);
  const [paged, setPaged] = useState<string | null>(null);
  const day = chosen ?? latest;
  const month = paged ?? day.slice(0, 7);
  const open = (date: string) => {
    setChosen(date);
    setPaged(date.slice(0, 7));
  };

  const inMonth = useMemo(() => daily.filter((d) => d.date.startsWith(month)), [daily, month]);
  const traded = useMemo(() => inMonth.filter((d) => d.trades > 0), [inMonth]);
  const noted = inMonth.filter((d) => d.note);
  const net = traded.reduce((sum, d) => sum + d.net_micros, 0);

  return (
    <Panels columns="minmax(0, 1fr) minmax(0, 1fr)">
      <Panel
        title={monthName(month)}
        actions={
          <div className={s.monthBar}>
            <IconButton size="sm" label="Previous month" icon={<CaretLeft weight="light" size={16} />} onClick={() => setPaged(addMonths(month, -1))} />
            <IconButton size="sm" label="Next month" icon={<CaretRight weight="light" size={16} />} disabled={month >= today.slice(0, 7)} onClick={() => setPaged(addMonths(month, 1))} />
          </div>
        }
        footer={
          <div className={cx(s.monthFoot, "num")}>
            {traded.length > 0 ? (
              <>
                <span>
                  Month <Money micros={net} />
                </span>
                <span>{traded.length === 1 ? "1 trading day" : `${traded.length} trading days`}</span>
                <span>{traded.filter((d) => d.net_micros > 0).length} up</span>
                <span>{traded.filter((d) => d.net_micros < 0).length} down</span>
              </>
            ) : (
              <span>No trade closed in this month with these filters.</span>
            )}
          </div>
        }
      >
        <CalendarHeat
          label={`Daily result, ${monthName(month)}`}
          month={month}
          days={traded.map((d) => ({ date: d.date, value: d.net_micros / 1e6, count: d.trades }))}
          format={(v) => formatMoney(v * 1e6, { plus: true })}
          formatCell={(v) => formatMoney(v * 1e6, { plus: true, decimals: 0 })}
          selected={day}
          onDayClick={open}
        />
      </Panel>
      <DayPage key={day} date={day} onMove={(by) => open(addDays(day, by))} month={month} noted={noted} onOpen={open} />
    </Panels>
  );
}

interface DayPageProps {
  date: string;
  onMove: (by: number) => void;
  month: string;
  /** Days of the month on the left that carry a note. */
  noted: DayPnl[];
  onOpen: (date: string) => void;
}

function DayPage({ date, onMove, month, noted, onOpen }: DayPageProps) {
  const { filter, zone, today, openTrade, instrument } = useJournal();
  const bounds = useMemo(() => span(date, date), [date]);
  const list = useKept(useQuery("journal.list", { ...filter, ...bounds }));
  // Without the other filters: the note belongs to the day, not to the trades that happen to match.
  const whole = useKept(useQuery("journal.report", bounds));
  const save = useAction("journal.day_note");
  const written = whole.data?.daily.find((d) => d.date === date)?.note ?? "";
  const note = useAutosave(written, async (text) => {
    const ok = (await save.run({ date, text })) !== undefined;
    if (!ok) toast(`The note for ${longDay(date)} was not saved.`, "error");
    return ok;
  });

  const rows = list.data?.trades ?? [];
  const others = (whole.data?.stats.n ?? 0) - rows.length;
  const net = rows.reduce((sum, t) => sum + t.net_micros, 0);
  const rs = rows.flatMap((t) => (typeof t.r === "number" ? [t.r] : []));

  return (
    <Panel state={panelState<unknown>(whole.error ? whole : list, { failed: "This day could not be opened", lines: 6 })}>
      <div className={s.day}>
        <div>
          <div className={s.dayHead}>
            <div className={s.monthBar}>
              <h2 className={s.date}>{longDay(date)}</h2>
              <IconButton size="sm" label="Day before" icon={<CaretLeft weight="light" size={16} />} onClick={() => onMove(-1)} />
              <IconButton size="sm" label="Day after" icon={<CaretRight weight="light" size={16} />} disabled={date >= today} onClick={() => onMove(1)} />
            </div>
            {rows.length > 0 && (
              <span className={s.dayFigures}>
                {rs.length > 0 && <R value={rs.reduce((a, b) => a + b, 0)} />}
                <Money micros={net} />
              </span>
            )}
          </div>
          <p className={s.dim}>
            {rows.length === 0 ? "No trade closed on this day" : `${trades(rows.length)}, by closing time in ${zoneName(zone, bounds.to)}`}
            {others > 0 ? `. ${others} more ${others === 1 ? "is" : "are"} hidden by the filters.` : "."}
          </p>
        </div>
        {rows.length > 0 && (
          <div className={s.lines}>
            {[...rows].reverse().map((t) => (
              <button key={t.id} type="button" className={s.line} onClick={() => openTrade(t.id)}>
                <span className={cx("num", s.dim)}>{formatTime(t.exit_at, zone)}</span>
                <span className={s.cut}>
                  {SIDE[t.direction]} {instrument(t.instrument_id)?.symbol ?? t.instrument_id}
                </span>
                <span className={cx(s.cut, s.dim)}>{t.setup ?? "No setup"}</span>
                <R value={t.r} />
                <Money micros={t.net_micros} />
              </button>
            ))}
          </div>
        )}
        {whole.data && (
          <div>
            <div className={s.noteHead}>
              <h3>Day note</h3>
              <SaveNote state={note.state} error={save.error && errorText(save.error)} onRetry={() => void note.flush()} />
            </div>
            <Ruled label={`Note for ${longDay(date)}`} value={note.text} onChange={note.set} onBlur={() => void note.flush()} placeholder="How the day went, and what you want to remember of it" rows={4} />
          </div>
        )}
        {noted.length > 0 && (
          <div>
            <h3>Notes in {monthName(month)}</h3>
            <ul className={s.noted}>
              {noted.map((d) => (
                <li key={d.date}>
                  <button type="button" className={s.notedDay} aria-current={d.date === date || undefined} onClick={() => onOpen(d.date)}>
                    <span className="num">{dayInMonth(d.date)}</span>
                    <span className={cx(s.cut, s.dim)}>{d.note}</span>
                  </button>
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>
    </Panel>
  );
}
