import { useState } from "react";
import { type SwarmReview, useAction, useQuery } from "@/api";
import { Button, errorText, Panel, panelState, Panels, Select, Tabs, Workspace } from "@/kit";
import { openWith, useHandoff } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { useCommands } from "@/shell/commands";
import { useDisplayZone } from "@/shell/status";
import { OnTheTable, PastHearings } from "./Docket";
import { Hearing } from "./Hearing";
import { OUTCOME } from "./labels";
import { Scorecard } from "./Scorecard";
import s from "./swarm.module.css";

/** How many past reviews to list. */
const HISTORY = 100;

export default function Swarm() {
  const zone = useDisplayZone();
  const [tab, setTab] = useState<"hearing" | "scorecard">("hearing");
  const history = useQuery("swarm.history", { limit: HISTORY });
  const sessions = useQuery("session.list", {});
  const instruments = useQuery("instruments.list", {});
  const review = useAction("swarm.review");
  const [reviewId, setReviewId] = useState<string | null>(null);
  const status = useQuery("system.status", {});
  const [picked, setSessionId] = useState<string | null>(null);
  // Asking twice about one moment returns the first review, which can be older than the list.
  const [answer, setAnswer] = useState<SwarmReview | null>(null);
  const [spoken, setSpoken] = useState("");

  useHandoff("swarm", (note) => {
    setTab("hearing");
    if (note.reviewId) setReviewId(note.reviewId);
    if (note.sessionId) setSessionId(note.sessionId);
  });

  const list = history.data ?? [];
  const all = sessions.data ?? [];
  // Until something is picked, this is about the session in the top bar, and shows its newest review if it has one.
  const sessionId = picked ?? (reviewId === null ? (status.data?.active_session?.id ?? null) : null);
  const asked = reviewId ?? (sessionId && list.find((r) => r.session_id === sessionId)?.id);
  const unheard = reviewId === null && sessionId !== null && !asked;
  const current = unheard ? undefined : (list.find((r) => r.id === asked) ?? (answer?.id === asked ? answer : list[0]));
  const missing = reviewId !== null && history.data !== undefined && current?.id !== reviewId;
  const session = all.find((m) => m.id === sessionId) ?? all.find((m) => m.id === current?.session_id) ?? all.find((m) => m.status === "active") ?? all[0];

  const run = async () => {
    if (!session || review.busy) return;
    setTab("hearing");
    const r = await review.run({ session_id: session.id });
    if (!r) return;
    setAnswer(r);
    setReviewId(r.id);
    setSessionId(session.id);
    setSpoken(`${OUTCOME[r.verdict.outcome]}. ${r.verdict.reasons.join(" ")}`);
  };
  const pick = (id: string) => {
    setReviewId(id);
    const from = list.find((r) => r.id === id)?.session_id;
    if (all.some((m) => m.id === from)) setSessionId(from ?? null);
  };
  const move = (by: number) => {
    const next = list[list.findIndex((r) => r.id === current?.id) + by];
    if (next) pick(next.id);
  };

  useHotkeys([
    { combo: "r", label: "Review the current setup", group: "Swarm", run: () => void run() },
    { combo: "[", label: "Older review", group: "Swarm", run: () => move(1) },
    { combo: "]", label: "Newer review", group: "Swarm", run: () => move(-1) },
  ]);
  useCommands("Swarm", [
    { id: "swarm-review", label: "Review the current setup", keywords: "judge vote reviewers", combo: "r", run: () => void run() },
    { id: "swarm-score", label: "Open the reviewers' scorecard", keywords: "calibration brier evaluate", run: () => setTab("scorecard") },
    { id: "swarm-hearing", label: "Open the hearing", keywords: "verdict dissent", run: () => setTab("hearing") },
  ]);

  const state = panelState(status.loading ? { ...history, data: undefined, loading: true, error: undefined } : history, {
    failed: "Past reviews could not be read",
    lines: 8,
    isEmpty: (d) => d.length === 0,
    empty: {
      title: "No hearing yet",
      reason: "Eight reviewers judge the setup in a paper session. Each vote is sealed before any other is shown, and a judge applies fixed rules to the result.",
      action: session ? (
        <Button variant="primary" busy={review.busy} onClick={() => void run()}>
          Review {session.name}
        </Button>
      ) : (
        <Button variant="primary" onClick={() => openWith("replay", { action: "new" })}>
          Start a replay
        </Button>
      ),
    },
  });

  return (
    <Workspace
      title="Swarm"
      subtitle="Eight reviewers argue each setup"
      actions={
        session &&
        tab === "hearing" && (
          <>
            <div className={s.sessionPick}>
              <Select
                label="Session to review"
                value={session.id}
                onChange={(id) => {
                  setSessionId(id);
                  setReviewId(null);
                }}
                options={all.map((m) => ({ value: m.id, label: m.name }))}
              />
            </div>
            {list.length > 0 && (
              <Button variant="primary" busy={review.busy} onClick={() => void run()}>
                Review current setup
              </Button>
            )}
          </>
        )
      }
      toolbar={
        <Tabs
          label="Swarm"
          value={tab}
          onChange={setTab}
          items={[
            { key: "hearing", label: "Hearing" },
            { key: "scorecard", label: "Scorecard" },
          ]}
        />
      }
    >
      <p className="visually-hidden" role="status">
        {spoken}
      </p>
      {tab === "scorecard" ? (
        <Scorecard zone={zone} />
      ) : (
        <Panels fill columns="minmax(0, 1fr) 300px">
          <div className={s.scroll} key={current?.id}>
            {review.error && (
              <p className={s.problemBar} role="alert">
                <strong>The setup was not reviewed.</strong> {errorText(review.error)}
              </p>
            )}
            {missing && (
              <p className={s.problemBar} role="status">
                That review is not among the last {HISTORY}. The newest one is shown instead.
              </p>
            )}
            {state ? (
              <Panel state={state} />
            ) : unheard ? (
              <Panel
                state={{
                  kind: "empty",
                  title: list.length < HISTORY ? "This session has had no hearing" : `No hearing among the newest ${HISTORY}`,
                  reason: "The reviewers judge the setup at the session's clock. Ask them now, or open an earlier review from the list.",
                  action: (
                    <Button busy={review.busy} onClick={() => void run()}>
                      Review {session?.name}
                    </Button>
                  ),
                }}
              />
            ) : (
              current && <Hearing review={current} session={all.find((m) => m.id === current.session_id)} instruments={instruments.data ?? []} zone={zone} />
            )}
          </div>
          <div className={`${s.scroll} ${s.rail}`}>
            {sessions.error || sessions.loading ? (
              <Panel title="On the table" state={panelState(sessions, { failed: "The sessions could not be read", lines: 4 })} />
            ) : (
              <OnTheTable session={session} zone={zone} />
            )}
            {list.length > 0 && <PastHearings limit={HISTORY} reviews={list} current={current?.id ?? null} onPick={pick} sessions={all} instruments={instruments.data ?? []} zone={zone} />}
          </div>
        </Panels>
      )}
    </Workspace>
  );
}
