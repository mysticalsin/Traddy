import { ArrowLeft } from "@phosphor-icons/react/ArrowLeft";
import { type ReactNode, useEffect, useRef, useState } from "react";
import { type Experiment, useAction, useQuery } from "@/api";
import { Button, Dialog, errorText, Field, Menu, Panel, panelState, ProvenanceTag, TextArea, toast, Workspace } from "@/kit";
import { useCommands } from "@/shell/commands";
import { useDisplayZone } from "@/shell/status";
import { cx } from "@/lib/cx";
import { formatDateTime, formatMoney, formatR } from "@/lib/format";
import { useHotkeys } from "@/lib/hotkeys";
import { Checks } from "./Checks";
import { EquityBands } from "./EquityBands";
import { Evidence, sectionsOf } from "./Evidence";
import { Holdout } from "./Holdout";
import { Manifest } from "./Manifest";
import { isOver, useRun, watch } from "./runner";
import { Running } from "./Running";
import { count, outOfSample, pct, reproductionOf, span, tally, verdictOf } from "./words";
import s from "./Report.module.css";

/** One experiment, whatever state it is in: waiting, running, stopped or finished. */
export function Report({ id, onBack, onCompare, onRepeat }: { id: string; onBack: () => void; onCompare: () => void; onRepeat: (e: Experiment) => void }) {
  const query = useQuery("research.get", { id });
  const run = useRun(id);
  const instruments = useQuery("instruments.list", {}, { live: false });
  const datasets = useQuery("data.list", {}, { live: false });
  useEffect(() => {
    watch(id);
    return () => watch(null);
  }, [id]);
  // While this page drives the run its own snapshots are newer than the last answer to research.get.
  const live = run?.experiment && (run.driving || !query.data || !isOver(query.data.status)) ? run.experiment : null;
  const e = live ?? query.data;

  const reproduce = useAction("research.reproduce");
  const [asking, setAsking] = useState<"holdout" | "promote" | "manifest" | null>(null);
  const done = e?.status === "done";
  const again = async () => {
    if (!done || reproduce.busy) return;
    const r = await reproduce.run({ id });
    if (r?.reproduction?.equal) toast("Reproduced. Both runs gave the same hash.", "done");
  };
  const keys = [
    { combo: "escape", label: "Back to all experiments", group: "Report", run: onBack },
    ...(done
      ? [
          { combo: "r", label: "Run it again and compare", group: "Report", run: () => void again() },
          { combo: "e", label: "Export the manifest", group: "Report", run: () => setAsking("manifest") },
          ...(e.holdout.sealed ? [{ combo: "h", label: "Open the sealed holdout", group: "Report", run: () => setAsking("holdout") }] : []),
        ]
      : []),
  ];
  useHotkeys(keys);
  useCommands("Report", keys.map((k) => ({ id: k.combo, label: k.label, combo: k.combo, run: k.run })));

  const back = (
    <Button icon={<ArrowLeft weight="light" size={16} />} onClick={onBack}>
      All experiments
    </Button>
  );
  if (!e || (query.error && !live))
    return (
      <Workspace title="Experiment" actions={back}>
        <Panel state={panelState(query, { failed: "This experiment could not be read", lines: 8 }) ?? { kind: "loading", lines: 8 }} />
      </Workspace>
    );
  const dataset = datasets.data?.find((d) => d.id === e.config.dataset_id);
  const symbol = instruments.data?.find((i) => i.id === dataset?.instrument_id)?.symbol ?? dataset?.instrument_id;
  const eligible = e.gate.status === "eligible";
  return (
    <Workspace
      title={e.config.name}
      subtitle={
        <span className={s.subtitle}>
          {e.config.strategy.name}, version {e.config.strategy.version}
          {symbol && ` · ${symbol}`} <ProvenanceTag kind={e.provenance} />
        </span>
      }
      actions={
        <>
          {back}
          {done && (
            <Button busy={reproduce.busy} onClick={() => void again()}>
              {reproduce.busy ? "Running it again" : "Reproduce"}
            </Button>
          )}
          <Menu
            label="More actions"
            trigger={<Button>More</Button>}
            items={[
              { label: "Export manifest", onSelect: () => setAsking("manifest") },
              { label: "Compare with another", onSelect: onCompare },
              { label: "Plan a new one like this", onSelect: () => onRepeat(e) },
            ]}
          />
          {eligible && (
            <Button variant="primary" onClick={() => setAsking("promote")}>
              Promote
            </Button>
          )}
        </>
      }
      toolbar={done && e.report ? <Contents sections={sectionsOf(e)} /> : undefined}
    >
      {isOver(e.status) ? (
        <>
          <Opening e={e} reproducing={reproduce.busy} reproduceError={reproduce.error ? errorText(reproduce.error) : null} asking={asking === "holdout"} setAsking={(on) => setAsking(on ? "holdout" : null)} />
          {done && e.report && <Evidence e={e} symbol={symbol} decimals={instruments.data?.find((i) => i.id === dataset?.instrument_id)?.price_decimals ?? 2} />}
        </>
      ) : (
        <Running e={e} run={run} />
      )}
      <Manifest id={id} open={asking === "manifest"} onClose={() => setAsking(null)} />
      <Promote e={e} open={asking === "promote" && eligible} onClose={() => setAsking(null)} />
    </Workspace>
  );
}

