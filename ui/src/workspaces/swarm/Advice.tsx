import { useEffect, useState } from "react";
import { type Provider, type ProviderStatus, type SwarmReview, useAction, useQuery } from "@/api";
import { Button, EmptyState, errorText, Panel, panelState, Select, Tag, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDuration } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { useNow } from "@/lib/hooks";
import { Argument } from "./Bench";
import { VOTE } from "./labels";
import s from "./swarm.module.css";

const STATUS: Record<ProviderStatus, string> = {
  ready: "Ready",
  not_found: "Not found",
  disabled: "Found, switched off",
  broken: "Does not start",
  unavailable: "Not available here",
};

const seconds = (ms: number) => `${(ms / 1000).toFixed(ms < 10_000 ? 1 : 0)} s`;

function cost(p: Provider): string {
  if (p.p50_ms == null) return "No call yet, so its time is unknown. Up to a minute is normal.";
  const usual = `Usually ${seconds(p.p50_ms)}${p.p95_ms == null ? "" : `, at worst about ${seconds(p.p95_ms)}`}`;
  return `${usual}, over ${p.calls} ${p.calls === 1 ? "call" : "calls"}${p.failures > 0 ? `, ${p.failures} failed` : ""}.`;
}

function Waiting({ since, name }: { since: number; name: string }) {
  const now = useNow(1000);
  return (
    <p className={cx(s.quietText, "num")}>
      {name} is reading the case. {formatDuration(Math.max(0, now - since))} so far.
    </p>
  );
}

/** A language model may comment on a review. The engine keeps its opinion apart and never counts it. */
export function Advice({ review }: { review: SwarmReview }) {
  const providers = useQuery("swarm.providers", {});
  const ask = useAction("swarm.ask");
  const [picked, setPicked] = useState<string | null>(null);
  const [since, setSince] = useState(0);
  const [took, setTook] = useState<{ review: string; name: string; ms: number } | null>(null);
  const given = review.opinions.filter((o) => o.advisory);
  const usable = (providers.data ?? []).filter((p) => p.enabled && p.status === "ready");
  const chosen = usable.find((p) => p.id === picked) ?? usable[0];
  const nameOf = (id: string) => providers.data?.find((p) => p.id === id)?.name ?? id;

  // An error belongs to the review it was asked about.
  const { clear } = ask;
  useEffect(() => clear(), [review.id, clear]);

  const run = async () => {
    if (!chosen || ask.busy) return;
    const started = Date.now();
    setSince(started);
    const answer = await ask.run({ provider: chosen.id, review_id: review.id });
    if (!answer) return;
    setTook({ review: review.id, name: chosen.name, ms: Date.now() - started });
    toast(`${chosen.name} is done. The verdict is unchanged.`, "info");
  };
  useHotkeys(chosen ? [{ combo: "a", label: "Ask a model for advice", group: "Swarm", run: () => void run() }] : []);

  return (
    <Panel
      title="Second opinion from a model"
      tag={<Tag>Advice only, cannot change the verdict</Tag>}
      state={panelState(providers, { failed: "The list of models could not be read", lines: 2 })}
    >
      <div className={s.advice}>
        {given.map((o, i) => (
          <Argument key={i} o={o} side="none" name={`${nameOf(o.provider)}: ${VOTE[o.vote].toLowerCase()}`} />
        ))}
        {chosen ? (
          <div className={s.askRow}>
            {usable.length > 1 && <Select label="Model" value={chosen.id} onChange={setPicked} options={usable.map((p) => ({ value: p.id, label: p.name }))} />}
            <Button busy={ask.busy} onClick={() => void run()}>
              Ask {chosen.name}
            </Button>
            <div className={s.askNote} aria-live="polite">
              {ask.busy ? (
                <Waiting since={since} name={chosen.name} />
              ) : took?.review === review.id ? (
                <p className={cx(s.quietText, "num")}>
                  {took.name} took {seconds(took.ms)}. The verdict is unchanged.
                </p>
              ) : (
                <p className={cx(s.quietText, "num")}>
                  {cost(chosen)} {chosen.local ? "Nothing leaves this computer." : "The market facts of this review are sent to its provider."}
                </p>
              )}
            </div>
          </div>
        ) : (
          <div>
            <EmptyState
              title="No model is switched on"
              reason="The eight reviewers are fixed rules and need no model. For a comment from a command-line model installed on this computer, switch it on in Preferences, under Models, then come back."
              action={<Button onClick={() => openWith("preferences", { section: "models" })}>Open model preferences</Button>}
            />
            {(providers.data?.length ?? 0) > 0 && (
              <ul className={s.providers} aria-label="Models Traddy knows how to ask">
                {providers.data?.map((p) => (
                  <li key={p.id}>
                    <span>{p.name}</span>
                    <span className={s.quietText}>{STATUS[p.status]}</span>
                    <span className={s.quietText}>{p.note}</span>
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
        {ask.error && (
          <p className={s.problem} role="alert">
            <strong>No advice this time.</strong> {errorText(ask.error)}
          </p>
        )}
      </div>
    </Panel>
  );
}
