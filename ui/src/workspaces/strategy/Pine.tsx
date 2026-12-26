import { Export } from "@phosphor-icons/react/Export";
import { useEffect, useMemo, useState } from "react";
import { useQuery } from "@/api";
import type { Instrument } from "@/api/types/Instrument";
import type { StrategySpec } from "@/api/types/StrategySpec";
import { Button, CodeBlock, errorText, ExportDialog, Field, Select, SkeletonLines, Tabs } from "@/kit";
import { cx } from "@/lib/cx";
import { openWith } from "@/lib/handoff";
import { useHeld, usePaced } from "./live";
import s from "./Pine.module.css";
import { TF_LABEL } from "./vocabulary";
import { Empty, Failed } from "./States";

type Script = "indicator" | "strategy" | "alert";
const ABOUT: Record<Script, string> = {
  indicator: "Marks each signal on the chart and can send the alert. Use this one to compare TradingView with Traddy, bar by bar.",
  strategy: "Runs the same rules in TradingView's own tester. Its fills and costs differ from Traddy's, so expect different numbers.",
  alert: "The message TradingView sends. Traddy records it in the paper ledger. No order is placed anywhere.",
};

/** The strategy as TradingView scripts. What could not be translated comes before the code. */
export function Pine({ spec, blocked, instruments, instrumentId, dirty }: { spec: StrategySpec; blocked: boolean; instruments: readonly Instrument[] | undefined; instrumentId: string | undefined; dirty: boolean }) {
  const [chosen, setChosen] = useState<string>();
  const id = chosen ?? instrumentId ?? instruments?.[0]?.id ?? "";
  const text = useMemo(() => JSON.stringify(spec), [spec]);
  const paced = usePaced(text, 300);
  const asked = useMemo(() => JSON.parse(paced) as StrategySpec, [paced]);
  const q = useQuery("strategy.pine", { spec: asked, instrument_id: id }, { enabled: id !== "" && !blocked, live: false });
  const held = useHeld(q, text !== paced, `${spec.id}:${id}`);
  const [tab, setTab] = useState<Script>("indicator");
  const [exporting, setExporting] = useState(false);
  useEffect(() => setExporting(false), [tab]);

  if (blocked) return <Empty title="Nothing to translate yet" reason="The rules have a problem that stops them from running. Fix it and the scripts appear here." />;
  if (held.error) return <Failed title="The scripts could not be written" detail={errorText(held.error)} onRetry={held.refetch} />;
  const p = held.data;
  if (!p)
    return (
      <div className={s.root}>
        <SkeletonLines lines={8} />
      </div>
    );
  const code = tab === "indicator" ? p.indicator : tab === "strategy" ? p.strategy : p.alert_template;
  const file = `${(spec.name || "strategy").toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "strategy"}-${tab}.${tab === "alert" ? "json" : "pine"}`;

  return (
    <div className={s.root} aria-busy={held.updating}>
      <section className={cx(s.lost, p.unsupported.length > 0 && s.some)}>
        <h2>{p.unsupported.length === 0 ? "Every rule was translated" : p.unsupported.length === 1 ? "One rule could not be translated" : `${p.unsupported.length} rules could not be translated`}</h2>
        {p.unsupported.length > 0 && (
          <>
            <p>The scripts leave {p.unsupported.length === 1 ? "it" : "them"} out, so their signals are not this strategy's signals. Judge them as a different strategy.</p>
            <ul>
              {p.unsupported.map((u) => (
                <li key={u}>{u}</li>
              ))}
            </ul>
          </>
        )}
      </section>

      <div className={s.controls}>
        <Field label="Instrument">
          <Select value={id} onChange={setChosen} options={(instruments ?? []).map((i) => ({ value: i.id, label: `${i.symbol}, ${i.name}` }))} />
        </Field>
        <Button icon={<Export size={16} />} onClick={() => setExporting(true)}>
          Export {tab === "alert" ? "message" : tab}
        </Button>
      </div>
      <Tabs
        label="Script"
        value={tab}
        onChange={setTab}
        items={[
          { key: "indicator", label: "Indicator" },
          { key: "strategy", label: "Strategy" },
          { key: "alert", label: "Alert message" },
        ]}
      >
        <p className={s.about}>{ABOUT[tab]}</p>
        <div className={s.code}>
          <CodeBlock title={file} code={code} />
        </div>
      </Tabs>

      {p.notes.length > 0 && (
        <section className={s.section}>
          <h2>Differences to expect</h2>
          <ul className={s.bullets}>
            {p.notes.map((n) => (
              <li key={n}>{n}</li>
            ))}
          </ul>
        </section>
      )}

      <section className={s.section}>
        <h2>Send its alerts to Traddy</h2>
        <ol className={s.steps}>
          <li>In TradingView, open the Pine editor, paste the indicator and choose “Add to chart”. Use a {TF_LABEL[spec.base_tf]} chart of the instrument above.</li>
          <li>Open the script's settings. Paste the secret from the forward test into “Alert secret”, and check that “Send alerts” is on.</li>
          <li>Create an alert. As its condition choose the script, then “Any alert() function call”. The script writes the message itself.</li>
          <li>Under notifications, enter the web address shown in the forward test. TradingView can only reach a public address. If yours is not public, paste each message into the forward test by hand.</li>
        </ol>
        {dirty && <p className={s.warn}>These scripts include unsaved edits. Save the strategy before you use them, so alerts match a version Traddy knows.</p>}
        <Button size="sm" onClick={() => openWith("backtest", { tab: "forward" })}>
          Open forward test
        </Button>
      </section>
      <ExportDialog open={exporting} onClose={() => setExporting(false)} title={`Export ${file}`} filename={file} text={code} />
    </div>
  );
}
