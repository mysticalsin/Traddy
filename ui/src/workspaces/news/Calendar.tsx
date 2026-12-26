import { CaretLeft } from "@phosphor-icons/react/CaretLeft";
import { CaretRight } from "@phosphor-icons/react/CaretRight";
import { useMemo, useRef } from "react";
import { useQuery } from "@/api";
import type { Impact } from "@/api/types/Impact";
import type { NewsEvent } from "@/api/types/NewsEvent";
import type { NewsFilter } from "@/api/types/NewsFilter";
import { Button, Checkbox, Drawer, EmptyState, IconButton, Panel, panelState, Popover, ProvenanceTag, SearchInput, Segmented, StatusWord } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatDuration } from "@/lib/format";
import { useMedia, useNow } from "@/lib/hooks";
import { useHotkeys } from "@/lib/hotkeys";
import { Agenda } from "./Agenda";
import { EventDetail } from "./EventDetail";
import { dayKey, dayStart, IMPACT_WORD, shortDay, shortWhen, weekStart } from "./model";
import s from "./news.module.css";
import { LoadSample } from "./parts";
import { Sources } from "./Sources";
import { WeekRuler } from "./WeekRuler";

export interface Place {
  view: "week" | "day";
  /** Any instant inside the week or day on screen. Null follows the clock. */
  anchor: number | null;
  selected: string | null;
  currencies: string[];
  impact: Impact;
  text: string;
}
export const START: Place = { view: "week", anchor: null, selected: null, currencies: [], impact: "none", text: "" };

const HOUR = 3_600_000;
const DAY = 24 * HOUR;

