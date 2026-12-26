import { type Provider, type ProviderStatus, useAction, useQuery } from "@/api";
import { Button, KeyValue, Panel, panelState, Switch, Tag, toast } from "@/kit";
import { formatDuration, formatQuantity } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { Failure, Lead } from "./parts";
import s from "./preferences.module.css";

const STATE: Record<ProviderStatus, { word: string; meaning: string; warn?: boolean }> = {
  ready: { word: "Ready", meaning: "It is installed and answered when asked for its version." },
  disabled: { word: "Off", meaning: "It is installed. Traddy does not use it until you switch it on." },
  not_found: { word: "Not found", meaning: "No program with this name is on this computer's search path." },
  broken: { word: "Not working", meaning: "It is installed but did not answer.", warn: true },
  unavailable: { word: "Not available", meaning: "It cannot be used in this version of Traddy." },
};

function Model({ p }: { p: Provider }) {
  const set = useAction("swarm.set_provider");
  const state = STATE[p.status];
  const usable = p.status === "ready" || p.status === "disabled" || p.enabled;
  return (
    <li className={s.model}>
      <div className={s.modelHead}>
        <h3 className={s.settingName}>{p.name}</h3>
        <Tag tone={state.warn ? "warn" : p.enabled ? "strong" : undefined}>{p.enabled && p.status === "ready" ? "On" : state.word}</Tag>
        {usable && (
          <div className={s.modelSwitch}>
            <Switch
              label={p.enabled ? "In use" : "Use for advice"}
              checked={p.enabled}
              disabled={set.busy}
              onChange={async (enabled) => {
                if (await set.run({ id: p.id, enabled })) toast(enabled ? `${p.name} is on. It answers only when you ask.` : `${p.name} is off`, "done");
              }}
            />
          </div>
        )}
      </div>
      <div className={s.modelText}>
        <p className={s.quiet}>{p.note || state.meaning}</p>
        <Failure title={`${p.name} was not changed`} error={set.error} />
      </div>
      {(p.version || p.path || p.calls > 0) && (
        <KeyValue
          items={[
            ...(p.version ? [{ label: "Version", value: p.version }] : []),
            ...(p.path ? [{ label: "Program", value: p.path }] : []),
            ...(p.calls > 0
              ? [
                  { label: "Asked", value: `${formatQuantity(p.calls)} times, ${p.failures === 0 ? "none failed" : `${formatQuantity(p.failures)} failed`}` },
                  ...(p.p50_ms != null ? [{ label: "Time to answer", value: `${formatDuration(p.p50_ms)} typical${p.p95_ms != null ? `, ${formatDuration(p.p95_ms)} for the slowest 5%` : ""}` }] : []),
                ]
              : []),
          ]}
        />
      )}
    </li>
  );
}

export function Models({ host }: { host: "server" | "browser" | undefined }) {
  const providers = useQuery("swarm.providers", {});
  const list = [...(providers.data ?? [])].sort((a, b) => Number(b.status !== "not_found") - Number(a.status !== "not_found"));
  const on = list.filter((p) => p.enabled).length;
  const found = list.filter((p) => p.status !== "not_found" && p.status !== "unavailable").length;
  const browser = host === "browser";

  return (
    <>
      <Lead
        section="Models"
        word={!providers.data && !browser ? (providers.error ? "Models are not known" : "Looking for models") : on > 0 ? (on === 1 ? "1 model is on" : `${on} models are on`) : "No model is in use"}
        reason="A language model can comment on a review of a setup, when you ask it to. Its advice is shown beside the verdict and never changes it. Traddy works fully without one."
      >
        <Button onClick={() => openWith("swarm", {})}>Open the swarm</Button>
      </Lead>
      <div className={s.panels}>
        <Panel
          title="Programs on this computer"
          count={browser || !providers.data ? undefined : found}
          state={
            browser
              ? {
                  kind: "empty",
                  title: "This version cannot start programs",
                  reason: "You are using Traddy inside the browser, where a page may not run anything on your computer. Install the Traddy program and open it from there: models with a command-line program then appear here.",
                  action: <Button onClick={() => openWith("preferences", { section: "data" })}>Back up to move your data</Button>,
                }
              : panelState(providers, {
                  failed: "The list of programs could not be read",
                  isEmpty: (d) => d.length === 0,
                  empty: {
                    title: "No model program was found",
                    reason: "Traddy looks for command-line programs of language models that you installed yourself. Install one, sign in to it in a terminal, then look again.",
                    action: <Button onClick={providers.refetch}>Look again</Button>,
                  },
                })
          }
          actions={
            !browser &&
            list.length > 0 && (
              <Button size="sm" variant="quiet" busy={providers.fetching} onClick={providers.refetch}>
                Look again
              </Button>
            )
          }
        >
          <p className={s.quiet}>Traddy knows the programs below and looks for them at most once a minute.</p>
          <ul className={s.models}>
            {list.map((p) => (
              <Model key={p.id} p={p} />
            ))}
          </ul>
        </Panel>
        <div className={s.pair}>
          <Panel title="What is sent">
            <ul className={s.points}>
              <li>Facts about one market at one moment: its price and levels, the wave state, the idea with its stop and target, the evidence, the session and news timing.</li>
              <li>Only when you press the button that asks. Nothing runs in the background.</li>
            </ul>
          </Panel>
          <Panel title="What is never sent">
            <ul className={s.points}>
              <li>Your balance, limits, accounts, trades, journal notes or documents.</li>
              <li>Passwords and keys. Traddy does not have any: the program uses its own sign-in.</li>
            </ul>
          </Panel>
        </div>
      </div>
    </>
  );
}
