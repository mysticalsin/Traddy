import type { ReactNode } from "react";
import type { SessionView } from "@/api/types/SessionView";
import type { SystemStatus } from "@/api/types/SystemStatus";
import { WaveRail } from "@/charts";
import { Button, ErrorState, errorText, ProvenanceTag, toast } from "@/kit";
import { type Action } from "@/api";
import { cx } from "@/lib/cx";
import { formatDateTime, formatTime, zoneName } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useMedia } from "@/lib/hooks";
import { isHidden } from "@/lib/session";
import { reachedOf } from "../market/reached";
import type { Answer } from "./answer";
import s from "./command.module.css";
import { openStep } from "./steps";

export function loadSample(load: Action<"system.load_sample">): void {
  void load.run({}).then((r) => {
    if (r) toast(`${r.datasets.length} synthetic markets and ${r.events} releases loaded`, "done");
  });
}

/** Runs the one thing the answer asks for. */
export function act(a: Answer, status: SystemStatus, load: Action<"system.load_sample">): void {
  const sessionId = status.active_session?.id;
  if (a.kind === "step" && a.step) return a.step.id === "data" ? loadSample(load) : openStep(a.step);
  if (a.kind === "over") return openWith("journal", { tab: "trades" });
  if (a.kind === "market") return openWith("replay", { tab: "sessions", action: "new" });
  openWith("terminal", { sessionId });
}

const STEP_LABELS: Record<string, string> = { data: "Load sample markets", limits: "Set risk limits", rules: "Approve the wave rules", session: "Start a paper session" };

export const actLabel = (a: Answer): string =>
  a.kind === "step" && a.step ? (STEP_LABELS[a.step.id] ?? a.step.action) : a.kind === "proposal" ? "Review the proposal" : a.kind === "over" ? "Open the journal" : a.kind === "market" ? "Start a paper session" : "Open the terminal";

/** The answer, set very large, with its reason and the one thing to press. */
export function Hero({ answer: a, status, session, zone, load }: { answer: Answer; status: SystemStatus; session?: SessionView; zone: string; load: Action<"system.load_sample"> }) {
  const roomy = useMedia("(min-width: 1360px)");
  const meta = status.active_session;
  const blind = isHidden(meta);
  const wave = session?.market.wave;

  let about: ReactNode = null;
  if (meta && session)
    about = (
      <>
        <strong>{blind ? "Blind session" : session.instrument.symbol}</strong>
        {!blind && <span className={s.aboutName}>{session.instrument.name}</span>}
        <ProvenanceTag kind={meta.provenance} />
        <span className="num">{blind ? `${formatTime(meta.clock, zone)} ${zoneName(zone, meta.clock)}` : formatDateTime(meta.clock, zone)}</span>
      </>
    );

  return (
    <section className={s.hero} aria-label="Is there anything to do right now?">
      {about && <p className={s.about}>{about}</p>}
      <div role="status" className={s.answer}>
        {/* The key restarts the short fade when the word changes. */}
        <h2 key={a.word} className={cx(s.word, a.word.length > 11 && s.phrase, a.danger && s.wordDanger)}>
          {a.word}
        </h2>
        <p className={s.reason}>{a.reason}</p>
      </div>
      {a.more.length > 0 && (
        <ul className={s.more}>
          {(wave ? a.more.slice(0, 1) : a.more).map((r) => (
            <li key={r}>{r}</li>
          ))}
        </ul>
      )}
      <div className={s.actions}>
        <Button
          size="lg"
          // Waiting asks for nothing, so its button does not shout.
          variant={a.kind === "session" || a.kind === "stopped" || a.kind === "over" ? "secondary" : "primary"}
          busy={load.busy}
          onClick={() => act(a, status, load)}
        >
          {load.busy ? "Loading sample markets" : actLabel(a)}
        </Button>
        {a.step?.id === "data" && !load.busy && (
          <Button size="lg" variant="quiet" onClick={() => openWith("market", { tab: "data", action: "import" })}>
            Import a price file
          </Button>
        )}
      </div>
      {load.error && <ErrorState title="The sample markets were not loaded" detail={errorText(load.error)} />}
      {wave && meta?.status === "active" && (
        <div className={s.rail}>
          <WaveRail
            size={roomy ? "full" : "compact"}
            label="Wave state of the session market"
            state={wave.state}
            direction={wave.direction ?? null}
            reached={reachedOf(wave)}
            reason={wave.abstain_reasons.find((r) => !a.reason.includes(r))}
            timezone={zone}
          />
        </div>
      )}
    </section>
  );
}
