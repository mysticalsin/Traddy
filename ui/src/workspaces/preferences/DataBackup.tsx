import { useState } from "react";
import { type Backup, type RestoreResult, type SampleLoaded, useAction, useQuery } from "@/api";
import { Button, ConfirmDialog, CopyButton, Dialog, Field, FileDrop, KeyValue, Panel, panelState, ProvenanceTag, TextInput, toast } from "@/kit";
import { formatBytes, formatDate, formatDateTime, formatQuantity, MISSING, msToZonedInput } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useDisplayZone } from "@/shell/status";
import { type BackupSummary, readBackup } from "./backupFile";
import { dropDrafts } from "./draft";
import { Failure, Lead } from "./parts";
import s from "./preferences.module.css";
import { SaveDialog } from "./SaveDialog";

/** A backup comes back in one request of at most 320 MB, in which every quote takes two characters. */
const MOST = 256 * 1024 * 1024;

const count = (n: number, one: string, many = `${one}s`) => `${formatQuantity(n)} ${n === 1 ? one : many}`;

function BackUp() {
  const zone = useDisplayZone();
  const run = useAction("system.backup", { quiet: true });
  const [made, setMade] = useState<Backup & { size: number }>();
  const [open, setOpen] = useState(false);
  return (
    <Panel title="Back up">
      <p className={s.prose}>Writes everything into one file: settings, limits, market data, trades, strategies, notes, documents and the audit log. Keep it somewhere private, because it holds your journal in plain text.</p>
      <Button
        busy={run.busy}
        onClick={async () => {
          const b = await run.run({});
          if (!b) return;
          setMade({ ...b, size: new Blob([b.json]).size });
          setOpen(true);
        }}
      >
        Make a backup
      </Button>
      <Failure title="The backup was not made" error={run.error} />
      {made && (
        <div className={s.result} role="status">
          <KeyValue
            items={[
              { label: "Made", value: formatDateTime(made.created_at, zone, true) },
              { label: "Holds", value: `${formatQuantity(made.items)} items, ${formatBytes(made.size)}` },
              {
                label: "Fingerprint",
                value: (
                  <span className={s.hashRow}>
                    <span className={s.hash}>{made.sha256}</span>
                    <CopyButton text={made.sha256} label="Copy the SHA-256" />
                  </span>
                ),
              },
            ]}
          />
          <p className={s.quiet}>This is the SHA-256 of the content. Traddy checks it when you restore, so a damaged file is refused.</p>
          {made.size > MOST && (
            <p className={s.failure} role="alert">
              <b>This file is too large to be restored here.</b> The limit is {formatBytes(MOST)}. Delete market data or screenshots you no longer need, then make another backup.
            </p>
          )}
          <Button size="sm" onClick={() => setOpen(true)}>
            Save the file again
          </Button>
        </div>
      )}
      {made && open && <SaveDialog onClose={() => setOpen(false)} title={`Backup of ${formatQuantity(made.items)} items`} filename={`traddy-backup-${msToZonedInput(made.created_at, zone).slice(0, 10)}.json`} mime="application/json" text={made.json} />}
    </Panel>
  );
}

function Restore() {
  const zone = useDisplayZone();
  const status = useQuery("system.status", {});
  const run = useAction("system.restore");
  const [file, setFile] = useState<{ name: string; text: string; read: ReturnType<typeof readBackup> }>();
  const [asking, setAsking] = useState(false);
  const [done, setDone] = useState<RestoreResult>();
  const summary: BackupSummary | null = file && "summary" in file.read ? file.read.summary : null;
  const now = status.data;
  return (
    <Panel title="Restore">
      <p className={s.prose}>Puts everything back to the moment a backup was made. What is here now is replaced, not merged.</p>
      <FileDrop
        label="Drop a backup file, or choose one"
        accept={[".json"]}
        maxBytes={MOST}
        onFiles={([f]) => {
          if (!f) return;
          run.clear();
          setDone(undefined);
          setFile({ name: f.name, text: f.content, read: readBackup(f.content) });
        }}
      />
      {file && "problem" in file.read && (
        <p className={s.failure} role="alert">
          <b>{file.name} cannot be restored.</b> {file.read.problem}
        </p>
      )}
      {file && summary && (
        <div className={s.result}>
          <KeyValue
            items={[
              { label: "Made", value: summary.createdAt === null ? "Not stated in the file" : formatDateTime(summary.createdAt, zone) },
              { label: "Holds", value: `${count(summary.markets, "market")}, ${count(summary.trades, "trade")}, ${count(summary.audit, "audit entry", "audit entries")}` },
              { label: "Size", value: formatBytes(summary.size) },
              ...(summary.version ? [{ label: "Made by", value: `Traddy ${summary.version}` }] : []),
            ]}
          />
          <Button onClick={() => setAsking(true)}>Restore this backup</Button>
        </div>
      )}
      <Failure title="Nothing was replaced" error={run.error} />
      {done && (
        <div className={s.result} role="status">
          <p>
            <b>Restored {formatQuantity(done.items)} items.</b> {done.notes.join(" ")}
          </p>
        </div>
      )}
      <ConfirmDialog
        open={asking}
        onClose={() => setAsking(false)}
        danger
        busy={run.busy}
        title="Replace everything with this backup?"
        confirmLabel="Replace everything"
        onConfirm={async () => {
          if (!file) return;
          const r = await run.run({ json: file.text });
          setAsking(false);
          if (!r) return;
          dropDrafts();
          setFile(undefined);
          setDone(r);
        }}
      >
        <p>
          {now ? `What is here now will be gone: ${count(now.datasets, "market")}, ${count(now.trades, "trade")}, ${count(now.audit_events, "audit entry", "audit entries")} and every setting.` : "Everything here now will be gone."}{" "}
          Make a backup first if you may want them again.
        </p>
      </ConfirmDialog>
    </Panel>
  );
}

