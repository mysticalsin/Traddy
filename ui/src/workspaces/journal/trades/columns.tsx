import type { ReactNode } from "react";
import type { FundedAccount } from "@/api/types/FundedAccount";
import type { Instrument } from "@/api/types/Instrument";
import type { Playbook } from "@/api/types/Playbook";
import type { Trade } from "@/api/types/Trade";
import { WAVE_LABELS } from "@/charts";
import { type Column, ProvenanceTag } from "@/kit";
import { formatDate, formatDuration, formatMoney, formatPrice, formatQuantity, formatTime } from "@/lib/format";
import { Money, R } from "../shared";
import { EXIT, REGIME, SESSION, SIDE, SOURCE } from "../words";
import { PickBox } from "./picked";
import s from "./Trades.module.css";

interface Known {
  zone: string;
  instrument: (id: string) => Instrument | undefined;
  playbooks: Playbook[];
  accounts: FundedAccount[];
}

const words = (list: string[]): ReactNode => (list.length === 0 ? <span className={s.dim}>–</span> : <span className={s.words}>{list.join(", ")}</span>);
const text = (v: string | null | undefined): ReactNode => (v ? <span className={s.words}>{v}</span> : <span className={s.dim}>–</span>);

export const DEFAULT_COLUMNS = ["closed", "market", "side", "r", "net", "setup", "tags", "source"];

/** Every column the trader can choose. The order here is the order on screen. */
export function allColumns({ zone, instrument, playbooks, accounts }: Known): Column<Trade>[] {
  const year = formatDate(Date.now(), zone).slice(-4);
  // The year only where it is not this one, so the column stays narrow.
  const when = (ms: number) => `${formatDate(ms, zone).replace(` ${year}`, "")} ${formatTime(ms, zone)}`;
  const price = (t: Trade, v: number | null | undefined) => formatPrice(v, instrument(t.instrument_id)?.price_decimals ?? 2);
  const symbol = (t: Trade) => instrument(t.instrument_id)?.symbol ?? t.instrument_id;
  const playbook = (t: Trade) => (t.playbook_id ? (playbooks.find((p) => p.id === t.playbook_id)?.name ?? "Deleted playbook") : null);
  const account = (t: Trade) => (t.account_id ? (accounts.find((a) => a.id === t.account_id)?.alias ?? "Removed account") : null);
  return [
    { key: "closed", header: "Closed", width: 126, grow: 0, cell: (t) => when(t.exit_at), value: (t) => t.exit_at },
    { key: "opened", header: "Opened", width: 126, grow: 0, cell: (t) => when(t.entry_at), value: (t) => t.entry_at },
    { key: "held", header: "Held", numeric: true, width: 76, cell: (t) => formatDuration(t.exit_at - t.entry_at), value: (t) => t.exit_at - t.entry_at },
    { key: "market", header: "Market", width: 76, grow: 0, cell: symbol, value: symbol },
    { key: "side", header: "Side", width: 56, grow: 0, cell: (t) => SIDE[t.direction], value: (t) => t.direction },
    { key: "r", header: "R", numeric: true, width: 74, cell: (t) => <R value={t.r} />, value: (t) => t.r ?? null },
    { key: "net", header: "Net", numeric: true, width: 100, cell: (t) => <Money micros={t.net_micros} />, value: (t) => t.net_micros },
    { key: "size", header: "Size", numeric: true, width: 62, cell: (t) => formatQuantity(t.qty), value: (t) => t.qty },
    { key: "setup", header: "Setup", width: 130, cell: (t) => text(t.setup), value: (t) => t.setup ?? null },
    { key: "playbook", header: "Playbook", width: 130, cell: (t) => text(playbook(t)), value: playbook },
    { key: "session", header: "Session", width: 130, cell: (t) => SESSION[t.market_session], value: (t) => SESSION[t.market_session] },
    { key: "entry", header: "Entry", numeric: true, width: 88, cell: (t) => price(t, t.entry_price), value: (t) => t.entry_price },
    { key: "stop", header: "Stop", numeric: true, width: 88, cell: (t) => price(t, t.stop_loss), value: (t) => t.stop_loss ?? null },
    { key: "target", header: "Target", numeric: true, width: 88, cell: (t) => price(t, t.take_profit), value: (t) => t.take_profit ?? null },
    { key: "price", header: "Exit", numeric: true, width: 88, cell: (t) => price(t, t.exit_price), value: (t) => t.exit_price },
    { key: "exit", header: "Closed by", width: 92, grow: 0, cell: (t) => EXIT[t.exit_reason], value: (t) => EXIT[t.exit_reason] },
    { key: "risk", header: "Risk", numeric: true, width: 88, cell: (t) => formatMoney(t.risk_micros), value: (t) => t.risk_micros ?? null },
    { key: "costs", header: "Costs", numeric: true, width: 78, cell: (t) => formatMoney(t.commission_micros), value: (t) => t.commission_micros },
    { key: "against", header: "Against", numeric: true, width: 82, cell: (t) => <R value={typeof t.mae_r === "number" ? -t.mae_r : null} />, value: (t) => t.mae_r ?? null },
    { key: "for", header: "In favour", numeric: true, width: 88, cell: (t) => <R value={t.mfe_r} />, value: (t) => t.mfe_r ?? null },
    { key: "wave", header: "Wave at entry", width: 140, cell: (t) => text(t.wave_state && WAVE_LABELS[t.wave_state]), value: (t) => t.wave_state ?? null },
    { key: "volatility", header: "Volatility", width: 84, grow: 0, cell: (t) => REGIME[t.regime], value: (t) => t.regime },
    { key: "rating", header: "Rating", numeric: true, width: 74, cell: (t) => (t.rating ? `${t.rating} of 5` : <span className={s.dim}>–</span>), value: (t) => t.rating ?? null },
    { key: "tags", header: "Tags", width: 90, cell: (t) => words(t.tags), value: (t) => t.tags.join(", ") || null },
    { key: "mistakes", header: "Mistakes", width: 110, cell: (t) => words(t.mistakes), value: (t) => t.mistakes.join(", ") || null },
    { key: "note", header: "Note", width: 180, cell: (t) => text(t.note), value: (t) => t.note || null },
    { key: "account", header: "Account", width: 110, cell: (t) => text(account(t)), value: account },
    { key: "reviewed", header: "Reviewed", width: 84, grow: 0, cell: (t) => (t.reviewed_at ? "Yes" : <span className={s.dim}>Not yet</span>), value: (t) => (t.reviewed_at ? 1 : 0) },
    { key: "source", header: "Source", width: 78, grow: 0, cell: (t) => SOURCE[t.source], value: (t) => SOURCE[t.source] },
    { key: "data", header: "Data", width: 96, grow: 0, cell: (t) => <ProvenanceTag kind={t.provenance} />, value: (t) => t.provenance },
  ];
}

export const pickColumn: Column<Trade> = { key: "pick", header: "Pick", width: 48, grow: 0, cell: (t) => <PickBox id={t.id} /> };
