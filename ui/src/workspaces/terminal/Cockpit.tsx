import { Columns } from "@phosphor-icons/react/Columns";
import { useEffect, useMemo, useRef, useState } from "react";
import type { Tf } from "@/api";
import { AccountStrip, Blotter, DecisionPanel, type Desk, DeskChart, OrderTicket, Proposals } from "@/desk";
import { Button, errorText, IconButton, Split } from "@/kit";
import { useStored } from "@/lib/storage";
import s from "./Terminal.module.css";

/** Below this width the screen becomes one column. The kit's own panes switch at the same place. */
const ONE_COLUMN = 860;
/** A second chart needs this much room to be readable beside the first. */
const TWO_CHARTS = 1100;

export function Cockpit({ desk }: { desk: Desk }) {
  const root = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);
  useEffect(() => {
    const o = new ResizeObserver(([e]) => e && setWidth(e.contentRect.width));
    o.observe(root.current!);
    return () => o.disconnect();
  }, []);
  const [tf, setTf] = useStored<Tf>("terminal:tf", "M5");
  const [tf2, setTf2] = useStored<Tf>("terminal:tf2", "M15");
  const [second, setSecond] = useStored<boolean | null>("terminal:second", null);
  const two = second ?? width >= TWO_CHARTS;

  const pending = desk.view?.proposals.some((p) => p.status === "pending") ?? false;
  const past = (desk.view?.proposals.length ?? 0) > 0;

  const wide = width > ONE_COLUMN;
  const toggle = useMemo(
    () => wide && <IconButton size="sm" label={two ? "Hide the second chart" : "Show a second chart"} aria-pressed={two} icon={<Columns weight="light" size={16} aria-hidden />} onClick={() => setSecond(!two)} />,
    [wide, two],
  );
  const main = (
    <DeskChart
      desk={desk}
      tf={tf}
      onTf={setTf}
      syncId="terminal"
      actions={toggle}
    />
  );
  const small = <DeskChart desk={desk} tf={tf2} onTf={setTf2} syncId="terminal" compact />;
  const ticketFailure = desk.actionError && !desk.ticket && (
    <p className={s.failed} role="alert">
      {errorText(desk.actionError)}
      <Button size="sm" variant="quiet" onClick={desk.clearError}>
        Dismiss
      </Button>
    </p>
  );

  return (
    <div ref={root} className={s.root}>
      {width === 0 ? null : width <= ONE_COLUMN ? (
        <div className={s.stack}>
          {ticketFailure}
          {pending && <Proposals desk={desk} />}
          <DecisionPanel desk={desk} part="head" />
          <div className={s.phoneChart}>{main}</div>
          <OrderTicket desk={desk} />
          <AccountStrip desk={desk} />
          <div className={s.phoneRecord}>
            <Blotter desk={desk} />
          </div>
          <DecisionPanel desk={desk} part="rest" />
          {!pending && past && <Proposals desk={desk} />}
        </div>
      ) : (
        <div className={s.desk}>
          <Split id="terminal-rows" label="charts" direction="vertical" initial={67} min={35} max={85}>
            {two ? (
              <Split id="terminal-charts" label="main chart" initial={68} min={40} max={80}>
                {main}
                {small}
              </Split>
            ) : (
              main
            )}
            <div className={s.record}>
              <AccountStrip desk={desk} />
              <Blotter desk={desk} />
            </div>
          </Split>
          <aside className={s.side} aria-label="Decision and order ticket">
            <div className={s.reasons}>
              {ticketFailure}
              {pending && <Proposals desk={desk} />}
              <DecisionPanel desk={desk} />
              {!pending && past && <Proposals desk={desk} />}
            </div>
            <div className={s.ticket} data-open={desk.ticket !== null || undefined}>
              <OrderTicket desk={desk} />
            </div>
          </aside>
        </div>
      )}
    </div>
  );
}
