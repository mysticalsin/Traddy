import { useEffect, useState } from "react";
import { useQuery } from "@/api";
import type { StrategySpec } from "@/api/types/StrategySpec";
import { Button, EmptyState, ErrorState, errorText, SkeletonLines, Workspace } from "@/kit";
import { useHandoff } from "@/lib/handoff";
import { Describe } from "./Describe";
import type { Draft } from "./draft";
import { Home } from "./Home";
import { Studio } from "./Studio";

type View = { at: "home" } | { at: "describe"; text: string } | { at: "find"; id: string; datasetId?: string } | { at: "studio"; n: number; saved: StrategySpec | null; initial: Draft; datasetId?: string };

let opened = 0;

export default function Strategy() {
  const [view, setView] = useState<View>({ at: "home" });
  const home = () => setView({ at: "home" });
  const open = (saved: StrategySpec | null, initial: Draft, datasetId?: string) => setView({ at: "studio", n: (opened += 1), saved, initial, datasetId });
  useHandoff("strategy", (note) => {
    if (note.strategyId) setView({ at: "find", id: note.strategyId, datasetId: note.datasetId });
  });

  if (view.at === "studio")
    return <Studio key={view.n} saved={view.saved} initial={view.initial} datasetId={view.datasetId} onClose={home} onOpen={(saved, initial) => open(saved, initial, view.datasetId)} />;
  if (view.at === "describe") return <Describe text={view.text} onBack={home} onAccept={(spec) => open(null, { spec, off: [] })} />;
  if (view.at === "find") return <Find id={view.id} onHome={home} onFound={(spec) => open(spec, { spec, off: [] }, view.datasetId)} />;
  return <Home onOpen={(saved, initial) => open(saved, initial)} onDescribe={(text) => setView({ at: "describe", text })} />;
}

/** Opens a strategy another workspace asked for. "id@3" means its third version. */
function Find({ id, onHome, onFound }: { id: string; onHome: () => void; onFound: (spec: StrategySpec) => void }) {
  const [plain] = id.split("@");
  const list = useQuery("strategy.list", {});
  const hit = list.data?.find((x) => x.id === plain);
  useEffect(() => {
    if (hit) onFound(hit);
  });
  return (
    <Workspace title="Strategy" padded>
      {list.error ? (
        <ErrorState title="The strategy could not be opened" detail={errorText(list.error)} onRetry={list.refetch} />
      ) : list.data && !hit ? (
        <EmptyState title="This strategy is not here" reason="It was deleted, or it belongs to a backup that is not loaded." action={<Button onClick={onHome}>Show all strategies</Button>} />
      ) : (
        <SkeletonLines lines={6} />
      )}
    </Workspace>
  );
}
