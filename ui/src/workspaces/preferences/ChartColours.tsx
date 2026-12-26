import { useMemo, useState } from "react";
import { type Settings, useAction } from "@/api";
import { PriceChart } from "@/charts";
import { Button, Field, FileDrop, Panel, Row, Stack, Tag, TextArea, toast } from "@/kit";
import { readColours, SAMPLE, storedProfile } from "./colours";
import { Failure } from "./parts";
import s from "./preferences.module.css";
import { testPattern } from "./testBars";

const BARS = testPattern(140);

export function ChartColours({ settings }: { settings: Settings }) {
  const [text, setText] = useState("");
  const save = useAction("settings.set");
  const read = useMemo(() => readColours(text), [text]);
  const stored = settings.chart_profile || null;
  const saved = useMemo(() => storedProfile(stored), [stored]);
  const profile = read.kind === "good" ? read.profile : saved;

  const store = async (value: string, done: string) => {
    if (!(await save.run({ chart_profile: value }))) return;
    setText("");
    toast(done, "done");
  };

  return (
    <Panel
      title="Chart colours"
      tag={<Tag>{stored ? "Your colours" : "Built in"}</Tag>}
      actions={
        stored && (
          <Button size="sm" busy={save.busy} onClick={() => void store("", "Back to the built-in colours")}>
            Use the built-in colours
          </Button>
        )
      }
    >
      <div className={s.colours}>
        <Stack gap={3}>
          <p className={s.quiet}>
            Bring the candle, background and grid colours of the chart you already know. Paste its settings as JSON, or drop the file. Both flat names and nested objects work, with colours as hex or rgb.
          </p>
          <FileDrop label="Drop a JSON file, or choose one" accept={[".json", ".txt"]} maxBytes={1_000_000} onFiles={([f]) => f && setText(f.content)} />
          <Field label="Settings as JSON" error={read.kind === "bad" ? read.message : null}>
            <TextArea code rows={7} value={text} onChange={setText} placeholder={SAMPLE} />
          </Field>
          {read.kind === "good" && (
            <div role="status">
              <p>
                <b>{read.used.length === 1 ? "1 setting" : `${read.used.length} settings`} read.</b>{" "}
                {read.profile.provisional ? "No candle colour is among them, so the candles stay built in." : "The preview shows them now."}
              </p>
              {read.ignored.length > 0 && (
                <details className={s.details}>
                  <summary>{read.ignored.length === 1 ? "1 entry was left out" : `${read.ignored.length} entries were left out`}</summary>
                  <ul>
                    {read.ignored.slice(0, 40).map((x) => (
                      <li key={x.key}>
                        {x.key}: {x.reason.toLowerCase()}
                      </li>
                    ))}
                    {read.ignored.length > 40 && <li>and {read.ignored.length - 40} more</li>}
                  </ul>
                </details>
              )}
            </div>
          )}
          <Failure title="The colours were not saved" error={save.error} />
          {text && (
            <Row>
              <Button variant="primary" busy={save.busy} disabled={read.kind !== "good"} onClick={() => read.kind === "good" && void store(read.keep, "Chart colours saved")}>
                Save these colours
              </Button>
              <Button onClick={() => setText("")}>Clear</Button>
            </Row>
          )}
        </Stack>
        <figure className={s.preview}>
          <PriceChart label={read.kind === "good" ? "Preview, not saved" : "Preview"} bars={BARS} decimals={2} profile={profile} height={360} initialBars={90} />
          <figcaption className={s.quiet}>A test pattern drawn by Traddy. It is not a market.</figcaption>
        </figure>
      </div>
    </Panel>
  );
}
