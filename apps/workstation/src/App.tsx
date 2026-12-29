import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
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
  Lock,
  Moon,
  NotebookPen,
  Search,
  Settings,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Sun,
} from "lucide-react";
import { api, clearApiCache } from "./api";
import { prewarmWebGl2Pool } from "./components/CanvasChart";
import { resolveSupervisorEndpoints } from "./utils/format";
import { CommandPalette, type NavItemDef, type PaletteCommand } from "./components/CommandPalette";
import { SettingsModal } from "./components/SettingsModal";
import { TraddyCopilotDrawer } from "./components/TraddyCopilotDrawer";
import { VesperLogo } from "./components/VesperLogo";
import { DecisionNotch } from "./components/DecisionNotch";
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
import { EnterpriseGovernanceWorkspace } from "./workspaces/EnterpriseGovernanceWorkspace";
import { RiskOptionsWorkspace } from "./workspaces/RiskOptionsWorkspace";
import type {
  ChartProfile,
  FullIntelSuitePayload,
  IntelLiveNewsResponse,
  SetupRadarReport,
  SetupRadarRow,
  WorkspaceId,
} from "./types";

const NAV_ITEMS: NavItemDef[] = [
  { id: "command-center", label: "Command Center", group: "Core", keyHint: "1" },
  { id: "terminal", label: "Terminal", group: "Core", keyHint: "2" },
  { id: "market", label: "Market State", group: "Core", keyHint: "3" },
  { id: "news", label: "News Intel", group: "Research", keyHint: "4" },
  { id: "strategy-ide", label: "Strategy IDE", group: "Research", keyHint: "5" },
  { id: "backtest", label: "Backtest Lab", group: "Research", keyHint: "6" },
  { id: "risk-options", label: "Risk & Options", group: "Research", keyHint: "R" },
  { id: "replay", label: "Replay Studio", group: "Practice", keyHint: "7" },
  { id: "journal", label: "Journal & Coach", group: "Practice", keyHint: "8" },
  { id: "funded-accounts", label: "Funded Accounts", group: "Governance", keyHint: "9" },
  { id: "library", label: "Course Library", group: "Governance", keyHint: "0" },
  { id: "enterprise", label: "Enterprise Ops", group: "Governance", keyHint: "G" },
  { id: "swarm", label: "Swarm & CLIs", group: "Intelligence", keyHint: "-" },
  { id: "memory", label: "Memory & Graph", group: "Intelligence", keyHint: "=" },
];

const SHORTCUT_TO_WS: Record<string, WorkspaceId> = Object.fromEntries(
  NAV_ITEMS.map((item) => [item.keyHint.toLowerCase(), item.id]),
);

