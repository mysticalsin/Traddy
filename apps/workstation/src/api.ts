import { resolveSupervisorEndpoints } from "./utils/format";
import type {
  AlertRule,
  AlphaZooReport,
  BrinsonAttributionBundle,
  DeskPreset,
  DeskRunRecord,
  IvObservation,
  IvSurfaceDiagnostics,
  McpManifestResponse,
  OptionsLabApiResponse,
  OptionsPayoffReport,
  OptionsStrategySpec,
  OutboxDelivery,
  RebalanceProposalReport,
  RiskXrayApiResponse,
  ScheduleStateResponse,
  ShadowAccountApiResponse,
  StrategyCompareApiResponse,
} from "./types";

function getApiBase(): string {
  if (typeof window === "undefined") return "";
  return resolveSupervisorEndpoints(window.location, "__TAURI_INTERNALS__" in window).apiBase;
}

function getAuthHeaders(): Record<string, string> {
  if (typeof window === "undefined") return {};
  try {
    const token = window.sessionStorage.getItem("traddy_bearer_token");
    if (token && token.trim().length > 0) {
      return { Authorization: `Bearer ${token.trim()}` };
    }
  } catch {
    // ignore storage restriction
  }
  return {};
}

interface SwrEntry {
  data: unknown;
  ts: number;
}

const MAX_SWR_ENTRIES = 128;
const FRESH_GET_TTL_MS = 1800;
const swrGetCache = new Map<string, SwrEntry>();
const inflightGetMap = new Map<string, Promise<unknown>>();

function getAuthScopeKey(): string {
  if (typeof window === "undefined") return "anon";
  try {
    const token = window.sessionStorage.getItem("traddy_bearer_token")?.trim() || "";
    if (!token) return "local";
    // Fast FNV-1a 32-bit fingerprint so raw token material is never stored in Map keys
    let h = 0x811c9dc5;
    for (let i = 0; i < token.length; i++) {
      h ^= token.charCodeAt(i);
      h = Math.imul(h, 0x01000193);
    }
    return `tok_${(h >>> 0).toString(16)}`;
  } catch {
    return "local";
  }
}

function bypassShortCircuit(path: string): boolean {
  return (
    path.startsWith("/api/livez") ||
    path.startsWith("/api/readyz") ||
    path.startsWith("/metrics") ||
    path.startsWith("/api/v1/telemetry/traces") ||
    path.startsWith("/api/v1/compliance/")
  );
}

export function clearApiCache(): void {
  swrGetCache.clear();
  inflightGetMap.clear();
}

export function peekApiCache<T = any>(path: string): T | undefined {
  const entry = swrGetCache.get(`${getAuthScopeKey()}::${path}`);
  return entry ? (entry.data as T) : undefined;
}

async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const method = (init?.method || "GET").toUpperCase();
  const cacheKey = `${getAuthScopeKey()}::${path}`;

  if (method === "GET" && !bypassShortCircuit(path)) {
    const hit = swrGetCache.get(cacheKey);
    if (hit && Date.now() - hit.ts <= FRESH_GET_TTL_MS) {
      return hit.data as T;
    }
  }

  if (method === "GET") {
    const inflight = inflightGetMap.get(cacheKey);
    if (inflight) {
      return inflight as Promise<T>;
    }
  } else {
    // Immediately invalidate cached GET snapshots on any state-mutating request
    swrGetCache.clear();
  }

  const exec = (async (): Promise<T> => {
    const headers: Record<string, string> = { ...getAuthHeaders() };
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
    if (method === "GET") {
      if (swrGetCache.size >= MAX_SWR_ENTRIES) {
        const oldest = swrGetCache.keys().next().value;
        if (oldest !== undefined) swrGetCache.delete(oldest);
      }
      swrGetCache.set(cacheKey, { data, ts: Date.now() });
    } else {
      swrGetCache.clear();
    }
    return data as T;
  })();

  if (method === "GET") {
    inflightGetMap.set(cacheKey, exec);
    exec.finally(() => {
      if (inflightGetMap.get(cacheKey) === exec) {
        inflightGetMap.delete(cacheKey);
      }
    });
  }
  return exec;
}

async function requestText(path: string): Promise<string> {
  const res = await fetch(`${getApiBase()}${path}`, { headers: getAuthHeaders() });
  const text = await res.text();
  if (!res.ok) {
    throw new Error(`HTTP ${res.status}: ${text.slice(0, 160)}`);
  }
  return text;
}

