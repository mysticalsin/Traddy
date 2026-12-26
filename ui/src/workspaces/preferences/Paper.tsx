import { type BrokerConfig, type SessionConfig, type Settings, useAction, useQuery } from "@/api";
import { NumberInput, Panel, Row, Segmented, toast } from "@/kit";
import { formatMoney, formatPercent, formatPrice, formatQuantity } from "@/lib/format";
import { useDraft } from "./draft";
import { exampleMarket, money } from "./limits";
import { type Change, Lead, SaveBar, Setting } from "./parts";
import s from "./preferences.module.css";

/** The part of a session's settings this page edits, flat so each edit is one key. */
type Form = Pick<SessionConfig, "starting_balance_micros" | "risk_pct"> & Omit<BrokerConfig, "seed">;

const toForm = (c: SessionConfig): Form => ({
  starting_balance_micros: c.starting_balance_micros,
  risk_pct: c.risk_pct,
  spread_ticks: c.broker.spread_ticks ?? null,
  slippage_ticks: c.broker.slippage_ticks,
  latency_bars: c.broker.latency_bars,
  volume_share: c.broker.volume_share ?? null,
  commission_factor: c.broker.commission_factor,
  ambiguous_bar: c.broker.ambiguous_bar,
});

const SHOW: { [K in keyof Form]-?: [string, (v: Form[K]) => string] } = {
  starting_balance_micros: ["Starting balance", money],
  risk_pct: ["Risk per trade", (v) => `${formatQuantity(v)}%`],
  spread_ticks: ["Spread", (v) => (v == null ? "from the data" : `${v} ticks`)],
  slippage_ticks: ["Slippage", (v) => `${v} ticks`],
  commission_factor: ["Commission", (v) => `${formatQuantity(v)} times the market's`],
  latency_bars: ["Delay before a fill", (v) => `${v} ${v === 1 ? "bar" : "bars"}`],
  volume_share: ["Share of a bar's volume", (v) => (v == null ? "no limit" : formatPercent(v, 0))],
  ambiguous_bar: ["Stop and target in one bar", (v) => (v === "stop_first" ? "stop first" : "target first")],
};

function changesOf(before: Form, after: Form): Change[] {
  return (Object.keys(SHOW) as (keyof Form)[])
    .filter((k) => (before[k] ?? null) !== (after[k] ?? null))
    .map((k) => {
      const [label, show] = SHOW[k] as [string, (v: unknown) => string];
      return { label, from: show(before[k]), to: show(after[k]) };
    });
}

