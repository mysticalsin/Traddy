import { useEffect, useState } from "react";
import { Button, CodeBlock, Panel, Tag } from "@/kit";
import { Lead } from "./parts";
import s from "./preferences.module.css";
import { entry, TOOLS } from "./toolList";

/** Where the running program lies. "traddy" until it is known, and in the browser version. */
function useProgram(host: string | undefined): string {
  const [program, setProgram] = useState("traddy");
  useEffect(() => {
    if (host !== "server") return;
    fetch("api/health")
      .then((r) => r.json())
      .then((h: { program?: unknown }) => typeof h.program === "string" && setProgram(h.program))
      .catch(() => undefined);
  }, [host]);
  return program;
}

export function Tools({ host, onAudit }: { host: "server" | "browser" | undefined; onAudit: (kind: string) => void }) {
  const browser = host === "browser";
  const program = useProgram(host);
  return (
    <>
      <Lead
        section="Agent tools"
        word="Read and suggest"
        reason="Another program on this computer, such as a coding assistant, can look at Traddy and hand in ideas. It can never decide: every decision stays with you."
      >
        <Button onClick={() => onAudit("model")}>See what tools did in the audit log</Button>
      </Lead>
      <div className={s.panels}>
        {browser && (
          <Panel title="Not in the browser version">
            <p className={s.prose}>A page cannot offer tools to other programs. Install the Traddy program to use them. What follows shows how it works there.</p>
          </Panel>
        )}
        <Panel title="Connect a program">
          <div className={s.connect}>
            <ol className={s.steps}>
              <li>Close nothing: the tool server works beside the Traddy you have open.</li>
              <li>Add this entry to your program's list of MCP servers. MCP is the common way for assistants to reach local tools.</li>
              <li>Restart that program. It starts "traddy mcp" by itself and stops it again.</li>
              <li>Only if you start Traddy with your own data folder: add <code className={s.inline}>--data</code> and that folder to the args.</li>
            </ol>
            <CodeBlock title="MCP server entry" code={entry(program)} />
          </div>
        </Panel>
        <Panel title="What it can use" count={TOOLS.length}>
          <ul className={s.tools}>
            {TOOLS.map((t) => (
              <li key={t.name}>
                <code>{t.name}</code>
                <span className={s.quiet}>{t.what}</span>
                {t.writes && <Tag>Suggests</Tag>}
              </li>
            ))}
          </ul>
        </Panel>
        <Panel title="What it can never do">
          <ul className={s.points}>
            <li>Place, approve, change or cancel an order, not even a paper one.</li>
            <li>Change a limit, a setting or the kill switch.</li>
            <li>Approve a rule, a strategy or a proposal, or open a sealed holdout.</li>
            <li>Delete, restore or erase anything.</li>
          </ul>
        </Panel>
      </div>
    </>
  );
}
