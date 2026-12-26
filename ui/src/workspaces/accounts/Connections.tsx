import { useQuery } from "@/api";
import type { AdapterInfo } from "@/api/types/AdapterInfo";
import type { AdapterStatus } from "@/api/types/AdapterStatus";
import { Panel, panelState, StatusWord } from "@/kit";
import s from "./accounts.module.css";

const GROUPS: ReadonlyArray<{ status: AdapterStatus; title: string; text: string }> = [
  { status: "working", title: "Working in this build", text: "Tested. The evidence says how far." },
  { status: "not_built", title: "Not built", text: "No code exists for these." },
  { status: "prohibited", title: "Prohibited", text: "Left out on purpose. No setting turns them on." },
];
const KIND: Record<string, string> = { data: "Prices", execution: "Orders", statement: "Statements", alerts: "Alerts" };

function Row({ a }: { a: AdapterInfo }) {
  return (
    <li>
      <div>
        <h4>{a.name}</h4>
        <span>{KIND[a.kind] ?? a.kind}</span>
      </div>
      <p>{a.capabilities.length > 0 ? `Can ${a.capabilities.join(", ")}.` : "Can do nothing."}</p>
      <p>
        <b>Evidence</b> {a.evidence}
      </p>
      <p>{a.note}</p>
    </li>
  );
}

/** Every way in and out of Traddy, with what is proven about it. */
export function Connections() {
  const list = useQuery("accounts.adapters", {});
  const state = panelState(list, { failed: "The connections could not be read", lines: 8 });
  if (state) return <Panel state={state} />;
  const all = list.data ?? [];
  const working = all.filter((a) => a.status === "working").length;
  return (
    <>
      <Panel>
        <StatusWord word={`${working} of ${all.length} work`} reason="None of them can send an order to a broker. You place real trades yourself, in your own platform." />
      </Panel>
      <Panel flush>
        {GROUPS.map((g) => {
          const rows = all.filter((a) => a.status === g.status);
          if (rows.length === 0) return null;
          return (
            <section key={g.status} className={s.adapters}>
              <header>
                <h3>{g.title}</h3>
                <p>{g.text}</p>
              </header>
              <ul>
                {rows.map((a) => (
                  <Row key={a.id} a={a} />
                ))}
              </ul>
            </section>
          );
        })}
      </Panel>
    </>
  );
}
