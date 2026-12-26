import { Check } from "@phosphor-icons/react/Check";
import { PencilSimple } from "@phosphor-icons/react/PencilSimple";
import { Trash } from "@phosphor-icons/react/Trash";
import { X } from "@phosphor-icons/react/X";
import { useState } from "react";
import { type Query, useAction, useQuery } from "@/api";
import type { AccountStatus } from "@/api/types/AccountStatus";
import type { Capability } from "@/api/types/Capability";
import type { Headroom } from "@/api/types/Headroom";
import { LineChart } from "@/charts";
import { Button, ConfirmDialog, KeyValue, Panel, Panels, panelState, ProvenanceTag, StatusWord, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatDateTime, formatPercent } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import s from "./accounts.module.css";
import { HeadroomScale } from "./Headroom";
import { capabilityWord, money, policyName, RULE_WORD } from "./model";
import { Failure, RuleStatus } from "./parts";

/** One of the two figures that matter: what can still be lost before a rule breaks. */
function Room({ room, when, missing, onRules }: { room: Headroom; when: string; missing: string; onRules: () => void }) {
  if (room.left_micros == null || room.limit_micros == null)
    return (
      <div className={s.room}>
        <StatusWord word="Unknown" tone="warn" reason={<>{missing} <button type="button" className={s.link} onClick={onRules}>Fill it in</button></>} />
      </div>
    );
  const share = room.used_pct ?? 0;
  const gone = room.left_micros <= 0;
  return (
    <div className={s.room}>
      <StatusWord
        word={money(room.left_micros)}
        tone={gone ? "danger" : share >= 70 ? "warn" : undefined}
        reason={
          <>
            {gone ? `is left to lose ${when}. The limit is reached.` : `can still be lost ${when}.`}
            <span className={cx(s.spent, "num")}>
              {money(room.used_micros)} of {money(room.limit_micros)} used{share >= 70 && !gone ? ", close to the limit" : ""}
            </span>
          </>
        }
      />
    </div>
  );
}

/** Uses that share one answer and one reason read as one line. */
function byReason(all: readonly Capability[]) {
  const out: { allowed: boolean; reason: string; names: string[] }[] = [];
  for (const c of all) {
    const same = out.find((x) => x.allowed === c.allowed && x.reason === c.reason);
    if (same) same.names.push(capabilityWord(c));
    else out.push({ allowed: c.allowed, reason: c.reason, names: [capabilityWord(c)] });
  }
  return out;
}

function Goal({ label, value, share, note }: { label: string; value: string; share: number | null; note: string }) {
  return (
    <div className={s.goal}>
      <div>
        <span>{label}</span>
        <b className="num">{value}</b>
      </div>
      {share !== null && (
        <span className={s.goalBar} aria-hidden>
          <i style={{ transform: `scaleX(${Math.min(1, Math.max(0, share))})` }} />
        </span>
      )}
      <p>{note}</p>
    </div>
  );
}

function Trades({ id, count }: { id: string; count: number }) {
  const list = useQuery("journal.list", { account_id: id }, { enabled: count > 0 });
  const last = list.data?.trades[0];
  const kinds = [...new Set(list.data?.trades.map((t) => t.provenance))];
  if (count === 0)
    return (
      <>
        <p className={s.quiet}>No trade counts toward this account yet. Set the account on a trade in the journal, choose it when you import a statement, or let a paper session follow its rules.</p>
        <Button onClick={() => openWith("journal", { tab: "trades" })}>Open the journal</Button>
      </>
    );
  return (
    <>
      <p className={s.quiet}>
        <span className="num">{count.toLocaleString("en-US")}</span> {count === 1 ? "trade counts" : "trades count"} toward this account.{" "}
        {kinds.map((k) => (
          <ProvenanceTag key={k} kind={k} />
        ))}
      </p>
      {list.error && <Failure error={list.error} />}
      <Button onClick={() => openWith("journal", { tab: "trades", ...(last && { tradeId: last.id }) })}>{last ? "Open the latest in the journal" : "Open the journal"}</Button>
    </>
  );
}

