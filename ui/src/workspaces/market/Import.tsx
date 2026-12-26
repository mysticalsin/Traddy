import { useId, useState } from "react";
import { useAction } from "@/api";
import type { ImportedDataset } from "@/api/types/ImportedDataset";
import type { ImportPreview } from "@/api/types/ImportPreview";
import type { Instrument } from "@/api/types/Instrument";
import type { Zone } from "@/api/types/Zone";
import { TF_LONG } from "@/desk/words";
import { Button, type DroppedFile, ErrorState, errorText, Field, FileDrop, KeyValue, NumberInput, Select, SkeletonLines, TextArea, TextInput } from "@/kit";
import { formatBytes, formatDateTime } from "@/lib/format";
import { Added } from "./Added";
import s from "./market.module.css";
import { FORMAT, KIND, suggestion, ZONE, ZONE_HINT, ZONES } from "./words";

type Clock = Zone | "fixed";

/** The form can be taller than the screen, so a refusal comes into view by itself. */
const show = (el: HTMLElement | null) => el?.scrollIntoView({ block: "center" });

function Sample({ preview: p }: { preview: ImportPreview }) {
  return (
    <div className={s.scroll} role="region" aria-label="First rows of the file" tabIndex={0}>
      <table className={`${s.sample} num`}>
        <thead>
          <tr>
            {p.columns.map((c, i) => (
              <th key={i} scope="col">
                {c}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {p.sample.slice(0, 6).map((row, i) => (
            <tr key={i}>
              {row.map((cell, j) => (
                <td key={j}>{cell}</td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/** Drop a file, check what was understood, import it, read its quality. */
export function Import({ instruments, zone, onClose, onOpen }: { instruments: readonly Instrument[]; zone: string; onClose: () => void; onOpen: (id: string) => void }) {
  const [file, setFile] = useState<DroppedFile<string>>();
  const [preview, setPreview] = useState<ImportPreview>();
  const [done, setDone] = useState<ImportedDataset>();
  const [name, setName] = useState("");
  const [instrument, setInstrument] = useState<string | null>(null);
  const [clock, setClock] = useState<Clock>("utc");
  const [hours, setHours] = useState<number | null>(0);
  const [note, setNote] = useState("");
  const look = useAction("data.preview", { quiet: true });
  const load = useAction("data.import");
  const title = useId();

  const reset = () => {
    setFile(undefined);
    setPreview(undefined);
    setDone(undefined);
    look.clear();
    load.clear();
  };
  const take = (f: DroppedFile<string>) => {
    reset();
    setFile(f);
    setName(f.name.replace(/\.[^.]+$/, ""));
    void look.run({ file_name: f.name, content: f.content }).then((p) => {
      if (!p) return;
      setPreview(p);
      setInstrument(suggestion(f.name, p.instrument_guesses));
      // MetaTrader writes its server's clock; anything else is most often written in UTC.
      setClock(p.format === "mt4" || p.format === "mt5" ? "broker_ny_close" : "utc");
    });
  };
  const ready = file && preview?.base_tf && instrument && name.trim() && (clock !== "fixed" || hours !== null);
  const submit = () => {
    if (!ready) return;
    void load
      .run({ name: name.trim(), instrument_id: instrument, content: file.content, file_name: file.name, zone: clock === "fixed" ? "utc" : clock, offset_min: clock === "fixed" ? Math.round((hours ?? 0) * 60) : null, license_note: note.trim() || null })
      .then((r) => r && setDone(r));
  };

  if (done) return <Added result={done} zone={zone} onOpen={onOpen} again="Import another file" onAgain={reset} />;

  const guesses = preview?.instrument_guesses ?? [];
  const order = [...instruments].sort((a, b) => (guesses.indexOf(a.id) + 1 || 99) - (guesses.indexOf(b.id) + 1 || 99));
  const chosen = instruments.find((i) => i.id === instrument);
  return (
    <section className={s.flow} aria-labelledby={title}>
      <header className={s.flowHead}>
        <h2 id={title}>{preview ? "Check what was understood" : "Import a price file"}</h2>
        <Button variant="quiet" onClick={onClose}>
          Cancel
        </Button>
      </header>
      {!preview && (
        <>
          <p className={s.lead}>A text file with one bar per row: time, open, high, low, close. Exports from MetaTrader 4 and 5 and from TradingView are recognised, and so are plain columns.</p>
          <FileDrop label="Drop a price file, or choose one" hint="CSV or text, up to 50 MB. The file is read by Traddy itself and sent nowhere else." accept={[".csv", ".txt", ".tsv"]} onFiles={(f) => f[0] && take(f[0])} />
          {look.busy && <SkeletonLines lines={4} />}
          {look.error && <ErrorState title={`${file?.name ?? "The file"} could not be read as prices`} detail={errorText(look.error)} />}
        </>
      )}
      {preview && file && (
        <form
          className={s.check}
          onSubmit={(e) => {
            e.preventDefault();
            submit();
          }}
        >
          <KeyValue
            columns={2}
            items={[
              { label: "File", value: `${file.name}, ${formatBytes(file.size)}` },
              { label: "Layout", value: `${FORMAT[preview.format]}, split by ${preview.delimiter}` },
              { label: "Bar length", value: preview.base_tf ? TF_LONG[preview.base_tf] : "Not recognised" },
              { label: "First row", value: preview.first == null ? "Not readable" : `${formatDateTime(preview.first, "UTC").replace(/ (GMT|UTC).*$/, "")}, as written` },
            ]}
          />
          <Sample preview={preview} />
          {preview.warnings.length > 0 && (
            <ul className={s.plain}>
              {preview.warnings.map((w) => (
                <li key={w}>{w}</li>
              ))}
            </ul>
          )}
          <div className={s.fields}>
            <Field label="Instrument" hint={chosen ? `${chosen.name}. ${chosen.id === suggestion(file.name, guesses) ? "Suggested by the name of the file and its prices." : "Chosen by you."}` : "Which contract these prices belong to."} error={guesses.length === 0 && !chosen ? "Nothing fits these prices. Choose the instrument yourself." : null}>
              <Select value={instrument} onChange={setInstrument} placeholder="Choose one" options={order.map((i) => ({ value: i.id, label: `${i.symbol}, ${KIND[i.kind]}${guesses.includes(i.id) ? ", fits" : ""}` }))} />
            </Field>
            <Field label="Clock of the file" hint={clock === "broker_ny_close" ? ZONE_HINT : "The zone the times in the file are written in. A wrong one shifts every session."}>
              <Select<Clock> value={clock} onChange={setClock} options={[...ZONES.map((z) => ({ value: z as Clock, label: ZONE[z] })), { value: "fixed" as Clock, label: "A fixed offset from UTC" }]} />
            </Field>
            {clock === "fixed" && (
              <Field label="Hours ahead of UTC" hint="Negative when behind. This ignores summer time.">
                <NumberInput value={hours} onChange={setHours} step={0.5} min={-14} max={14} suffix="h" />
              </Field>
            )}
            <Field label="Name">
              <TextInput value={name} onChange={setName} maxLength={120} />
            </Field>
            <Field label="Licence note" optional hint="Where the prices come from and what you may do with them.">
              <TextArea value={note} onChange={setNote} rows={2} maxLength={1000} />
            </Field>
          </div>
          {!preview.base_tf && <p className={s.loss}>The bar length was not recognised, so this file cannot be imported as it is.</p>}
          {load.error && (
            <div ref={show}>
              <ErrorState title="Nothing was imported" detail={errorText(load.error)} />
            </div>
          )}
          <div className={s.flowActions}>
            <Button type="submit" variant="primary" busy={load.busy} disabled={!ready}>
              {load.busy ? "Importing" : "Import"}
            </Button>
            <Button variant="quiet" onClick={reset}>
              Choose another file
            </Button>
          </div>
        </form>
      )}
    </section>
  );
}
