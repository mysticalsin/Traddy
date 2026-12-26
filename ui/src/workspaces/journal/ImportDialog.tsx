import { useState } from "react";
import { useAction } from "@/api";
import type { ImportSummary } from "@/api/types/ImportSummary";
import type { Zone } from "@/api/types/Zone";
import { Button, Dialog, errorText, Field, FileDrop, NumberInput, Select, TextArea } from "@/kit";
import { cx } from "@/lib/cx";
import s from "./ImportDialog.module.css";
import { EVERYTHING } from "./model";
import { useJournal } from "./shared";
import { trades } from "./words";

const ZONES: Record<Zone, string> = {
  broker_ny_close: "MetaTrader server time (day ends at 17:00 New York)",
  utc: "UTC",
  new_york: "New York",
  chicago: "Chicago",
  london: "London",
  tokyo: "Tokyo",
  sydney: "Sydney",
};
const STEPS = ["Statement", "Times and account", "Result"];

/** A broker statement in three steps. Nothing is written before the last one, and importing twice adds nothing twice. */
export function ImportDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  // Mounted only while open, so every import starts from the beginning.
  return open ? <Flow onClose={onClose} /> : null;
}

function Flow({ onClose }: { onClose: () => void }) {
  const { accounts, showTrades } = useJournal();
  const [step, setStep] = useState(0);
  const [file, setFile] = useState<{ name: string; content: string } | null>(null);
  const [pasting, setPasting] = useState(false);
  const [zone, setZone] = useState<Zone | "fixed">("broker_ny_close");
  const [hours, setHours] = useState<number | null>(0);
  const [account, setAccount] = useState("");
  const [result, setResult] = useState<ImportSummary | null>(null);
  const run = useAction("journal.import");

  const lines = file ? file.content.split(/\r?\n/).filter((l) => l.trim() !== "") : [];
  const start = async () => {
    if (!file) return;
    const summary = await run.run({
      content: file.content,
      file_name: file.name,
      account_id: account || null,
      zone: zone === "fixed" ? "utc" : zone,
      offset_min: zone === "fixed" ? Math.round((hours ?? 0) * 60) : null,
    });
    if (!summary) return;
    setResult(summary);
    setStep(2);
  };

  return (
    <Dialog
      open
      onClose={onClose}
      width={640}
      title="Import a broker statement"
      footer={
        step === 0 ? (
          <>
            <Button onClick={onClose}>Cancel</Button>
            <Button variant="primary" disabled={lines.length === 0} onClick={() => setStep(1)}>
              Continue
            </Button>
          </>
        ) : step === 1 ? (
          <>
            <Button onClick={() => (run.clear(), setStep(0))}>Back</Button>
            <Button variant="primary" busy={run.busy} disabled={zone === "fixed" && hours === null} onClick={() => void start()}>
              Import trades
            </Button>
          </>
        ) : (
          <>
            <Button onClick={() => setStep(1)}>Change settings and import again</Button>
            <Button
              variant="primary"
              onClick={() => {
                if (result && result.imported + result.duplicates > 0) showTrades({ ...EVERYTHING, sources: ["reported"] });
                onClose();
              }}
            >
              {result && result.imported + result.duplicates > 0 ? "Show reported trades" : "Close"}
            </Button>
          </>
        )
      }
    >
      <ol className={s.steps} aria-label="Steps">
        {STEPS.map((name, i) => (
          <li key={name} aria-current={i === step ? "step" : undefined} data-done={i < step || undefined}>
            {name}
          </li>
        ))}
      </ol>
      {step === 0 && (
        <div className={s.stack}>
          <p className={s.dim}>
            Closed trades from MetaTrader 4 or 5, TradingView's list of trades, or any CSV with open and close times, symbol, side, quantity, prices and profit. The file is read on this machine and goes nowhere else. Account numbers and names in it are
            not kept.
          </p>
          {pasting ? (
            <Field label="Statement text" hint="Include the line that names the columns.">
              <TextArea code rows={8} data-autofocus value={file?.content ?? ""} onChange={(content) => setFile({ name: "Pasted statement", content })} />
            </Field>
          ) : (
            <FileDrop label="Drop the statement here, or choose a file" hint="CSV or text, as exported by the platform" accept={[".csv", ".txt", ".tsv"]} onFiles={([f]) => f && setFile({ name: f.name, content: f.content })} />
          )}
          <button type="button" className={s.link} onClick={() => setPasting((p) => !p)}>
            {pasting ? "Choose a file instead" : "Paste the text instead"}
          </button>
          {file && !pasting && lines.length > 0 && (
            <figure>
              <figcaption className={s.dim}>
                {file.name}, {lines.length.toLocaleString("en-US")} lines. It begins like this:
              </figcaption>
              <pre className={s.preview} tabIndex={0} aria-label="First lines of the file">
                {lines.slice(0, 5).join("\n")}
              </pre>
            </figure>
          )}
          {file && !pasting && lines.length === 0 && (
            <p className={s.loss} role="alert">
              {file.name} is empty. Export the account history again and choose that file.
            </p>
          )}
        </div>
      )}
      {step === 1 && (
        <div className={s.stack}>
          <Field label="Times in the file are in" hint="Session, news and weekday figures depend on this. A close in the future is refused, which usually means the wrong zone.">
            <Select value={zone} onChange={setZone} options={[...(Object.keys(ZONES) as Zone[]).map((z) => ({ value: z as Zone | "fixed", label: ZONES[z] })), { value: "fixed", label: "A fixed number of hours from UTC" }]} />
          </Field>
          {zone === "fixed" && (
            <Field label="Hours ahead of UTC" hint="Use a minus sign for behind. Half hours are allowed.">
              <NumberInput value={hours} onChange={setHours} step={0.5} min={-14} max={14} suffix="hours" />
            </Field>
          )}
          <Field label="Account" optional hint={accounts.length > 0 ? "Trades count for this account's figures." : "No funded account is set up. The trades are imported without one."}>
            <Select value={account} onChange={setAccount} disabled={accounts.length === 0} options={[{ value: "", label: "No account" }, ...accounts.map((a) => ({ value: a.id, label: a.alias }))]} />
          </Field>
          {run.error && (
            <p className={s.loss} role="alert">
              Nothing was imported. {errorText(run.error)}
            </p>
          )}
        </div>
      )}
      {step === 2 && result && <Result r={result} />}
    </Dialog>
  );
}

