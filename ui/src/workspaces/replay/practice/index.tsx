import { type ReactNode, useState } from "react";
import { type Drill, useQuery } from "@/api";
import { Button, ErrorState, errorText, SkeletonLines, Workspace } from "@/kit";
import { Question } from "./Question";
import { Score } from "./Score";

/** One set: its next question, a look back at an answered one, or its result. */
export function DrillView({ drillId, onOpen, onLeave }: { drillId: string; onOpen: (id: string) => void; onLeave: () => void }) {
  const drills = useQuery("coach.drills", {});
  const [answered, setAnswered] = useState<Drill>();
  /** A question number, or the result. Empty follows the set. */
  const [at, setAt] = useState<number | "result">();

  const listed = drills.data?.find((d) => d.id === drillId);
  // The answer comes back before the list does.
  const drill = answered?.id === drillId && answered.answered >= (listed?.answered ?? 0) ? answered : listed;

  if (!drill) {
    const frame = (body: ReactNode) => (
      <Workspace title="Practice" padded actions={<Button onClick={onLeave}>All practice</Button>}>
        {body}
      </Workspace>
    );
    if (drills.error) return frame(<ErrorState title="This set could not be read" detail={errorText(drills.error)} onRetry={drills.refetch} />);
    if (drills.data) return frame(<ErrorState title="This set is gone" detail="It is not among the stored practice sets. Start a new one." action={<Button onClick={onLeave}>All practice</Button>} />);
    return frame(<SkeletonLines lines={6} />);
  }

  const open = drill.items.findIndex((i) => !i.answer);
  const view = at ?? (open === -1 ? "result" : open);
  if (view === "result") return <Score key={drill.id} drill={drill} onQuestion={setAt} onStarted={onOpen} onLeave={onLeave} />;
  return (
    <Question
      key={`${drill.id}:${view}`}
      drill={drill}
      index={view}
      onIndex={setAt}
      onDrill={(d) => {
        // Stay on the question just answered until the trader moves on.
        setAt(view);
        setAnswered(d);
      }}
      onSummary={() => setAt("result")}
      onLeave={onLeave}
    />
  );
}
