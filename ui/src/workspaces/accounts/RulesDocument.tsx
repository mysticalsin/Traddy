import { ArrowSquareOut } from "@phosphor-icons/react/ArrowSquareOut";
import { type ReactNode, useState } from "react";
import { useAction } from "@/api";
import type { FirmPolicy } from "@/api/types/FirmPolicy";
import type { FundedAccount } from "@/api/types/FundedAccount";
import type { Permission } from "@/api/types/Permission";
import { Button, Checkbox, ConfirmDialog, Field, NumberInput, Panel, Segmented, Select, TextArea, TextInput, toast } from "@/kit";
import s from "./accounts.module.css";
import { DrawdownChoice } from "./Drawdown";
import { FIGURE_COUNT, HOLDING, MICROS, missingFigures, PERMISSIONS, policyName, RESET_ZONES, signatureState } from "./model";
import { Failure, RuleStatus } from "./parts";
import { Signature } from "./Signature";
import { Versions } from "./Versions";

type Patch = (part: Partial<FirmPolicy>) => void;

function Article({ title, children, text }: { title: string; text: string; children: ReactNode }) {
  return (
    <section className={s.article}>
      <header>
        <h3>{title}</h3>
        <p>{text}</p>
      </header>
      <div className={s.articleBody}>{children}</div>
    </section>
  );
}

function Amount({ label, hint, value, onChange }: { label: string; hint: string; value: number | null | undefined; onChange: (micros: number | null) => void }) {
  return (
    <Field label={label} hint={hint}>
      <NumberInput value={value == null ? null : value / MICROS} onChange={(v) => onChange(v === null ? null : Math.round(v * MICROS))} min={0} step={100} suffix="USD" placeholder="Not known" />
    </Field>
  );
}

/** A limit that some firms do not have. 0 is stored for "no such rule", which is an answer; empty means nobody knows. */
function Limit({ label, hint, value, scale = 1, step, suffix, onChange }: { label: string; hint: string; value: number | null | undefined; scale?: number; step?: number; suffix?: string; onChange: (v: number | null) => void }) {
  const none = value === 0;
  return (
    <Field label={label} hint={none ? "Recorded: this firm has no such rule." : hint}>
      <NumberInput
        value={value == null || none ? null : value / scale}
        onChange={(v) => onChange(v === null || v === 0 ? null : scale === 1 ? v : Math.round(v * scale))}
        min={0}
        step={step}
        suffix={suffix}
        placeholder={none ? "No such rule" : "Not known"}
        disabled={none}
      />
      <Checkbox checked={none} onChange={(on) => onChange(on ? 0 : null)} label="The firm has no such rule" />
    </Field>
  );
}

function Allowed({ label, hint, value, options = PERMISSIONS, onChange }: { label: string; hint?: string; value: Permission; options?: typeof PERMISSIONS; onChange: (p: Permission) => void }) {
  return (
    <Field label={label} hint={hint}>
      <Select value={value} options={options} onChange={onChange} />
    </Field>
  );
}

const clock = (min: number) => `${String(Math.floor(min / 60)).padStart(2, "0")}:${String(min % 60).padStart(2, "0")}`;

function News({ value, set }: { value: number | null | undefined; set: Patch }) {
  // A window without its minutes is still "not known", so the choice is remembered here until a number is there.
  const [asked, setAsked] = useState(false);
  const mode = value == null ? (asked ? "window" : "unknown") : value === 0 ? "none" : "window";
  return (
    <>
      <div className={s.double}>
      <Field label="Trading around news" hint={mode === "window" && value == null ? "Enter the minutes, or this counts as not known." : undefined}>
        <Segmented
          value={mode}
          onChange={(next) => {
            setAsked(next === "window");
            set({ news_window_min: next === "none" ? 0 : null });
          }}
          options={[
            { value: "unknown", label: "Not known" },
            { value: "none", label: "No rule" },
            { value: "window", label: "Quiet window" },
          ]}
        />
      </Field>
      </div>
      {mode === "window" && (
        <Field label="Minutes before and after" hint="Around a high-impact release.">
          <NumberInput value={value || null} onChange={(v) => { setAsked(true); set({ news_window_min: v === null || v === 0 ? null : v }); }} min={1} max={1440} suffix="min" />
        </Field>
      )}
    </>
  );
}

