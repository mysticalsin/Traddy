import { ClockCounterClockwise } from "@phosphor-icons/react/ClockCounterClockwise";
import { Lock } from "@phosphor-icons/react/Lock";
import { type ReactNode, useState } from "react";
import { useAction } from "@/api";
import type { Trade } from "@/api/types/Trade";
import { WAVE_LABELS } from "@/charts";
import { Button, ConfirmDialog, errorText, KeyValue, ProvenanceTag, Tag, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatDateTime, formatDuration, formatMoney, formatPrice, formatQuantity, formatR, formatTime } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { useJournal } from "../shared";
import { EXIT, newsWords, REGIME, SESSION, SIDE, SOURCE, SOURCE_MEANS } from "../words";
import { Excursion } from "./Excursion";
import { PlanTable } from "./PlanTable";
import { Review } from "./Review";
import { Screenshots } from "./Screenshots";
import { TradeChart } from "./TradeChart";
import s from "./Detail.module.css";

/** Nothing in here can be changed; the lock and the words say so. */
function Recorded({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className={s.section}>
      <h3 className={s.sectionTitle}>
        {title}
        <span className={s.locked}>
          <Lock weight="light" size={13} aria-hidden />
          Recorded, cannot be edited
        </span>
      </h3>
      {children}
    </section>
  );
}

