import { useState } from "react";
import { useAction } from "@/api";
import type { Instrument } from "@/api/types/Instrument";
import type { Trade } from "@/api/types/Trade";
import type { TradePlan } from "@/api/types/TradePlan";
import { Button, Dialog, errorText, Field, NumberInput, TextArea } from "@/kit";
import { cx } from "@/lib/cx";
import { formatPrice, formatQuantity, MISSING } from "@/lib/format";
import s from "./Detail.module.css";

const EMPTY: TradePlan = { entry: null, stop: null, target: null, qty: null, reason: "" };

/** What was meant against what was done, line by line. */
export function PlanTable({ trade: t, instrument }: { trade: Trade; instrument: Instrument | undefined }) {
  const [editing, setEditing] = useState(false);
  const decimals = instrument?.price_decimals ?? 2;
  const price = (v: number | null | undefined) => formatPrice(v, decimals);
  const plan = t.plan;
  const sign = t.direction === "long" ? 1 : -1;
  /** In words, because a plus or minus alone does not say who gained by it. */
  const gap = (planned: number | null | undefined, done: number | null | undefined, worse: string, better: string, towards: 1 | -1) => {
    if (typeof planned !== "number" || typeof done !== "number") return MISSING;
    const d = (done - planned) * sign * towards;
    return Number(Math.abs(d).toFixed(decimals)) === 0 ? "As planned" : `${price(Math.abs(d))} ${d > 0 ? worse : better}`;
  };
  const rows = [
    ["Entry", price(plan?.entry), price(t.entry_price), gap(plan?.entry, t.entry_price, "worse", "better", 1)],
    ["Stop", price(plan?.stop), price(t.stop_loss), gap(plan?.stop, t.stop_loss, "wider", "tighter", -1)],
    ["Target", price(plan?.target), price(t.take_profit), gap(plan?.target, t.take_profit, "further", "nearer", 1)],
    ["Exit", MISSING, price(t.exit_price), MISSING],
    ["Size", formatQuantity(plan?.qty), formatQuantity(t.qty), typeof plan?.qty === "number" ? (plan.qty === t.qty ? "As planned" : `${formatQuantity(Math.abs(t.qty - plan.qty))} ${t.qty > plan.qty ? "larger" : "smaller"}`) : MISSING],
  ];
  return (
    <>
      <h3 className={s.sectionTitle}>
        Plan against what happened
        <Button size="sm" variant="quiet" onClick={() => setEditing(true)}>
          {plan ? "Edit plan" : "Write the plan"}
        </Button>
      </h3>
      {plan ? (
        <>
          <table className={cx(s.plan, "num")}>
            <thead>
              <tr>
                <th scope="col">Part</th>
                <th scope="col">Planned</th>
                <th scope="col">Happened</th>
                <th scope="col">Difference</th>
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <tr key={r[0]}>
                  <th scope="row">{r[0]}</th>
                  <td>{r[1]}</td>
                  <td>{r[2]}</td>
                  <td className={s.dim}>{r[3]}</td>
                </tr>
              ))}
            </tbody>
          </table>
          {plan.reason && <p className={s.reason}>{plan.reason}</p>}
        </>
      ) : (
        <p className={s.dim}>No plan was written before this trade, so there is nothing to hold it against.</p>
      )}
      {editing && <PlanDialog trade={t} decimals={decimals} qtyLabel={instrument?.qty_label} step={instrument?.qty_step ?? 0.01} onClose={() => setEditing(false)} />}
    </>
  );
}

function PlanDialog({ trade, decimals, qtyLabel, step, onClose }: { trade: Trade; decimals: number; qtyLabel?: string; step: number; onClose: () => void }) {
  const [plan, setPlan] = useState<TradePlan>(trade.plan ?? EMPTY);
  const save = useAction("journal.update");
  const set = (patch: Partial<TradePlan>) => setPlan((p) => ({ ...p, ...patch }));
  const tick = 10 ** -decimals;
  const blank = plan.reason.trim() === "" && [plan.entry, plan.stop, plan.target, plan.qty].every((v) => v === null || v === undefined);
  return (
    <Dialog
      open
      onClose={onClose}
      title={trade.plan ? "Edit the plan" : "Write the plan"}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button variant="primary" busy={save.busy} disabled={blank} onClick={async () => (await save.run({ id: trade.id, patch: { plan } })) && onClose()}>
            Save plan
          </Button>
        </>
      }
    >
      <div className={s.form}>
        <p>Written after the fact, so put down only what you really meant to do at the time.</p>
        <div className={s.pair}>
          <Field label="Entry">
            <NumberInput value={plan.entry ?? null} onChange={(entry) => set({ entry })} step={tick} min={0} />
          </Field>
          <Field label="Size">
            <NumberInput value={plan.qty ?? null} onChange={(qty) => set({ qty })} step={step} min={0} suffix={qtyLabel} />
          </Field>
          <Field label="Stop">
            <NumberInput value={plan.stop ?? null} onChange={(stop) => set({ stop })} step={tick} min={0} />
          </Field>
          <Field label="Target">
            <NumberInput value={plan.target ?? null} onChange={(target) => set({ target })} step={tick} min={0} />
          </Field>
        </div>
        <Field label="Reason">
          <TextArea rows={4} value={plan.reason} onChange={(reason) => set({ reason })} />
        </Field>
        {save.error && (
          <p className={s.loss} role="alert">
            The plan was not saved. {errorText(save.error)}
          </p>
        )}
      </div>
    </Dialog>
  );
}
