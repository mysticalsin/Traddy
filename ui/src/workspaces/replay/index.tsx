import { useCallback, useState } from "react";
import { useAction } from "@/api";
import { Tabs, Workspace } from "@/kit";
import { useHandoff } from "@/lib/handoff";
import { useStored } from "@/lib/storage";
import { useCommands } from "@/shell/commands";
import { DrillView } from "./practice";
import { Home } from "./practice/Home";
import { kindOf, type KindId } from "./practice/kinds";
import { Room } from "./room/Room";
import { NewReplay } from "./sessions/NewReplay";
import { Sessions } from "./sessions/Sessions";

type Tab = "sessions" | "practice";
/** Where the trader was, so a visit to another workspace does not lose the replay. */
interface Place {
  tab: Tab;
  sessionId?: string;
  drillId?: string;
}

const TABS = [
  { key: "sessions", label: "Sessions" },
  { key: "practice", label: "Practice" },
] as const;

export default function Replay() {
  const [place, setPlace] = useStored<Place>("replay:place", { tab: "sessions" });
  const [kind, setKind] = useState<KindId>("mixed");
  const [creating, setCreating] = useState<{ datasetId?: string } | null>(null);

  const { run: activate } = useAction("session.activate");
  const openSession = useCallback(
    (sessionId: string) => {
      setCreating(null);
      setPlace({ tab: "sessions", sessionId });
      // The top bar shows the session on screen.
      void activate({ id: sessionId });
    },
    [setPlace, activate],
  );
  const toSessions = useCallback(() => setPlace({ tab: "sessions" }), [setPlace]);
  const openDrill = useCallback((drillId: string) => setPlace({ tab: "practice", drillId }), [setPlace]);
  const toPractice = useCallback(() => setPlace({ tab: "practice" }), [setPlace]);

  useHandoff("replay", (n) => {
    if (n.sessionId) return openSession(n.sessionId);
    if (n.drillId) return openDrill(n.drillId);
    if (n.drillKind) {
      setKind(kindOf(n.drillKind)?.id ?? "mixed");
      return toPractice();
    }
    if (n.action === "new" || n.datasetId) {
      toSessions();
      return setCreating({ datasetId: n.datasetId });
    }
    if (n.tab) setPlace({ tab: n.tab });
  });

  useCommands("Replay", [
    { id: "replay-new", label: "Start a replay", keywords: "new session paper", run: () => (toSessions(), setCreating({})) },
    { id: "replay-sessions", label: "Show all replays", keywords: "sessions list", run: toSessions },
    { id: "replay-practice", label: "Practise with blind charts", keywords: "drill question wait", run: toPractice },
  ]);

  const form = creating && <NewReplay datasetId={creating.datasetId} onClose={() => setCreating(null)} onCreated={openSession} />;

  if (place.tab === "practice" && place.drillId) return <DrillView key={place.drillId} drillId={place.drillId} onOpen={openDrill} onLeave={toPractice} />;
  if (place.tab === "sessions" && place.sessionId)
    return (
      <>
        <Room key={place.sessionId} id={place.sessionId} onLeave={toSessions} />
        {form}
      </>
    );

  return (
    <Workspace
      title="Replay"
      subtitle="Practise with the future hidden"
      toolbar={<Tabs label="Replay" items={TABS} value={place.tab} onChange={(tab) => setPlace({ tab })} />}
    >
      {place.tab === "practice" ? <Home kind={kind} onKind={setKind} onOpen={openDrill} /> : <Sessions onOpen={openSession} onNew={() => setCreating({})} />}
      {form}
    </Workspace>
  );
}
