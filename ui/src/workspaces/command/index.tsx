import { useAction, useQuery } from "@/api";
import { Button, errorText, Panels, SkeletonLines, Workspace } from "@/kit";
import { cx } from "@/lib/cx";

import { openWith } from "@/lib/handoff";
import { useNow } from "@/lib/hooks";
import { useHotkeys } from "@/lib/hotkeys";
import { isHidden } from "@/lib/session";
import { useCommands } from "@/shell/commands";
import { useDisplayZone } from "@/shell/status";
import { answer } from "./answer";
import { Clock } from "./Clock";
import s from "./command.module.css";
import { Desk } from "./Desk";
import { act, actLabel, Hero, loadSample } from "./Hero";
import { Path } from "./Path";
import { Releases } from "./Releases";
import { Results } from "./Results";
import { Watch } from "./Watch";

const MINUTE = 60_000;
const DAY = 86_400_000;

/** The first screen. It answers one question: is there anything to do right now? */
export default function CommandCenter() {
  const zone = useDisplayZone();
  const wall = useNow(MINUTE);
  const status = useQuery("system.status", {}, { every: 5000 });
  const st = status.data;
  const meta = st?.active_session;
  const session = useQuery("session.get", { id: meta?.id ?? "" }, { enabled: Boolean(meta), every: meta?.kind === "live" ? 5000 : undefined });
  const blind = isHidden(meta);
  // Reading every market takes longest after a start, so the answer goes first. A blind session keeps them all covered.
  const watch = useQuery("market.watch", {}, { every: 15_000, enabled: st !== undefined && !blind && (!meta || session.data !== undefined || session.error !== undefined) });
  const load = useAction("system.load_sample");

  // Market time: the session clock, else a live file, else the end of the newest stored prices, else the wall clock.
  const rows = watch.data ?? [];
  const live = rows.find((r) => r.provenance === "live_file");
  const newest = rows.reduce<(typeof rows)[number] | undefined>((a, r) => (!a || r.at > a.at ? r : a), undefined);
  const from = live ?? newest;
  const now = meta ? meta.clock : (from?.at ?? wall);
  const source = meta ? (meta.kind === "live" ? "newest bar of the live session" : "clock of the replay") : live ? "newest bar of the live file" : from ? "end of the stored prices" : "time on this computer";

  // Six hours back for the dial, two weeks ahead for the list. Rounded, so a moving clock does not ask each time.
  const hour = Math.floor(now / 3_600_000) * 3_600_000;
  const calendar = useQuery("news.calendar", { from: hour - 6 * 3_600_000, to: hour + 14 * DAY, min_impact: "low", limit: 200 }, { enabled: st !== undefined && !blind });
  const events = blind ? [] : (calendar.data?.events ?? []);

  const a = st ? answer(st, session.data, watch.data ?? (watch.error || blind ? [] : undefined)) : null;
  const go = () => {
    if (st && a && !load.busy) act(a, st, load);
  };
  const label = a ? actLabel(a) : "Do the next step";
  useHotkeys([{ combo: "g", label: "Do the next step", group: "Command center", run: go }]);
  useCommands("Command center", [
    { id: "next", label, combo: "g", keywords: "next step do now", run: go },
    { id: "sample", label: "Load sample markets", keywords: "synthetic demo data generate", run: () => loadSample(load) },
    { id: "import", label: "Import a price file", keywords: "csv data mt5", run: () => openWith("market", { tab: "data", action: "import" }) },
  ]);

  // One failure explains all others, so it takes the place of the answer.
  const broken = status.error && !st ? status : session.error && !session.data ? session : null;
  const setup = st && a?.kind === "step" && (!st.ready || st.trades === 0);
  const bare = st !== undefined && st.datasets === 0 && !meta;

  return (
    <Workspace title="Command center" subtitle="Is there anything to do right now?">
      <div className={cx(s.page, bare && s.bare)}>
        <div className={s.top}>
          {broken ? (
            <section className={s.hero} role="alert">
              <h2 className={cx(s.word, s.wordDanger)}>No answer.</h2>
              <p className={s.reason}>{errorText(broken.error)}</p>
              <div className={s.actions}>
                <Button size="lg" variant="primary" busy={broken.fetching} onClick={broken.refetch}>
                  Try again
                </Button>
              </div>
            </section>
          ) : st && a ? (
            <Hero answer={a} status={st} session={session.data} zone={zone} load={load} />
          ) : (
            <section className={s.hero} aria-busy="true">
              <SkeletonLines lines={4} />
            </section>
          )}
          {/* Until the engine answers nobody knows which clock counts, so none is shown. */}
          {st || status.error ? <Clock now={now} source={source} zone={zone} datasetId={meta?.dataset_id ?? from?.dataset_id} events={events} blind={blind} failed={status.error !== undefined || watch.error !== undefined} /> : <div className={s.dial} />}
        </div>
        {setup && <Path items={st.readiness} current={a.step} />}
        {st && !bare && (
          <Panels columns="minmax(0, 1fr) var(--side)">
            {blind ? null : <Watch query={watch} replayed={meta?.kind === "replay" && meta.status === "active" ? meta.dataset_id : undefined} zone={zone} />}
            {blind ? null : <Releases query={calendar} events={events} now={now} zone={zone} />}
            <Desk query={session} active={Boolean(meta)} />
            <Results now={now} zone={zone} blind={blind} />
          </Panels>
        )}
      </div>
    </Workspace>
  );
}
