import { EnvelopeSimple } from "@phosphor-icons/react/EnvelopeSimple";
import { EnvelopeSimpleOpen } from "@phosphor-icons/react/EnvelopeSimpleOpen";
import { useState } from "react";
import { type Experiment, useAction } from "@/api";
import { Button, Dialog, errorText, Field, TextArea, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate, formatDateTime, formatMoney, formatR } from "@/lib/format";
import { count, span } from "./words";
import s from "./Report.module.css";

/** The sealed envelope: data nobody has seen, that can be looked at exactly once. */
export function Holdout({ e, zone, asking, setAsking }: { e: Experiment; zone: string; asking: boolean; setAsking: (open: boolean) => void }) {
  const h = e.holdout;
  const period = `${formatDate(h.from, zone)} to ${formatDate(h.to, zone)}`;
  const r = h.result?.expectancy_r;
  if (!h.sealed)
    return (
      <div className={cx(s.envelope, s.opened)}>
        <EnvelopeSimpleOpen weight="thin" size={36} aria-hidden />
        <div>
          <h3>Holdout opened {formatDateTime(h.opened_at, zone)}</h3>
          {h.result && (
            <p className="num">
              {h.result.n === 0 ? (
                "The strategy made no trades in it."
              ) : (
                <>
                  <b className={cx((r?.value ?? h.result.net_micros) < 0 && s.loss)}>{r ? `${formatR(r.value)} per trade` : formatMoney(h.result.net_micros)}</b>
                  {r && ` (${span(r)})`}, n = {h.result.n}, net <span className={cx(h.result.net_micros < 0 && s.loss)}>{formatMoney(h.result.net_micros, { decimals: 0 })}</span>
                </>
              )}
            </p>
          )}
          <p className={s.note}>
            {period}. {h.times_opened > 1 ? <span className={s.warnText}>{`This period has now been looked at ${h.times_opened} times, so it is no longer a clean test.`}</span> : "This was its only look. It cannot be sealed again."}
          </p>
        </div>
      </div>
    );
  return (
    <div className={cx(s.envelope, s.sealed)}>
      <EnvelopeSimple weight="thin" size={36} aria-hidden />
      <div>
        <h3>The holdout is sealed</h3>
        <p className={s.note}>
          {period}. No part of this report has seen it.{h.times_opened > 0 && <span className={s.warnText}>{` Earlier experiments looked at this period ${count(h.times_opened, "time")}, so it is no longer clean.`}</span>}
        </p>
      </div>
      {e.status === "done" && <Button onClick={() => setAsking(true)}>Open the holdout</Button>}
      <OpenDialog e={e} open={asking && e.status === "done"} onClose={() => setAsking(false)} period={period} />
    </div>
  );
}

function OpenDialog({ e, open, onClose, period }: { e: Experiment; open: boolean; onClose: () => void; period: string }) {
  const action = useAction("research.open_holdout");
  const [reason, setReason] = useState("");
  const close = () => {
    action.clear();
    onClose();
  };
  const run = async () => {
    if (!reason.trim() || action.busy) return;
    if (!(await action.run({ id: e.id, reason: reason.trim() }))) return;
    setReason("");
    onClose();
    toast("The holdout is open. Its result is in the report.", "done");
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      title="Open the sealed holdout?"
      footer={
        <>
          <Button onClick={close}>Keep it sealed</Button>
          <Button variant="danger" busy={action.busy} disabled={!reason.trim()} onClick={() => void run()}>
            Open it, once
          </Button>
        </>
      }
    >
      <div className={s.dialog}>
        <p>
          <b>This can happen once.</b> After it, {period} is data you have seen. If you then change the strategy, you will need later data for the next honest test.
        </p>
        {e.holdout.times_opened > 0 && <p className={s.warnText}>Earlier experiments have already looked at this period {count(e.holdout.times_opened, "time")}. The promotion check for a clean holdout will not pass.</p>}
        <Field label="Why now?" hint="Kept in the audit trail with the time" error={action.error ? errorText(action.error) : null}>
          <TextArea data-autofocus rows={3} value={reason} onChange={setReason} placeholder="The settings are final and every other check has been read." />
        </Field>
      </div>
    </Dialog>
  );
}
