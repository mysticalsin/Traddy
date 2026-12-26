import { useState } from "react";
import { useAction, useQuery } from "@/api";
import type { FirmPolicy } from "@/api/types/FirmPolicy";
import { Button, Checkbox, Field, NumberInput, TextInput, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDate } from "@/lib/format";
import s from "./accounts.module.css";
import { DAY, signatureState } from "./model";
import { Failure } from "./parts";

/** The foot of the document: who compared it with the firm's page, and when. */
export function Signature({ policy: p, dirty, zone, onStale }: { policy: FirmPolicy; dirty: boolean; zone: string; onStale: (days: number) => void }) {
  const reviewer = useQuery("settings.get", {}).data?.reviewer_name ?? "";
  const sign = useAction("accounts.sign_policy");
  const [name, setName] = useState<string | null>(null);
  const [checked, setChecked] = useState(false);
  const [again, setAgain] = useState(false);
  const state = signatureState(p);
  const who = name ?? reviewer;
  const open = state !== "verified" || again;
  const until = p.verified_at == null ? null : p.verified_at + p.stale_after_days * DAY;

  return (
    <section className={s.signature} aria-label="Signature">
      <div className={s.signed}>
        {p.verified_at != null ? (
          <>
            <p className={s.signedName}>{p.verified_by}</p>
            <p className={cx(s.signedLine, "num")}>Checked against the firm's page on {formatDate(p.verified_at, zone)}</p>
            {until !== null && (
              <p className={cx(state === "stale" && s.warn, "num")}>
                {state === "stale" ? `Out of date since ${formatDate(until, zone)}. Firms change their rules, so accounts are watch only until you check again.` : `Check again by ${formatDate(until, zone)}.`}
              </p>
            )}
          </>
        ) : (
          <>
            <p className={cx(s.signedName, s.unsigned)}>Not signed</p>
            <p className={s.signedLine}>Accounts under these rules are watch only until someone has compared every number with the firm's page.</p>
          </>
        )}
        <Field label="A check counts for">
          <NumberInput value={p.stale_after_days} onChange={(v) => v !== null && onStale(Math.round(v))} min={1} max={366} suffix="days" />
        </Field>
      </div>
      <div className={s.signForm}>
        {dirty ? (
          <p className={s.quiet}>Save the changes first. A signature is for one saved version.</p>
        ) : open ? (
          <form
            onSubmit={async (e) => {
              e.preventDefault();
              if (!checked || !who.trim() || sign.busy) return;
              if (!(await sign.run({ id: p.id, name: who.trim(), confirmed: checked }))) return;
              toast("The rules are signed", "done");
              setChecked(false);
              setAgain(false);
            }}
          >
            <Checkbox checked={checked} onChange={setChecked} label="I have checked this against the firm's page" hint="Every number, the reset time and what is allowed." />
            <Field label="Your name" hint={`Dated ${formatDate(Date.now(), zone)}. Stays on this machine.`}>
              <TextInput value={who} onChange={setName} autoComplete="name" />
            </Field>
            <Failure error={sign.error} />
            <div className={s.actions}>
              {again && <Button onClick={() => setAgain(false)}>Cancel</Button>}
              <Button type="submit" variant="primary" busy={sign.busy} disabled={!checked || !who.trim()}>
                Sign
              </Button>
            </div>
          </form>
        ) : (
          <Button onClick={() => setAgain(true)}>I checked it again</Button>
        )}
      </div>
    </section>
  );
}