function Samples() {
  const run = useAction("system.load_sample");
  const [done, setDone] = useState<SampleLoaded>();
  return (
    <Panel title="Sample markets">
      <p className={s.prose}>Generates five made-up markets and a made-up news calendar on this computer, to try every part of Traddy without data of your own. They are marked Synthetic wherever they appear and say nothing about real prices.</p>
      <Button
        busy={run.busy}
        onClick={async () => {
          const r = await run.run({});
          if (r) setDone(r);
        }}
      >
        Load sample markets
      </Button>
      <Failure title="The sample markets were not loaded" error={run.error} />
      {done && (
        <div className={s.result} role="status">
          <p>
            <b>
              {formatQuantity(done.datasets.length)} markets and {formatQuantity(done.events)} news events are ready.
            </b>{" "}
            {done.notes.join(" ")}
          </p>
          <ul className={s.samples}>
            {done.datasets.map((d) => (
              <li key={d.id}>
                <span>{d.name}</span>
                <ProvenanceTag kind={d.provenance} />
                <span className="num">
                  {formatQuantity(d.bars)} bars, {formatDate(d.from)} to {formatDate(d.to)}
                </span>
              </li>
            ))}
          </ul>
          <Button size="sm" onClick={() => openWith("market", { tab: "data" })}>
            Open the market data
          </Button>
        </div>
      )}
    </Panel>
  );
}

const WORD = "ERASE";

function Erase() {
  const run = useAction("system.erase");
  const [open, setOpen] = useState(false);
  const [typed, setTyped] = useState("");
  const close = () => {
    setOpen(false);
    setTyped("");
    run.clear();
  };
  const erase = async () => {
    if (typed.trim() !== WORD || run.busy || !(await run.run({ confirm: WORD }))) return;
    dropDrafts();
    close();
    toast("Everything was erased. Traddy is as it was on the first day.", "done");
  };
  return (
    <Panel title="Erase everything">
      <p className={s.prose}>Deletes your markets, trades, strategies, documents, limits, settings and the audit log. A backup is the only way back.</p>
      <Button variant="danger" onClick={() => setOpen(true)}>
        Erase everything
      </Button>
      <Dialog
        open={open}
        onClose={close}
        title="Erase everything?"
        footer={
          <>
            <Button onClick={close}>Keep my data</Button>
            <Button variant="danger" busy={run.busy} disabled={typed.trim() !== WORD} onClick={() => void erase()}>
              Erase everything
            </Button>
          </>
        }
      >
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void erase();
          }}
        >
          <p className={s.prose}>This cannot be undone. Nothing is kept, not even the audit log.</p>
          <Field label={`Type ${WORD} to confirm`} hint="In capitals, exactly as written.">
            <TextInput data-autofocus value={typed} onChange={setTyped} autoComplete="off" spellCheck={false} />
          </Field>
          <Failure title="Nothing was erased" error={run.error} />
        </form>
      </Dialog>
    </Panel>
  );
}

export function DataBackup() {
  const status = useQuery("system.status", {});
  const d = status.data;
  const browser = d?.host === "browser";
  return (
    <>
      <Lead
        section="Data and backup"
        word={!d ? (status.error ? "Storage is not known" : "Checking storage") : d.storage_ok ? (browser ? "Saved in this browser" : "Saved on this computer") : "Changes are not being saved"}
        tone={d && !d.storage_ok ? "warn" : undefined}
        reason={
          browser
            ? "This version keeps its data in this browser only. Clearing the browser's site data deletes it, and another browser does not see it, so make backups."
            : "Your data stays in a folder on this computer. Traddy has no account and no cloud copy, so a backup is up to you."
        }
      />
      <div className={s.panels}>
        <Panel title="What is stored" state={panelState(status, { failed: "The storage state could not be read" })}>
          {d && (
            <KeyValue
              columns={2}
              items={[
                { label: "State", value: d.storage_ok ? "Saving works" : <span className={s.warn}>Not saving</span> },
                { label: "Where", value: d.storage_note || MISSING },
                { label: "Markets", value: formatQuantity(d.datasets) },
                { label: "Trades", value: formatQuantity(d.trades) },
                { label: "Audit entries", value: formatQuantity(d.audit_events) },
                { label: "Audit chain", value: d.audit_ok ? "Intact" : <span className={s.danger}>Broken</span> },
              ]}
            />
          )}
        </Panel>
        <div className={s.pair}>
          <BackUp />
          <Restore />
        </div>
        <div className={s.pair}>
          <Samples />
          <Erase />
        </div>
      </div>
    </>
  );
}
