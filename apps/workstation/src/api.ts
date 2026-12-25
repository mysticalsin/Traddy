import { resolveSupervisorEndpoints } from "./utils/format";

function getApiBase(): string {
  if (typeof window === "undefined") return "";
  return resolveSupervisorEndpoints(window.location, "__TAURI_INTERNALS__" in window).apiBase;
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const headers: Record<string, string> = {};
  if (init?.body) {
    headers["content-type"] = "application/json";
  }
  const res = await fetch(`${getApiBase()}${path}`, {
    ...init,
    headers: { ...headers, ...(init?.headers as Record<string, string> | undefined) },
  });
  const text = await res.text();
  let data: any = null;
  try {
    data = text ? JSON.parse(text) : null;
  } catch {
    data = { error: `HTTP ${res.status}: ${text.slice(0, 140)}` };
  }
  if (!res.ok) {
    throw new Error(data?.error || JSON.stringify(data?.vetoes || data));
  }
  return data as T;
}

export const api = {
  apiBase: getApiBase,
  health: () => request<any>("/api/health"),
  toggleKillSwitch: (engaged: boolean, reason: string) =>
    request<any>("/api/kill-switch", {
      method: "POST",
      body: JSON.stringify({ engaged, reason }),
    }),
  overview: (symbol: string) =>
    request<any>(`/api/overview?symbol=${encodeURIComponent(symbol)}`),
  market: (symbol: string, tf = "M5") =>
    request<any>(`/api/market?symbol=${encodeURIComponent(symbol)}&tf=${encodeURIComponent(tf)}`),
  replayControl: (payload: Record<string, unknown>) =>
    request<any>("/api/replay/control", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  submitPaperOrder: (payload: Record<string, unknown>) =>
    request<any>("/api/paper/order", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  cancelPaperOrder: (order_id: string, reason = "User canceled in workstation") =>
    request<any>("/api/paper/order/cancel", {
      method: "POST",
      body: JSON.stringify({ order_id, reason }),
    }),
  closePaperPosition: (position_id: string, reason = "Manual paper close") =>
    request<any>("/api/paper/position/close", {
      method: "POST",
      body: JSON.stringify({ position_id, reason }),
    }),
  backtest: (symbol: string) =>
    request<any>(`/api/backtest?symbol=${encodeURIComponent(symbol)}`),
  evolution: (symbol: string) =>
    request<any>(`/api/evolution?symbol=${encodeURIComponent(symbol)}`),
  runEvolution: (payload: Record<string, unknown>) =>
    request<any>("/api/evolution/run", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  evolutionLifecycle: (payload: Record<string, unknown>) =>
    request<any>("/api/evolution/lifecycle", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  news: (symbol?: string, regime = "ALL", surprise = "ALL") => {
    const qs = new URLSearchParams();
    if (symbol) qs.set("symbol", symbol);
    if (regime) qs.set("regime", regime);
    if (surprise) qs.set("surprise", surprise);
    return request<any>(`/api/news?${qs.toString()}`);
  },
  strategyIde: () => request<any>("/api/strategy-ide"),
  compileStrategyIde: (ir: unknown) =>
    request<any>("/api/strategy-ide/compile", {
      method: "POST",
      body: JSON.stringify(ir),
    }),
  backtestStrategyIde: (ir: unknown) =>
    request<any>("/api/strategy-ide/backtest", {
      method: "POST",
      body: JSON.stringify(ir),
    }),
  fundedAccounts: () => request<any>("/api/funded-accounts"),
  saveFundedAccountPolicy: (payload: Record<string, unknown>) =>
    request<any>("/api/funded-accounts/policy", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  library: () => request<any>("/api/library"),
  swarm: () => request<any>("/api/swarm"),
  swarmCalibration: () => request<any>("/api/swarm/calibration"),
  swarmCliTest: (prompt: string) =>
    request<any>("/api/swarm/cli-test", {
      method: "POST",
      body: JSON.stringify({ prompt }),
    }),
  observationStatus: () => request<any>("/api/observation/status"),
  verifyObservation: (payload: Record<string, unknown> = {}) =>
    request<any>("/api/observation/verify", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  memory: () => request<any>("/api/memory"),
  recallMemory: (payload: Record<string, unknown>) =>
    request<any>("/api/memory/recall", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  reflectMemory: (topic: string) =>
    request<any>("/api/memory/reflect", {
      method: "POST",
      body: JSON.stringify({ topic }),
    }),
  exportMemory: () => request<any>("/api/memory/export"),
  benchmarks: () => request<any>("/api/benchmarks"),
  experiments: () => request<any>("/api/experiments"),
  actualFills: () => request<any>("/api/journal/actual-fills"),
  importJournalCsv: (csv_text: string, account_alias: string) =>
    request<any>("/api/journal/import-csv", {
      method: "POST",
      body: JSON.stringify({ csv_text, account_alias }),
    }),
  journalAnnotations: () => request<any>("/api/journal/annotations"),
  saveJournalAnnotation: (payload: Record<string, unknown>) =>
    request<any>("/api/journal/annotations", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  journalPlaybooks: () => request<any>("/api/journal/playbooks"),
  saveJournalPlaybook: (payload: Record<string, unknown>) =>
    request<any>("/api/journal/playbooks", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  blindPractice: (seed?: number) =>
    request<any>(
      seed !== undefined ? `/api/coach/blind-practice?seed=${seed}` : "/api/coach/blind-practice",
    ),
  submitBlindPractice: (payload: Record<string, unknown>) =>
    request<any>("/api/coach/blind-practice/submit", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  settings: () => request<any>("/api/settings"),
  saveSettings: (payload: Record<string, unknown>) =>
    request<any>("/api/settings", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  importMarketCsv: (
    symbol: string,
    timeframe: string,
    csv_text: string,
    source_label: string,
  ) =>
    request<any>("/api/market/import-csv", {
      method: "POST",
      body: JSON.stringify({ symbol, timeframe, csv_text, source_label }),
    }),
  orchestrator: () => request<any>("/api/orchestrator"),
  runOrchestratorIteration: () =>
    request<any>("/api/orchestrator/run-iteration", {
      method: "POST",
    }),
  probeHindsightUpstream: () =>
    request<any>("/api/memory/sync-upstream", {
      method: "POST",
    }),
  exportColumnar: (symbol: string) =>
    request<any>(`/api/market/export-columnar?symbol=${encodeURIComponent(symbol)}`),
  exportArrow: (symbol: string) =>
    request<any>(`/api/market/export-arrow?symbol=${encodeURIComponent(symbol)}`),
  exportParquet: (symbol: string) =>
    request<any>(`/api/market/export-parquet?symbol=${encodeURIComponent(symbol)}`),
  marketDataQuality: (symbol: string) =>
    request<any>(`/api/market/data-quality?symbol=${encodeURIComponent(symbol)}`),
  adapterStatus: () => request<any>("/api/adapter/status"),
  sendTvAlert: (payload: Record<string, unknown>) =>
    request<any>("/api/adapter/tv-alert", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  sendMtSnapshot: (payload: Record<string, unknown>) =>
    request<any>("/api/adapter/mt-snapshot", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
};
