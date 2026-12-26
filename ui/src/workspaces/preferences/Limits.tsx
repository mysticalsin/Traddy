import { type Instrument, type RiskLimits, type Settings, useAction, useQuery } from "@/api";
import { Button, Checkbox, NumberInput, Panel, panelState, toast } from "@/kit";
import { formatPercent, formatRelative } from "@/lib/format";
import { useDraft } from "./draft";
import { exampleMarket, fillFrom, limitChanges, LIMIT_COUNT, LIMITS, missingLimits, money, share, STARTING_POINTS, type StartingPoint, type Trader } from "./limits";
import { Lead, SaveBar, Setting } from "./parts";
import s from "./preferences.module.css";

const lower = (text: string) => text.charAt(0).toLowerCase() + text.slice(1);

function StartingPoints({ balance, onFill }: { balance: number; onFill: (p: StartingPoint) => void }) {
  return (
    <Panel title="Start from a set of numbers">
      <div className={s.starts}>
        {STARTING_POINTS.map((p) => (
          <div key={p.name} className={s.start}>
            <h3 className={s.startName}>{p.name}</h3>
            <p>
              <span className="num">
                {money(balance * p.trade)} a trade, {money(balance * p.day)} a day, {money(balance * p.fall)} from the high
              </span>
              <span className={s.quiet}>
                {" "}
                ({share(p.trade, 1)}, {formatPercent(p.day, 0)} and {formatPercent(p.fall, 0)} of {money(balance)}). {p.summary}
              </span>
            </p>
            <Button onClick={() => onFill(p)}>Fill in {p.name.toLowerCase()} numbers</Button>
          </div>
        ))}
      </div>
      <p className={s.fine}>This only fills the form. Nothing is saved until you press Save. The numbers are common starting points, not advice, and you still choose the markets.</p>
    </Panel>
  );
}

function Markets({ allowed, onChange }: { allowed: readonly string[]; onChange: (ids: string[]) => void }) {
  const known = useQuery("instruments.list", {});
  const list: ReadonlyArray<Pick<Instrument, "id" | "symbol" | "name">> = [
    ...(known.data ?? []),
    // A market that was allowed and is no longer known stays visible, so it can be taken off.
    ...allowed.filter((id) => known.data && !known.data.some((i) => i.id === id)).map((id) => ({ id, symbol: id, name: "Not a known market any more" })),
  ];
  const all = list.length > 0 && list.every((i) => allowed.includes(i.id));
  return (
    <Panel
      title="Allowed markets"
      actions={
        list.length > 0 && (
          <Button size="sm" variant="quiet" onClick={() => onChange(all ? [] : list.map((i) => i.id))}>
            {all ? "Allow none" : "Allow all"}
          </Button>
        )
      }
      state={panelState(known, { failed: "The markets could not be read" })}
    >
      <p className={allowed.length === 0 ? s.warn : s.quiet} aria-live="polite">
        {allowed.length === 0 ? "None allowed, so every order is rejected." : `${allowed.length} of ${list.length} allowed. An order in any other market is rejected.`}
      </p>
      <div className={s.markets}>
        {list.map((i) => (
          <Checkbox key={i.id} label={i.symbol} hint={i.name} checked={allowed.includes(i.id)} onChange={(on) => onChange(on ? [...allowed, i.id] : allowed.filter((x) => x !== i.id))} />
        ))}
      </div>
    </Panel>
  );
}

export function Limits({ settings }: { settings: Settings }) {
  const { value, edit, discard } = useDraft<RiskLimits>("limits", settings.limits);
  const save = useAction("settings.set");
  const status = useQuery("system.status", {});
  const known = useQuery("instruments.list", {});
  const balance = settings.default_config.starting_balance_micros;
  const market = exampleMarket(known.data, value.allowed_instruments);
  const trader: Trader = { balance, market, allowed: known.data?.filter((i) => value.allowed_instruments.includes(i.id)) ?? [], limits: value };
  // What an empty row is explained with. It is never filled in by itself.
  const scale = fillFrom(STARTING_POINTS[0]!, balance);
  const missing = missingLimits(settings.limits);
  const verdict = status.data?.readiness.find((r) => r.id === "limits");
  const changes = limitChanges(settings.limits, value);

  const onSave = async () => {
    const saved = await save.run({ limits: value });
    if (!saved) return;
    discard();
    toast("Risk limits saved", "done");
  };

  return (
    <>
      <Lead
        section="Risk limits"
        word={missing.length > 0 ? "Nothing can trade" : "Limits are set"}
        tone={missing.length > 0 ? "warn" : undefined}
        reason={
          missing.length === LIMIT_COUNT
            ? "No limit is set yet. A missing limit rejects every order, so Traddy waits until you have decided all of them."
            : missing.length > 0
              ? `${missing.length === 1 ? `${missing[0]} is` : `${missing.length} of ${LIMIT_COUNT} are`} still missing. A missing limit rejects every order.`
              : `${verdict?.detail ?? "Every order is checked against all of them."}${settings.limits.updated_at ? ` Last changed ${formatRelative(settings.limits.updated_at)}.` : ""}`
        }
      />
      <div className={s.panels}>
        <StartingPoints balance={balance} onFill={(p) => edit(fillFrom(p, balance))} />
        {LIMITS.map((g) => (
          <Panel key={g.group} title={g.group}>
            {g.limits.map((x) => {
              const v = value[x.key] ?? null;
              return (
                <Setting key={x.key} label={x.label} what={x.what} tone={v === null ? "warn" : undefined} result={v === null ? "Not set, so every order is rejected." : x.example(v, trader)} aside={v === null ? `For scale, ${lower(x.example(scale[x.key] ?? 0, { ...trader, limits: { ...value, ...scale } }))}` : undefined}>
                  <NumberInput
                    label={`${x.label}, ${x.unit}`}
                    value={v === null ? null : v / x.scale}
                    onChange={(n) => edit({ [x.key]: n === null ? null : x.fractional ? n : Math.round(n * x.scale) })}
                    step={x.step}
                    min={x.min}
                    max={x.max}
                    suffix={x.unit}
                    placeholder="Not set"
                  />
                </Setting>
              );
            })}
          </Panel>
        ))}
        <Markets allowed={value.allowed_instruments} onChange={(ids) => edit({ allowed_instruments: ids })} />
      </div>
      <SaveBar changes={changes} what="risk limits" busy={save.busy} error={save.error} onSave={() => void onSave()} onDiscard={discard} />
    </>
  );
}

export const limitsMissing = (settings: Settings) => missingLimits(settings.limits).length;