export function Calendar({
  zone,
  asOf,
  place,
  onPlace,
  onStudy,
  onImport,
}: {
  zone: string;
  asOf: number | null;
  place: Place;
  onPlace: (next: Place | ((now: Place) => Place)) => void;
  onStudy: (event: string) => void;
  onImport: () => void;
}) {
  const search = useRef<HTMLInputElement>(null);
  const narrow = useMedia("(max-width: 1180px)");
  const clock = useNow(1000);
  const ref = asOf ?? clock;
  const set = (part: Partial<Place>) => onPlace((now) => ({ ...now, ...part }));

  const anchor = place.anchor ?? ref;
  const from = weekStart(anchor, zone);
  const to = weekStart(anchor, zone, 1) - 1;
  const filter: NewsFilter = {
    ...(place.currencies.length > 0 && { currencies: place.currencies }),
    ...(place.impact !== "none" && { min_impact: place.impact }),
    ...(place.text.trim() && { text: place.text.trim() }),
  };
  const filtered = Object.keys(filter).length > 0;
  const week = useQuery("news.calendar", { ...filter, from, to, as_of: asOf });
  const names = useQuery("news.names", {});
  const currencies = useMemo(() => [...new Set(names.data?.map((n) => n.currency))].sort(), [names.data]);
  // Asked on the hour, so the countdown does not ask every second.
  const ahead = useQuery("news.calendar", { from: Math.floor(ref / HOUR) * HOUR, min_impact: "high", limit: 40, as_of: asOf });
  const next = ahead.data?.events.find((e) => e.at > ref);

  const events = useMemo(() => week.data?.events ?? [], [week.data]);
  const today = dayKey(anchor, zone);
  const listed = place.view === "week" ? events : events.filter((e) => dayKey(e.at, zone) === today);
  const selected = events.find((e) => e.id === place.selected) ?? null;

  // Nothing here: point at the nearest release instead of leaving the reader to page through empty weeks.
  const bare = week.data !== undefined && listed.length === 0 && week.data.covers_from != null;
  const edge = place.view === "week" ? [from, to] : [dayStart(anchor, zone), dayStart(anchor, zone, 1) - 1];
  const after = useQuery("news.calendar", { ...filter, from: (edge[1] ?? 0) + 1, limit: 1 }, { enabled: bare });
  const prior = useQuery("news.calendar", { ...filter, from: (edge[0] ?? 0) - 400 * DAY, to: (edge[0] ?? 0) - 1 }, { enabled: bare });
  const later = after.data?.events[0];
  const before = prior.data?.events.at(-1);
  const nowhere = after.data !== undefined && prior.data !== undefined && !later && !before;

  const step = (by: number) => set({ anchor: place.view === "week" ? weekStart(anchor, zone, by) + 12 * HOUR : dayStart(anchor, zone, by) + 12 * HOUR });
  const goTo = (e: NewsEvent) => set({ anchor: e.at, selected: e.id });
  useHotkeys([
    { combo: "[", label: "Earlier week or day", group: "News", run: () => step(-1) },
    { combo: "]", label: "Later week or day", group: "News", run: () => step(1) },
    { combo: "t", label: "Go to today", group: "News", run: () => set({ anchor: null }) },
    { combo: "w", label: "Show the week", group: "News", run: () => set({ view: "week" }) },
    { combo: "d", label: "Show one day", group: "News", run: () => set({ view: "day" }) },
    { combo: "/", label: "Search releases", group: "News", run: () => search.current?.focus() },
  ]);

  const noCalendar = week.data !== undefined && week.data.covers_from == null;
  if (noCalendar)
    return (
      <Panel>
        <div className={s.blank}>
          <EmptyState
            title="No calendar yet"
            reason="Economic releases belong here, with what was forecast and what was first published. Traddy has none, so it treats news as unknown and cannot tell a quiet hour from a dangerous one. Import a calendar file, or try the screen on invented releases."
            action={
              <>
                <Button variant="primary" onClick={onImport}>
                  Import calendar
                </Button>
                <LoadSample />
              </>
            }
          />
        </div>
      </Panel>
    );

  const detail = selected && <EventDetail event={selected} zone={zone} now={ref} onStudy={() => onStudy(selected.title)} />;
  const title = place.view === "week" ? `${shortDay(from, zone)} to ${formatDate(to, zone)}` : `${shortDay(anchor, zone)} ${formatDate(anchor, zone).slice(-4)}`;
  const state = panelState(week, { failed: "The calendar could not be read", lines: 10 });

  return (
    <div className={s.calendar}>
      <header className={s.lead}>
        {next ? (
          <StatusWord
            size="lg"
            word={formatDuration(next.at - ref)}
            reason={
              <>
                until {next.title}, {next.currency}, {IMPACT_WORD[next.impact].toLowerCase()} impact. {shortWhen(next.at, zone)}. {next.provenance === "synthetic" && <ProvenanceTag kind="synthetic" />}{" "}
                <button type="button" className={s.link} onClick={() => goTo(next)}>
                  Show it
                </button>
              </>
            }
          />
        ) : ahead.error ? (
          <StatusWord size="lg" tone="warn" word="Next release unknown" reason={ahead.error.message} />
        ) : ahead.data ? (
          <StatusWord
            size="lg"
            tone="warn"
            word="Next release unknown"
            reason={
              ahead.data.covers_to != null && ahead.data.covers_to < ref
                ? `The calendar ends on ${formatDate(ahead.data.covers_to, zone)}. After that, silence means unknown, not quiet.`
                : `No high-impact release is listed before the calendar ends on ${formatDate(ahead.data.covers_to, zone)}.`
            }
          />
        ) : (
          <StatusWord size="lg" word="Reading" reason="Looking for the next high-impact release" />
        )}
      </header>

      <div className={s.controls} role="group" aria-label="Calendar controls">
        <div className={s.pager}>
          <IconButton label={place.view === "week" ? "Earlier week" : "Earlier day"} shortcut="[" icon={<CaretLeft weight="light" size={16} />} onClick={() => step(-1)} />
          <h2 className={cx(s.range, "num")} aria-live="polite">
            {title}
          </h2>
          <IconButton label={place.view === "week" ? "Later week" : "Later day"} shortcut="]" icon={<CaretRight weight="light" size={16} />} onClick={() => step(1)} />
          <Button onClick={() => set({ anchor: null })}>{asOf === null ? "Today" : "That day"}</Button>
        </div>
        <Segmented label="Span" value={place.view} onChange={(view) => set({ view })} options={[{ value: "week", label: "Week" }, { value: "day", label: "Day" }]} />
        <Segmented<Impact>
          label="Lowest impact"
          value={place.impact}
          onChange={(impact) => set({ impact })}
          options={[
            { value: "none", label: "All" },
            { value: "medium", label: "Medium and up" },
            { value: "high", label: "High" },
          ]}
        />
        {currencies.length > 0 && (
          <Popover label="Currencies" trigger={<Button>{place.currencies.length === 0 ? "All currencies" : place.currencies.join(", ")}</Button>}>
            {(close) => (
              <div className={s.currencies}>
                {currencies.map((c) => (
                  <Checkbox
                    key={c}
                    label={c}
                    checked={place.currencies.includes(c)}
                    onChange={(on) => set({ currencies: on ? [...place.currencies, c] : place.currencies.filter((x) => x !== c) })}
                  />
                ))}
                <Button
                  size="sm"
                  onClick={() => {
                    set({ currencies: [] });
                    close();
                  }}
                >
                  Show all currencies
                </Button>
              </div>
            )}
          </Popover>
        )}
        <div className={s.search}>
          <SearchInput ref={search} label="Search releases" placeholder="Search releases" value={place.text} onChange={(text) => set({ text })} />
        </div>
      </div>

      <WeekRuler from={from} zone={zone} now={ref} events={events} day={place.view === "day" ? today : null} onDay={(at) => set({ view: "day", anchor: at })} />

      <div className={s.columns}>
        <Panel title="Releases" count={week.data ? listed.length : undefined} tag={listed.length > 0 && listed.every((e) => e.provenance === "synthetic") ? <ProvenanceTag kind="synthetic" /> : undefined} flush state={state}>
          {listed.length > 0 ? (
            <Agenda events={listed} zone={zone} now={ref} selected={place.selected} onSelect={(e) => set({ selected: e.id })} />
          ) : (
            <div className={s.blank}>
              <EmptyState
                title={filtered ? "No release matches here" : `No release this ${place.view}`}
                reason={
                  filtered
                    ? nowhere
                      ? "Nothing in the calendar fits your filters."
                      : `The calendar has none that fit your filters in this ${place.view}.`
                    : `The calendar covers ${formatDate(week.data?.covers_from, zone)} to ${formatDate(week.data?.covers_to, zone)}.`
                }
                action={
                  <>
                    {before && <Button onClick={() => goTo(before)}>Go back to {shortDay(before.at, zone)}</Button>}
                    {later && <Button onClick={() => goTo(later)}>Go on to {shortDay(later.at, zone)}</Button>}
                    {filtered && <Button onClick={() => set({ currencies: [], impact: "none", text: "" })}>Clear filters</Button>}
                  </>
                }
              />
            </div>
          )}
        </Panel>
        <div className={s.aside}>
          {!narrow && (
            <Panel title="Release">
              {detail || <p className={s.quiet}>Choose a release to see its numbers, its revisions and what price did after it.</p>}
            </Panel>
          )}
          <Sources calendar={week.data} zone={zone} onImport={onImport} />
        </div>
      </div>
      <Drawer open={narrow && selected !== null} onClose={() => set({ selected: null })} title="Release">
        {detail}
      </Drawer>
    </div>
  );
}
