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
  backtest: (symbol: string) =>
    request<any>(`/api/backtest?symbol=${encodeURIComponent(symbol)}`),
  news: () => request<any>("/api/news"),
  strategyIde: () => request<any>("/api/strategy-ide"),
  compileStrategyIde: (ir: unknown) =>
    request<any>("/api/strategy-ide/compile", {
      method: "POST",
      body: JSON.stringify(ir),
    }),
  fundedAccounts: () => request<any>("/api/funded-accounts"),
  library: () => request<any>("/api/library"),
  swarm: () => request<any>("/api/swarm"),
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
  benchmarks: () => request<any>("/api/benchmarks"),
  experiments: () => request<any>("/api/experiments"),
  actualFills: () => request<any>("/api/journal/actual-fills"),
  importJournalCsv: (csv_text: string, account_alias: string) =>
    request<any>("/api/journal/import-csv", {
      method: "POST",
      body: JSON.stringify({ csv_text, account_alias }),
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