const ICONS: Record<WorkspaceId, React.ReactNode> = {
  "command-center": <Activity size={14} />,
  terminal: <CandlestickChart size={14} />,
  market: <Globe size={14} />,
  news: <BarChart3 size={14} />,
  "strategy-ide": <Code2 size={14} />,
  backtest: <Cpu size={14} />,
  "risk-options": <SlidersHorizontal size={14} />,
  replay: <History size={14} />,
  journal: <NotebookPen size={14} />,
  "funded-accounts": <ShieldCheck size={14} />,
  library: <BookOpen size={14} />,
  enterprise: <Lock size={14} />,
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
  const [symbol, setSymbol] = useState<string>(() => localStorage.getItem("traddy_symbol") || "XAUUSD");
  const [profileId, setProfileId] = useState<string>(
    () => localStorage.getItem("traddy_profile_id") || "tv_recovered_2021_provisional",
  );
  const [sidebarWidth, setSidebarWidth] = useState<number>(() => {
    const saved = Number(localStorage.getItem("traddy_sidebar_width") || "224");
    return Number.isFinite(saved) && saved >= 176 && saved <= 340 ? saved : 224;
  });
  const [draggingSidebar, setDraggingSidebar] = useState(false);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [copilotOpen, setCopilotOpen] = useState(false);
  const [errorBanner, setErrorBanner] = useState<string>("");

  const [overview, setOverview] = useState<any>(null);
  const [market, setMarket] = useState<any>(null);
  const [dataQuality, setDataQuality] = useState<any>(null);
  const [backtest, setBacktest] = useState<any>(null);
  const [evolution, setEvolution] = useState<any>(null);
  const [news, setNews] = useState<any>(null);
  const [newsRegime, setNewsRegime] = useState<string>("ALL");
  const [newsSurprise, setNewsSurprise] = useState<string>("ALL");
  const [ideData, setIdeData] = useState<any>(null);
  const [funded, setFunded] = useState<any>(null);
  const [adapterStatus, setAdapterStatus] = useState<any>(null);
  const [library, setLibrary] = useState<any>(null);
  const [swarm, setSwarm] = useState<any>(null);
  const [calibration, setCalibration] = useState<any>(null);
  const [observationStatus, setObservationStatus] = useState<any>(null);
  const [orchestrator, setOrchestrator] = useState<any>(null);
  const [memory, setMemory] = useState<any>(null);
  const [benchmarks, setBenchmarks] = useState<any>(null);
  const [experiments, setExperiments] = useState<any>(null);
  const [actualFills, setActualFills] = useState<any>(null);
  const [annotations, setAnnotations] = useState<Record<string, any>>({});
  const [playbooks, setPlaybooks] = useState<any[]>([]);
  const [wsStatus, setWsStatus] = useState<"connecting" | "live" | "fallback">("connecting");
  const [wsTick, setWsTick] = useState<any>(null);
  const [blindPracticeCategory, setBlindPracticeCategory] = useState<string | null>(null);
  const [tenantInfo, setTenantInfo] = useState<{
    tenant_id: string;
    deployment_mode: string;
    principal_id: string;
  } | null>(null);
  const [toast, setToast] = useState<{ msg: string; tone: "ok" | "warn" | "danger" } | null>(null);
  const [authTokenVersion, setAuthTokenVersion] = useState(0);
  const [uiResetVersion, setUiResetVersion] = useState(0);
  const [intelSuite, setIntelSuite] = useState<FullIntelSuitePayload | null>(null);
  const [intelRadar, setIntelRadar] = useState<SetupRadarReport | null>(null);
  const [liveNews, setLiveNews] = useState<IntelLiveNewsResponse | null>(null);
  const [syncingIntel, setSyncingIntel] = useState(false);
  const [feedMode, setFeedMode] = useState<"SYNTHETIC_SANDBOX" | "LIVE_PUBLIC_DELAYED">(
    "SYNTHETIC_SANDBOX",
  );
  const [strictPropLock, setStrictPropLock] = useState(false);

  const showToast = useCallback((msg: string, tone: "ok" | "warn" | "danger" = "ok") => {
    setToast({ msg, tone });
  }, []);

  const toggleTheme = useCallback(() => {
    const root = document.documentElement;
    root.classList.add("theme-switching");
    setTheme((prev) => {
      const next = prev === "dark" ? "light" : "dark";
      localStorage.setItem("traddy_theme", next);
      return next;
    });
    window.requestAnimationFrame(() => {
      window.requestAnimationFrame(() => {
        root.classList.remove("theme-switching");
      });
    });
  }, []);

  const selectSymbol = useCallback((next: string) => {
    localStorage.setItem("traddy_symbol", next);
    setSymbol(next);
  }, []);

  const selectProfileId = useCallback((next: string) => {
    localStorage.setItem("traddy_profile_id", next);
    setProfileId(next);
  }, []);

  const handleAuthTokenChanged = useCallback(() => {
    clearApiCache();
    setOverview(null);
    setMarket(null);
    setDataQuality(null);
    setBacktest(null);
    setEvolution(null);
    setNews(null);
    setIdeData(null);
    setFunded(null);
    setAdapterStatus(null);
    setLibrary(null);
    setSwarm(null);
    setCalibration(null);
    setObservationStatus(null);
    setOrchestrator(null);
    setMemory(null);
    setBenchmarks(null);
    setExperiments(null);
    setActualFills(null);
    setAnnotations({});
    setPlaybooks([]);
    setTenantInfo(null);
    setIntelSuite(null);
    setIntelRadar(null);
    setLiveNews(null);
    setErrorBanner("");
    setAuthTokenVersion((v) => v + 1);
  }, []);

  const resetUiPreferences = useCallback(() => {
    localStorage.removeItem("traddy_theme");
    localStorage.removeItem("traddy_symbol");
    localStorage.removeItem("traddy_profile_id");
    localStorage.removeItem("traddy_sidebar_width");
    localStorage.removeItem("traddy_terminal_layout");
    setTheme("dark");
    setSymbol("XAUUSD");
    setProfileId("tv_recovered_2021_provisional");
    setSidebarWidth(224);
    setUiResetVersion((v) => v + 1);
    document.documentElement.setAttribute("data-theme", "dark");
    showToast("UI preferences reset to fresh-install Dark Mode defaults", "ok");
  }, [showToast]);

  useEffect(() => {
    if (!toast) return;
    const t = window.setTimeout(() => setToast(null), 3800);
    return () => window.clearTimeout(t);
  }, [toast]);

  const sidebarDragRef = useRef<{ startX: number; startW: number }>({ startX: 0, startW: 224 });

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
  }, [theme]);

  // Drag-resizable sidebar splitter (persists width explicitly on drag with zero text selection)
  useEffect(() => {
    if (!draggingSidebar) return;
    document.body.classList.add("resizing-col");
    const onMove = (e: MouseEvent) => {
      e.preventDefault();
      const next = Math.round(
        Math.max(
          176,
          Math.min(340, sidebarDragRef.current.startW + (e.clientX - sidebarDragRef.current.startX)),
        ),
      );
      localStorage.setItem("traddy_sidebar_width", String(next));
      setSidebarWidth(next);
    };
    const onUp = () => setDraggingSidebar(false);
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    window.addEventListener("blur", onUp);
    return () => {
      document.body.classList.remove("resizing-col");
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
      window.removeEventListener("blur", onUp);
    };
  }, [draggingSidebar]);

  // Resilient live WebSocket telemetry connection to /ws/stream (re-handshakes with single-use ?ticket= whenever Bearer token changes)
  useEffect(() => {
    let closed = false;
    let ws: WebSocket | null = null;
    let retryTimer: number | null = null;
    let retryAttempt = 0;

    const bootErr =
      typeof window !== "undefined" ? (window as any).__VESPER_BOOT_ERROR__ : undefined;
    if (typeof bootErr === "string" && bootErr.trim().length > 0) {
      setWsStatus("fallback");
      setErrorBanner(bootErr);
      return;
    }

    const scheduleReconnect = () => {
      if (closed || retryTimer !== null) return;
      const delayMs = Math.min(15000, 1000 * Math.pow(2, retryAttempt));
      retryAttempt = Math.min(retryAttempt + 1, 5);
      retryTimer = window.setTimeout(() => {
        retryTimer = null;
        if (!closed) {
          void connect();
        }
      }, delayMs);
    };

    setWsStatus("connecting");
    setWsTick(null);
    const connect = async () => {
      try {
        const { wsUrl } = resolveSupervisorEndpoints(
          window.location,
          "__TAURI_INTERNALS__" in window,
        );
        let finalWsUrl = wsUrl;
        const bearerToken =
          typeof window !== "undefined" ? window.sessionStorage.getItem("traddy_bearer_token") : null;
        if (bearerToken && bearerToken.trim().length > 0) {
          const grant = await api.issueWsTicket();
          if (closed) return;
          const sep = wsUrl.includes("?") ? "&" : "?";
          finalWsUrl = `${wsUrl}${sep}ticket=${encodeURIComponent(grant.ticket)}`;
        }
        if (closed) return;
        ws = new WebSocket(finalWsUrl);
        ws.onopen = () => {
          retryAttempt = 0;
          if (!closed) setWsStatus((s) => (s === "live" ? s : "live"));
        };
        ws.onmessage = (ev) => {
          if (closed) return;
          try {
            const msg = JSON.parse(ev.data);
            setWsTick((prev: any) =>
              prev &&
              prev.audit_chain_verified_count === msg?.audit_chain_verified_count &&
              prev.storage_mode === msg?.storage_mode
                ? prev
                : msg,
            );
            setWsStatus((s) => (s === "live" ? s : "live"));
          } catch {
            // ignore non-JSON frames
          }
        };
        ws.onerror = () => {
          if (!closed) setWsStatus("fallback");
        };
        ws.onclose = () => {
          if (!closed) {
            setWsStatus("fallback");
            scheduleReconnect();
          }
        };
      } catch {
        if (!closed) {
          setWsStatus("fallback");
          scheduleReconnect();
        }
      }
    };
    connect();
    return () => {
      closed = true;
      if (retryTimer !== null) {
        window.clearTimeout(retryTimer);
        retryTimer = null;
      }
      if (ws && (ws.readyState === WebSocket.OPEN || ws.readyState === WebSocket.CONNECTING)) {
        ws.close();
      }
    };
  }, [authTokenVersion]);

  const refreshLiveIntel = useCallback(async (sym: string) => {
    try {
      const [suiteRes, radarRes, liveNewsRes] = await Promise.all([
        api.intelSuite(sym, "M5").catch(() => null),
        api.intelRadar().catch(() => null),
        api.intelLiveNews().catch(() => null),
      ]);
      if (suiteRes?.suite) setIntelSuite(suiteRes.suite);
      if (suiteRes?.settings) {
        setFeedMode(
          suiteRes.settings.feed_mode === "LIVE_PUBLIC_DELAYED"
            ? "LIVE_PUBLIC_DELAYED"
            : "SYNTHETIC_SANDBOX",
        );
        setStrictPropLock(Boolean(suiteRes.settings.strict_prop_blackout_lock));
      }
      if (radarRes) setIntelRadar(radarRes);
      if (liveNewsRes) setLiveNews(liveNewsRes);
    } catch {
      // non-fatal
    }
  }, []);

  const loadCore = useCallback(async () => {
    const bootErr =
      typeof window !== "undefined" ? (window as any).__VESPER_BOOT_ERROR__ : undefined;
    if (typeof bootErr === "string" && bootErr.trim().length > 0) {
      setErrorBanner(bootErr);
      return false;
    }
    try {
      const [ov, mk] = await Promise.all([api.overview(symbol), api.market(symbol, "M5")]);
      setOverview(ov);
      setMarket(mk);
      setErrorBanner("");
      void refreshLiveIntel(symbol);
      return true;
    } catch (e: any) {
      setErrorBanner(`Rust Supervisor offline or unreachable: ${e.message}`);
      return false;
    }
  }, [symbol, refreshLiveIntel]);

  const handleSyncLivePlatforms = useCallback(
    async (forceRefresh = false) => {
      setSyncingIntel(true);
      try {
        const res = await api.intelSync(undefined, forceRefresh);
        showToast(
          `Synced live platforms (${res?.headlines_persisted ?? 0} headlines · ${res?.orderflow_persisted ?? 0} /Orders · ${res?.symbols_synced?.length ?? 0} MTF bundles)`,
          "ok",
        );
        await loadCore();
      } catch (e: any) {
        showToast(`Live feed sync notice: ${e?.message || "sync failed"}`, "warn");
      } finally {
        setSyncingIntel(false);
      }
    },
    [loadCore, showToast],
  );

  const toggleFeedMode = useCallback(async () => {
    const nextMode =
      feedMode === "LIVE_PUBLIC_DELAYED" ? "SYNTHETIC_SANDBOX" : "LIVE_PUBLIC_DELAYED";
    try {
      await api.setIntelFeedMode({ feed_mode: nextMode });
      setFeedMode(nextMode);
      showToast(
        nextMode === "LIVE_PUBLIC_DELAYED"
          ? "Switched to LIVE PUBLIC DELAYED mode — syncing multi-platform feeds…"
          : "Switched to SYNTHETIC SANDBOX replay mode",
        "ok",
      );
      if (nextMode === "LIVE_PUBLIC_DELAYED") {
        await handleSyncLivePlatforms(false);
      } else {
        await loadCore();
      }
    } catch (e: any) {
      showToast(`Feed mode switch failed: ${e?.message || "error"}`, "danger");
    }
  }, [feedMode, handleSyncLivePlatforms, loadCore, showToast]);

  const togglePropLock = useCallback(async () => {
    const nextLock = !strictPropLock;
    try {
      await api.setIntelFeedMode({ strict_prop_blackout_lock: nextLock });
      setStrictPropLock(nextLock);
      showToast(
        nextLock
          ? "Strict Prop-Firm Red-Folder Blackout Lock ENABLED (RiskGate vetoes T-15m..T+5m)"
          : "Strict Prop-Firm Blackout Lock relaxed for local paper research",
        nextLock ? "warn" : "ok",
      );
      void refreshLiveIntel(symbol);
    } catch (e: any) {
      showToast(`Prop-lock update failed: ${e?.message || "error"}`, "danger");
    }
  }, [strictPropLock, refreshLiveIntel, symbol, showToast]);

  const stageRadarPaperOrder = useCallback(
    async (row: SetupRadarRow) => {
      if (!row.blueprint) return;
      try {
        const res = await api.submitPaperOrder({
          symbol: row.symbol,
          side: row.blueprint.side,
          order_type: "MARKET",
          stop_loss: row.blueprint.structural_sl,
          take_profit: row.blueprint.tp2_price,
          mode: "paper",
        });
        showToast(
          `Staged paper ${row.blueprint.side} on ${row.symbol} (${res.order?.order_id || "OK"})`,
          "ok",
        );
        await loadCore();
      } catch (e: any) {
        showToast(`Paper order vetoed by RiskGate: ${e?.message || "rejected"}`, "warn");
      }
    },
    [loadCore, showToast],
  );

  useEffect(() => {
    let cancelled = false;
    let bootRetryTimer: number | null = null;
    const bootErr =
      typeof window !== "undefined" ? (window as any).__VESPER_BOOT_ERROR__ : undefined;
    if (typeof bootErr === "string" && bootErr.trim().length > 0) {
      setErrorBanner(bootErr);
      return;
    }

    const loadWithRetry = async (attempt: number) => {
      const ok = await loadCore();
      if (!ok && !cancelled && attempt < 4) {
        bootRetryTimer = window.setTimeout(() => {
          void loadWithRetry(attempt + 1);
        }, 600 * (attempt + 1));
      }
    };
    void loadWithRetry(0);
    api.benchmarks().then(setBenchmarks).catch(() => {});
    api.news(symbol, newsRegime, newsSurprise).then(setNews).catch(() => {});
    api
      .tenantMe()
      .then((me) =>
        setTenantInfo({
          tenant_id: me?.tenant_id || "default",
          deployment_mode: me?.deployment_mode || "desktop_local",
          principal_id: me?.principal_id || "local-desktop-operator",
        }),
      )
      .catch(() => setTenantInfo(null));
    return () => {
      cancelled = true;
      if (bootRetryTimer !== null) {
        window.clearTimeout(bootRetryTimer);
      }
    };
  }, [loadCore, symbol, newsRegime, newsSurprise, authTokenVersion]);

  // Intent hover/focus prefetch for snappy zero-flicker workspace switching across all 13 views
  const prefetchWorkspace = useCallback(
    (id: WorkspaceId) => {
      if (id === "terminal" || id === "replay") {
        prewarmWebGl2Pool(id === "terminal" ? 4 : 2);
      } else if (id === "market") {
        if (!dataQuality) api.marketDataQuality(symbol).then(setDataQuality).catch(() => {});
      } else if (id === "backtest") {
        if (!backtest) api.backtest(symbol).then(setBacktest).catch(() => {});
        if (!evolution) api.evolution(symbol).then(setEvolution).catch(() => {});
        if (!experiments) api.experiments().then(setExperiments).catch(() => {});
        api.alphaZoo(symbol).catch(() => {});
        api.strategyCompare(symbol).catch(() => {});
      } else if (id === "risk-options") {
        api.riskXray(symbol, 0.95).catch(() => {});
        api.riskAttribution(4).catch(() => {});
        api.optionsLab(symbol, "iron_condor", "").catch(() => {});
      } else if (id === "journal") {
        if (!backtest) api.backtest(symbol).then(setBacktest).catch(() => {});
        if (!actualFills) api.actualFills().then(setActualFills).catch(() => {});
        api.journalAnnotations().then((d) => setAnnotations(d.by_trade_id || {})).catch(() => {});
        api.journalPlaybooks().then((d) => setPlaybooks(d.playbooks || [])).catch(() => {});
        api.journalShadow(symbol, "SIMULATED").catch(() => {});
      } else if (id === "memory" && !memory) {
        api.memory().then(setMemory).catch(() => {});
      } else if (id === "swarm") {
        if (!swarm) {
          api.swarm().then(setSwarm).catch(() => {});
          api.swarmCalibration().then(setCalibration).catch(() => {});
          api.adapterStatus().then(setAdapterStatus).catch(() => {});
          api.observationStatus().then(setObservationStatus).catch(() => {});
          api.orchestrator().then(setOrchestrator).catch(() => {});
        }
        api.deskPresets().catch(() => {});
        api.deskRuns().catch(() => {});
        api.scheduleState().catch(() => {});
        api.mcpManifest().catch(() => {});
      } else if (id === "funded-accounts" && !funded) {
        api.fundedAccounts().then(setFunded).catch(() => {});
        api.adapterStatus().then(setAdapterStatus).catch(() => {});
      } else if (id === "library" && !library) {
        api.library().then(setLibrary).catch(() => {});
      } else if (id === "strategy-ide" && !ideData) {
        api.strategyIde().then(setIdeData).catch(() => {});
      } else if (id === "enterprise") {
        Promise.all([
          api.tenantMe(),
          api.livez(),
          api.readyz(),
          api.listGovernanceProposals(),
          api.listLegalHolds(),
          api.listApiKeys(),
          api.listFeatureFlags(),
          api.jwksSummary(),
          api.scimListUsers(),
          api.scimListGroups(),
          api.listTenants(),
          api.traces(120),
        ]).catch(() => {});
      }
    },
    [symbol, dataQuality, backtest, evolution, experiments, actualFills, memory, swarm, funded, library, ideData],
  );

  // Post-paint idle warm-up: pre-compiles 2 WebGL2 contexts and hydrates secondary SWR caches in parallel (lock-free backend)
  useEffect(() => {
    let cancelled = false;
    prewarmWebGl2Pool(2);
    const t = window.setTimeout(() => {
      if (cancelled) return;
      api.marketDataQuality(symbol).then((d) => !cancelled && setDataQuality(d)).catch(() => {});
      api.strategyIde().then((d) => !cancelled && setIdeData(d)).catch(() => {});
      api.fundedAccounts().then((d) => !cancelled && setFunded(d)).catch(() => {});
      api.adapterStatus().then((d) => !cancelled && setAdapterStatus(d)).catch(() => {});
      api.library().then((d) => !cancelled && setLibrary(d)).catch(() => {});
      api.memory().then((d) => !cancelled && setMemory(d)).catch(() => {});
      api.backtest(symbol).then((d) => !cancelled && setBacktest(d)).catch(() => {});
      api.evolution(symbol).then((d) => !cancelled && setEvolution(d)).catch(() => {});
      api.experiments().then((d) => !cancelled && setExperiments(d)).catch(() => {});
      api.actualFills().then((d) => !cancelled && setActualFills(d)).catch(() => {});
      api.journalAnnotations().then((d) => !cancelled && setAnnotations(d.by_trade_id || {})).catch(() => {});
      api.journalPlaybooks().then((d) => !cancelled && setPlaybooks(d.playbooks || [])).catch(() => {});
      api.swarm().then((d) => !cancelled && setSwarm(d)).catch(() => {});
      api.swarmCalibration().then((d) => !cancelled && setCalibration(d)).catch(() => {});
      api.observationStatus().then((d) => !cancelled && setObservationStatus(d)).catch(() => {});
      api.orchestrator().then((d) => !cancelled && setOrchestrator(d)).catch(() => {});
      Promise.all([
        api.riskXray(symbol, 0.95),
        api.riskAttribution(4),
        api.optionsLab(symbol, "iron_condor", ""),
        api.alphaZoo(symbol),
        api.strategyCompare(symbol),
        api.journalShadow(symbol, "SIMULATED"),
        api.deskPresets(),
        api.deskRuns(),
        api.scheduleState(),
        api.mcpManifest(),
      ]).catch(() => {});
      Promise.all([
        api.livez(),
        api.readyz(),
        api.listGovernanceProposals(),
        api.listLegalHolds(),
        api.listApiKeys(),
        api.listFeatureFlags(),
        api.jwksSummary(),
        api.scimListUsers(),
        api.scimListGroups(),
        api.listTenants(),
        api.traces(120),
      ]).catch(() => {});
    }, 60);
    return () => {
      cancelled = true;
      window.clearTimeout(t);
    };
  }, [symbol, authTokenVersion]);

  // Lazy-load secondary workspace datasets when entered
  useEffect(() => {
    const fail = (label: string) => (e: any) =>
      setErrorBanner(`Failed to load ${label}: ${e?.message || "request error"}`);
    if (workspace === "market") {
      api.marketDataQuality(symbol).then(setDataQuality).catch(fail("Data Quality"));
    } else if (workspace === "backtest") {
      api.backtest(symbol).then((d) => { setBacktest(d); setErrorBanner(""); }).catch(fail("Backtest Lab"));
      api.evolution(symbol).then(setEvolution).catch(fail("Evolution Lab"));
      api.experiments().then(setExperiments).catch(fail("Experiment Ledger"));
    } else if (workspace === "journal") {
      api.backtest(symbol).then((d) => { setBacktest(d); setErrorBanner(""); }).catch(fail("Journal"));
      api.actualFills().then(setActualFills).catch(fail("Actual Broker Fills"));
      api.journalAnnotations().then((d) => setAnnotations(d.by_trade_id || {})).catch(() => {});
      api.journalPlaybooks().then((d) => setPlaybooks(d.playbooks || [])).catch(() => {});
    } else if (workspace === "news") {
      api
        .news(symbol, newsRegime, newsSurprise)
        .then((d) => { setNews(d); setErrorBanner(""); })
        .catch(fail("News Intelligence"));
    } else if (workspace === "strategy-ide") {
      api.strategyIde().then((d) => { setIdeData(d); setErrorBanner(""); }).catch(fail("Strategy IDE"));
    } else if (workspace === "funded-accounts") {
      api.fundedAccounts().then((d) => { setFunded(d); setErrorBanner(""); }).catch(fail("Funded Accounts"));
      api.adapterStatus().then(setAdapterStatus).catch(fail("Adapter Bridge"));
    } else if (workspace === "library") {
      api.library().then((d) => { setLibrary(d); setErrorBanner(""); }).catch(fail("Course Library"));
    } else if (workspace === "swarm") {
      api.swarm().then((d) => { setSwarm(d); setErrorBanner(""); }).catch(fail("Swarm & CLIs"));
      api.swarmCalibration().then(setCalibration).catch(() => {});
      api.adapterStatus().then(setAdapterStatus).catch(() => {});
      api.observationStatus().then(setObservationStatus).catch(() => {});
      api.orchestrator().then(setOrchestrator).catch(fail("Ralph Orchestrator"));
    } else if (workspace === "memory") {
      api.memory().then((d) => { setMemory(d); setErrorBanner(""); }).catch(fail("Hindsight Memory"));
    }
  }, [workspace, symbol, newsRegime, newsSurprise, authTokenVersion]);

  // Global keyboard shortcuts: Cmd/Ctrl+K palette, 1-9/0/G/-/= workspace nav, T theme, , settings, Escape modals
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((o) => !o);
        return;
      }
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "j") {
        e.preventDefault();
        setCopilotOpen((o) => !o);
        return;
      }
      if (e.key === "Escape") {
        setPaletteOpen(false);
        setSettingsOpen(false);
        setCopilotOpen(false);
        return;
      }
      const activeEl = document.activeElement as HTMLElement | null;
      const tag = activeEl?.tagName;
      const inputType = tag === "INPUT" ? (activeEl as HTMLInputElement).type : "";
      const isTextEntry =
        tag === "TEXTAREA" ||
        tag === "SELECT" ||
        (tag === "INPUT" && !["checkbox", "radio", "range", "button", "submit"].includes(inputType));
      if (e.metaKey || e.ctrlKey || e.altKey || isTextEntry) {
        return;
      }
      const keyLower = e.key.toLowerCase();
      if (keyLower === "t") {
        toggleTheme();
      } else if (e.key === ",") {
        e.preventDefault();
        setSettingsOpen((o) => !o);
      } else if (SHORTCUT_TO_WS[keyLower]) {
        e.preventDefault();
        setWorkspace(SHORTCUT_TO_WS[keyLower]!);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [toggleTheme]);

  const profiles: ChartProfile[] = market?.chart_profiles?.profiles || [FALLBACK_PROFILE];
  const activeProfile = profiles.find((p) => p.id === profileId) || profiles[0] || FALLBACK_PROFILE;

  // Optimistic kill switch toggle with instant rollback on rejection
  const toggleKillSwitch = async () => {
    const prev = Boolean(overview?.kill_switch_engaged);
    const next = !prev;
    setOverview((cur: any) => (cur ? { ...cur, kill_switch_engaged: next } : cur));
    try {
      await api.toggleKillSwitch(next, "Topbar emergency switch");
      showToast(
        next ? "Kill Switch engaged — all execution halted" : "Kill Switch released",
        next ? "danger" : "ok",
      );
      loadCore();
    } catch (e: any) {
      setOverview((cur: any) => (cur ? { ...cur, kill_switch_engaged: prev } : cur));
      showToast(`Kill Switch update failed (rolled back): ${e.message}`, "danger");
    }
  };

  const jumpToReplayTimestamp = async (targetMs: number, targetSym?: string) => {
    const sym = targetSym || symbol;
    if (sym !== symbol) selectSymbol(sym);
    try {
      await api.replayControl({ action: "seek_timestamp", symbol: sym, timestamp_ms: targetMs });
    } catch {
      await api.replayControl({ action: "seek", symbol: sym, index: 160 }).catch(() => {});
    }
    setWorkspace("replay");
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
        id: "open-settings",
        label: "Open Workstation Settings (Routing, Google Tier, Chart Profile, Hindsight)",
        group: "Display",
        shortcut: ",",
        action: () => setSettingsOpen(true),
      },
      {
        id: "toggle-theme",
        label: `Switch Shell Theme to ${theme === "dark" ? "Light" : "Dark"} Mode`,
        group: "Display",
        shortcut: "T",
        action: toggleTheme,
      },
      {
        id: "ask-copilot",
        label: "Ask Vesper Copilot (read-only, grounded, no order execution)",
        group: "Intelligence",
        shortcut: "⌘J",
        action: () => setCopilotOpen(true),
      },
      ...[
        "XAUUSD",
        "GC",
        "EURUSD",
        "GBPUSD",
        "USDJPY",
        "MNQ",
        "NQ",
        "NAS100",
        "US30",
        "YM",
        "XAGUSD",
        "SI",
      ].map((sym) => ({
        id: `sym-${sym}`,
        label: `Switch Active Instrument to ${sym}`,
        group: "Market",
        action: () => selectSymbol(sym),
      })),
    ],
    [theme, toggleTheme, selectSymbol],
  );

  const groups = ["Core", "Research", "Practice", "Governance", "Intelligence"];
  const basisProxy =
    feedMode === "LIVE_PUBLIC_DELAYED"
      ? symbol === "XAUUSD"
        ? "GC"
        : symbol === "XAGUSD"
          ? "SI"
          : symbol === "MNQ"
            ? "NQ"
            : null
      : null;
  const isRedBlackout = Boolean(
    liveNews?.macro_calendar?.is_red_folder_blackout || intelRadar?.is_red_folder_blackout,
  );

  return (
    <div
      className="shell"
      style={{ gridTemplateColumns: `${sidebarWidth}px minmax(0, 1fr)` }}
    >
      <header className="topbar">
        <div className="topbar-left">
          <div className="brand" title="Vesper — Trading Intelligence Workstation">
            <VesperLogo size={22} />
            <span style={{ letterSpacing: "-0.02em", fontWeight: 600 }}>Vesper</span>
            <span className="brand-version mono">v0.8</span>
          </div>
          <select
            aria-label="Active Instrument"
            className="select mono"
            value={symbol}
            onChange={(e) => selectSymbol(e.target.value)}
          >
            <option value="XAUUSD">XAUUSD · Spot Gold</option>
            <option value="GC">GC · Gold Futures (Live)</option>
            <option value="EURUSD">EURUSD · Spot FX (Live)</option>
            <option value="GBPUSD">GBPUSD · Spot FX (Live)</option>
            <option value="USDJPY">USDJPY · Spot FX (Live)</option>
            <option value="MNQ">MNQ · Micro Nasdaq Fut</option>
            <option value="NQ">NQ · Nasdaq 100 Fut (Live)</option>
            <option value="NAS100">NAS100 · Nasdaq Index (Live)</option>
            <option value="US30">US30 · Dow 30 Index (Live)</option>
            <option value="YM">YM · Dow Futures (Live)</option>
            <option value="XAGUSD">XAGUSD · Spot Silver</option>
            <option value="SI">SI · Silver Futures (Live)</option>
          </select>
          <button
            type="button"
            className={`provenance-pill mono ${
              feedMode === "LIVE_PUBLIC_DELAYED" || market?.is_synthetic === false ? "ok" : "warn"
            }`}
            style={{ cursor: "pointer" }}
            onClick={toggleFeedMode}
            title="Click to toggle between LIVE_PUBLIC_DELAYED (15 live macro/news feeds + Yahoo v8 MTF bars) and SYNTHETIC_SANDBOX replay"
          >
            <span
              className={`ag-dot ${
                feedMode === "LIVE_PUBLIC_DELAYED" || market?.is_synthetic === false ? "ok" : "warn"
              }`}
            />
            {feedMode === "LIVE_PUBLIC_DELAYED"
              ? "LIVE PUBLIC · PAPER ONLY"
              : market?.is_synthetic === false
                ? "REAL OHLCV CSV · PAPER ONLY"
                : "SYNTHETIC · PAPER ONLY"}
          </button>
        </div>

        <div className="topbar-center">
          <button
            className="omnibar-trigger"
            onClick={() => setPaletteOpen(true)}
            title="Command Palette (Ctrl/Cmd+K)"
            aria-label="Search commands or workspaces"
          >
            <span className="omnibar-trigger-left">
              <Search size={13} />
              <span>Search or jump…</span>
            </span>
            <span className="kbd mono">⌘K</span>
          </button>
        </div>

        <div className="topbar-right">
          <span className="provenance-pill ok mono" title="Default incremental API budget is $0.00">
            API $0.00
          </span>
          {tenantInfo && (
            <button
              className="provenance-pill mono"
              style={{ cursor: "pointer" }}
              onClick={() => setWorkspace("enterprise")}
              title={`Active Tenant: ${tenantInfo.tenant_id} · Topology: ${tenantInfo.deployment_mode} · Principal: ${tenantInfo.principal_id}`}
            >
              TENANT {tenantInfo.tenant_id}
            </button>
          )}
          <span
            className={`provenance-pill mono ${wsStatus === "live" ? "ok" : ""}`}
            title={
              wsTick
                ? `Live WebSocket stream · audit seq #${wsTick.audit_chain_verified_count} · ${wsTick.storage_mode}`
                : "WebSocket telemetry channel"
            }
          >
            <span className={`ag-dot ${wsStatus === "live" ? "ok" : "warn"}`} />
            {wsStatus === "live"
              ? `WS LIVE · #${wsTick?.audit_chain_verified_count ?? 0}`
              : wsStatus === "connecting"
                ? "WS SYNC"
                : "HTTP POLL"}
          </span>
          <button
            className="btn small topbar-compact-cmd"
            onClick={() => setPaletteOpen(true)}
            title="Command Palette (Ctrl/Cmd+K)"
          >
            <Command size={12} /> <span className="mono">⌘K</span>
          </button>
          <button
            className="btn small"
            onClick={() => setSettingsOpen(true)}
            aria-label="Open Settings"
            title="Settings (,)"
          >
            <Settings size={13} /> <span className="topbar-settings-label">Settings</span>
          </button>
          <button
            className="btn small"
            onClick={toggleTheme}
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
            <span className="mono">
              {overview?.kill_switch_engaged ? "KILL ENGAGED" : "Kill Switch"}
            </span>
          </button>
        </div>
      </header>

      <div className="sidebar-wrap">
        <nav className="sidebar" aria-label="14 Workspaces" style={{ flex: 1 }}>
          {groups.map((grp) => (
            <React.Fragment key={grp}>
              <div className="nav-group-label">{grp}</div>
              {NAV_ITEMS.filter((i) => i.group === grp).map((item) => (
                <button
                  key={item.id}
                  className={`nav-item ${workspace === item.id ? "active" : ""}`}
                  onClick={() => setWorkspace(item.id)}
                  onMouseEnter={() => prefetchWorkspace(item.id)}
                  onFocus={() => prefetchWorkspace(item.id)}
                >
                  <span className="nav-item-left">
                    {ICONS[item.id]}
                    <span>{item.label}</span>
                  </span>
                  <span className="kbd nav-shortcut mono">{item.keyHint}</span>
                </button>
              ))}
            </React.Fragment>
          ))}
          <div className="sidebar-footer">
            <button
              className="sidebar-profile-btn"
              onClick={() => setWorkspace("enterprise")}
              onMouseEnter={() => prefetchWorkspace("enterprise")}
              onFocus={() => prefetchWorkspace("enterprise")}
              title="Open Enterprise Governance & Tenant Ops"
            >
              <span className="sidebar-avatar" aria-hidden="true">
                {(tenantInfo?.tenant_id || "T").slice(0, 1).toUpperCase()}
              </span>
              <span className="sidebar-profile-meta">
                <span className="sidebar-profile-name">
                  {tenantInfo?.principal_id || "local-desktop-operator"}
                </span>
                <span className="sidebar-profile-sub mono">
                  {String(tenantInfo?.deployment_mode || "desktop_local").replace(/_/g, " ")} ·{" "}
                  {tenantInfo?.tenant_id || "default"}
                </span>
              </span>
            </button>
          </div>
        </nav>
        <div
          className={`sidebar-resizer ${draggingSidebar ? "dragging" : ""}`}
          role="separator"
          aria-orientation="vertical"
          aria-label="Resize navigation sidebar"
          title="Drag to resize sidebar"
          onMouseDown={(e) => {
            e.preventDefault();
            const wrapW = e.currentTarget.parentElement?.getBoundingClientRect().width;
            sidebarDragRef.current = {
              startX: e.clientX,
              startW: wrapW && wrapW > 0 ? Math.round(wrapW) : sidebarWidth,
            };
            setDraggingSidebar(true);
          }}
        />
      </div>

      <main key={`auth-${authTokenVersion}`} className="workspace-main">
        {errorBanner && (
          <div className="panel" role="alert" style={{ borderColor: "var(--negative)", marginBottom: 12 }}>
            <strong className="text-neg">Connection Notice:</strong> {errorBanner}
          </div>
        )}

        {(feedMode === "LIVE_PUBLIC_DELAYED" || isRedBlackout) && (
          <div
            className="panel row mono"
            style={{
              marginBottom: 12,
              padding: "8px 12px",
              justifyContent: "space-between",
              flexWrap: "wrap",
              gap: 8,
            }}
          >
            <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
              <span className={`tag ${isRedBlackout ? "err" : "ok"}`}>
                {isRedBlackout
                  ? `RED-FOLDER BLACKOUT: ${liveNews?.macro_calendar?.active_blackout_event || "T-15m..T+5m"}`
                  : "LIVE PUBLIC DELAYED · 15 SOURCES"}
              </span>
              {basisProxy && (
                <button
                  type="button"
                  className="btn small primary"
                  onClick={() => selectSymbol(basisProxy)}
                >
                  Basis Guard: Switch {symbol} → {basisProxy} (Direct Live Feed)
                </button>
              )}
            </div>
            <div className="row" style={{ gap: 6, flexWrap: "wrap" }}>
              <button
                type="button"
                className={`btn small ${strictPropLock ? "danger" : ""}`}
                onClick={togglePropLock}
              >
                Prop Blackout Lock: {strictPropLock ? "ON" : "OFF"}
              </button>
              <button
                type="button"
                className="btn small"
                disabled={syncingIntel}
                onClick={() => handleSyncLivePlatforms(false)}
              >
                {syncingIntel ? "Syncing…" : "Sync Live Feeds"}
              </button>
            </div>
          </div>
        )}

        {workspace === "command-center" && (
          <CommandCenterWorkspace
            overview={overview}
            benchmarks={benchmarks}
            radar={intelRadar}
            symbol={symbol}
            onSelectSymbol={selectSymbol}
            onRefreshRadar={() => refreshLiveIntel(symbol)}
            onStageRadarOrder={stageRadarPaperOrder}
            onRefresh={loadCore}
            onJump={setWorkspace}
          />
        )}
        {workspace === "terminal" && (
          <TerminalWorkspace
            key={`term-${uiResetVersion}`}
            market={market}
            overview={overview}
            news={news}
            symbol={symbol}
            profile={activeProfile}
            profiles={profiles}
            intelSuite={intelSuite}
            onProfileChange={selectProfileId}
            onRefresh={loadCore}
          />
        )}
        {workspace === "market" && (
          <MarketWorkspace
            market={market}
            dataQuality={dataQuality}
            symbol={symbol}
            onRefresh={() => {
              loadCore();
              api.marketDataQuality(symbol).then(setDataQuality).catch(() => {});
            }}
          />
        )}
        {workspace === "news" && (
          <NewsWorkspace
            news={news}
            liveNews={liveNews}
            syncingLiveNews={syncingIntel}
            onSyncLiveNews={handleSyncLivePlatforms}
            onSelectSymbol={(sym) => {
              selectSymbol(sym);
              setWorkspace("terminal");
            }}
            regime={newsRegime}
            surprise={newsSurprise}
            onRegimeChange={setNewsRegime}
            onSurpriseChange={setNewsSurprise}
            onJumpToReplay={jumpToReplayTimestamp}
            onRefresh={() => {
              api.news(symbol, newsRegime, newsSurprise).then(setNews).catch(() => {});
              api.intelLiveNews().then(setLiveNews).catch(() => {});
            }}
          />
        )}
        {workspace === "strategy-ide" && (
          <StrategyIdeWorkspace ideData={ideData} onCompiled={setIdeData} />
        )}
        {workspace === "backtest" && (
          <BacktestWorkspace
            backtest={backtest}
            evolution={evolution}
            experiments={experiments}
            benchmarks={benchmarks}
            symbol={symbol}
            theme={theme}
            onEvolutionUpdated={setEvolution}
          />
        )}
        {workspace === "risk-options" && (
          <RiskOptionsWorkspace
            key={`risk-opt-${authTokenVersion}`}
            symbol={symbol}
            onToast={showToast}
          />
        )}
        {workspace === "replay" && (
          <ReplayWorkspace
            market={market}
            overview={overview}
            news={news}
            symbol={symbol}
            profile={activeProfile}
            initialBlindCategory={blindPracticeCategory}
            onBlindCategoryConsumed={() => setBlindPracticeCategory(null)}
            onRefresh={loadCore}
          />
        )}
        {workspace === "journal" && (
          <JournalWorkspace
            backtest={backtest}
            market={market}
            symbol={symbol}
            profile={activeProfile}
            theme={theme}
            actualFills={actualFills}
            annotations={annotations}
            playbooks={playbooks}
            onRefreshActualFills={() => api.actualFills().then(setActualFills).catch(() => {})}
            onAnnotationsChanged={setAnnotations}
            onPlaybooksChanged={setPlaybooks}
            onLaunchBlindDrill={(cat) => {
              setBlindPracticeCategory(cat);
              setWorkspace("replay");
            }}
          />
        )}
        {workspace === "funded-accounts" && (
          <FundedAccountsWorkspace
            funded={funded}
            adapterStatus={adapterStatus}
            onRefreshAll={() => {
              loadCore();
              api.fundedAccounts().then(setFunded).catch(() => {});
              api.adapterStatus().then(setAdapterStatus).catch(() => {});
            }}
          />
        )}
        {workspace === "library" && (
          <LibraryWorkspace
            library={library}
            onRefresh={() => api.library().then(setLibrary).catch(() => {})}
          />
        )}
        {workspace === "enterprise" && (
          <EnterpriseGovernanceWorkspace
            key={`ent-${authTokenVersion}`}
            onToast={showToast}
            onTenantInfoLoaded={setTenantInfo}
          />
        )}
        {workspace === "swarm" && (
          <SwarmWorkspace
            swarm={swarm}
            calibration={calibration}
            observationStatus={observationStatus}
            orchestrator={orchestrator}
            adapterStatus={adapterStatus}
            symbol={symbol}
            onRefreshOrchestrator={() => api.orchestrator().then(setOrchestrator).catch(() => {})}
            onRefreshObservation={() => api.observationStatus().then(setObservationStatus).catch(() => {})}
          />
        )}
        {workspace === "memory" && (
          <MemoryWorkspace
            memory={memory}
            onRefresh={() => api.memory().then(setMemory).catch(() => {})}
          />
        )}
      </main>

      {toast && (
        <div className={`toast-bar mono ${toast.tone}`} role="status" aria-live="polite">
          {toast.msg}
        </div>
      )}

      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        commands={paletteCommands}
      />
      <SettingsModal
        open={settingsOpen}
        onClose={() => setSettingsOpen(false)}
        onSaved={loadCore}
        onAuthTokenChanged={handleAuthTokenChanged}
        onResetPreferences={resetUiPreferences}
      />
      <TraddyCopilotDrawer
        open={copilotOpen}
        onClose={() => setCopilotOpen(false)}
        symbol={symbol}
      />
      <DecisionNotch
        overview={overview}
        onAskCopilot={() => setCopilotOpen(true)}
        onOpenTerminal={() => setWorkspace("terminal")}
      />
    </div>
  );
};
