import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  Activity,
  BarChart3,
  BookOpen,
  Brain,
  CandlestickChart,
  Code2,
  Command,
  Cpu,
  Globe,
  History,
  Moon,
  NotebookPen,
  ShieldAlert,
  ShieldCheck,
  Sun,
} from "lucide-react";
import { api } from "./api";
import { resolveSupervisorEndpoints } from "./utils/format";
import { CommandPalette, type NavItemDef, type PaletteCommand } from "./components/CommandPalette";
import {
  BacktestWorkspace,
  CommandCenterWorkspace,
  MarketWorkspace,
  NewsWorkspace,
  StrategyIdeWorkspace,
  TerminalWorkspace,
} from "./workspaces/WorkspacesPrimary";
import {
  FundedAccountsWorkspace,
  JournalWorkspace,
  LibraryWorkspace,
  MemoryWorkspace,
  ReplayWorkspace,
  SwarmWorkspace,
} from "./workspaces/WorkspacesSecondary";
import type { ChartProfile, WorkspaceId } from "./types";

const NAV_ITEMS: NavItemDef[] = [
  { id: "command-center", label: "Command Center", group: "Core", keyHint: "1" },
  { id: "terminal", label: "Terminal", group: "Core", keyHint: "2" },
  { id: "market", label: "Market State", group: "Core", keyHint: "3" },
  { id: "news", label: "News Intel", group: "Research", keyHint: "4" },
  { id: "strategy-ide", label: "Strategy IDE", group: "Research", keyHint: "5" },
  { id: "backtest", label: "Backtest Lab", group: "Research", keyHint: "6" },
  { id: "replay", label: "Replay Studio", group: "Practice", keyHint: "7" },
  { id: "journal", label: "Journal & Coach", group: "Practice", keyHint: "8" },
  { id: "funded-accounts", label: "Funded Accounts", group: "Governance", keyHint: "9" },
  { id: "library", label: "Course Library", group: "Governance", keyHint: "0" },
  { id: "swarm", label: "Swarm & CLIs", group: "Intelligence", keyHint: "-" },
  { id: "memory", label: "Memory & Graph", group: "Intelligence", keyHint: "=" },
];

const ICONS: Record<WorkspaceId, React.ReactNode> = {
  "command-center": <Activity size={14} />,
  terminal: <CandlestickChart size={14} />,
  market: <Globe size={14} />,
  news: <BarChart3 size={14} />,
  "strategy-ide": <Code2 size={14} />,
  backtest: <Cpu size={14} />,
  replay: <History size={14} />,
  journal: <NotebookPen size={14} />,
  "funded-accounts": <ShieldCheck size={14} />,
  library: <BookOpen size={14} />,
  swarm: <ShieldAlert size={14} />,
  memory: <Brain size={14} />,
};

const FALLBACK_PROFILE: ChartProfile = {
  id: "tv_recovered_2021_provisional",
  name: "TradingView Markup (Recovered Sep 2021 — Provisional)",
  provenance: "Sampled from Drive Markups.png",
  provisional: true,
  background: "#131722",
  grid: "#1E222D",
  text: "#B2B5BE",
  crosshair: "#758696",
  candle_bull_body: "#26A69A",
  candle_bull_border: "#26A69A",
  candle_bull_wick: "#26A69A",
  candle_bear_body: "#EF5350",
  candle_bear_border: "#EF5350",
  candle_bear_wick: "#EF5350",
  level_resistance: "#EF5350",
  level_key_intermediate: "#FF9800",
  level_support: "#4CAF50",
  level_pivot: "#2962FF",
};