export function Paper({ settings }: { settings: Settings }) {
  const config = settings.default_config;
  const saved = toForm(config);
  const { value: v, edit, discard } = useDraft<Form>("paper", saved);
  const save = useAction("settings.set");
  const known = useQuery("instruments.list", {});
  const market = exampleMarket(known.data, settings.limits.allowed_instruments);
  const perTrade = (v.starting_balance_micros * v.risk_pct) / 100;
  const cap = settings.limits.max_trade_loss_micros;
  const inPrice = (ticks: number) => (market ? `On ${market.symbol} that is ${formatPrice(ticks * market.tick_size, market.price_decimals)} in price.` : "");

  const onSave = async () => {
    const { starting_balance_micros, risk_pct, ...broker } = v;
    const done = await save.run({ default_config: { ...config, starting_balance_micros, risk_pct, broker: { ...config.broker, ...broker } } });
    if (!done) return;
    discard();
    toast("Paper account defaults saved", "done");
  };

  return (
    <>
      <Lead
        section="Paper account"
        word={`${money(saved.starting_balance_micros)} to start`}
        reason="Every new session begins with this balance and these costs. Sessions that already exist keep what they started with. No broker is involved: the money is simulated."
      />
      <div className={s.panels}>
        <Panel title="Account">
          <Setting label="Starting balance" what="Simulated cash in a new session." result={`${formatPercent(0.01, 0)} of it is ${money(v.starting_balance_micros / 100)}.`}>
            <NumberInput label="Starting balance, USD" value={v.starting_balance_micros / 1e6} onChange={(n) => n !== null && edit({ starting_balance_micros: Math.round(n * 1e6) })} step={1000} min={1} max={1e9} suffix="USD" />
          </Setting>
          <Setting
            label="Risk per trade"
            what="Share of equity a proposal puts at risk between entry and stop. It sets the size."
            tone={cap != null && perTrade > cap ? "warn" : undefined}
            result={
              cap != null && perTrade > cap
                ? `${formatQuantity(v.risk_pct)}% of ${money(v.starting_balance_micros)} is ${money(perTrade)}, above your limit of ${money(cap)} a trade.`
                : `${formatQuantity(v.risk_pct)}% of ${money(v.starting_balance_micros)} is ${money(perTrade)} per trade.`
            }
          >
            <NumberInput label="Risk per trade, percent" value={v.risk_pct} onChange={(n) => n !== null && edit({ risk_pct: n })} step={0.05} min={0.01} max={100} suffix="%" />
          </Setting>
        </Panel>
        <Panel title="Costs">
          <Setting
            label="Spread"
            what="The gap between buy and sell price that every round trip pays."
            result={
              v.spread_ticks == null
                ? `Uses the spread in the data, or the market's typical one when the data has none.${market ? ` ${market.symbol}: ${market.typical_spread_ticks} ticks.` : ""}`
                : inPrice(v.spread_ticks)
            }
          >
            <Segmented
              label="Where the spread comes from"
              value={v.spread_ticks == null ? "data" : "fixed"}
              onChange={(k) => edit({ spread_ticks: k === "data" ? null : (saved.spread_ticks ?? market?.typical_spread_ticks ?? 1) })}
              options={[
                { value: "data", label: "From the data" },
                { value: "fixed", label: "Fixed" },
              ]}
            />
            {v.spread_ticks != null && <NumberInput label="Fixed spread, ticks" value={v.spread_ticks} onChange={(n) => n !== null && edit({ spread_ticks: Math.round(n) })} min={0} max={1e6} suffix="ticks" />}
          </Setting>
          <Setting label="Slippage" what="Extra ticks lost on every market and stop fill." result={v.slippage_ticks === 0 ? "None. Real fills are rarely this good." : inPrice(v.slippage_ticks)}>
            <NumberInput label="Slippage, ticks" value={v.slippage_ticks} onChange={(n) => n !== null && edit({ slippage_ticks: Math.round(n) })} min={0} max={1e6} suffix="ticks" />
          </Setting>
          <Setting
            label="Commission"
            what="Multiplies the commission on file for each market. 1 is as quoted, 0 is free."
            result={
              market &&
              `${market.symbol}: ${formatMoney(market.commission_micros * v.commission_factor, { decimals: 3 })} per ${formatQuantity(market.qty_step)} ${market.qty_label}, on the way in and on the way out.`
            }
          >
            <NumberInput label="Commission, times the quoted one" value={v.commission_factor} onChange={(n) => n !== null && edit({ commission_factor: n })} step={0.25} min={0} max={100} suffix="times" />
          </Setting>
        </Panel>
        <Panel title="How fills behave">
          <Setting
            label="Delay before a fill"
            what="How many bars after sending an order it can fill at the earliest."
            result={`An order sent as one bar closes can fill ${v.latency_bars <= 1 ? "in the next bar at the earliest, never in the same one" : `${formatQuantity(v.latency_bars)} bars later at the earliest. Closing orders wait just as long`}.`}
          >
            <NumberInput label="Delay before a fill, bars" value={v.latency_bars} onChange={(n) => n !== null && edit({ latency_bars: Math.round(n) })} min={1} max={1000} suffix={v.latency_bars === 1 ? "bar" : "bars"} />
          </Setting>
          <Setting
            label="Share of a bar's volume"
            what="The most of one bar's traded volume a single order may take. The rest waits for the next bar."
            result={v.volume_share == null ? "No limit: orders fill in one piece." : `If a bar traded 1,000, one order gets at most ${formatQuantity(1000 * v.volume_share)} of it. A bar without volume sets no limit.`}
          >
            <Segmented
              label="Partial fills"
              value={v.volume_share == null ? "whole" : "share"}
              onChange={(k) => edit({ volume_share: k === "whole" ? null : (saved.volume_share ?? 0.1) })}
              options={[
                { value: "whole", label: "Fill whole" },
                { value: "share", label: "Limit it" },
              ]}
            />
            {v.volume_share != null && <NumberInput label="Largest share of a bar's volume, percent" value={Math.round(v.volume_share * 1e4) / 100} onChange={(n) => n !== null && edit({ volume_share: n / 100 })} step={5} min={0.1} max={100} suffix="%" />}
          </Setting>
          <Setting
            label="Stop and target in one bar"
            what="A bar can touch both. The data does not say which came first, so Traddy has to assume."
            tone={v.ambiguous_bar === "target_first" ? "warn" : undefined}
            result={v.ambiguous_bar === "stop_first" ? "Counts as a loss. Results lean to the careful side." : "Counts as a win. Results will look better than they should."}
          >
            <Row>
              <Segmented
                label="Which came first"
                value={v.ambiguous_bar}
                onChange={(k) => edit({ ambiguous_bar: k })}
                options={[
                  { value: "stop_first", label: "Stop first" },
                  { value: "target_first", label: "Target first" },
                ]}
              />
            </Row>
          </Setting>
        </Panel>
      </div>
      <SaveBar changes={changesOf(saved, v)} what="paper defaults" busy={save.busy} error={save.error} onSave={() => void onSave()} onDiscard={discard} />
    </>
  );
}