export const api = {
  apiBase: getApiBase,
  clearCache: clearApiCache,
  peek: peekApiCache,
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
  // Wave 11-16 endpoints
  watchdog: () => request<any>("/api/supervisor/watchdog"),
  setActiveAccount: (account_id: string) =>
    request<any>("/api/active-account", {
      method: "POST",
      body: JSON.stringify({ account_id }),
    }),
  partialClosePaperPosition: (position_id: string, close_fraction = 0.5, move_sl_to_be = true) =>
    request<any>("/api/paper/position/partial-close", {
      method: "POST",
      body: JSON.stringify({ position_id, close_fraction, move_sl_to_be }),
    }),
  modifyPaperPosition: (position_id: string, stop_loss?: string, take_profit?: string) =>
    request<any>("/api/paper/position/modify", {
      method: "POST",
      body: JSON.stringify({ position_id, stop_loss, take_profit }),
    }),
  paperClosedTrades: () => request<any>("/api/journal/paper-trades"),
  strategyIdeNlDraft: (prompt: string) =>
    request<any>("/api/strategy-ide/nl-draft", {
      method: "POST",
      body: JSON.stringify({ prompt }),
    }),
  backtestSweep: (payload: Record<string, unknown>) =>
    request<any>("/api/backtest/sweep", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  newsImportVintages: (format: "csv" | "json", payload: string) =>
    request<any>("/api/news/import-vintages", {
      method: "POST",
      body: JSON.stringify({ format, payload }),
    }),
  waveBenchmark: () => request<any>("/api/wave/benchmark"),
  simulateFundedAccount: (payload: Record<string, unknown>) =>
    request<any>("/api/funded-accounts/simulate", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  coachReport: (symbol: string) =>
    request<any>(`/api/coach/report?symbol=${encodeURIComponent(symbol)}`),
  blindPracticeTargeted: (seed?: number, category?: string) => {
    const qs = new URLSearchParams();
    if (seed !== undefined) qs.set("seed", String(seed));
    if (category && category !== "GENERAL") qs.set("category", category);
    const q = qs.toString();
    return request<any>(q ? `/api/coach/blind-practice?${q}` : "/api/coach/blind-practice");
  },
  stepBlindPractice: (drill_id: string, steps = 1) =>
    request<any>("/api/coach/blind-practice/step", {
      method: "POST",
      body: JSON.stringify({ drill_id, steps }),
    }),
  deleteMemory: (id: string) =>
    request<any>("/api/memory/delete", {
      method: "POST",
      body: JSON.stringify({ id }),
    }),
  rebuildMemory: () =>
    request<any>("/api/memory/rebuild", {
      method: "POST",
      body: "{}",
    }),
  queryKnowledgeGraph: (params: {
    entity_type?: string;
    namespace?: string;
    text?: string;
    node_id?: string;
    include_private?: boolean;
  }) => {
    const qs = new URLSearchParams();
    if (params.entity_type && params.entity_type !== "ALL") qs.set("entity_type", params.entity_type);
    if (params.namespace && params.namespace !== "ALL") qs.set("namespace", params.namespace);
    if (params.text?.trim()) qs.set("text", params.text.trim());
    if (params.node_id) qs.set("node_id", params.node_id);
    if (params.include_private !== undefined) qs.set("include_private", String(params.include_private));
    return request<any>(`/api/memory/graph/query?${qs.toString()}`);
  },
  marketSqlQuery: (payload: {
    symbol?: string;
    sql: string;
    max_rows?: number;
    include_format_benchmark?: boolean;
  }) =>
    request<any>("/api/market/query", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  libraryIngest: (payload: { namespace: string; source_id: string; title: string; content: string }) =>
    request<any>("/api/library/ingest", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  libraryReviewRule: (payload: { rule_id: string; reviewer_id: string; approve: boolean; note?: string }) =>
    request<any>("/api/library/rules/review", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  opsSecurityStatus: () => request<any>("/api/ops/security-status"),
  opsBackup: (passphrase: string) =>
    request<any>("/api/ops/backup", {
      method: "POST",
      body: JSON.stringify({ passphrase }),
    }),
  opsRestoreVerify: (passphrase: string, backup_hex: string) =>
    request<any>("/api/ops/restore-verify", {
      method: "POST",
      body: JSON.stringify({ passphrase, backup_hex }),
    }),
  opsPruneAudit: (max_rows = 5000, max_age_days = 90) =>
    request<any>("/api/ops/prune-audit", {
      method: "POST",
      body: JSON.stringify({ max_rows, max_age_days }),
    }),
  opsReconcile: () =>
    request<any>("/api/ops/reconcile", {
      method: "POST",
      body: "{}",
    }),
  // Enterprise Multi-Tenant Governance, Compliance & SRE Endpoints
  livez: () => request<any>("/api/livez"),
  readyz: () => request<any>("/api/readyz"),
  metricsText: () => requestText("/metrics"),
  tenantMe: () => request<any>("/api/v1/tenants/me"),
  cryptoShredTenant: () =>
    request<any>("/api/v1/tenants/crypto-shred", {
      method: "POST",
      body: "{}",
    }),
  listApiKeys: () => request<any>("/api/v1/auth/api-keys"),
  createApiKey: (payload: { label: string; principal_id?: string; roles: string[]; ttl_seconds?: number }) =>
    request<any>("/api/v1/auth/api-keys", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  revokeCredential: (payload: { token_id: string; reason?: string }) =>
    request<any>("/api/v1/auth/revoke", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  issueWsTicket: () =>
    request<{ ticket: string; expires_at_ms: number; revocation_epoch: number }>(
      "/api/v1/auth/ws-ticket",
      {
        method: "POST",
        body: "{}",
      },
    ),
  listGovernanceProposals: (status?: string) =>
    request<any>(
      status ? `/api/v1/governance/proposals?status=${encodeURIComponent(status)}` : "/api/v1/governance/proposals",
    ),
  createGovernanceProposal: (payload: {
    action_kind: string;
    target_resource: string;
    resource_version?: number;
    payload: Record<string, unknown>;
    ttl_seconds?: number;
  }) =>
    request<any>("/api/v1/governance/proposals", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  approveGovernanceProposal: (proposalId: string, expected_payload_sha256: string) =>
    request<any>(`/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/approve`, {
      method: "POST",
      body: JSON.stringify({ expected_payload_sha256 }),
    }),
  rejectGovernanceProposal: (proposalId: string, reason: string) =>
    request<any>(`/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/reject`, {
      method: "POST",
      body: JSON.stringify({ reason }),
    }),
  executeGovernanceProposal: (
    proposalId: string,
    expected_payload_sha256: string,
    current_resource_version?: number,
  ) =>
    request<any>(`/api/v1/governance/proposals/${encodeURIComponent(proposalId)}/execute`, {
      method: "POST",
      body: JSON.stringify({ expected_payload_sha256, current_resource_version }),
    }),
  listLegalHolds: () => request<any>("/api/v1/governance/legal-holds"),
  placeLegalHold: (reason: string, min_retention_days?: number) =>
    request<any>("/api/v1/governance/legal-holds", {
      method: "POST",
      body: JSON.stringify({ reason, min_retention_days }),
    }),
  releaseLegalHold: (holdId: string, proposal_id: string) =>
    request<any>(`/api/v1/governance/legal-holds/${encodeURIComponent(holdId)}/release`, {
      method: "POST",
      body: JSON.stringify({ proposal_id }),
    }),
  verifyComplianceAudit: () =>
    request<any>("/api/v1/compliance/audit/verify", {
      method: "POST",
      body: "{}",
    }),
  exportSiem: (format: "ecs_jsonl" | "cef" = "ecs_jsonl") =>
    request<any>(`/api/v1/compliance/siem/export?format=${encodeURIComponent(format)}`),
  complianceAttestationPack: () => request<any>("/api/v1/compliance/attestation-pack"),
  listFeatureFlags: () => request<any>("/api/v1/flags"),
  upsertFeatureFlag: (rule: {
    key: string;
    description: string;
    global_enabled: boolean;
    canary_percent: number;
    tenant_overrides: Record<string, boolean>;
  }) =>
    request<any>("/api/v1/flags", {
      method: "POST",
      body: JSON.stringify(rule),
    }),
  // OIDC JWKS (kid-addressed Ed25519 key ring)
  jwksSummary: () => request<any>("/api/v1/auth/jwks"),
  rotateJwks: (grace_seconds = 3600) =>
    request<any>("/api/v1/auth/jwks/rotate", {
      method: "POST",
      body: JSON.stringify({ grace_seconds }),
    }),
  // SCIM 2.0 provisioning (tenant-scoped)
  scimListUsers: (userName?: string) =>
    request<any>(
      `/api/v1/scim/v2/Users${
        userName ? `?filter=${encodeURIComponent(`userName eq "${userName}"`)}` : ""
      }`,
    ),
  scimCreateUser: (userName: string, email?: string) =>
    request<any>("/api/v1/scim/v2/Users", {
      method: "POST",
      body: JSON.stringify({
        schemas: ["urn:ietf:params:scim:schemas:core:2.0:User"],
        userName,
        emails: email ? [{ value: email, primary: true }] : [],
      }),
    }),
  scimSetActive: (userId: string, active: boolean) =>
    request<any>(`/api/v1/scim/v2/Users/${encodeURIComponent(userId)}`, {
      method: "PATCH",
      body: JSON.stringify({
        schemas: ["urn:ietf:params:scim:api:messages:2.0:PatchOp"],
        Operations: [{ op: "replace", path: "active", value: active }],
      }),
    }),
  scimListGroups: () => request<any>("/api/v1/scim/v2/Groups"),
  // Tenant directory & lifecycle (SuperAdmin for cross-tenant)
  listTenants: () => request<any>("/api/v1/tenants"),
  setTenantLifecycle: (tenantId: string, state: string) =>
    request<any>(`/api/v1/tenants/${encodeURIComponent(tenantId)}/lifecycle`, {
      method: "PATCH",
      body: JSON.stringify({ state }),
    }),
  // Tenant-filtered W3C trace spans
  traces: (limit = 200) => request<any>(`/api/v1/telemetry/traces?limit=${limit}`),
  // Deterministic, read-only Traddy Copilot ($0.00, never executes orders)
  copilotAsk: (question: string, symbol?: string) =>
    request<any>("/api/v1/copilot/ask", {
      method: "POST",
      body: JSON.stringify({ question, symbol }),
    }),
  // Vibe-Trading Quant, Risk X-Ray, Options Lab, Shadow Account, Desk Presets, Schedule & MCP
  riskXray: (symbol: string, confidence = 0.95) =>
    request<RiskXrayApiResponse>(vibePaths.riskXray(symbol, confidence)),
  runRiskXray: (payload: { weights: Record<string, number>; confidence?: number }) =>
    request<RiskXrayApiResponse>("/api/risk/xray", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  optionsLab: (symbol: string, preset = "iron_condor", altPreset = "") =>
    request<OptionsLabApiResponse>(vibePaths.optionsLab(symbol, preset, altPreset)),
  analyzeOptionsPayoff: (payload: {
    primary: OptionsStrategySpec;
    alternative?: OptionsStrategySpec | null;
    spot_steps?: number;
    iv_shifts?: number[];
  }) =>
    request<OptionsLabApiResponse | OptionsPayoffReport>("/api/options/payoff", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  diagnoseIvSurface: (payload: {
    spot: number;
    risk_free_rate: number;
    dividend_yield: number;
    observations: IvObservation[];
  }) =>
    request<IvSurfaceDiagnostics>("/api/options/iv-diagnostics", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  alphaZoo: (
    symbol: string,
    slippage_bps = 5,
    impact_coefficient = 0.1,
    borrow_rate = 0.03,
  ) =>
    request<AlphaZooReport>(vibePaths.alphaZoo(symbol, slippage_bps, impact_coefficient, borrow_rate)),
  runAlphaBench: (payload: {
    symbol: string;
    capital?: number;
    slippage_bps?: number;
    impact_coefficient?: number;
    borrow_rate?: number;
    max_participation?: number;
  }) =>
    request<AlphaZooReport>("/api/alpha/bench", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  strategyCompare: (
    symbol: string,
    opts?: { a?: string; b?: string; start_idx?: number; end_idx?: number },
  ) => request<StrategyCompareApiResponse>(vibePaths.strategyCompare(symbol, opts)),
  journalShadow: (symbol: string, stream = "SIMULATED") =>
    request<ShadowAccountApiResponse>(vibePaths.journalShadow(symbol, stream)),
  deskPresets: () => request<{ presets: DeskPreset[] }>("/api/desk/presets"),
  deskRuns: () => request<{ runs: DeskRunRecord[] }>("/api/desk/runs"),
  runDesk: (payload: { preset_id: string; symbol: string; prompt?: string }) =>
    request<DeskRunRecord>("/api/desk/run", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  scheduleState: () => request<ScheduleStateResponse>("/api/schedule/state"),
  runSchedulePlaybook: (payload: { playbook_id: string; symbol: string }) =>
    request<OutboxDelivery>("/api/schedule/playbooks/run", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  upsertScheduleAlert: (payload: {
    id?: string;
    name: string;
    trigger_kind: string;
    threshold: number;
    channel?: string;
    enabled: boolean;
  }) =>
    request<AlertRule>("/api/schedule/alerts", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  evaluateScheduleAlerts: (payload: { symbol: string }) =>
    request<{ triggered: OutboxDelivery[]; outbox_count: number }>("/api/schedule/alerts/evaluate", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  mcpManifest: () => request<McpManifestResponse>("/api/mcp/manifest"),
  riskAttribution: (periods = 4) =>
    request<BrinsonAttributionBundle>(vibePaths.riskAttribution(periods)),
  runRiskAttribution: (payload: {
    portfolio_weights?: Record<string, number>;
    benchmark_weights?: Record<string, number>;
    periods?: number;
  }) =>
    request<BrinsonAttributionBundle>("/api/risk/attribution", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  proposeRebalance: (payload: {
    total_equity_usd?: number;
    current_weights?: Record<string, number>;
    target_weights: Record<string, number>;
    slippage_bps?: number;
  }) =>
    request<RebalanceProposalReport>("/api/portfolio/rebalance", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
  openapiSpec: () => request<Record<string, unknown>>("/api/openapi.json"),
  intelSuite: (symbol: string, tf = "M5", mode?: string) => {
    const qs = new URLSearchParams({ symbol, tf });
    if (mode) qs.set("mode", mode);
    return request<any>(`/api/intel/suite?${qs.toString()}`);
  },
  intelManipulation: (symbol: string, tf = "M5") =>
    request<any>(
      `/api/intel/manipulation?symbol=${encodeURIComponent(symbol)}&tf=${encodeURIComponent(tf)}`,
    ),
  intelRadar: () => request<any>("/api/intel/radar"),
  intelLiveNews: () => request<any>("/api/intel/live-news"),
  intelSync: (symbols?: string[], force_refresh = false) =>
    request<any>("/api/intel/sync", {
      method: "POST",
      body: JSON.stringify({ symbols, force_refresh }),
    }),
  setIntelFeedMode: (payload: {
    feed_mode?: "SYNTHETIC_SANDBOX" | "LIVE_PUBLIC_DELAYED";
    strict_prop_blackout_lock?: boolean;
    sniper_mode?: "SNIPER" | "BALANCED" | "AGGRESSIVE";
    blackout_pre_mins?: number;
    blackout_post_mins?: number;
  }) =>
    request<any>("/api/intel/feed-mode", {
      method: "POST",
      body: JSON.stringify(payload),
    }),
};

export function normalizeShadowStream(stream: string): "simulated" | "paper" | "actual" {
  const s = (stream || "").trim().toLowerCase();
  if (s === "actual" || s.includes("actual")) return "actual";
  if (s === "paper" || s.includes("paper")) return "paper";
  return "simulated";
}

export const vibePaths = {
  intelSuite: (symbol: string, tf = "M5") =>
    `/api/intel/suite?symbol=${encodeURIComponent(symbol)}&tf=${encodeURIComponent(tf)}`,
  intelManipulation: (symbol: string, tf = "M5") =>
    `/api/intel/manipulation?symbol=${encodeURIComponent(symbol)}&tf=${encodeURIComponent(tf)}`,
  riskXray: (symbol: string, confidence = 0.95) =>
    `/api/risk/xray?symbol=${encodeURIComponent(symbol)}&confidence=${encodeURIComponent(String(confidence))}`,
  riskAttribution: (periods = 4) =>
    `/api/risk/attribution?periods=${encodeURIComponent(String(periods))}`,
  optionsLab: (symbol: string, preset = "iron_condor", altPreset = "") => {
    const qs = new URLSearchParams({ symbol, preset });
    qs.set("alt_preset", altPreset || "none");
    return `/api/options/lab?${qs.toString()}`;
  },
  alphaZoo: (
    symbol: string,
    slippage_bps = 5,
    impact_coefficient = 0.1,
    borrow_rate = 0.03,
  ) =>
    `/api/alpha/zoo?symbol=${encodeURIComponent(symbol)}&slippage_bps=${encodeURIComponent(String(slippage_bps))}&impact_coefficient=${encodeURIComponent(String(impact_coefficient))}&borrow_rate=${encodeURIComponent(String(borrow_rate))}`,
  strategyCompare: (
    symbol: string,
    opts?: { a?: string; b?: string; start_idx?: number; end_idx?: number },
  ) => {
    const qs = new URLSearchParams({ symbol });
    if (opts?.a) qs.set("a", opts.a);
    if (opts?.b) qs.set("b", opts.b);
    if (opts?.start_idx !== undefined) qs.set("start_idx", String(opts.start_idx));
    if (opts?.end_idx !== undefined) qs.set("end_idx", String(opts.end_idx));
    return `/api/strategy/compare?${qs.toString()}`;
  },
  journalShadow: (symbol: string, stream = "simulated") =>
    `/api/journal/shadow?symbol=${encodeURIComponent(symbol)}&stream=${encodeURIComponent(normalizeShadowStream(stream))}`,
};
