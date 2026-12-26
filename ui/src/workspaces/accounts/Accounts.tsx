import { useQuery, type Query } from "@/api";
import type { FirmPolicy } from "@/api/types/FirmPolicy";
import type { FundedAccount } from "@/api/types/FundedAccount";
import { Button, EmptyState, Panel, panelState } from "@/kit";
import { cx } from "@/lib/cx";
import s from "./accounts.module.css";
import { AccountStatusView } from "./AccountStatusView";
import { money, policyName } from "./model";

/** The accounts on the left, the headroom of one of them on the right. */
export function Accounts({
  accounts,
  policies,
  zone,
  selected,
  onSelect,
  onAdd,
  onEdit,
  onRules,
}: {
  accounts: Query<FundedAccount[]>;
  policies: readonly FirmPolicy[];
  zone: string;
  selected: string | null;
  onSelect: (id: string | null) => void;
  onAdd: () => void;
  onEdit: (a: FundedAccount) => void;
  onRules: (policyId: string) => void;
}) {
  const current = accounts.data?.find((a) => a.id === selected) ?? accounts.data?.[0];
  const status = useQuery("accounts.status", { id: current?.id ?? "" }, { enabled: current !== undefined, every: 15_000 });
  const state = panelState(accounts, { failed: "The accounts could not be read", lines: 8 });
  if (state) return <Panel state={state} />;
  if (!current)
    return (
      <Panel>
        <div className={s.blank}>
          <EmptyState
            title="No funded account yet"
            reason="Add one by nickname and Traddy shows how much it can still lose, today and overall, before the firm's rules break. It needs the rules first, because Traddy never guesses a limit."
            action={
              <>
                <Button variant="primary" onClick={onAdd}>
                  Add account
                </Button>
                <Button onClick={() => onRules(policies[0]?.id ?? "")}>Fill in firm rules</Button>
              </>
            }
          />
        </div>
      </Panel>
    );
  return (
    <div className={s.withList}>
      <nav className={s.list} aria-label="Accounts">
        <ul>
          {accounts.data?.map((a) => {
            const policy = policies.find((p) => p.id === a.policy_id);
            return (
              <li key={a.id}>
                <button type="button" className={cx(s.item, a.id === current.id && s.itemOn)} aria-current={a.id === current.id || undefined} onClick={() => onSelect(a.id)}>
                  <b>{a.alias}</b>
                  <span>{policy ? policyName(policy) : "Rules missing"}</span>
                  <span className="num">
                    {money(a.starting_balance_micros)}
                    {policy && policy.verified_at == null && <em>Rules not checked</em>}
                  </span>
                </button>
              </li>
            );
          })}
        </ul>
      </nav>
      <div className={s.main}>
        <AccountStatusView key={current.id} query={status} zone={zone} onEdit={() => onEdit(current)} onDeleted={() => onSelect(null)} onRules={() => onRules(current.policy_id)} />
      </div>
    </div>
  );
}
