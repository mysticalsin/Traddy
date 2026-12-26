import { ArrowRight } from "@phosphor-icons/react/ArrowRight";
import { useState } from "react";
import { type SessionMeta, useAction } from "@/api";
import { Button, ConfirmDialog, errorText, KeyValue, ProvenanceTag, Tag, toast } from "@/kit";
import { cx } from "@/lib/cx";
import { formatDateTime, formatMoney, formatR } from "@/lib/format";
import { openWith } from "@/lib/handoff";
import { useDisplayZone } from "@/shell/status";
import type { useNames } from "../lookups";
import { Scale } from "../Scale";
import { count, isHidden } from "../words";
import { Proof } from "./Proof";
import type { Result } from "./results";
import { period } from "./Sessions";
import s from "./Sessions.module.css";

/** One session, large: where its clock stands, what it is made of, and every action on it. */
export function Lead({ meta, result, names, onOpen }: { meta: SessionMeta; result: Result | undefined; names: ReturnType<typeof useNames>; onOpen: (id: string) => void }) {
  const zone = useDisplayZone();
  const prove = useAction("session.prove", { quiet: true });
  const finish = useAction("session.finish");
  const remove = useAction("session.delete");
  const [proof, setProof] = useState<Awaited<ReturnType<typeof prove.run>>>();
  const [asking, setAsking] = useState<"finish" | "delete" | null>(null);

  const hidden = isHidden(meta);
  const active = meta.status === "active";
  const live = meta.kind === "live";
  const share = meta.bars_total ? meta.bars_done / meta.bars_total : null;
  const bars = meta.bars_total ? `${meta.bars_done.toLocaleString("en-US")} of ${count(meta.bars_total, "bar")}` : count(meta.bars_done, "bar");
  const open = () => (live && active ? openWith("terminal", { sessionId: meta.id }) : onOpen(meta.id));
  const failure = prove.error ?? finish.error ?? remove.error;

  const confirm = async () => {
    const done = asking === "finish" ? await finish.run({ id: meta.id }) : await remove.run({ id: meta.id });
    const was = asking;
    setAsking(null);
    if (done) toast(was === "finish" ? "Replay finished" : "Session deleted", "done");
  };

  return (
    <section className={s.lead} aria-label={`Chosen session: ${meta.name}`}>
      <div className={s.main}>
        <div className={s.nameRow}>
          <h2 className={s.name}>{meta.name}</h2>
          <ProvenanceTag kind={meta.provenance} />
          {meta.config.blind && <Tag>Blind</Tag>}
          {meta.status === "halted" && <Tag tone="danger">Halted</Tag>}
        </div>
        <p className={cx(s.sentence, "num")}>
          {hidden
            ? `${bars} replayed. The market, the dates and how much is left stay hidden until you finish.`
            : active
              ? `The clock stands at ${formatDateTime(meta.clock, zone)}. ${bars} ${live ? "read" : "replayed"}.`
              : `${meta.status === "halted" ? "Halted" : "Finished"} at ${formatDateTime(meta.clock, zone)}. ${bars} ${live ? "read" : "replayed"}.`}
        </p>
        {!live && <Scale label="Replayed" value={hidden ? null : share} text={hidden ? "Hidden in a blind session" : bars} />}
        <div className={s.buttons}>
          <Button variant="primary" onClick={open}>
            {!active ? "Open the result" : live ? "Open in Terminal" : "Continue"}
            <ArrowRight />
          </Button>
          <Button busy={prove.busy} onClick={async () => setProof(await prove.run({ id: meta.id }))}>
            Prove this replay
          </Button>
          {active && (
            <Button busy={finish.busy} onClick={() => setAsking("finish")}>
              Finish
            </Button>
          )}
          <Button variant="quiet" busy={remove.busy} onClick={() => setAsking("delete")}>
            Delete
          </Button>
        </div>
        {failure && (
          <p className={s.bad} role="alert">
            {errorText(failure)}
          </p>
        )}
        {proof && <Proof proof={proof} />}
      </div>
      <div className={s.facts}>
        <KeyValue
          items={[
            { label: "Market", value: hidden ? "Hidden" : names.market(meta.instrument_id) },
            { label: "Period", value: period(meta, zone) },
            {
              label: "Result",
              value: !result ? "–" : result.trades === 0 ? "No closed trades" : (
                <span className={cx(result.netMicros < 0 && s.bad)}>
                  {formatMoney(result.netMicros, { plus: true })}, {formatR(result.r)}
                </span>
              ),
            },
            { label: "Trades", value: result?.trades ?? "–" },
            { label: "Rules", value: names.strategy(meta.config.strategy_id) },
            { label: "Risk per proposal", value: `${meta.config.risk_pct}% of equity` },
            { label: "Beside it", value: meta.config.companions.length ? count(meta.config.companions.length, "more market") : "One market" },
          ]}
        />
      </div>
      <ConfirmDialog
        open={asking !== null}
        onClose={() => setAsking(null)}
        onConfirm={() => void confirm()}
        busy={finish.busy || remove.busy}
        danger={asking === "delete"}
        title={asking === "delete" ? `Delete ${meta.name}?` : `Finish ${meta.name}?`}
        confirmLabel={asking === "delete" ? "Delete session" : "Finish replay"}
      >
        <p>
          {asking === "delete"
            ? result?.trades
              ? `Its ${count(result.trades, "trade")} will also leave the journal. This cannot be undone.`
              : "It has no closed trades. This cannot be undone."
            : `Open orders are cancelled, open positions close at the last price, and the clock stops for good.${meta.config.blind ? " The market and the dates are then shown." : ""}`}
        </p>
      </ConfirmDialog>
    </section>
  );
}