export const App: React.FC = () => {
  const [workspace, setWorkspace] = useState<WorkspaceId>("command-center");
  const [theme, setTheme] = useState<"dark" | "light">(() => {
    const saved = localStorage.getItem("traddy_theme");
    return saved === "light" ? "light" : "dark";
  });
  const [symbol, setSymbol] = useState<string>("XAUUSD");
  const [profileId, setProfileId] = useState<string>("tv_recovered_2021_provisional");
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string>("");

  const [overview, setOverview] = useState<any>(null);
  const [market, setMarket] = useState<any>(null);
  const [backtest, setBacktest] = useState<any>(null);
  const [news, setNews] = useState<any>(null);
  const [ideData, setIdeData] = useState<any>(null);
  const [funded, setFunded] = useState<any>(null);
  const [adapterStatus, setAdapterStatus] = useState<any>(null);
  const [library, setLibrary] = useState<any>(null);
  const [swarm, setSwarm] = useState<any>(null);
  const [orchestrator, setOrchestrator] = useState<any>(null);
  const [memory, setMemory] = useState<any>(null);
  const [benchmarks, setBenchmarks] = useState<any>(null);
  const [experiments, setExperiments] = useState<any>(null);
  const [actualFills, setActualFills] = useState<any>(null);
  const [wsStatus, setWsStatus] = useState<"connecting" | "live" | "fallback">("connecting");
  const [wsTick, setWsTick] = useState<any>(null);

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
    localStorage.setItem("traddy_theme", theme);
  }, [theme]);

  // Resilient live WebSocket telemetry connection to /ws/stream
  useEffect(() => {
    let closed = false;
    let ws: WebSocket | null = null;
    try {
      const { wsUrl } = resolveSupervisorEndpoints(
        window.location,
        "__TAURI_INTERNALS__" in window,
      );
      ws = new WebSocket(wsUrl);
      ws.onopen = () => {
        if (!closed) setWsStatus("live");
      };
      ws.onmessage = (ev) => {
        if (closed) return;
        try {
          const msg = JSON.parse(ev.data);
          setWsTick(msg);
          setWsStatus("live");
        } catch {
          // ignore non-JSON frames
        }
      };
      ws.onerror = () => {
        if (!closed) setWsStatus("fallback");
      };
      ws.onclose = () => {
        if (!closed) setWsStatus("fallback");
      };
    } catch {
      setWsStatus("fallback");
    }
    return () => {
      closed = true;
      if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) {
        ws.close();
      }
    };
  }, []);

  const loadCore = useCallback(async () => {
    try {
      const [ov, mk] = await Promise.all([api.overview(symbol), api.market(symbol, "M5")]);
      setOverview(ov);
      setMarket(mk);
      setErrorBanner("");
    } catch (e: any) {
      setErrorBanner(`Rust Supervisor offline or unreachable: ${e.message}`);
    }
  }, [symbol]);

  useEffect(() => {
    loadCore();
    api.benchmarks().then(setBenchmarks).catch(() => {});
  }, [loadCore]);

  // Lazy-load secondary workspace datasets when entered (surface errors cleanly instead of infinite loading)
  useEffect(() => {
    const fail = (label: string) => (e: any) =>
      setErrorBanner(`Failed to load ${label}: ${e?.message || "request error"}`);
    if (workspace === "backtest") {
      api.backtest(symbol).then((d) => { setBacktest(d); setErrorBanner(""); }).catch(fail("Backtest Lab"));
      api.experiments().then(setExperiments).catch(fail("Experiment Ledger"));
    } else if (workspace === "journal") {
      api.backtest(symbol).then((d) => { setBacktest(d); setErrorBanner(""); }).catch(fail("Journal"));
      api.actualFills().then(setActualFills).catch(fail("Actual Broker Fills"));
    } else if (workspace === "news") {
      api.news().then((d) => { setNews(d); setErrorBanner(""); }).catch(fail("News Intelligence"));
    } else if (workspace === "strategy-ide") {
      api.strategyIde().then((d) => { setIdeData(d); setErrorBanner(""); }).catch(fail("Strategy IDE"));
    } else if (workspace === "funded-accounts") {
      api.fundedAccounts().then((d) => { setFunded(d); setErrorBanner(""); }).catch(fail("Funded Accounts"));
      api.adapterStatus().then(setAdapterStatus).catch(fail("Adapter Bridge"));
    } else if (workspace === "library") {
      api.library().then((d) => { setLibrary(d); setErrorBanner(""); }).catch(fail("Course Library"));
    } else if (workspace === "swarm") {
      api.swarm().then((d) => { setSwarm(d); setErrorBanner(""); }).catch(fail("Swarm & CLIs"));
      api.orchestrator().then(setOrchestrator).catch(fail("Ralph Orchestrator"));
    } else if (workspace === "memory") {
      api.memory().then((d) => { setMemory(d); setErrorBanner(""); }).catch(fail("Hindsight Memory"));
    }
  }, [workspace, symbol]);

  // Global keyboard shortcuts (Cmd/Ctrl+K palette, T theme toggle)
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((o) => !o);
      } else if (
        !e.metaKey &&
        !e.ctrlKey &&
        !e.altKey &&
        document.activeElement?.tagName !== "INPUT" &&
        document.activeElement?.tagName !== "TEXTAREA" &&
        document.activeElement?.tagName !== "SELECT"
      ) {
        if (e.key.toLowerCase() === "t") {
          setTheme((prev) => (prev === "dark" ? "light" : "dark"));
        }
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  const profiles: ChartProfile[] = market?.chart_profiles?.profiles || [FALLBACK_PROFILE];
  const activeProfile = profiles.find((p) => p.id === profileId) || profiles[0] || FALLBACK_PROFILE;

  const toggleKillSwitch = async () => {
    const next = !overview?.kill_switch_engaged;
    await api.toggleKillSwitch(next, "Topbar emergency switch");
    loadCore();
  };

  const paletteCommands: PaletteCommand[] = useMemo(
    () => [
      ...NAV_ITEMS.map((n) => ({
        id: `nav-${n.id}`,
        label: n.label,
        group: n.group,
        shortcut: n.keyHint,
        action: () => setWorkspace(n.id),
      })),
      {
        id: "toggle-theme",
        label: `Switch Shell Theme to ${theme === "dark" ? "Light" : "Dark"} Mode`,
        group: "Display",
        shortcut: "T",
        action: () => setTheme((prev) => (prev === "dark" ? "light" : "dark")),
      },
      ...["XAUUSD", "XAGUSD", "MNQ", "US30", "USDJPY"].map((sym) => ({
        id: `sym-${sym}`,
        label: `Switch Active Instrument to ${sym}`,
        group: "Market",
        action: () => setSymbol(sym),
      })),
    ],
    [theme],
  );

  const groups = ["Core", "Research", "Practice", "Governance", "Intelligence"];

  return (
    <div className="shell">
      <header className="topbar">
        <div className="topbar-left">
          <div className="brand">
            <span>TRADDY</span>
            <span className="brand-version mono">NEON SWARM V8</span>
          </div>
          <select
            aria-label="Active Instrument"
            className="select mono"
            value={symbol}
            onChange={(e) => setSymbol(e.target.value)}
          >
            <option value="XAUUSD">XAUUSD · Spot Gold</option>
            <option value="XAGUSD">XAGUSD · Spot Silver</option>
            <option value="MNQ">MNQ · Micro Nasdaq Fut</option>
            <option value="US30">US30 · Dow CFD</option>
            <option value="USDJPY">USDJPY · Spot FX</option>
          </select>
          <span
            className={`provenance-pill mono ${market?.is_synthetic === false ? "ok" : "warn"}`}
            title={
              market?.is_synthetic === false
                ? "Real Imported OHLCV CSV · Paper-Only Default"
                : "Synthetic Replay · Paper-Only Default"
            }
          >
            {market?.is_synthetic === false
              ? "REAL OHLCV CSV · PAPER ONLY"
              : "SYNTHETIC · PAPER ONLY"}
          </span>
          <span className="provenance-pill ok mono" title="Default incremental API budget is $0.00">
            API $0.00
          </span>
          <span
            className={`provenance-pill mono ${wsStatus === "live" ? "ok" : ""}`}
            title={wsTick ? `Live WebSocket stream · audit seq #${wsTick.audit_chain_verified_count} · ${wsTick.storage_mode}` : "WebSocket telemetry channel"}
          >
            {wsStatus === "live"
              ? `WS LIVE · #${wsTick?.audit_chain_verified_count ?? 0}`
              : wsStatus === "connecting"
                ? "WS SYNC"
                : "HTTP POLL"}
          </span>
        </div>

        <div className="topbar-right">
          <button className="btn small" onClick={() => setPaletteOpen(true)} title="Command Palette (Ctrl/Cmd+K)">
            <Command size={12} /> <span className="mono">⌘K</span>
          </button>
          <button
            className="btn small"
            onClick={() => setTheme((t) => (t === "dark" ? "light" : "dark"))}
            aria-label="Toggle Light/Dark Theme"
          >
            {theme === "dark" ? <Sun size={13} /> : <Moon size={13} />}
            <span>{theme === "dark" ? "Light" : "Dark"}</span>
          </button>
          <button
            className={`btn small danger ${overview?.kill_switch_engaged ? "active" : ""}`}
            onClick={toggleKillSwitch}
          >
            <ShieldAlert size={13} />
            <span className="mono">{overview?.kill_switch_engaged ? "KILL ENGAGED" : "Kill Switch"}</span>
          </button>
        </div>
      </header>

      <nav className="sidebar" aria-label="12 Workspaces">
        {groups.map((grp) => (
          <React.Fragment key={grp}>
            <div className="nav-group-label">{grp}</div>
            {NAV_ITEMS.filter((i) => i.group === grp).map((item) => (
              <button
                key={item.id}
                className={`nav-item ${workspace === item.id ? "active" : ""}`}
                onClick={() => setWorkspace(item.id)}
              >
                <span className="nav-item-left">
                  {ICONS[item.id]}
                  <span>{item.label}</span>
                </span>
                <span className="nav-shortcut mono">{item.keyHint}</span>
              </button>
            ))}
          </React.Fragment>
        ))}
      </nav>

      <main className="workspace-main">
        {errorBanner && (
          <div className="panel" style={{ borderColor: "var(--negative)", marginBottom: 12 }}>
            <strong className="text-neg">Connection Notice:</strong> {errorBanner}
          </div>
        )}

        {workspace === "command-center" && (
          <CommandCenterWorkspace
            overview={overview}
            benchmarks={benchmarks}
            onRefresh={loadCore}
            onJump={setWorkspace}
          />
        )}
        {workspace === "terminal" && (
          <TerminalWorkspace
            market={market}
            symbol={symbol}
            profile={activeProfile}
            profiles={profiles}
            onProfileChange={setProfileId}
            onRefresh={loadCore}
          />
        )}
        {workspace === "market" && (
          <MarketWorkspace market={market} symbol={symbol} onRefresh={loadCore} />
        )}
        {workspace === "news" && <NewsWorkspace news={news} />}
        {workspace === "strategy-ide" && (
          <StrategyIdeWorkspace ideData={ideData} onCompiled={setIdeData} />
        )}
        {workspace === "backtest" && (
          <BacktestWorkspace
            backtest={backtest}
            experiments={experiments}
            benchmarks={benchmarks}
            theme={theme}
          />
        )}
        {workspace === "replay" && (
          <ReplayWorkspace
            market={market}
            symbol={symbol}
            profile={activeProfile}
            onRefresh={loadCore}
          />
        )}
        {workspace === "journal" && (
          <JournalWorkspace
            backtest={backtest}
            actualFills={actualFills}
            onRefreshActualFills={() => api.actualFills().then(setActualFills).catch(() => {})}
          />
        )}
        {workspace === "funded-accounts" && (
          <FundedAccountsWorkspace
            funded={funded}
            adapterStatus={adapterStatus}
            onRefreshAdapterStatus={() =>
              api.adapterStatus().then(setAdapterStatus).catch(() => {})
            }
          />
        )}
        {workspace === "library" && <LibraryWorkspace library={library} />}
        {workspace === "swarm" && (
          <SwarmWorkspace
            swarm={swarm}
            orchestrator={orchestrator}
            onRefreshOrchestrator={() =>
              api.orchestrator().then(setOrchestrator).catch(() => {})
            }
          />
        )}
        {workspace === "memory" && (
          <MemoryWorkspace
            memory={memory}
            onRefresh={() => api.memory().then(setMemory).catch(() => {})}
          />
        )}
      </main>

      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        commands={paletteCommands}
      />
    </div>
  );
};
