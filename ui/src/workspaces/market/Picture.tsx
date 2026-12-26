import type { ReactNode } from "react";
import { useQuery } from "@/api";
import type { DatasetMeta } from "@/api/types/DatasetMeta";
import type { Instrument } from "@/api/types/Instrument";
import type { Level } from "@/api/types/Level";
import type { MarketState } from "@/api/types/MarketState";
import type { TfStructure } from "@/api/types/TfStructure";
import { WaveRail } from "@/charts";
import { EvidenceLedger } from "@/desk/EvidenceLedger";
import { afterWord, capital, REGIME, SESSION, TF_SHORT } from "@/desk/words";
import { type Column, DataTable, KeyValue, Panel, panelState } from "@/kit";
import { cx } from "@/lib/cx";
import { useMedia } from "@/lib/hooks";
import { formatDateTime, formatPercent, formatPrice, formatTime, MISSING } from "@/lib/format";
import s from "./market.module.css";
import { reachedOf } from "./reached";
import { LEVEL_STATUS, TREND } from "./words";

const structure = (dec: number): ReadonlyArray<Column<TfStructure>> => {
  const price = (key: "last_high" | "last_low" | "atr", header: string): Column<TfStructure> => ({ key, header, numeric: true, width: 78, cell: (t) => (t[key] == null ? MISSING : formatPrice(t[key], dec)) });
  return [
    { key: "tf", header: "Bars", width: 44, cell: (t) => TF_SHORT[t.tf] },
    { key: "trend", header: "Trend", width: 84, cell: (t) => <strong className={t.trend === "unknown" ? s.dim : undefined}>{TREND[t.trend]}</strong> },
    price("last_high", "Last high"),
    price("last_low", "Last low"),
    price("atr", "Usual bar"),
    { key: "efficiency", header: "Straight", numeric: true, width: 66, cell: (t) => (t.efficiency == null ? MISSING : `${Math.round(t.efficiency * 100)}%`) },
  ];
};

const levels = (m: MarketState, dec: number): ReadonlyArray<Column<Level>> => [
  { key: "price", header: "Price", numeric: true, width: 76, cell: (l) => formatPrice(l.price, dec), value: (l) => l.price },
  { key: "away", header: "Away", numeric: true, width: 64, cell: (l) => (m.price == null ? MISSING : formatPrice(l.price - m.price, dec)), value: (l) => (m.price == null ? null : Math.abs(l.price - m.price)) },
  { key: "label", header: "Level", width: 172, cell: (l) => <span className={s.levelName} title={l.label}>{l.label}</span> },
  { key: "status", header: "Status", width: 62, cell: (l) => <span className={l.status === "broken" ? s.dim : undefined}>{LEVEL_STATUS[l.status]}</span>, value: (l) => l.status },
  { key: "touches", header: "Hits", numeric: true, width: 60, cell: (l) => l.touches.length, value: (l) => l.touches.length },
];

function facts(m: MarketState, dec: number, zone: string): Array<{ label: string; value: ReactNode }> {
  const { volatility: v, session: x, liquidity: q, news } = m;
  return [
    { label: "Regime", value: v.rank_pct == null ? REGIME[v.regime] : `${REGIME[v.regime]}, rank ${Math.round(v.rank_pct)} of 100 in 20 days` },
    { label: "Session", value: x.ends_at ? `${SESSION[x.name]}, until ${formatTime(x.ends_at, zone)}` : SESSION[x.name] },
    { label: "Spread", value: q.spread == null ? "Unknown" : `${formatPrice(q.spread, dec)}${q.spread_ratio == null ? "" : `, ${q.spread_ratio.toFixed(1)} times usual`}` },
    { label: "Volume", value: q.volume_ratio == null ? "Unknown" : `${q.volume_ratio.toFixed(1)} times usual for the hour` },
    { label: "News", value: news.next && news.calendar_covers ? `${news.next.title}, ${formatDateTime(news.next.at, zone)}` : news.note },
    { label: "Data", value: m.quality.note || capital(m.quality.status) },
  ];
}