function Result({ r }: { r: ImportSummary }) {
  return (
    <div className={s.stack} role="status">
      <p className={s.word}>{r.imported > 0 ? `${trades(r.imported)} imported` : r.duplicates > 0 ? "Nothing new in this file" : "No trade could be imported"}</p>
      <ul className={s.facts}>
        {r.duplicates > 0 && (
          <li>
            {trades(r.duplicates)} {r.duplicates === 1 ? "was" : "were"} already in the journal and {r.duplicates === 1 ? "was" : "were"} left as {r.duplicates === 1 ? "it is" : "they are"}, with {r.duplicates === 1 ? "its" : "their"} notes.
          </li>
        )}
        {r.skipped > 0 && (
          <li>
            {r.skipped} {r.skipped === 1 ? "row is" : "rows are"} not a trade, for example a deposit or an open position, and {r.skipped === 1 ? "was" : "were"} passed over.
          </li>
        )}
        {r.notes.map((n) => (
          <li key={n}>{n}</li>
        ))}
        {r.imported > 0 && <li>These trades are marked Reported: the figures are the broker's and are not checked here.</li>}
      </ul>
      {r.errors.length > 0 && (
        <div>
          <h3 className={s.loss}>
            {r.errors.length} {r.errors.length === 1 ? "row was" : "rows were"} not read
          </h3>
          <p className={s.dim}>Fix {r.errors.length === 1 ? "it" : "them"} in the file and import it again. What is already here is not added twice.</p>
          <div className={s.errors} tabIndex={0} role="region" aria-label="Rows that were not read">
            <table>
              <thead>
                <tr>
                  <th scope="col">Line</th>
                  <th scope="col">What is wrong</th>
                </tr>
              </thead>
              <tbody>
                {r.errors.map((e, i) => (
                  <tr key={i}>
                    <td className={cx("num")}>{e.line}</td>
                    <td>{e.message}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        </div>
      )}
    </div>
  );
}
