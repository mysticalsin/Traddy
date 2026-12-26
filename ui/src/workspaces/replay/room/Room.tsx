import { ArrowLeft } from "@phosphor-icons/react/ArrowLeft";
import { useState } from "react";
import { useAction } from "@/api";
import { AccountStrip, Blotter, DecisionPanel, OrderTicket, Proposals, Transport, useDesk } from "@/desk";
import { Button, ConfirmDialog, Dialog, ErrorState, errorText, IconButton, ProvenanceTag, Segmented, SkeletonLines, Split, Workspace } from "@/kit";
import { useHotkeys } from "@/lib/hotkeys";
import { useStored } from "@/lib/storage";
import { useCommands } from "@/shell/commands";
import { Proof } from "../sessions/Proof";
import { isHidden } from "../words";
import { ChartGrid, type Layout } from "./ChartGrid";
import { Summary } from "./Summary";
import s from "./Room.module.css";

const LAYOUTS = [
  { value: "1", label: "1" },
  { value: "2", label: "2" },
  { value: "4", label: "4" },
] as const;

/** The replay room: charts on one clock, the future behind a curtain, and the paper desk beside them. */
export function Room({ id, onLeave }: { id: string; onLeave: () => void }) {
  const desk = useDesk(id);
  const { view } = desk;
  const [layout, setLayout] = useStored<Layout>("replay:layout", "2");
  const [showCharts, setShowCharts] = useState(false);
  const [finishing, setFinishing] = useState(false);
  const [proving, setProving] = useState(false);
  const prove = useAction("session.prove", { quiet: true });
  const [proof, setProof] = useState<Awaited<ReturnType<typeof prove.run>>>();

  const active = view?.meta.status === "active";
  const pending = view?.proposals.some((p) => p.status === "pending") ?? false;

  const startProof = async () => {
    desk.pause();
    setProof(undefined);
    setProving(true);
    setProof(await prove.run({ id }));
  };

  useHotkeys([{ combo: "v", label: "Next chart layout", group: "Replay", run: () => setLayout(layout === "1" ? "2" : layout === "2" ? "4" : "1") }]);
  useCommands("This replay", [
    { id: "room-prove", label: "Prove this replay", keywords: "hash log rerun", run: () => void startProof() },
    ...(active ? [{ id: "room-finish", label: "Finish this replay", run: () => setFinishing(true) }] : []),
    ...LAYOUTS.map((l) => ({ id: `room-layout-${l.value}`, label: `Show ${l.value} ${l.value === "1" ? "chart" : "charts"}`, run: () => setLayout(l.value) })),
  ]);

  const back = <IconButton label="All sessions" icon={<ArrowLeft />} onClick={onLeave} />;
  if (!view)
    return (
      <Workspace title="Replay" padded actions={<Button onClick={onLeave}>All sessions</Button>}>
        {desk.error ? <ErrorState title="This replay could not be opened" detail={errorText(desk.error)} onRetry={desk.retry} /> : <SkeletonLines lines={8} />}
      </Workspace>
    );

  const { meta } = view;
  const charts = active || showCharts;
  return (
    <Workspace
      title={meta.name}
      subtitle={
        <span className={s.what}>
          {isHidden(meta) ? "Market and dates hidden" : `${view.instrument.symbol}, paper replay`}
          <ProvenanceTag kind={meta.provenance} />
        </span>
      }
      actions={
        <>
          {charts && <Segmented label="Charts" size="sm" value={layout} onChange={setLayout} options={LAYOUTS} />}
          {!active && <Button onClick={() => setShowCharts(!showCharts)}>{showCharts ? "Show the result" : "Show the charts"}</Button>}
          <Button busy={prove.busy} onClick={() => void startProof()}>
            Prove this replay
          </Button>
          {active && <Button onClick={() => setFinishing(true)}>Finish</Button>}
          {back}
        </>
      }
      toolbar={active ? <Transport desk={desk} /> : undefined}
    >
      {charts ? (
        <div className={s.room}>
          <AccountStrip desk={desk} />
          <div className={s.desk}>
            <Split id="replay-room" label="charts" initial={72} min={45}>
              <Split key={layout} id={`replay-charts-${layout}`} label="charts" direction="vertical" initial={layout === "4" ? 82 : 72} min={35} max={90}>
                <ChartGrid desk={desk} view={view} layout={layout} />
                <Blotter desk={desk} />
              </Split>
              <aside className={s.side} aria-label="Decision and order ticket">
                <div className={s.reasons}>
                  {desk.actionError && !desk.ticket && !finishing && (
                    <p className={s.failed} role="alert">
                      {errorText(desk.actionError)}
                      <Button size="sm" variant="quiet" onClick={desk.clearError}>
                        Dismiss
                      </Button>
                    </p>
                  )}
                  {pending && <Proposals desk={desk} />}
                  <DecisionPanel desk={desk} />
                  {!pending && view.proposals.length > 0 && <Proposals desk={desk} />}
                </div>
                <div className={s.ticket} data-open={desk.ticket !== null || undefined}>
                  <OrderTicket desk={desk} />
                </div>
              </aside>
            </Split>
          </div>
        </div>
      ) : (
        <Summary view={view} />
      )}
      <ConfirmDialog
        open={finishing}
        onClose={() => setFinishing(false)}
        onConfirm={async () => {
          if (!(await desk.finish())) return;
          setFinishing(false);
          setShowCharts(false);
        }}
        busy={desk.busy}
        title="Finish this replay?"
        confirmLabel="Finish replay"
        cancelLabel="Keep replaying"
      >
        <p>
          Open orders are cancelled, open positions close at the last price, and the clock stops for good.
          {meta.config.blind && " The market and the dates are then shown."}
        </p>
        {desk.actionError && (
          <p className={s.bad} role="alert">
            {errorText(desk.actionError)}
          </p>
        )}
      </ConfirmDialog>
      <Dialog open={proving} onClose={() => setProving(false)} title="Prove this replay" width={620} footer={<Button onClick={() => setProving(false)}>Close</Button>}>
        {prove.error ? (
          <ErrorState title="The proof did not run" detail={errorText(prove.error)} onRetry={() => void startProof()} />
        ) : proof ? (
          <Proof proof={proof} />
        ) : (
          <>
            <p>Running every recorded action again from the first bar.</p>
            <SkeletonLines lines={3} />
          </>
        )}
      </Dialog>
    </Workspace>
  );
}
