import { useState } from "react";
import { useAction } from "@/api";
import type { FirmPolicy } from "@/api/types/FirmPolicy";
import type { FundedAccount } from "@/api/types/FundedAccount";
import { Button, DateTimeInput, Dialog, Field, NumberInput, Select, TextArea, TextInput, toast } from "@/kit";
import s from "./accounts.module.css";
import { blankAccount, MICROS, money, policyName } from "./model";
import { Failure } from "./parts";

function Form({
  initial,
  policies,
  zone,
  onSaved,
  onRules,
}: {
  initial: FundedAccount | "new";
  policies: readonly FirmPolicy[];
  zone: string;
  onSaved: (a: FundedAccount) => void;
  onRules: () => void;
}) {
  const save = useAction("accounts.save");
  const [draft, setDraft] = useState<FundedAccount>(() =>
    initial === "new" ? { ...blankAccount(policies.find((p) => p.verified_at != null) ?? undefined), started_at: Math.floor(Date.now() / 60_000) * 60_000 } : initial,
  );
  const set = (part: Partial<FundedAccount>) => setDraft((now) => ({ ...now, ...part }));
  const policy = policies.find((p) => p.id === draft.policy_id);
  const size = policy?.account_size_micros;
  const ready = draft.alias.trim() !== "" && draft.policy_id !== "" && draft.starting_balance_micros > 0 && draft.started_at > 0;
  return (
    <form
      className={s.form}
      onSubmit={async (e) => {
        e.preventDefault();
        if (!ready || save.busy) return;
        const saved = await save.run(draft);
        if (!saved) return;
        toast(`${saved.alias} was saved`, "done");
        onSaved(saved);
      }}
    >
      <Field label="Nickname" hint="Any name you will recognise. Never the account number: Traddy refuses to store one.">
        <TextInput value={draft.alias} onChange={(alias) => set({ alias })} data-autofocus autoComplete="off" />
      </Field>
      <Field label="Rules it follows" hint={policy && policy.verified_at == null ? "These rules have not been checked, so the account starts as watch only." : undefined}>
        <Select
          value={draft.policy_id || null}
          placeholder="Choose the firm's rules"
          onChange={(policy_id) => {
            const next = policies.find((p) => p.id === policy_id)?.account_size_micros;
            // The size on file is offered, and never replaces an amount already typed.
            set({ policy_id, ...(draft.starting_balance_micros === 0 && next ? { starting_balance_micros: next } : {}) });
          }}
          options={policies.map((p) => ({ value: p.id, label: policyName(p) }))}
        />
      </Field>
      <div className={s.pairWide}>
        <Field label="Starting balance" hint={size && size !== draft.starting_balance_micros ? `The rules say ${money(size)}.` : undefined}>
          <NumberInput
            value={draft.starting_balance_micros > 0 ? draft.starting_balance_micros / MICROS : null}
            onChange={(v) => set({ starting_balance_micros: v === null ? 0 : Math.round(v * MICROS) })}
            min={0}
            step={1000}
            suffix="USD"
          />
        </Field>
        <Field label="Trading since" hint="Only trades opened after this count.">
          <DateTimeInput value={draft.started_at || null} onChange={(at) => set({ started_at: at ?? 0 })} zone={zone} />
        </Field>
      </div>
      <Field label="Note" optional>
        <TextArea rows={2} value={draft.note} onChange={(note) => set({ note })} />
      </Field>
      <Failure error={save.error} />
      <div className={s.actions}>
        <Button onClick={onRules}>Go to firm rules</Button>
        <Button type="submit" variant="primary" busy={save.busy} disabled={!ready}>
          Save account
        </Button>
      </div>
    </form>
  );
}

export function AccountForm({
  account,
  onClose,
  ...rest
}: {
  account: FundedAccount | "new" | null;
  policies: readonly FirmPolicy[];
  zone: string;
  onClose: () => void;
  onSaved: (a: FundedAccount) => void;
  onRules: () => void;
}) {
  return (
    <Dialog open={account !== null} onClose={onClose} title={account === "new" ? "Add a funded account" : "Change this account"} width={560}>
      {account && <Form initial={account} {...rest} />}
    </Dialog>
  );
}