export function Detail({ trade: t, move, onGone }: { trade: Trade; move: ReactNode; onGone: () => void }) {
  const { zone, instrument, accounts } = useJournal();
  const i = instrument(t.instrument_id);
  const decimals = i?.price_decimals ?? 2;
  const replay = useAction("journal.replay");
  const review = useAction("journal.update");
  const remove = useAction("journal.delete");
  const [asking, setAsking] = useState(false);

  const startReplay = async () => {
    const view = await replay.run({ id: t.id });
    if (view) openWith("replay", { tab: "sessions", sessionId: view.meta.id });
  };
  const toggleReviewed = () => void review.run({ id: t.id, patch: { reviewed: !t.reviewed_at } });
  useHotkeys([
    { combo: "r", label: "Mark this trade reviewed, or not", group: "Journal", run: toggleReviewed },
    { combo: "p", label: "Replay this trade", group: "Journal", run: () => void startReplay() },
  ]);

  const sameDay = formatDate(t.entry_at, zone) === formatDate(t.exit_at, zone);
  const problem = replay.error ? ["The replay could not be opened.", replay.error] : review.error ? ["The review mark was not saved.", review.error] : null;

  return (
    <article className={s.detail} aria-label={`${SIDE[t.direction]} ${i?.symbol ?? t.instrument_id}, ${formatR(t.r)}`}>
      <header className={s.head}>
        <div className={s.top}>
          <h2 className={s.title}>
            {SIDE[t.direction]} {i?.symbol ?? t.instrument_id}
          </h2>
          <Tag>{SOURCE[t.source]}</Tag>
          {t.provenance !== t.source && <ProvenanceTag kind={t.provenance} />}
          {move}
        </div>
        <div className={s.result}>
          <span className={cx(s.big, "num", t.net_micros < 0 && s.loss)}>{typeof t.r === "number" ? formatR(t.r) : formatMoney(t.net_micros, { plus: true })}</span>
          <span className={s.resultText}>
            {typeof t.r === "number" ? (
              <span className={cx("num", t.net_micros < 0 && s.loss)}>{formatMoney(t.net_micros, { plus: true })} net</span>
            ) : (
              <span className={s.warn}>No stop on record, so there is no R</span>
            )}
            <span className={cx("num", s.dim)}>
              {sameDay
                ? `${formatDate(t.entry_at, zone)}, ${formatTime(t.entry_at, zone)} to ${formatDateTime(t.exit_at, zone).slice(12)}`
                : `${formatDate(t.entry_at, zone)} ${formatTime(t.entry_at, zone)} to ${formatDateTime(t.exit_at, zone)}`}
              , held {formatDuration(t.exit_at - t.entry_at)}
            </span>
          </span>
        </div>
        <div className={s.actions}>
          <Button size="sm" icon={<ClockCounterClockwise weight="light" size={15} />} busy={replay.busy} onClick={() => void startReplay()}>
            Replay this trade
          </Button>
          <Button size="sm" variant={t.reviewed_at ? "secondary" : "primary"} busy={review.busy} onClick={toggleReviewed}>
            {t.reviewed_at ? "Reopen review" : "Mark reviewed"}
          </Button>
          {t.session_id && t.source !== "backtest" && (
            <Button size="sm" variant="quiet" onClick={() => (t.source === "replay" ? openWith("replay", { tab: "sessions", sessionId: t.session_id ?? undefined }) : openWith("terminal", { sessionId: t.session_id ?? undefined, tradeId: t.id }))}>
              Open its session
            </Button>
          )}
          <Button size="sm" variant="quiet" onClick={() => setAsking(true)}>
            Delete trade
          </Button>
        </div>
        {t.reviewed_at && <p className={cx(s.small, s.dim)}>Reviewed {formatDateTime(t.reviewed_at, zone)}</p>}
        {problem && (
          <p className={cx(s.small, s.loss)} role="alert">
            {problem[0] as string} {errorText(problem[1])}
          </p>
        )}
      </header>

      <TradeChart trade={t} instrument={i} />

      <section className={s.section}>
        <h3 className={s.sectionTitle}>Your review</h3>
        <Review trade={t} />
      </section>
      <section className={s.section}>
        <Screenshots trade={t} />
      </section>
      <section className={s.section}>
        <PlanTable trade={t} instrument={i} />
      </section>
      {typeof t.r === "number" && typeof t.mae_r === "number" && typeof t.mfe_r === "number" && (
        <section className={s.section}>
          <h3 className={s.sectionTitle}>While it was open</h3>
          <Excursion against={t.mae_r} favour={t.mfe_r} result={t.r} />
        </section>
      )}
      <Recorded title="What was known at entry">
        <KeyValue
          items={[
            { label: "Wave state", value: t.wave_state ? WAVE_LABELS[t.wave_state] : "Not recorded" },
            { label: "Evidence score", value: typeof t.evidence_score === "number" ? `${formatQuantity(t.evidence_score, 1)} on a scale from \u22126 to 6` : "Not recorded" },
            { label: "Nearest high-impact news", value: newsWords(t.news_minutes) },
            { label: "Session", value: SESSION[t.market_session] },
            { label: "Volatility", value: REGIME[t.regime] },
          ]}
        />
      </Recorded>
      <Recorded title="The trade">
        <KeyValue
          items={[
            { label: "Entry", value: `${formatPrice(t.entry_price, decimals)} at ${formatDateTime(t.entry_at, zone, true)}` },
            { label: "Exit", value: `${formatPrice(t.exit_price, decimals)} at ${formatDateTime(t.exit_at, zone, true)}` },
            { label: "Closed by", value: EXIT[t.exit_reason] },
            { label: "Size", value: `${formatQuantity(t.qty)} ${i?.qty_label ?? ""}` },
            { label: "Risk at the original stop", value: t.risk_micros ? formatMoney(t.risk_micros) : "Unknown, no stop on record" },
            { label: "Before costs", value: formatMoney(t.gross_micros, { plus: true }) },
            { label: "Commission", value: formatMoney(t.commission_micros) },
            { label: "Net result", value: formatMoney(t.net_micros, { plus: true }) },
            ...(t.account_id ? [{ label: "Account", value: accounts.find((a) => a.id === t.account_id)?.alias ?? "Removed account" }] : []),
            { label: "Where it comes from", value: SOURCE_MEANS[t.source] },
          ]}
        />
      </Recorded>

      <ConfirmDialog
        open={asking}
        onClose={() => {
          setAsking(false);
          remove.clear();
        }}
        danger
        busy={remove.busy}
        title="Delete this trade?"
        confirmLabel="Delete trade"
        cancelLabel="Keep it"
        onConfirm={async () => {
          if ((await remove.run({ ids: [t.id] })) === undefined) return;
          setAsking(false);
          onGone();
          toast("Trade deleted", "done");
        }}
      >
        <p>
          {SIDE[t.direction]} {i?.symbol ?? t.instrument_id}, closed {formatDateTime(t.exit_at, zone)}. Its note and screenshots go with it, and every figure in the journal changes. This cannot be undone.
        </p>
        {remove.error && (
          <p className={s.loss} role="alert">
            {errorText(remove.error)}
          </p>
        )}
      </ConfirmDialog>
    </article>
  );
}