/** The verdict, the checks and the sealed envelope: all a trader needs before believing anything below. */
function Opening({ e, reproducing, reproduceError, asking, setAsking }: { e: Experiment; reproducing: boolean; reproduceError: string | null; asking: boolean; setAsking: (open: boolean) => void }) {
  const zone = useDisplayZone();
  const verdict = verdictOf(e);
  const oos = outOfSample(e);
  const r = oos?.stats.expectancy_r;
  const t = tally(e.gate.checks);
  const facts: { label: string; value: ReactNode; note: ReactNode; loss?: boolean }[] = oos
    ? [
        { label: "Per trade", value: formatR(r?.value), note: r ? `95% interval ${span(r)}` : oos.stats.n ? "No planned risk, so no R" : "Nothing to average", loss: (r?.value ?? 0) < 0 },
        { label: "Trades", value: oos.stats.n.toLocaleString("en-US"), note: oos.stats.n ? `${pct(oos.stats.win_rate_pct)} won` : "The rules never fired" },
        { label: "Net after costs", value: formatMoney(oos.stats.net_micros, { decimals: 0 }), note: `Costs ${formatMoney(oos.stats.costs_micros, { decimals: 0 })}`, loss: oos.stats.net_micros < 0 },
        { label: "Deepest drawdown", value: pct(oos.stats.max_drawdown_pct, 1), note: oos.stats.max_consecutive_losses ? `Longest losing run: ${oos.stats.max_consecutive_losses}` : "No losing run" },
      ]
    : [];
  return (
    <div className={s.opening} id="verdict">
      <section className={s.verdict} aria-label="Verdict">
        <h2 className={cx(s.sentence, verdict.tone === "danger" && s.loss, verdict.tone === "warn" && s.warnText)}>{verdict.sentence}</h2>
        {e.error && <p className={s.loss}>{e.error}</p>}
        {e.provenance === "synthetic" && e.status === "done" && (
          <p className={s.stamp}>
            <b>Synthetic</b>
            <span>Traddy generated these prices. The figures show that the machinery works. They say nothing about a real market, whatever they are.</span>
          </p>
        )}
        {oos && (
          <>
            <h3 className={s.sub}>Out of sample, after costs ({oos.source})</h3>
            <dl className={s.figures}>
              {facts.map((f) => (
                <div key={f.label}>
                  <dt>{f.label}</dt>
                  <dd className={cx("num", s.figure, f.loss && s.loss)}>{f.value}</dd>
                  <dd className={cx("num", s.under)}>{f.note}</dd>
                </div>
              ))}
            </dl>
          </>
        )}
        <figure className={s.hypothesis}>
          <blockquote>{e.config.hypothesis || "No hypothesis was written."}</blockquote>
          <figcaption className="num">Hypothesis, locked {formatDateTime(e.created_at, zone)}, before the run</figcaption>
        </figure>
        {e.status === "done" && <Holdout e={e} zone={zone} asking={asking} setAsking={setAsking} />}
        {e.report && (
          <div className={s.curve}>
            <h3 className={s.sub}>Equity after costs{e.holdout.sealed && ". The hatched part stays unread until the holdout is opened"}</h3>
            <EquityBands e={e} zone={zone} />
          </div>
        )}
        {reproduceError && (
          <p className={s.loss} role="alert">
            It could not be run again. {reproduceError}
          </p>
        )}
        {reproducing && (
          <p className={s.warnText} role="status">
            The whole test is running again from the start. A large one can take a minute.
          </p>
        )}
        {e.reproduction && !reproducing && (
          <p className={e.reproduction.equal ? s.note : s.loss} role="status">
            {reproductionOf(e.reproduction)}. {formatDateTime(e.reproduction.at, zone)}. The hashes are in the record below.
          </p>
        )}
        {e.gate.status === "promoted" && (
          <p>
            Promoted {formatDateTime(e.gate.approved_at, zone)}
            {e.gate.approved_by && ` by ${e.gate.approved_by}`}
            {e.gate.note && `: ${e.gate.note}`}
          </p>
        )}
      </section>
      <section className={s.gate} aria-label="Promotion checks">
        <header>
          <h2>{e.gate.status === "promoted" ? "Promotion checks" : e.gate.status === "eligible" ? "Ready for promotion" : "Missing for promotion"}</h2>
          <p className="num">
            {t.passed} passed, {t.failed} failed, {t.open} not measured
          </p>
        </header>
        <Checks checks={e.gate.checks} />
      </section>
    </div>
  );
}

