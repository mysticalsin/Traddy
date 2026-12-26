import { type Settings, type Theme, useAction } from "@/api";
import { Button, Field, KeyValue, Panel, Row, Segmented, TextInput, toast } from "@/kit";
import { formatDateTime, formatMoney, formatPercent, formatPrice, formatQuantity, formatR, formatTime } from "@/lib/format";
import { useNow } from "@/lib/hooks";
import { setTheme, themeChoice, useTheme } from "@/lib/theme";
import { ChartColours } from "./ChartColours";
import { useDraft } from "./draft";
import { Failure, Lead } from "./parts";
import s from "./preferences.module.css";
import { ZonePicker } from "./ZonePicker";
import { cityOf, utcOffset } from "./zones";

/** The name written beside a review of a rule card. */
function ReviewerName({ settings }: { settings: Settings }) {
  const { value, edit, discard } = useDraft("name", { reviewer_name: settings.reviewer_name });
  const save = useAction("settings.set");
  const changed = value.reviewer_name.trim() !== settings.reviewer_name;
  return (
    <Panel title="Your name">
      <form
        className={s.nameForm}
        onSubmit={async (e) => {
          e.preventDefault();
          if (!changed || !(await save.run({ reviewer_name: value.reviewer_name.trim() }))) return;
          discard();
          toast("Name saved", "done");
        }}
      >
        <Field label="Name for reviews" optional hint="Written beside your verdict when you review a rule card. It stays with your data and is never sent anywhere.">
          <Row>
            <TextInput value={value.reviewer_name} onChange={(t) => edit({ reviewer_name: t })} maxLength={80} autoComplete="off" />
            <Button type="submit" busy={save.busy} disabled={!changed}>
              Save name
            </Button>
          </Row>
        </Field>
        <Failure title="The name was not saved" error={save.error} />
      </form>
    </Panel>
  );
}

export function Display({ settings }: { settings: Settings }) {
  useTheme(); // redraws this page when the theme is switched from the top bar
  const now = useNow(1000);
  const theme = useAction("settings.set");
  const zone = useAction("settings.set");
  const shown = settings.display_zone || Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";

  return (
    <>
      <Lead
        section="Display"
        word={`${formatTime(now, shown)} in ${cityOf(shown)}`}
        reason={`Times everywhere are shown in this zone, ${utcOffset(shown, now)}. Traddy stores every time in UTC, so changing the zone never changes a result.`}
      />
      <div className={s.panels}>
        <div className={s.pair}>
          <Panel title="Time zone">
            <ZonePicker
              value={settings.display_zone}
              onChange={async (z) => {
                if (await zone.run({ display_zone: z })) toast(z ? `Times are now shown in ${cityOf(z)} time` : "Times now follow this computer", "done");
              }}
            />
            <Failure title="The time zone was not changed" error={zone.error} />
          </Panel>
          <Panel title="Theme and figures">
            <Field label="Theme" hint="Applies at once, here and in your saved settings.">
              <Segmented<Theme>
                value={themeChoice()}
                onChange={(t) => {
                  setTheme(t);
                  void theme.run({ theme: t });
                }}
                options={[
                  { value: "dark", label: "Dark" },
                  { value: "light", label: "Light" },
                  { value: "system", label: "Follow the computer" },
                ]}
              />
            </Field>
            <Failure title="The theme changed here but was not saved" error={theme.error} />
            <h3 className={s.subhead}>How figures are written</h3>
            <KeyValue
              items={[
                { label: "Price", value: formatPrice(1234.5, 2) },
                { label: "Gain", value: formatMoney(1_250_000_000, { plus: true }) },
                { label: "Loss, always with its sign", value: <span className={s.danger}>{formatMoney(-1_250_000_000)}</span> },
                { label: "Result against the risk taken", value: `${formatR(1.8)}, ${formatR(-1)}` },
                { label: "Share", value: formatPercent(0.0525) },
                { label: "Quantity", value: formatQuantity(12500) },
                { label: "Missing, never shown as zero", value: formatMoney(null) },
                { label: "Time", value: formatDateTime(now, shown, true) },
              ]}
            />
            <p className={s.fine}>Examples of the format, not market figures.</p>
          </Panel>
        </div>
        <ChartColours settings={settings} />
        <ReviewerName settings={settings} />
      </div>
    </>
  );
}