/** What the engine makes of the market at the end of its data. */
export function Picture({ meta, instrument, zone }: { meta: DatasetMeta; instrument: Instrument; zone: string }) {
  const query = useQuery("market.state", { dataset_id: meta.id });
  const roomy = useMedia("(min-width: 1360px)");
  const m = query.data;
  const dec = instrument.price_decimals;
  if (!m) return <Panel title="At the end of this data" state={panelState(query, { failed: "The market picture could not be made", lines: 8 })} />;
  // The engine shows nothing later than the clock of a replay that runs on this data.
  const held = m.event_time < meta.to;
  const against = [...new Set([...m.evidence.vetoes, ...m.evidence.contrary])];
  return (
    <>
      <section className={s.verdict} aria-label="Decision at the end of this data">
        <p className={cx(s.asOf, "num")}>
          {held ? "At the clock of the running replay" : "At the end of this data"}, {formatDateTime(m.event_time, zone)}.{held && " Everything later stays hidden until the replay gets there."}
        </p>
        <div className={s.said}>
          <h2 className={cx(m.decision.word === "blocked" && s.loss)}>{capital(m.decision.word)}.</h2>
          <p>{afterWord(m.decision)}</p>
          {m.price != null && (
            <p className={cx(s.price, "num")}>
              {formatPrice(m.price, dec)}
              {m.change_day_pct != null && <span className={m.change_day_pct < 0 ? s.loss : undefined}>{formatPercent(m.change_day_pct / 100, 2, true)} on the day</span>}
            </p>
          )}
        </div>
        <WaveRail size={roomy ? "full" : "compact"} label={`${instrument.symbol}, wave state`} state={m.wave.state} direction={m.wave.direction ?? null} reached={reachedOf(m.wave)} reason={m.wave.abstain_reasons[0]} timezone={zone} />
      </section>
      <div className={s.two}>
        <Panel title="Evidence">
          <EvidenceLedger evidence={m.evidence} />
          {against.length > 0 && (
            <>
              <h3 className={s.small}>Best arguments against</h3>
              <ul className={s.plain}>
                {against.slice(0, 5).map((a) => (
                  <li key={a}>{a}</li>
                ))}
              </ul>
            </>
          )}
        </Panel>
        <Panel title="Levels" count={m.levels.length} flush state={m.levels.length === 0 ? { kind: "empty", title: "No levels yet", reason: "Levels appear once the data holds at least one full day." } : null}>
          <DataTable label="Levels" columns={levels(m, dec)} rows={m.levels} rowKey={(l) => l.id} maxHeight={396} />
        </Panel>
        <Panel title="Trend and structure" flush>
          <DataTable label="Structure per bar length" columns={structure(dec)} rows={m.structure} rowKey={(t) => t.tf} />
        </Panel>
        <Panel title="Conditions">
          <KeyValue items={facts(m, dec, zone)} />
        </Panel>
        <Panel title="Not certain about" count={m.uncertainty.length}>
          {m.uncertainty.length === 0 ? (
            <p className={s.dim}>The engine names nothing it is unsure about here.</p>
          ) : (
            <ul className={s.plain}>
              {m.uncertainty.map((u) => (
                <li key={u}>{u}</li>
              ))}
            </ul>
          )}
        </Panel>
        <Panel title="Moves together with">
          {m.correlations.length === 0 ? (
            <p className={s.dim}>No other stored market covers the same days.</p>
          ) : (
            <KeyValue items={m.correlations.map((c) => ({ label: c.instrument_id, value: `${c.value > 0 ? "+" : "−"}${Math.abs(c.value).toFixed(2)}, ${c.window}, n = ${c.samples}` }))} />
          )}
        </Panel>
      </div>
    </>
  );
}
