import { useState } from "react";
import { useAction } from "@/api";
import type { ImportedDataset } from "@/api/types/ImportedDataset";
import type { Instrument } from "@/api/types/Instrument";
import { Button, ErrorState, errorText, Field, NumberInput, ProvenanceTag, Select, Slider, TextInput } from "@/kit";
import { Added } from "./Added";
import s from "./market.module.css";
import { KIND } from "./words";

const anySeed = () => crypto.getRandomValues(new Uint32Array(1))[0]! % 1_000_000;

/** Makes a synthetic market. The seed decides everything, so it stays on screen. */
export function Generate({ instruments, zone, onClose, onOpen }: { instruments: readonly Instrument[]; zone: string; onClose: () => void; onOpen: (id: string) => void }) {
  const [instrument, setInstrument] = useState<string | null>((instruments.find((i) => i.id === "XAUUSD") ?? instruments[0])?.id ?? null);
  const [seed, setSeed] = useState<number | null>(anySeed);
  const [days, setDays] = useState(40);
  const [name, setName] = useState("");
  const [done, setDone] = useState<ImportedDataset>();
  const make = useAction("data.generate");
  if (done)
    return (
      <Added
        result={done}
        zone={zone}
        onOpen={onOpen}
        again="Generate another"
        onAgain={() => {
          setDone(undefined);
          setSeed(anySeed());
        }}
      />
    );
  const ready = instrument !== null && seed !== null;
  return (
    <section className={s.flow} aria-labelledby="generate-title">
      <header className={s.flowHead}>
        <h2 id="generate-title">Generate a market</h2>
        <ProvenanceTag kind="synthetic" />
        <Button variant="quiet" onClick={onClose}>
          Cancel
        </Button>
      </header>
      <p className={s.lead}>Invented prices with sessions, gaps between days and waves whose true position is known. Good for practice and for testing the engine. They say nothing about a real market.</p>
      <form
        className={s.check}
        onSubmit={(e) => {
          e.preventDefault();
          if (ready) void make.run({ instrument_id: instrument, seed, days, name: name.trim() || null }).then((r) => r && setDone(r));
        }}
      >
        <div className={s.fields}>
          <Field label="Instrument" hint={`${instruments.find((i) => i.id === instrument)?.name ?? ""}. Sets the prices, the tick and the hours.`}>
            <Select value={instrument} onChange={setInstrument} options={instruments.map((i) => ({ value: i.id, label: `${i.symbol}, ${KIND[i.kind]}` }))} />
          </Field>
          <Field label="Trading days">
            <Slider value={days} onChange={setDays} min={5} max={260} step={5} format={(d) => `${d} days`} />
          </Field>
          <Field label="Seed" hint="The same seed makes exactly the same market again.">
            <NumberInput value={seed} onChange={setSeed} min={0} max={4_294_967_295} />
          </Field>
          <Field label="Name" optional hint="Left empty, Traddy names it after the instrument and the seed.">
            <TextInput value={name} onChange={setName} maxLength={120} />
          </Field>
        </div>
        {make.error && <ErrorState title="It was not generated" detail={errorText(make.error)} />}
        <div className={s.flowActions}>
          <Button type="submit" variant="primary" busy={make.busy} disabled={!ready}>
            {make.busy ? "Generating" : "Generate"}
          </Button>
          <Button variant="quiet" onClick={() => setSeed(anySeed())}>
            Pick another seed
          </Button>
        </div>
      </form>
    </section>
  );
}
