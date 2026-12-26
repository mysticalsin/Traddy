import { CaretDown } from "@phosphor-icons/react/CaretDown";
import { useEffect, useMemo, useState } from "react";
import { type SessionKind, useAction, useQuery } from "@/api";
import { SessionForm, Transport, useDesk } from "@/desk";
import { Button, ConfirmDialog, ErrorState, errorText, Menu, Panel, Panels, ProvenanceTag, Segmented, Select, SkeletonLines, Tag, Workspace } from "@/kit";
import { openWith, useHandoff } from "@/lib/handoff";
import { isHidden } from "@/lib/session";
import { useCommands } from "@/shell/commands";
import { Cockpit } from "./Cockpit";
import { Sessions } from "./Sessions";
import s from "./Terminal.module.css";

/** The cockpit: one paper session with its chart, the decision and the ticket. */
export default function Terminal() {
  const status = useQuery("system.status", {});
  const sessions = useQuery("session.list", {});
  const activate = useAction("session.activate");
  const [openId, setOpenId] = useState<string>();
  const [starting, setStarting] = useState(false);
  const [finishing, setFinish] = useState(false);
  const [kind, setKind] = useState<SessionKind>("replay");
  const [wanted, setWanted] = useState<string>();

  // The active session is taken over once. After that this screen keeps what the trader opened, also when it ends.
  const active = status.data?.active_session?.id;
  useEffect(() => {
    if (active) setOpenId((now) => now ?? active);
  }, [active]);

  const open = (id: string) => {
    setOpenId(id);
    setStarting(false);
    // The list keeps the keyboard otherwise, and the desk keys would do nothing.
    if (document.activeElement instanceof HTMLElement) document.activeElement.blur();
    if (id !== active) void activate.run({ id });
  };
  useHandoff("terminal", (note) => {
    if (note.sessionId) open(note.sessionId);
    if (note.tradeId) setWanted(note.tradeId);
  });

  const desk = useDesk(starting ? undefined : openId);
  const { view, pick } = desk;
  const setFinishing = (on: boolean) => (desk.clearError(), setFinish(on));
  useEffect(() => {
    if (!wanted || !view) return;
    if (view.trades.some((t) => t.id === wanted)) pick(wanted);
    setWanted(undefined);
  }, [wanted, view, pick]);

  const list = sessions.data ?? [];
  const canFinish = view?.meta.status === "active";
  useCommands("Terminal", [
    { id: "new", label: "Start a new session", keywords: "replay live paper", run: () => setStarting(true) },
    ...(view && !desk.readOnly && view.meta.kind === "replay"
      ? [
          { id: "play", label: desk.playing ? "Pause the replay" : "Play the replay", combo: "space", run: desk.playing ? desk.pause : desk.play },
          { id: "next", label: "Run to the next event", combo: "n", run: desk.nextEvent },
        ]
      : []),
    ...(canFinish ? [{ id: "finish", label: "Finish this session", run: () => setFinishing(true) }] : []),
    ...list.filter((m) => m.id !== openId).slice(0, 8).map((m) => ({ id: `open-${m.id}`, label: `Open session ${m.name}`, run: () => open(m.id) })),
  ]);

  const options = useMemo(() => {
    const word = { active: "", finished: ", finished", halted: ", halted" };
    return list.map((m) => ({ value: m.id, label: `${m.name || "Unnamed session"}${word[m.status]}` }));
  }, [sessions.data]);

  // A running clock changes neither the controls nor the title, so neither is drawn again for it.
  const actions = useMemo(() => (
    <>
      {list.length > 0 && !starting && (
        <span className={s.pick}>
          <Select label="Session" value={openId && options.some((o) => o.value === openId) ? openId : null} placeholder="Open a session" onChange={open} options={options} />
        </span>
      )}
      {starting && openId ? (
        <Button onClick={() => setStarting(false)}>Back to the session</Button>
      ) : openId ? (
        <Menu
          label="Session actions"
          trigger={
            <Button>
              Session <CaretDown weight="light" size={14} aria-hidden />
            </Button>
          }
          items={[
            { label: "Start a new session", onSelect: () => setStarting(true) },
            { label: "Open it in Replay", onSelect: () => openWith("replay", { tab: "sessions", sessionId: openId }) },
            { label: "Ask the swarm to review it", onSelect: () => openWith("swarm", { sessionId: openId }) },
            { label: "Read its trades in the journal", onSelect: () => openWith("journal", { tab: "trades" }) },
            "divider",
            { label: "Finish this session", danger: true, disabled: !canFinish, onSelect: () => setFinishing(true) },
          ]}
        />
      ) : null}
    </>
  ), [sessions.data, openId, starting, canFinish, active, options]);

  const meta = view?.meta;
  const what = useMemo(
    () =>
        view && (
          <span className={s.what}>
            <b>{isHidden(view.meta) ? "Hidden market" : view.instrument.symbol}</b>
            {!isHidden(view.meta) && <span className={s.long}>{view.instrument.name}</span>}
            <ProvenanceTag kind={view.meta.provenance} />
            <Tag>{view.meta.kind === "live" ? "Live file session" : "Replay, future hidden"}</Tag>
            {view.meta.status !== "active" && <Tag tone={view.meta.status === "halted" ? "danger" : "strong"}>{view.meta.status === "halted" ? "Halted, read only" : "Finished, read only"}</Tag>}
          </span>
        ),
    [view?.instrument, meta?.config, meta?.provenance, meta?.kind, meta?.status],
  );

  if (starting || (!openId && status.data && !active)) {
    return (
      <Workspace title="Terminal" subtitle={list.length > 0 ? "Start a session, or open one you have" : "Start your first paper session"} actions={actions}>
        <Panels columns="minmax(0, 1.6fr) minmax(0, 1fr)">
          <Panel
            title="New session"
            actions={
              <Segmented<SessionKind>
                label="What the session runs on"
                size="sm"
                value={kind}
                onChange={setKind}
                options={[
                  { value: "replay", label: "Stored data" },
                  { value: "live", label: "Live file" },
                ]}
              />
            }
          >
            <SessionForm key={kind} kind={kind} onCreated={open} />
          </Panel>
          <Panel title="Your sessions" count={list.length || undefined} flush>
            <Sessions query={sessions} onOpen={open} />
          </Panel>
        </Panels>
      </Workspace>
    );
  }
  if (!openId)
    return (
      <Workspace title="Terminal" padded>
        {status.error ? <ErrorState title="The active session could not be found" detail={errorText(status.error)} onRetry={status.refetch} /> : <SkeletonLines lines={6} />}
      </Workspace>
    );
  if (desk.error)
    return (
      <Workspace title="Terminal" actions={actions} padded>
        <ErrorState title="This session could not be opened" detail={errorText(desk.error)} onRetry={desk.retry} action={<Button onClick={() => setStarting(true)}>Start a new session</Button>} />
      </Workspace>
    );

  return (
    <Workspace
      title="Terminal"
      subtitle={what}
      actions={actions}
      toolbar={<Transport desk={desk} />}
    >
      <Cockpit desk={desk} />
      <ConfirmDialog
        open={finishing}
        onClose={() => setFinishing(false)}
        danger
        busy={desk.busy}
        title="Finish this session?"
        cancelLabel="Keep trading"
        confirmLabel="Finish session"
        onConfirm={async () => {
          if (await desk.finish()) setFinishing(false);
        }}
      >
        <p>
          Waiting orders are cancelled, open positions are settled at the last price and the trades go to the journal. The session can then only be read.
        </p>
        {desk.actionError && (
          <p className={s.bad} role="alert">
            {errorText(desk.actionError)}
          </p>
        )}
      </ConfirmDialog>
    </Workspace>
  );
}