export function AccountStatusView({
  query,
  zone,
  onEdit,
  onDeleted,
  onRules,
}: {
  query: Query<AccountStatus>;
  zone: string;
  onEdit: () => void;
  onDeleted: () => void;
  onRules: () => void;
}) {
  const [asking, setAsking] = useState(false);
  const remove = useAction("accounts.delete");
  const st = query.data;
  // A failed background refresh must not wipe figures that are still true.
  const state = st ? null : panelState(query, { failed: "This account could not be judged", lines: 10 });
  if (state || !st) return <Panel state={state ?? { kind: "loading" }} />;
  const p = st.policy;
  const ended = st.breaches.find((b) => b.rule === "daily_loss" || b.rule === "max_loss");
  const series = st.series.length > 1 ? st.series : [];
  const hasFloor = series.some((x) => x.floor_micros != null);
  const share = st.best_day_share_pct;
  const answers = byReason(st.capabilities);

  return (
    <>
      <Panel>
        <header className={s.accountHead}>
          <div>
            <h2>{st.account.alias}</h2>
            <p>
              {policyName(p)} <RuleStatus status={st.policy_status} />
            </p>
          </div>
          <div className={s.actions}>
            <Button size="sm" icon={<PencilSimple weight="light" size={14} />} onClick={onEdit}>
              Change
            </Button>
            <Button size="sm" icon={<Trash weight="light" size={14} />} onClick={() => setAsking(true)}>
              Delete
            </Button>
          </div>
        </header>
        {query.error && <Failure error={query.error} />}
        {st.policy_status !== "verified" && (
          <div className={s.caution} role="note">
            <p>{st.policy_note}</p>
            <Button size="sm" onClick={onRules}>
              Check the rules
            </Button>
          </div>
        )}
        {ended ? (
          <div className={s.ended}>
            <StatusWord
              tone="danger"
              word={`${RULE_WORD[ended.rule] ?? ended.rule} limit broken`}
              reason={
                <>
                  {formatDateTime(ended.at, zone)}. {ended.detail}
                  <span className={s.spent}>Traddy counts this account as over, so it shows no headroom. Add a new account if the firm kept it open.</span>
                </>
              }
            />
          </div>
        ) : (
          <>
            <div className={s.rooms}>
              {p.daily_loss_micros === 0 ? (
                <div className={s.room}>
                  <StatusWord word="No daily limit" reason="The recorded rules have none. The overall limit still ends the account." />
                </div>
              ) : (
                <Room room={st.daily} when="today" missing="No daily loss limit is on file, so today has no safe amount." onRules={onRules} />
              )}
              <Room room={st.total} when="before the account ends" missing="The overall loss limit or the kind of drawdown is not on file." onRules={onRules} />
            </div>
            <HeadroomScale status={st} />
          </>
        )}
      </Panel>

      <Panels columns="minmax(0, 3fr) minmax(0, 2fr)">
        <Panel title="Balance and floor">
          {series.length > 0 ? (
            <LineChart
              label={`${st.account.alias}: balance${hasFloor ? " and the floor below it" : ""}`}
              height={230}
              x={series.map((_, i) => i)}
              formatX={(i) => formatDate(series[Math.round(i)]?.t, zone)}
              format={(v) => money(Math.round(v))}
              series={[{ name: "Balance", values: series.map((x) => x.equity_micros) }, ...(hasFloor ? [{ name: "Floor", values: series.map((x) => x.floor_micros ?? null) }] : [])]}
            />
          ) : (
            <p className={s.quiet}>The line starts with the first trade that counts toward this account.</p>
          )}
        </Panel>
        <Panel title="On the way to passing">
          <Goal
            label="Profit target"
            value={st.target.limit_micros == null ? "Not known" : `${money(st.target.used_micros)} of ${money(st.target.limit_micros)}`}
            share={st.target.used_pct == null ? null : st.target.used_pct / 100}
            note={st.target.limit_micros == null ? "No target is on file. A funded stage may not have one." : st.target.left_micros === 0 ? "Reached." : `${money(st.target.left_micros)} to go.`}
          />
          <Goal
            label="Trading days"
            value={p.min_days == null ? `${st.days_traded}, minimum not known` : `${st.days_traded} of ${p.min_days}`}
            share={p.min_days ? st.days_traded / p.min_days : null}
            note={p.min_days == null ? "The rules do not say how many are needed." : st.days_traded >= p.min_days ? "Enough days have been traded." : `${p.min_days - st.days_traded} more to trade.`}
          />
          <Goal
            label="Best day's share of profit"
            value={share == null ? "No profit yet" : formatPercent(share / 100)}
            share={null}
            note={
              p.consistency_pct == null
                ? "No consistency rule is on file."
                : st.consistency_ok == null
                  ? `The most allowed is ${formatPercent(p.consistency_pct / 100, 0)}. It is judged once there is profit.`
                  : st.consistency_ok
                    ? `Inside the limit of ${formatPercent(p.consistency_pct / 100, 0)}.`
                    : `Over the limit of ${formatPercent(p.consistency_pct / 100, 0)}. It falls as other days add profit.`
            }
          />
        </Panel>
      </Panels>

      <Panels columns="minmax(0, 3fr) minmax(0, 2fr)">
        <Panel title="What is allowed" flush>
          <ul className={s.allowed}>
            {answers.map(({ allowed, reason, names }) => (
              <li key={reason}>
                <span>
                  {names.map((name) => (
                    <b key={name}>{name}</b>
                  ))}
                </span>
                <span className={cx(s.answer, !allowed && s.no)}>
                  {allowed ? <Check weight="light" size={14} aria-hidden /> : <X weight="light" size={14} aria-hidden />}
                  {allowed ? "Yes" : "No"}
                </span>
                <p>{reason}</p>
              </li>
            ))}
          </ul>
        </Panel>
        <div className={s.stackedPanels}>
          <Panel title="Rules broken" count={st.breaches.length}>
            {st.breaches.length === 0 ? (
              <p className={s.quiet}>{st.trades === 0 ? "Nothing to judge yet." : "None in the trades on record."}</p>
            ) : (
              <ol className={s.breaches}>
                {st.breaches.map((b, i) => (
                  <li key={i}>
                    <b>{RULE_WORD[b.rule] ?? b.rule}</b>
                    <time dateTime={new Date(b.at).toISOString()} className="num">
                      {formatDateTime(b.at, zone)}
                    </time>
                    <p>{b.detail}</p>
                  </li>
                ))}
              </ol>
            )}
          </Panel>
          {st.warnings.length > 0 && (
            <Panel title="Keep in mind" count={st.warnings.length}>
              <ul className={s.notes}>
                {st.warnings.map((x) => (
                  <li key={x}>{x}</li>
                ))}
              </ul>
            </Panel>
          )}
          <Panel title="Trades behind this">
            <div className={s.trades}>
              <Trades id={st.account.id} count={st.trades} />
            </div>
          </Panel>
          <Panel title="Record">
            <KeyValue
              items={[
                { label: "Started", value: formatDate(st.account.started_at, zone) },
                { label: "Starting balance", value: money(st.account.starting_balance_micros) },
                { label: "Balance now", value: money(st.balance_micros) },
              ]}
            />
            {st.account.note && <p className={s.accountNote}>{st.account.note}</p>}
          </Panel>
        </div>
      </Panels>

      <ConfirmDialog
        open={asking}
        danger
        busy={remove.busy}
        title={`Delete ${st.account.alias}?`}
        confirmLabel="Delete account"
        onClose={() => {
          setAsking(false);
          remove.clear();
        }}
        onConfirm={async () => {
          if (!(await remove.run({ id: st.account.id }))) return;
          toast(`${st.account.alias} was deleted. Its trades are still in the journal.`, "done");
          setAsking(false);
          onDeleted();
        }}
      >
        <p>The account and its headroom go. Its trades stay in the journal, and the firm's rules stay on file.</p>
        <Failure error={remove.error} />
      </ConfirmDialog>
    </>
  );
}