/** One set of rules, written as the document a trader fills in and signs. */
export function RulesDocument({
  policy: p,
  saved,
  dirty,
  users,
  zone,
  onChange,
  onDiscard,
  onSaved,
  onDeleted,
}: {
  policy: FirmPolicy;
  /** The version on file. Null for rules that were never saved. */
  saved: FirmPolicy | null;
  dirty: boolean;
  users: readonly FundedAccount[];
  zone: string;
  onChange: (p: FirmPolicy) => void;
  onDiscard: () => void;
  onSaved: (p: FirmPolicy) => void;
  onDeleted: () => void;
}) {
  const save = useAction("accounts.save_policy");
  const remove = useAction("accounts.delete_policy");
  const [asking, setAsking] = useState(false);
  const set: Patch = (part) => onChange({ ...p, ...part });
  const missing = missingFigures(p);
  const trailing = p.drawdown_kind === "trailing_end_of_day" || p.drawdown_kind === "trailing_intraday";
  const page = /^https?:\/\//.test(p.policy_url.trim()) ? p.policy_url.trim() : null;
  const times = [...new Set([...Array.from({ length: 48 }, (_, i) => i * 30), p.reset_min])].sort((a, b) => a - b);
  const next = (saved?.version ?? 1) + 1;

  return (
    <>
      <Panel flush>
        <header className={s.docHead}>
          <div>
            <h2>{p.firm || "New rules"}</h2>
            <p>
              {[p.program, p.stage].filter(Boolean).join(", ") || "Programme and stage not named"}
              {saved?.version != null && <span className="num">Version {saved.version}</span>}
              <RuleStatus status={saved ? signatureState(saved) : "unverified"} />
            </p>
          </div>
          {page && (
            <a className={s.official} href={page} target="_blank" rel="noreferrer">
              Open the firm's page
              <ArrowSquareOut weight="light" size={16} aria-hidden />
            </a>
          )}
        </header>
        <p className={s.docIntro}>
          Traddy does not know this firm's numbers. Copy each one from the firm's own page, and leave a field empty when the page does not say.{" "}
          {missing.length > 0 && (
            <b className="num">
              {missing.length} of {FIGURE_COUNT} figures are still empty: {missing.join(", ")}.
            </b>
          )}
        </p>

        <Article title="Which rules these are" text="One document per programme and stage, because an evaluation and a funded account rarely share limits.">
          <Field label="Firm">
            <TextInput value={p.firm} onChange={(firm) => set({ firm })} autoComplete="off" />
          </Field>
          <Field label="Programme" hint="As the firm names it.">
            <TextInput value={p.program} onChange={(program) => set({ program })} autoComplete="off" />
          </Field>
          <Field label="Stage" hint="Such as evaluation, verification or funded.">
            <TextInput value={p.stage} onChange={(stage) => set({ stage })} autoComplete="off" />
          </Field>
          <Field label="Platform" hint="Where the account is traded.">
            <TextInput value={p.terminal} onChange={(terminal) => set({ terminal })} autoComplete="off" />
          </Field>
          <div className={s.rest}>
            <Field label="Official page" hint="The page the numbers come from. A direct link to the rules is best.">
              <TextInput value={p.policy_url} onChange={(policy_url) => set({ policy_url })} inputMode="url" autoComplete="off" />
            </Field>
          </div>
        </Article>

        <Article title="How much you may lose" text="Breaking either limit normally ends the account. The daily one is measured from the balance at the reset time.">
          <Amount label="Account size" hint="The balance the programme starts with." value={p.account_size_micros} onChange={(account_size_micros) => set({ account_size_micros })} />
          <Limit label="Daily loss limit" hint="The most that may be lost in one trading day." scale={MICROS} step={100} suffix="USD" value={p.daily_loss_micros} onChange={(daily_loss_micros) => set({ daily_loss_micros })} />
          <Amount label="Overall loss limit" hint="The distance to the overall floor." value={p.max_loss_micros} onChange={(max_loss_micros) => set({ max_loss_micros })} />
          <div className={s.wide}>
            <DrawdownChoice value={p.drawdown_kind ?? null} stops={p.trail_stops_at_start === true} onChange={(kind) => set({ drawdown_kind: kind, ...(kind === null || kind === "static" ? { trail_stops_at_start: null } : {}) })} />
          </div>
          {trailing && (
            <div className={s.wide}>
              <Field label="Once the floor reaches the starting balance" hint={p.trail_stops_at_start == null ? "Until you know, Traddy uses the stricter reading: it keeps rising." : undefined}>
                <Segmented
                  value={p.trail_stops_at_start == null ? "unknown" : p.trail_stops_at_start ? "stops" : "rises"}
                  onChange={(v) => set({ trail_stops_at_start: v === "unknown" ? null : v === "stops" })}
                  options={[
                    { value: "unknown", label: "Not known" },
                    { value: "stops", label: "It stops there" },
                    { value: "rises", label: "It keeps rising" },
                  ]}
                />
              </Field>
            </div>
          )}
          <Field label="The trading day resets at" hint="The daily limit starts again at this time, so copy it exactly.">
            <Select value={String(p.reset_min)} options={times.map((m) => ({ value: String(m), label: clock(m) }))} onChange={(v) => set({ reset_min: Number(v) })} />
          </Field>
          <Field label="On this clock">
            <Select value={p.reset_zone} options={RESET_ZONES} onChange={(reset_zone) => set({ reset_zone })} />
          </Field>
        </Article>

        <Article title="What it takes to pass" text="Leave these empty for a stage without a target.">
          <Amount label="Profit target" hint="Profit above the starting balance." value={p.profit_target_micros} onChange={(profit_target_micros) => set({ profit_target_micros })} />
          <Field label="Minimum trading days" hint="Days with at least one closed trade.">
            <NumberInput value={p.min_days ?? null} onChange={(min_days) => set({ min_days: min_days === null ? null : Math.round(min_days) })} min={0} max={365} suffix="days" placeholder="Not known" />
          </Field>
          <Field label="Best day, at most" hint="The consistency rule: one day's largest share of the total profit.">
            <NumberInput value={p.consistency_pct ?? null} onChange={(consistency_pct) => set({ consistency_pct: consistency_pct === 0 ? null : consistency_pct })} min={0} max={100} suffix="%" placeholder="Not known" />
          </Field>
        </Article>

        <Article title="How you may trade" text="What is not known counts as not allowed.">
          <Limit label="Largest size" hint="In contracts or lots, as the firm counts them." value={p.max_qty} onChange={(max_qty) => set({ max_qty })} />
          <Allowed label="Holding overnight" options={HOLDING} value={p.overnight} onChange={(overnight) => set({ overnight })} />
          <Allowed label="Holding over the weekend" options={HOLDING} value={p.weekend} onChange={(weekend) => set({ weekend })} />
          <Allowed label="Automation" hint="Programs that place orders by themselves." value={p.automation} onChange={(automation) => set({ automation })} />
          <Allowed label="Orders from a remote server" hint="Recorded for your reference. Traddy never sends orders." value={p.remote_orders} onChange={(remote_orders) => set({ remote_orders })} />
          <Allowed label="Copying trades between accounts" value={p.copy_trading} onChange={(copy_trading) => set({ copy_trading })} />
          <News value={p.news_window_min} set={set} />
        </Article>

        <Article title="In the firm's own words" text="Anything a number cannot carry. These lines are for you to read; Traddy does not check them.">
          <div className={s.wide}>
            <Field label="Other restrictions" hint="One per line.">
              <TextArea rows={Math.min(8, Math.max(3, p.restrictions.length + 1))} value={p.restrictions.join("\n")} onChange={(text) => set({ restrictions: text === "" ? [] : text.split("\n") })} />
            </Field>
          </div>
          <div className={s.wide}>
            <Field label="Notes" optional>
              <TextArea rows={3} value={p.notes} onChange={(notes) => set({ notes })} />
            </Field>
          </div>
        </Article>

        <Signature policy={p} dirty={dirty} zone={zone} onStale={(stale_after_days) => set({ stale_after_days })} />
      </Panel>

      {saved && (
        <Panel
          title="Versions and use"
          actions={
            <>
              <Button size="sm" disabled={dirty} onClick={() => onChange({ ...saved, id: "", stage: "", verified_at: null, verified_by: null, version: null, updated_at: 0 })}>
                Copy for another stage
              </Button>
              <Button size="sm" onClick={() => setAsking(true)}>
                Delete rules
              </Button>
            </>
          }
        >
          <p className={s.quiet}>{users.length === 0 ? "No account follows these rules." : `Followed by ${users.map((a) => a.alias).join(", ")}.`}</p>
          <Versions policyId={saved.id} zone={zone} />
        </Panel>
      )}

      {dirty && (
        <div className={s.saveBar} role="region" aria-label="Unsaved changes">
          <div>
            <p>
              {saved ? <>Unsaved changes. Saving makes version <span className="num">{next}</span>{saved.verified_at != null && <b> and removes the signature</b>}.</> : "These rules are not saved yet."}
              {!p.firm.trim() && " Enter the firm's name first."}
            </p>
            <Failure error={save.error} />
          </div>
          <div className={s.actions}>
            <Button onClick={() => { save.clear(); onDiscard(); }}>Discard</Button>
            <Button
              variant="primary"
              busy={save.busy}
              disabled={!p.firm.trim()}
              onClick={async () => {
                const done = await save.run({ ...p, restrictions: p.restrictions.map((r) => r.trim()).filter(Boolean) });
                if (!done) return;
                toast(`The rules for ${policyName(done)} were saved`, "done");
                onSaved(done);
              }}
            >
              Save rules
            </Button>
          </div>
        </div>
      )}

      <ConfirmDialog
        open={asking}
        danger
        busy={remove.busy}
        title={`Delete the rules for ${saved ? policyName(saved) : ""}?`}
        confirmLabel="Delete rules"
        onClose={() => {
          setAsking(false);
          remove.clear();
        }}
        onConfirm={async () => {
          if (!saved || !(await remove.run({ id: saved.id }))) return;
          toast("The rules were deleted", "done");
          setAsking(false);
          onDeleted();
        }}
      >
        <p>The numbers and the signature go. The review log keeps the record that they existed.</p>
        <Failure error={remove.error} />
      </ConfirmDialog>
    </>
  );
}
