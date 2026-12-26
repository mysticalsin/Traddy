import { useState } from "react";
import { useAction, useQuery } from "@/api";
import type { ImportSummary } from "@/api/types/ImportSummary";
import type { Zone } from "@/api/types/Zone";
import { Button, Dialog, errorText, Field, FileDrop, NumberInput, Select, SkeletonLines, TextInput, toast } from "@/kit";
import { formatDateTime, formatTime, zoneName } from "@/lib/format";
import { exampleInstant, shortWhen, ZONES } from "./model";
import s from "./news.module.css";
import { Failure, ImportResult, StepRail } from "./parts";

type Clock = Zone | "fixed";
const DAY = 86_400_000;

/** The third step: the trader compares a few releases with a page they trust, because only they can. */
function TimeCheck({ source, zone, onWrong, onRight }: { source: string; zone: string; onWrong: () => void; onRight: (at: number) => void }) {
  const [now] = useState(Date.now);
  const near = useQuery("news.calendar", { from: now - 45 * DAY, to: now + 45 * DAY });
  const all = useQuery("news.calendar", { limit: 400 }, { enabled: near.data !== undefined && !near.data.events.some((e) => e.source === source) });
  const mine = [...(near.data?.events ?? []), ...(all.data?.events ?? [])].filter((e) => e.source === source);
  const rated = mine.filter((e) => e.impact === "high");
  const show = (rated.length >= 3 ? rated : mine)
    .sort((a, b) => Math.abs(a.at - now) - Math.abs(b.at - now))
    .slice(0, 5)
    .sort((a, b) => a.at - b.at);
  if (near.error) return <Failure error={near.error} />;
  if (near.loading || all.loading) return <SkeletonLines lines={5} />;
  if (show.length === 0) return <p className={s.quiet}>Every row was already known from another source, so there is no time to check.</p>;
  return (
    <section className={s.check}>
      <h3>Compare these times with a page you trust</h3>
      <table className={s.plain}>
        <thead>
          <tr>
            <th scope="col">Release</th>
            <th scope="col">Your time</th>
            <th scope="col">UTC</th>
          </tr>
        </thead>
        <tbody>
          {show.map((e) => (
            <tr key={e.id}>
              <td>
                {e.currency} {e.title}
              </td>
              <td className="num">{shortWhen(e.at, zone)}</td>
              <td className="num">{formatTime(e.at)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className={s.actions}>
        <Button onClick={onWrong}>Times are wrong</Button>
        <Button variant="primary" onClick={() => onRight(show[0]?.at ?? now)}>
          Times are right, show the calendar
        </Button>
      </div>
    </section>
  );
}

function Steps({ zone, known, onShow }: { zone: string; known: readonly string[]; onShow: (at: number) => void }) {
  const [step, setStep] = useState(0);
  const [file, setFile] = useState<{ name: string; content: string } | null>(null);
  const [source, setSource] = useState("");
  const [url, setUrl] = useState("");
  const [clock, setClock] = useState<Clock | null>(null);
  const [hours, setHours] = useState<number | null>(null);
  const [done, setDone] = useState<ImportSummary | null>(null);
  const [wasKnown, setWasKnown] = useState(false);
  const importing = useAction("news.import");
  const removing = useAction("news.remove_source");

  const offset = clock === "fixed" ? (hours === null ? null : Math.round(hours * 60)) : null;
  const ready = clock !== null && (clock !== "fixed" || offset !== null);
  const example = ready ? exampleInstant(Date.now(), clock === "fixed" ? "utc" : clock, offset) : null;
  const badUrl = url.trim() !== "" && !/^https?:\/\/\S+$/.test(url.trim());

  const send = async () => {
    if (!file || !ready) return;
    const name = source.trim();
    setWasKnown(known.includes(name));
    const summary = await importing.run({
      content: file.content,
      file_name: file.name,
      source: name,
      source_url: url.trim() || null,
      zone: clock === "fixed" ? "utc" : clock,
      offset_min: offset,
    });
    if (!summary) return;
    setDone(summary);
    setStep(2);
  };
  const redo = async () => {
    if (!(await removing.run({ source: source.trim() }))) return;
    toast("That import was taken back. Choose the clock again.");
    setDone(null);
    setStep(1);
  };

  return (
    <div className={s.wizard}>
      <StepRail steps={["Choose the file", "Say which clock it uses", "Check the times"]} at={step} />

      {step === 0 && (
        <>
          <FileDrop
            label="Drop a calendar CSV, or choose a file"
            hint="It needs a header row with date, time, currency and event. Impact, actual, forecast and previous are read when they are there."
            accept={[".csv", ".txt", ".tsv"]}
            onFiles={([f]) => {
              if (!f) return;
              setFile(f);
              if (!source) setSource(f.name.replace(/\.[^.]+$/, ""));
            }}
          />
          {file && (
            <>
              <pre className={s.raw} tabIndex={0} role="region" aria-label="First lines of the file">
                {file.content.split(/\r?\n/).slice(0, 5).join("\n")}
              </pre>
              <Field label="Name of this source" hint="Shown beside every release, and used to remove it again.">
                <TextInput value={source} onChange={setSource} />
              </Field>
              <Field label="Page it came from" optional error={badUrl ? "Write the whole address, starting with https://" : null}>
                <TextInput value={url} onChange={setUrl} placeholder="https://" inputMode="url" />
              </Field>
            </>
          )}
          <div className={s.actions}>
            <Button variant="primary" disabled={!file || !source.trim() || badUrl} onClick={() => setStep(1)}>
              Next: the clock
            </Button>
          </div>
        </>
      )}

      {step === 1 && (
        <>
          <Field label="The times in this file are written in" hint="Look at one release you know. US payrolls, for example, come out at 08:30 New York time.">
            <Select<Clock> value={clock} onChange={setClock} placeholder="Choose a clock" options={[...ZONES, { value: "fixed", label: "A fixed distance from UTC" }]} />
          </Field>
          {clock === "fixed" && (
            <Field label="Hours ahead of UTC" hint="Negative when behind. It stays the same all year, without summer time.">
              <NumberInput value={hours} onChange={setHours} min={-14} max={14} step={0.25} suffix="h" />
            </Field>
          )}
          {example !== null && (
            <p className={s.example}>
              A row that says <b className="num">08:30</b> means <b className="num">{shortWhen(example, zone)}</b> on your clock ({zoneName(zone, example)}), which is <span className="num">{formatDateTime(example)}</span>. A row that carries its own offset
              keeps it.
            </p>
          )}
          <Failure error={importing.error} />
          <div className={s.actions}>
            <Button onClick={() => setStep(0)}>Back</Button>
            <Button variant="primary" busy={importing.busy} disabled={!ready} onClick={send}>
              {importing.busy ? "Reading the file" : "Import releases"}
            </Button>
          </div>
        </>
      )}

      {step === 2 && done && (
        <>
          <ImportResult summary={done} noun="Releases" />
          {wasKnown ? (
            <>
              <p className={s.quiet}>This source was already in the calendar, so its releases were brought up to date. Values that changed are kept as dated revisions.</p>
              <div className={s.actions}>
                <Button variant="primary" onClick={() => onShow(Date.now())}>
                  Show the calendar
                </Button>
              </div>
            </>
          ) : (
            <TimeCheck source={source.trim()} zone={zone} onRight={onShow} onWrong={redo} />
          )}
          {removing.error && <Failure error={errorText(removing.error)} />}
        </>
      )}
    </div>
  );
}

/** Import in three steps. The clock is asked for and then checked, because a calendar an hour off is worse than none. */
export function ImportCalendar({ open, zone, onClose, onShow }: { open: boolean; zone: string; onClose: () => void; onShow: (at: number) => void }) {
  const calendar = useQuery("news.calendar", { limit: 1 }, { enabled: open });
  return (
    <Dialog open={open} onClose={onClose} title="Import a calendar" width={620}>
      <Steps zone={zone} known={calendar.data?.sources ?? []} onShow={onShow} />
    </Dialog>
  );
}
