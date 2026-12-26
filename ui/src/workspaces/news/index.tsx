import { FileArrowUp } from "@phosphor-icons/react/FileArrowUp";
import { useEffect, useRef, useState } from "react";
import { useQuery } from "@/api";
import { Button, Tabs, Toolbar, Workspace } from "@/kit";
import { formatDateTime } from "@/lib/format";
import { useHandoff } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { useCommands } from "@/shell/commands";
import { useDisplayZone } from "@/shell/status";
import { AsOf } from "./AsOf";
import { Beliefs } from "./Beliefs";
import { Calendar, type Place, START } from "./Calendar";
import { Impact } from "./Impact";
import { ImportCalendar } from "./ImportCalendar";
import s from "./news.module.css";
import { useJudged } from "./useJudged";
import { Notice } from "./parts";

type Tab = "calendar" | "impact" | "beliefs";

export default function News() {
  const zone = useDisplayZone();
  const [tab, setTab] = useState<Tab>("calendar");
  const [asOf, setAsOf] = useState<number | null>(null);
  /** Looking at another moment also turns the calendar to it. */
  const moveTo = (at: number | null) => {
    setAsOf(at);
    setPlace((now) => ({ ...now, anchor: at ?? Date.now(), selected: null }));
  };
  const [importing, setImporting] = useState(false);
  const [place, setPlace] = useState<Place>(START);
  const [study, setStudy] = useState<{ event: string | null; dataset: string | null }>({ event: null, dataset: null });
  const beliefs = useQuery("news.beliefs", {});
  const judged = useJudged(beliefs.data, tab === "beliefs");

  const frame = useRef<HTMLDivElement>(null);
  // Each view starts at its top, not where the last one was left.
  useEffect(() => {
    frame.current?.parentElement?.scrollTo(0, 0);
  }, [tab]);

  const openStudy = (event: string, dataset?: string) => {
    setStudy((now) => ({ event, dataset: dataset ?? now.dataset }));
    setTab("impact");
  };
  const openInCalendar = (at: number, id: string) => {
    setPlace((now) => ({ ...now, anchor: at, selected: id, currencies: [], impact: "none", text: "" }));
    setTab("calendar");
  };

  useHandoff("news", (note) => {
    if (note.eventName) openStudy(note.eventName);
    if (note.tab) setTab(note.tab);
    if (note.action === "import") setImporting(true);
  });
  useHotkeys([{ combo: "i", label: "Import a calendar", group: "News", run: () => setImporting(true) }]);
  useCommands("News", [
    { id: "import", label: "Import a calendar", keywords: "news csv economic releases", combo: "i", run: () => setImporting(true) },
    { id: "calendar", label: "Show the release calendar", run: () => setTab("calendar") },
    { id: "impact", label: "Measure what a release did to price", keywords: "impact study event", run: () => setTab("impact") },
    { id: "beliefs", label: "Compare beliefs with the data", keywords: "hypothesis", run: () => setTab("beliefs") },
    ...(asOf === null ? [] : [{ id: "now", label: "Go back to what is known now", run: () => moveTo(null) }]),
  ]);

  return (
    <Workspace
      title="News"
      subtitle="When releases are due, and what price did after them"
      actions={
        <Button icon={<FileArrowUp weight="light" size={16} />} onClick={() => setImporting(true)}>
          Import calendar
        </Button>
      }
      toolbar={
        <Toolbar label="News views">
          <Tabs<Tab>
            label="News views"
            value={tab}
            onChange={setTab}
            items={[
              { key: "calendar", label: "Calendar" },
              { key: "impact", label: "Impact" },
              { key: "beliefs", label: "Beliefs", count: beliefs.data?.length },
            ]}
          />
          {tab !== "beliefs" && <AsOf value={asOf} onChange={moveTo} zone={zone} />}
        </Toolbar>
      }
    >
      <div ref={frame} className={s.frame}>
        {asOf !== null && tab !== "beliefs" && (
          <Notice action={<Button size="sm" onClick={() => moveTo(null)}>Back to now</Button>}>
            Only what was known on <b className="num">{formatDateTime(asOf, zone)}</b>. Later results and revisions are hidden.
          </Notice>
        )}
        {tab === "calendar" && <Calendar zone={zone} asOf={asOf} place={place} onPlace={setPlace} onStudy={openStudy} onImport={() => setImporting(true)} />}
        {tab === "impact" && (
          <Impact
            zone={zone}
            asOf={asOf}
            event={study.event}
            dataset={study.dataset}
            onEvent={(event) => setStudy((now) => ({ ...now, event }))}
            onDataset={(dataset) => setStudy((now) => ({ ...now, dataset }))}
            onOpen={openInCalendar}
            onImport={() => setImporting(true)}
          />
        )}
        {tab === "beliefs" && <Beliefs query={{ ...beliefs, data: judged.beliefs }} progress={judged.progress} onStudy={openStudy} />}
      </div>
      <ImportCalendar
        open={importing}
        zone={zone}
        onClose={() => setImporting(false)}
        onShow={(at) => {
          setPlace({ ...START, anchor: at });
          setTab("calendar");
          setImporting(false);
        }}
      />
    </Workspace>
  );
}
