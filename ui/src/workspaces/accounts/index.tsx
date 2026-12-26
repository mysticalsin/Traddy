import { Plus } from "@phosphor-icons/react/Plus";
import { useEffect, useRef, useState } from "react";
import { useQuery } from "@/api";
import type { FirmPolicy } from "@/api/types/FirmPolicy";
import type { FundedAccount } from "@/api/types/FundedAccount";
import { Button, Tabs, Toolbar, Workspace } from "@/kit";
import { useHandoff } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { useCommands } from "@/shell/commands";
import { useDisplayZone } from "@/shell/status";
import { AccountForm } from "./AccountForm";
import { Accounts } from "./Accounts";
import s from "./accounts.module.css";
import { Connections } from "./Connections";
import { blankPolicy } from "./model";
import { PassRate } from "./PassRate";
import { Rules } from "./Rules";

type Tab = "accounts" | "rules" | "pass" | "connections";

export default function FundedAccounts() {
  const zone = useDisplayZone();
  const [tab, setTab] = useState<Tab>("accounts");
  const [accountId, setAccountId] = useState<string | null>(null);
  const [policyId, setPolicyId] = useState<string | null>(null);
  /** Unsaved changes to a set of rules. Kept here so that a look at another tab does not lose them. */
  const [draft, setDraft] = useState<FirmPolicy | null>(null);
  const [form, setForm] = useState<FundedAccount | "new" | null>(null);
  const accounts = useQuery("accounts.list", {});
  const policies = useQuery("accounts.policies", {});

  const frame = useRef<HTMLDivElement>(null);
  useEffect(() => {
    frame.current?.parentElement?.scrollTo(0, 0);
  }, [tab]);

  const openRules = (id: string) => {
    // Changes that were not saved keep their place: the reader decides about them there.
    if (!draft) setPolicyId(id);
    setTab("rules");
  };
  const addRules = () => {
    if (!draft) setDraft(blankPolicy());
    setTab("rules");
  };

  useHandoff("accounts", (note) => {
    if (note.accountId) {
      setAccountId(note.accountId);
      setTab("accounts");
    }
    if (note.policyId) openRules(note.policyId);
  });
  useHotkeys([{ combo: "n", label: "Add an account, or rules", group: "Funded accounts", run: () => (tab === "rules" ? addRules() : setForm("new")) }]);
  useCommands("Funded accounts", [
    { id: "add", label: "Add a funded account", run: () => setForm("new") },
    { id: "rules", label: "Add firm rules", keywords: "policy limits drawdown", run: addRules },
    { id: "pass", label: "Estimate how often trades would pass", keywords: "simulate monte carlo evaluation", run: () => setTab("pass") },
    { id: "connections", label: "Show connections and their state", keywords: "adapters broker metatrader", run: () => setTab("connections") },
    ...(accounts.data ?? []).map((a) => ({
      id: `open-${a.id}`,
      label: `Open account ${a.alias}`,
      run: () => {
        setAccountId(a.id);
        setTab("accounts");
      },
    })),
  ]);

  return (
    <Workspace
      title="Funded accounts"
      subtitle="The firm's rules, and how much room is left before one breaks"
      actions={
        tab === "rules" ? (
          <Button icon={<Plus weight="light" size={16} />} disabled={draft !== null} onClick={addRules}>
            Add rules
          </Button>
        ) : (
          <Button icon={<Plus weight="light" size={16} />} onClick={() => setForm("new")}>
            Add account
          </Button>
        )
      }
      toolbar={
        <Toolbar label="Funded account views">
          <Tabs<Tab>
            label="Funded account views"
            value={tab}
            onChange={setTab}
            items={[
              { key: "accounts", label: "Headroom" },
              { key: "rules", label: "Firm rules" },
              { key: "pass", label: "Pass rate" },
              { key: "connections", label: "Connections" },
            ]}
          />
        </Toolbar>
      }
    >
      <div ref={frame} className={s.frame}>
        {tab === "accounts" && (
          <Accounts accounts={accounts} policies={policies.data ?? []} zone={zone} selected={accountId} onSelect={setAccountId} onAdd={() => setForm("new")} onEdit={setForm} onRules={openRules} />
        )}
        {tab === "rules" && <Rules policies={policies} accounts={accounts.data ?? []} zone={zone} selected={policyId} onSelect={setPolicyId} draft={draft} onDraft={setDraft} onAdd={addRules} />}
        {tab === "pass" && <PassRate policies={policies} onRules={openRules} />}
        {tab === "connections" && <Connections />}
      </div>
      <AccountForm
        account={form}
        policies={policies.data ?? []}
        zone={zone}
        onClose={() => setForm(null)}
        onSaved={(a) => {
          setForm(null);
          setAccountId(a.id);
          setTab("accounts");
        }}
        onRules={() => {
          setForm(null);
          setTab("rules");
        }}
      />
    </Workspace>
  );
}
