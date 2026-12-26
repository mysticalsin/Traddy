import { useState } from "react";
import { useAction, useQuery } from "@/api";
import type { FeedStatusView } from "@/api/types/FeedStatusView";
import type { Instrument } from "@/api/types/Instrument";
import type { Zone } from "@/api/types/Zone";
import { SessionForm } from "@/desk";
import { Button, CodeBlock, ErrorState, errorText, Field, KeyValue, Panel, Panels, panelState, ProvenanceTag, Select, StatusWord, TextInput, toast } from "@/kit";
import { formatDateTime, formatDuration, MISSING } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import s from "./market.module.css";
import { KIND, ZONE, ZONE_HINT, ZONES } from "./words";

const SAMPLE = `<DATE>,<TIME>,<OPEN>,<HIGH>,<LOW>,<CLOSE>,<TICKVOL>
2025.01.22,15:15,2751.10,2751.86,2750.94,2751.52,214
2025.01.22,15:16,2751.52,2751.60,2750.71,2750.88,187`;

const WORD = { fresh: "Fresh", stale: "Stale", gap: "Gap", unknown: "Waiting" } as const;

function Status({ feed: f, zone, onStopped }: { feed: FeedStatusView; zone: string; onStopped: () => void }) {
  const stop = useAction("feed.configure");
  return (
    <Panel title="The file being followed" tag={<ProvenanceTag kind="live_file" />}>
      <div className={s.feed} role="status">
        <StatusWord word={WORD[f.status]} tone={f.status === "stale" || f.status === "gap" ? "warn" : undefined} reason={f.message} size="lg" />
      </div>
      <KeyValue
        items={[
          { label: "File", value: <span className={s.path}>{f.path ?? MISSING}</span> },
          { label: "Instrument", value: f.instrument_id ?? MISSING },
          { label: "Clock of the file", value: ZONE[f.zone] },
          { label: "Newest bar", value: f.last_bar == null ? "None read yet" : formatDateTime(f.last_bar, zone) },
          { label: "Age", value: f.age_ms == null ? MISSING : formatDuration(f.age_ms) },
          { label: "Bars read", value: f.bars_read.toLocaleString("en-US") },
        ]}
      />
      <div className={s.flowActions}>
        {f.dataset_id && <Button onClick={() => openWith("market", { tab: "data", datasetId: f.dataset_id! })}>Open its chart</Button>}
        {f.session_id && (
          <Button variant="primary" onClick={() => openWith("terminal", { sessionId: f.session_id! })}>
            Open the live session
          </Button>
        )}
        <Button
          variant="quiet"
          busy={stop.busy}
          onClick={() =>
            void stop.run({ enabled: false, path: f.path ?? "", instrument_id: f.instrument_id ?? "", zone: f.zone }).then((r) => {
              if (!r) return;
              toast("The file is no longer followed. Its bars are kept.", "done");
              onStopped();
            })
          }
        >
          Stop following
        </Button>
      </div>
      {stop.error && <ErrorState title="It is still being followed" detail={errorText(stop.error)} />}
    </Panel>
  );
}

function Connect({ feed, instruments }: { feed: FeedStatusView; instruments: readonly Instrument[] }) {
  const [path, setPath] = useState(feed.path ?? "");
  const [instrument, setInstrument] = useState<string | null>(feed.instrument_id ?? null);
  const [zone, setZone] = useState<Zone>(feed.zone);
  const follow = useAction("feed.configure");
  const ready = path.trim() !== "" && instrument !== null;
  return (
    <Panel title="Follow a file">
      <form
        className={s.check}
        onSubmit={(e) => {
          e.preventDefault();
          if (ready) void follow.run({ enabled: true, path: path.trim(), instrument_id: instrument, zone }).then((r) => r && toast("Traddy follows the file now", "done"));
        }}
      >
        <Field label="Full path of the file" hint="On the computer Traddy runs on, for example C:\MetaTrader\MQL5\Files\gold.csv or /home/me/gold.csv.">
          <TextInput value={path} onChange={setPath} spellCheck={false} autoComplete="off" />
        </Field>
        <div className={s.fields}>
          <Field label="Instrument" hint={instruments.find((i) => i.id === instrument)?.name ?? "Which contract the prices belong to."}>
            <Select value={instrument} onChange={setInstrument} placeholder="Choose one" options={instruments.map((i) => ({ value: i.id, label: `${i.symbol}, ${KIND[i.kind]}` }))} />
          </Field>
          <Field label="Clock of the file" hint={zone === "broker_ny_close" ? ZONE_HINT : "The zone the times in the file are written in."}>
            <Select value={zone} onChange={setZone} options={ZONES.map((z) => ({ value: z, label: ZONE[z] }))} />
          </Field>
        </div>
        {follow.error && <ErrorState title="The file is not being followed" detail={errorText(follow.error)} />}
        <div className={s.flowActions}>
          <Button type="submit" variant="primary" busy={follow.busy} disabled={!ready}>
            Follow this file
          </Button>
        </div>
      </form>
    </Panel>
  );
}

const Setup = () => (
  <Panel title="How to write the file">
    <ol className={s.steps}>
      <li>Let a MetaTrader expert, a script or any other program open one text file and leave it in place.</li>
      <li>When a bar closes, add one line at the end. Never rewrite earlier lines.</li>
      <li>Write only finished bars, oldest first, all of the same length.</li>
    </ol>
    <CodeBlock title="Example file" code={SAMPLE} />
    <p className={s.note}>The columns may also be separated by semicolons or tabs. Programs inside MetaTrader may only write to its own MQL5\Files folder, so the file ends up there. Traddy reads the file and never writes to it, and no order goes back to MetaTrader.</p>
  </Panel>
);

/** A price file that another program keeps appending to. */
export function LiveTab({ instruments, zone }: { instruments: readonly Instrument[] | undefined; zone: string }) {
  const query = useQuery("feed.status", {}, { every: 2000 });
  const feed = query.data;
  const [again, setAgain] = useState(0);
  if (!feed || !instruments) return <Panel title="Live file" state={panelState({ ...query, data: instruments && feed }, { failed: "The state of the live file could not be read", lines: 6 })} />;
  if (!feed.available)
    return (
      <Panels columns="minmax(0, 1fr) minmax(0, 1fr)" fill>
        <Panel title="Not possible in the browser">
          <div className={s.feed}>
            <StatusWord word="Needs the local server" size="lg" reason={feed.message} />
          </div>
          <p>A web page may not open files on your computer by itself. The Traddy server can: it runs on your own machine, reads the file as it grows and keeps everything there. Everything else on this page works in the browser too.</p>
          <div className={s.flowActions}>
            <Button onClick={() => openWith("market", { tab: "data", action: "import" })}>Import a file once instead</Button>
          </div>
        </Panel>
        <Setup />
      </Panels>
    );
  return (
    <Panels columns="minmax(0, 1fr) minmax(0, 1fr)">
      {feed.enabled ? <Status feed={feed} zone={zone} onStopped={() => setAgain((n) => n + 1)} /> : <Connect key={again} feed={feed} instruments={instruments} />}
      <Setup />
      {feed.enabled && feed.dataset_id && !feed.session_id && (
        <Panel title="Trade it on paper" className={s.wide}>
          <SessionForm kind="live" onCreated={(id) => openWith("terminal", { sessionId: id })} />
        </Panel>
      )}
    </Panels>
  );
}
