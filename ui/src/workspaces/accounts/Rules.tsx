import { useState } from "react";
import type { Query } from "@/api";
import type { FirmPolicy } from "@/api/types/FirmPolicy";
import type { FundedAccount } from "@/api/types/FundedAccount";
import { Button, ConfirmDialog, EmptyState, Panel, panelState } from "@/kit";
import { cx } from "@/lib/cx";
import s from "./accounts.module.css";
import { FIGURE_COUNT, missingFigures, signatureState } from "./model";
import { RuleStatus } from "./parts";
import { RulesDocument } from "./RulesDocument";

/** The sets of rules on the left, one of them as a document on the right. */
export function Rules({
  policies,
  accounts,
  zone,
  selected,
  onSelect,
  draft,
  onDraft,
  onAdd,
}: {
  policies: Query<FirmPolicy[]>;
  accounts: readonly FundedAccount[];
  zone: string;
  selected: string | null;
  onSelect: (id: string | null) => void;
  draft: FirmPolicy | null;
  onDraft: (p: FirmPolicy | null) => void;
  onAdd: () => void;
}) {
  /** Where the reader wanted to go while there were unsaved changes. */
  const [leaving, setLeaving] = useState<string | null>(null);
  const state = panelState(policies, { failed: "The firm rules could not be read", lines: 8 });
  if (state) return <Panel state={state} />;
  const all = policies.data ?? [];
  const isNew = draft?.id === "";
  const saved = isNew ? null : (all.find((p) => p.id === (draft?.id ?? selected)) ?? all[0] ?? null);
  const shown = draft ?? saved;
  if (!shown)
    return (
      <Panel>
        <div className={s.blank}>
          <EmptyState
            title="No firm rules on file"
            reason="Write down the limits from the firm's own page, then sign that you compared them. Accounts are judged by these rules and nothing else."
            action={
              <Button variant="primary" onClick={onAdd}>
                Add rules
              </Button>
            }
          />
        </div>
      </Panel>
    );
  return (
    <div className={s.withList}>
      <nav className={s.list} aria-label="Firm rules">
        <ul>
          {isNew && (
            <li>
              <button type="button" className={cx(s.item, s.itemOn)} aria-current>
                <b>{draft?.firm || "New rules"}</b>
                <span>Not saved yet</span>
              </button>
            </li>
          )}
          {all.map((p) => {
            const on = !isNew && p.id === shown.id;
            const blank = missingFigures(p).length;
            return (
              <li key={p.id}>
                <button type="button" className={cx(s.item, on && s.itemOn)} aria-current={on || undefined} onClick={() => (draft && !on ? setLeaving(p.id) : onSelect(p.id))}>
                  <b>{p.firm}</b>
                  <span>{[p.program, p.stage].filter(Boolean).join(", ") || "No programme named"}</span>
                  <span className="num">
                    <RuleStatus status={signatureState(p)} />
                    {blank > 0 && (
                      <em>
                        {blank} of {FIGURE_COUNT} empty
                      </em>
                    )}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      </nav>
      <div className={s.main}>
        <RulesDocument
          key={shown.id || "new"}
          policy={shown}
          saved={saved}
          dirty={draft !== null}
          users={accounts.filter((a) => a.policy_id === shown.id)}
          zone={zone}
          onChange={(next) => onDraft(saved && JSON.stringify(next) === JSON.stringify(saved) ? null : next)}
          onDiscard={() => onDraft(null)}
          onSaved={(p) => {
            onDraft(null);
            onSelect(p.id);
          }}
          onDeleted={() => {
            onDraft(null);
            onSelect(null);
          }}
        />
      </div>
      <ConfirmDialog
        open={leaving !== null}
        danger
        title="Discard your changes?"
        confirmLabel="Discard changes"
        onClose={() => setLeaving(null)}
        onConfirm={() => {
          onDraft(null);
          onSelect(leaving);
          setLeaving(null);
        }}
      >
        <p>The changes to {shown.firm || "the new rules"} have not been saved.</p>
      </ConfirmDialog>
    </div>
  );
}
