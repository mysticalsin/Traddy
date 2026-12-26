import { useRef, useState } from "react";
import { useQuery } from "@/api";
import { Button, Tabs, Workspace } from "@/kit";
import { useHandoff } from "@/lib/handoff";
import { useHotkeys } from "@/lib/hotkeys";
import { useStored } from "@/lib/storage";
import { useCommands } from "@/shell/commands";
import { useDisplayZone } from "@/shell/status";
import { DataTab, type DataView } from "./DataTab";
import { InstrumentsTab } from "./InstrumentsTab";
import { LiveTab } from "./LiveTab";

type Tab = "data" | "instruments" | "feed";

/** Price data, contract numbers and the live file. */
export default function Market() {
  const zone = useDisplayZone();
  const datasets = useQuery("data.list", {});
  const instruments = useQuery("instruments.list", {});
  const [tab, setTab] = useStored<Tab>("market:tab", "data");
  const [view, setView] = useState<DataView>({ kind: "open" });
  const search = useRef<HTMLInputElement>(null);

  const show = (v: DataView) => {
    setTab("data");
    setView(v);
  };
  const find = () => {
    setTab("instruments");
    // The box exists after the tab has been drawn.
    requestAnimationFrame(() => search.current?.focus());
  };
  useHandoff("market", (note) => {
    if (note.action) return show({ kind: note.action });
    if (note.datasetId) return show({ kind: "open", id: note.datasetId });
    if (note.tab) setTab(note.tab);
  });
  useHotkeys([
    { combo: "i", label: "Import a price file", group: "Market", run: () => show({ kind: "import" }) },
    { combo: "n", label: "Generate a market", group: "Market", run: () => show({ kind: "generate" }) },
    { combo: "/", label: "Find an instrument", group: "Market", run: find },
  ]);
  useCommands("Market", [
    { id: "import", label: "Import a price file", combo: "i", keywords: "csv data mt4 mt5 tradingview", run: () => show({ kind: "import" }) },
    { id: "generate", label: "Generate a market", combo: "n", keywords: "synthetic seed", run: () => show({ kind: "generate" }) },
    { id: "find", label: "Find an instrument", combo: "/", keywords: "symbol resolve contract", run: find },
    { id: "live", label: "Follow a live file", keywords: "feed metatrader", run: () => setTab("feed") },
  ]);

  const open = instruments.data?.filter((i) => i.verified_at == null).length;
  return (
    <Workspace
      title="Market"
      subtitle="Prices, contracts and the live file"
      padded={false}
      actions={
        tab === "data" && (
          <>
            <Button variant="quiet" onClick={() => show({ kind: "generate" })}>
              Generate a market
            </Button>
            <Button onClick={() => show({ kind: "import" })}>Import a price file</Button>
          </>
        )
      }
      toolbar={
        <Tabs
          label="Market"
          items={[
            { key: "data", label: "Data", count: datasets.data?.length },
            { key: "instruments", label: open ? `Instruments, ${open} not confirmed` : "Instruments" },
            { key: "feed", label: "Live file" },
          ]}
          value={tab}
          onChange={setTab}
        />
      }
    >
      {tab === "data" ? (
        <DataTab datasets={datasets} instruments={instruments.data} zone={zone} view={view} onView={setView} />
      ) : tab === "instruments" ? (
        <InstrumentsTab query={instruments} zone={zone} searchRef={search} />
      ) : (
        <LiveTab instruments={instruments.data} zone={zone} />
      )}
    </Workspace>
  );
}