/** Jumps through the report and marks where the reader is. */
function Contents({ sections }: { sections: ReadonlyArray<{ id: string; label: string }> }) {
  const [at, setAt] = useState("verdict");
  const nav = useRef<HTMLElement>(null);
  const all = [{ id: "verdict", label: "Verdict" }, ...sections];
  const ids = all.map((x) => x.id).join();
  useEffect(() => {
    const body = document.getElementById("verdict")?.parentElement;
    if (!body) return;
    const read = () => {
      const top = body.getBoundingClientRect().top + 80;
      const passed = ids.split(",").filter((id) => (document.getElementById(id)?.getBoundingClientRect().top ?? Infinity) <= top);
      const end = body.scrollTop + body.clientHeight >= body.scrollHeight - 4;
      setAt((end ? ids.split(",").pop() : passed[passed.length - 1]) ?? "verdict");
    };
    read();
    body.addEventListener("scroll", read, { passive: true });
    return () => body.removeEventListener("scroll", read);
  }, [ids]);
  useEffect(() => {
    const el = nav.current?.querySelector<HTMLElement>("[aria-current]");
    if (el && nav.current) nav.current.scrollTo({ left: el.offsetLeft - 60 });
  }, [at]);
  return (
    <nav ref={nav} className={s.contents} aria-label="Report contents">
      {all.map((x) => (
        <button
          key={x.id}
          type="button"
          aria-current={x.id === at ? "true" : undefined}
          onClick={() => {
            const target = document.getElementById(x.id);
            const body = document.getElementById("verdict")?.parentElement;
            // Only the report scrolls. scrollIntoView would move the whole workstation along with it.
            if (target && body) body.scrollTop += target.getBoundingClientRect().top - body.getBoundingClientRect().top;
            target?.querySelector<HTMLElement>("h2")?.focus({ preventScroll: true });
          }}
        >
          {x.label}
        </button>
      ))}
    </nav>
  );
}

function Promote({ e, open, onClose }: { e: Experiment; open: boolean; onClose: () => void }) {
  const action = useAction("research.promote");
  const [reason, setReason] = useState("");
  const close = () => {
    action.clear();
    onClose();
  };
  const run = async () => {
    if (!reason.trim() || action.busy) return;
    if (!(await action.run({ id: e.id, reason: reason.trim() }))) return;
    onClose();
    toast(`${e.config.strategy.name} is promoted for paper trading`, "done");
  };
  return (
    <Dialog
      open={open}
      onClose={close}
      title={`Promote ${e.config.strategy.name}?`}
      footer={
        <>
          <Button onClick={close}>Not yet</Button>
          <Button variant="primary" busy={action.busy} disabled={!reason.trim()} onClick={() => void run()}>
            Promote strategy
          </Button>
        </>
      }
    >
      <div className={s.dialog}>
        <p>All {count(e.gate.checks.length, "check")} passed. Promotion marks version {e.config.strategy.version} as approved for paper trading. It never places a real order.</p>
        <Field label="Your reason" hint="Stored with your approval" error={action.error ? errorText(action.error) : null}>
          <TextArea data-autofocus rows={3} value={reason} onChange={setReason} />
        </Field>
      </div>
    </Dialog>
  );
}
