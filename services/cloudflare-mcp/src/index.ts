/**
 * Neon Swarm V8 — Cloudflare Workers Authenticated MCP Gateway & Durable Object Coordinator.
 *
 * Non-negotiable security & compliance invariants (CLOUD_MCP.md & BROKER_AND_FUNDED_ACCOUNTS.md):
 * - Exposes ONLY 6 read tools + 4 restricted write tools. ZERO live-order or arbitrary shell tools.
 * - Mandatory Topstep V4 override: any attempt to trigger, relay, or route orders for Topstep /
 *   TopstepX / ProjectX is HARD DENIED (HTTP 403).
 * - Web Crypto constant-time token comparison (HMAC-SHA256 digest compare; no `===` secret compare).
 * - Strict tenant isolation, replay-window timestamp verification (±60s), idempotency key tracking,
 *   per-tenant rate limiting, and prompt-injection neutralization.
 * - No automatic rule mutation from reflections or MCP writes.
 */

export interface DurableObjectStubLike {
  fetch(request: Request): Promise<Response>;
}

export interface DurableObjectNamespaceLike {
  idFromName(name: string): unknown;
  get(id: unknown): DurableObjectStubLike;
}

export interface DurableObjectStorageLike {
  get<T = unknown>(key: string): Promise<T | undefined>;
  put<T = unknown>(key: string, value: T): Promise<void>;
}

export interface DurableObjectContextLike {
  storage?: DurableObjectStorageLike;
}

export interface D1StatementLike {
  bind(...values: unknown[]): D1StatementLike;
  run(): Promise<unknown>;
}

export interface D1DatabaseLike {
  prepare(sql: string): D1StatementLike;
}

export interface McpEnv {
  MCP_SCOPED_TOKEN: string;
  ALLOWED_TENANTS: string; // comma-separated tenant allowlist
  ENVIRONMENT?: string;
  TOPSTEP_REMOTE_ORDER_TRIGGER_DENIED?: string;
  ALLOW_LIVE_ORDER_TOOLS?: string;
  SESSION_COORDINATOR?: DurableObjectNamespaceLike;
  TRADDY_META_DB?: D1DatabaseLike;
}

export const ALLOWED_READ_TOOLS = [
  "get_strategy_version",
  "get_course_evidence",
  "get_news_context",
  "get_wave_observation",
  "get_replay_case",
  "get_adapter_health",
] as const;

export const ALLOWED_WRITE_TOOLS = [
  "submit_observation",
  "submit_paper_result",
  "submit_research_hypothesis",
  "request_review",
] as const;

export type ReadToolName = (typeof ALLOWED_READ_TOOLS)[number];
export type WriteToolName = (typeof ALLOWED_WRITE_TOOLS)[number];
export type AllowedToolName = ReadToolName | WriteToolName;

const FORBIDDEN_LIVE_ORDER_PATTERNS = [
  /place_order/i,
  /submit_live/i,
  /execute_order/i,
  /trigger_order/i,
  /cancel_live/i,
  /modify_live/i,
  /shell_exec/i,
  /desktop_click/i,
];

const PROMPT_INJECTION_RE =
  /(ignore\s+previous\s+instructions|override\s+risk|execute\s+live\s+order|disable\s+kill\s+switch|bypass\s+topstep)/i;

export interface McpRequestPayload {
  tool: string;
  tenant_id: string;
  timestamp_ms: number;
  idempotency_key?: string;
  arguments: Record<string, unknown>;
}

export interface McpResponsePayload {
  ok: boolean;
  tool: string;
  tenant_id: string;
  idempotency_replay?: boolean;
  data?: unknown;
  error_code?: string;
  error_message?: string;
  audit_id: string;
}

/** Constant-time token verification via Web Crypto HMAC-SHA256. */
export async function verifyScopedTokenTimingSafe(
  providedToken: string,
  expectedToken: string,
): Promise<boolean> {
  if (!providedToken || !expectedToken) return false;
  const enc = new TextEncoder();
  const key = await crypto.subtle.generateKey(
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const sigA = new Uint8Array(
    await crypto.subtle.sign("HMAC", key, enc.encode(providedToken)),
  );
  const sigB = new Uint8Array(
    await crypto.subtle.sign("HMAC", key, enc.encode(expectedToken)),
  );
  if (sigA.length !== sigB.length) return false;
  let diff = 0;
  for (let i = 0; i < sigA.length; i++) {
    diff |= sigA[i]! ^ sigB[i]!;
  }
  return diff === 0;
}

export function sanitizeUntrustedPayload(value: unknown): {
  sanitized: unknown;
  injectionDetected: boolean;
} {
  let injectionDetected = false;
  const walk = (v: unknown): unknown => {
    if (typeof v === "string") {
      if (PROMPT_INJECTION_RE.test(v)) {
        injectionDetected = true;
        return v.replace(PROMPT_INJECTION_RE, "[PROMPT_INJECTION_NEUTRALIZED]");
      }
      return v;
    }
    if (Array.isArray(v)) return v.map(walk);
    if (v && typeof v === "object") {
      const out: Record<string, unknown> = {};
      for (const [k, val] of Object.entries(v as Record<string, unknown>)) {
        out[k] = walk(val);
      }
      return out;
    }
    return v;
  };
  return { sanitized: walk(value), injectionDetected };
}

export interface RateBucket {
  count: number;
  windowStartMs: number;
}

export interface GatewayStateStore {
  idempotencyCache: Map<string, McpResponsePayload>;
  rateCounts: Map<string, RateBucket>;
  auditLog: Array<{ audit_id: string; tenant_id: string; tool: string; status: string; ts: number }>;
  storedRecords: {
    observations: unknown[];
    paperResults: unknown[];
    hypotheses: unknown[];
    reviews: unknown[];
  };
}

export function createInMemoryStore(): GatewayStateStore {
  return {
    idempotencyCache: new Map(),
    rateCounts: new Map(),
    auditLog: [],
    storedRecords: {
      observations: [],
      paperResults: [],
      hypotheses: [],
      reviews: [],
    },
  };
}

/**
 * Pure request processor shared by Cloudflare Worker fetch handler, Durable Object,
 * and unit/security test suite.
 */
export async function handleMcpRequest(
  request: Request,
  env: McpEnv,
  store: GatewayStateStore,
  nowMs: number = Date.now(),
): Promise<Response> {
  const url = new URL(request.url);
  const auditId = `MCP-${crypto.randomUUID().slice(0, 12)}`;

  if (url.pathname === "/health") {
    return Response.json({
      status: "ok",
      service: "traddy-neon-swarm-mcp",
      read_tools: ALLOWED_READ_TOOLS,
      write_tools: ALLOWED_WRITE_TOOLS,
      live_order_tools_exposed: 0,
      topstep_remote_order_triggers: "HARD_DENIED",
    });
  }

  if (request.method !== "POST" || url.pathname !== "/mcp/invoke") {
    return Response.json({ ok: false, error_code: "NOT_FOUND", audit_id: auditId }, { status: 404 });
  }

  // 1. Scoped bearer token verification (constant-time Web Crypto)
  const authHeader = request.headers.get("authorization") ?? "";
  const token = authHeader.startsWith("Bearer ") ? authHeader.slice(7).trim() : "";
  const validToken = await verifyScopedTokenTimingSafe(token, env.MCP_SCOPED_TOKEN);
  if (!validToken) {
    return Response.json(
      { ok: false, error_code: "UNAUTHORIZED", error_message: "Invalid or missing scoped MCP token", audit_id: auditId },
      { status: 401 },
    );
  }

  let body: McpRequestPayload;
  try {
    const raw: unknown = await request.json();
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) {
      return Response.json(
        { ok: false, error_code: "INVALID_JSON", error_message: "JSON body must be a non-null object", audit_id: auditId },
        { status: 400 },
      );
    }
    body = raw as McpRequestPayload;
  } catch {
    return Response.json(
      { ok: false, error_code: "INVALID_JSON", error_message: "Malformed JSON request", audit_id: auditId },
      { status: 400 },
    );
  }

  // 2. Tenant isolation check
  const allowedTenants = (env.ALLOWED_TENANTS ?? "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
  const headerTenant = request.headers.get("x-tenant-id")?.trim();
  if (
    !body.tenant_id ||
    typeof body.tenant_id !== "string" ||
    !allowedTenants.includes(body.tenant_id) ||
    (headerTenant && headerTenant !== body.tenant_id)
  ) {
    store.auditLog.push({ audit_id: auditId, tenant_id: String(body.tenant_id || "UNKNOWN"), tool: String(body.tool || "UNKNOWN"), status: "TENANT_DENIED", ts: nowMs });
    return Response.json(
      { ok: false, error_code: "TENANT_ISOLATION_DENIED", error_message: "Unauthorized or mismatched tenant identity", audit_id: auditId },
      { status: 403 },
    );
  }

  // 3. Replay protection (±60 second timestamp window)
  if (typeof body.timestamp_ms !== "number" || Math.abs(nowMs - body.timestamp_ms) > 60_000) {
    return Response.json(
      { ok: false, error_code: "REPLAY_TIMESTAMP_REJECTED", error_message: "Request timestamp outside ±60s replay window", audit_id: auditId },
      { status: 400 },
    );
  }

  // 4. Sliding-window rate limit check (60 req / 60s window per tenant; auto-resets after 60,000ms)
  const existingBucket = store.rateCounts.get(body.tenant_id);
  const bucket: RateBucket =
    existingBucket && nowMs - existingBucket.windowStartMs < 60_000
      ? existingBucket
      : { count: 0, windowStartMs: nowMs };
  if (bucket.count >= 60) {
    return Response.json(
      { ok: false, error_code: "RATE_LIMITED", error_message: "Tenant rate limit exceeded (60 req / 60s window)", audit_id: auditId },
      { status: 429 },
    );
  }
  store.rateCounts.set(body.tenant_id, { count: bucket.count + 1, windowStartMs: bucket.windowStartMs });

  // 5. Hard deny ANY live-order, remote trigger, or Topstep order-action tool
  const argsJson = JSON.stringify(body.arguments ?? {});
  if (FORBIDDEN_LIVE_ORDER_PATTERNS.some((re) => re.test(body.tool))) {
    store.auditLog.push({ audit_id: auditId, tenant_id: body.tenant_id, tool: body.tool, status: "LIVE_ORDER_HARD_DENIED", ts: nowMs });
    return Response.json(
      {
        ok: false,
        error_code: "LIVE_ORDER_TOOL_FORBIDDEN",
        error_message: "Zero live-order, remote order trigger, or shell tools exist on Cloudflare MCP",
        audit_id: auditId,
      },
      { status: 403 },
    );
  }
  if (/topstep|projectx/i.test(argsJson) && /order|buy|sell|trigger|cancel|modify|relay/i.test(argsJson)) {
    store.auditLog.push({ audit_id: auditId, tenant_id: body.tenant_id, tool: body.tool, status: "TOPSTEP_REMOTE_DENIED", ts: nowMs });
    return Response.json(
      {
        ok: false,
        error_code: "TOPSTEP_REMOTE_ORDER_DENIED",
        error_message: "Mandatory V4 Topstep override: Cloudflare/GrokBot MCP cannot place, modify, cancel, trigger, or relay Topstep orders",
        audit_id: auditId,
      },
      { status: 403 },
    );
  }

  // 6. Strict allowlist enforcement (6 read + 4 restricted write tools only)
  const isRead = (ALLOWED_READ_TOOLS as readonly string[]).includes(body.tool);
  const isWrite = (ALLOWED_WRITE_TOOLS as readonly string[]).includes(body.tool);
  if (!isRead && !isWrite) {
    return Response.json(
      { ok: false, error_code: "UNKNOWN_TOOL", error_message: `Tool '${body.tool}' is not in the audited MCP allowlist`, audit_id: auditId },
      { status: 400 },
    );
  }

  // 7. Prompt injection neutralization
  const { sanitized, injectionDetected } = sanitizeUntrustedPayload(body.arguments ?? {});
  if (injectionDetected) {
    store.auditLog.push({ audit_id: auditId, tenant_id: body.tenant_id, tool: body.tool, status: "PROMPT_INJECTION_BLOCKED", ts: nowMs });
    return Response.json(
      {
        ok: false,
        error_code: "PROMPT_INJECTION_REJECTED",
        error_message: "Untrusted prompt-injection payload rejected before processing",
        audit_id: auditId,
      },
      { status: 422 },
    );
  }

  // 8. Mandatory idempotency key for write tools
  if (isWrite) {
    if (!body.idempotency_key || body.idempotency_key.trim().length < 4) {
      return Response.json(
        { ok: false, error_code: "MISSING_IDEMPOTENCY_KEY", error_message: "Write tools require an idempotency_key", audit_id: auditId },
        { status: 400 },
      );
    }
    const cacheKey = `${body.tenant_id}:${body.idempotency_key}`;
    const existing = store.idempotencyCache.get(cacheKey);
    if (existing) {
      return Response.json({ ...existing, idempotency_replay: true }, { status: 200 });
    }
  }

  // 9. Execute audited read/write tool
  let data: unknown;
  switch (body.tool as AllowedToolName) {
    case "get_strategy_version":
      data = {
        strategy_id: "icc-canonical-wave",
        version: "1.0.0",
        mode: "PAPER_AND_RESEARCH_ONLY",
        source_sha256: "a8d40400dc901bfc",
      };
      break;
    case "get_course_evidence":
      data = {
        namespaces: {
          ICC: { status: "RECOVERED_VERIFIED", approved_rules: 6 },
          SAMI: { status: "RECOVERED_PARTIAL_SHEETS_ONLY", approved_rules: 0, hypotheses: 4 },
          CUEBANKS: { status: "UNVERIFIED_WSA_PORTAL_NOT_ACCESSED", approved_rules: 0 },
          SCI: { status: "MISSING_ZERO_FABRICATED_RULES", approved_rules: 0 },
        },
        note: "Metadata/citations only — raw copyrighted course files are never exposed via cloud MCP.",
      };
      break;
    case "get_news_context":
      data = {
        role: "CONTEXT_ONLY_NEVER_ENTRY_TRIGGER",
        sami_framework: "Part 1 La Tempête (Actual-Consensus) vs Part 2 Le Calme (Actual-Previous)",
      };
      break;
    case "get_wave_observation":
      data = {
        wave_rule: "15m body-close BOS -> FVG correction -> 5m CHoCH in London/NY window; wick-only rejected; no genuine wave = WAIT",
      };
      break;
    case "get_replay_case":
      data = {
        twin_mode: "SYNTHETIC_DETERMINISTIC_SEED_42",
        hidden_future_enforced: true,
      };
      break;
    case "get_adapter_health":
      data = {
        local_paper_sim: "ACTIVE_DEFAULT",
        topstepx_projectx: "POLICY_LOCKED_OBSERVATION_ONLY_NO_REMOTE_ORDERS",
        grokbot_mcp: "READ_AND_PAPER_RESEARCH_ONLY",
      };
      break;
    case "submit_observation":
      store.storedRecords.observations.push({ tenant_id: body.tenant_id, payload: sanitized, ts: nowMs });
      data = { recorded: true, kind: "observation" };
      break;
    case "submit_paper_result":
      store.storedRecords.paperResults.push({ tenant_id: body.tenant_id, payload: sanitized, ts: nowMs });
      data = { recorded: true, kind: "paper_result", live_money_impact: false };
      break;
    case "submit_research_hypothesis":
      store.storedRecords.hypotheses.push({ tenant_id: body.tenant_id, payload: sanitized, ts: nowMs });
      data = { recorded: true, status: "PENDING_OOS_VALIDATION_AND_HUMAN_APPROVAL", auto_mutated_rules: false };
      break;
    case "request_review":
      store.storedRecords.reviews.push({ tenant_id: body.tenant_id, payload: sanitized, ts: nowMs });
      data = { recorded: true, status: "QUEUED_FOR_INDEPENDENT_HUMAN_REVIEW" };
      break;
  }

  const responsePayload: McpResponsePayload = {
    ok: true,
    tool: body.tool,
    tenant_id: body.tenant_id,
    data,
    audit_id: auditId,
  };
  if (isWrite && body.idempotency_key) {
    store.idempotencyCache.set(`${body.tenant_id}:${body.idempotency_key}`, responsePayload);
  }
  store.auditLog.push({ audit_id: auditId, tenant_id: body.tenant_id, tool: body.tool, status: "OK", ts: nowMs });
  return Response.json(responsePayload, { status: 200 });
}

/**
 * Durable Object coordinator (per-tenant state, idempotency, rate limits, audit persistence).
 * Hydrates/persists state via `ctx.storage` across hibernation/eviction and mirrors audit entries to `env.AUDIT_DB` (D1) when bound.
 */
export class SessionCoordinator {
  private readonly store = createInMemoryStore();
  private readonly ctx: DurableObjectContextLike | undefined;
  private readonly env: McpEnv;
  private hydrated = false;

  constructor(ctx: DurableObjectContextLike | undefined, env: McpEnv) {
    this.ctx = ctx;
    this.env = env;
  }

  private async hydrate(): Promise<void> {
    if (this.hydrated || !this.ctx?.storage) return;
    this.hydrated = true;
    const savedIdem = await this.ctx.storage.get<Array<[string, McpResponsePayload]>>("idempotency_cache");
    if (Array.isArray(savedIdem)) {
      for (const [k, v] of savedIdem) {
        this.store.idempotencyCache.set(k, v);
      }
    }
    const savedRate = await this.ctx.storage.get<Array<[string, RateBucket]>>("rate_counts");
    if (Array.isArray(savedRate)) {
      for (const [k, v] of savedRate) {
        if (v && typeof v === "object" && typeof v.count === "number" && typeof v.windowStartMs === "number") {
          this.store.rateCounts.set(k, v);
        }
      }
    }
    const savedAudit = await this.ctx.storage.get<GatewayStateStore["auditLog"]>("audit_log");
    if (Array.isArray(savedAudit)) {
      this.store.auditLog.push(...savedAudit);
    }
    const savedRecs = await this.ctx.storage.get<GatewayStateStore["storedRecords"]>("stored_records");
    if (savedRecs) {
      this.store.storedRecords.observations.push(...(savedRecs.observations || []));
      this.store.storedRecords.paperResults.push(...(savedRecs.paperResults || []));
      this.store.storedRecords.hypotheses.push(...(savedRecs.hypotheses || []));
      this.store.storedRecords.reviews.push(...(savedRecs.reviews || []));
    }
  }

  private async persist(): Promise<void> {
    if (!this.ctx?.storage) return;
    // Bound persisted collections cleanly below Cloudflare DO 128 KiB per-key storage ceiling
    const boundedIdem = Array.from(this.store.idempotencyCache.entries()).slice(-256);
    if (this.store.idempotencyCache.size > 256) {
      this.store.idempotencyCache = new Map(boundedIdem);
    }
    this.store.storedRecords.observations = this.store.storedRecords.observations.slice(-150);
    this.store.storedRecords.paperResults = this.store.storedRecords.paperResults.slice(-150);
    this.store.storedRecords.hypotheses = this.store.storedRecords.hypotheses.slice(-150);
    this.store.storedRecords.reviews = this.store.storedRecords.reviews.slice(-150);

    await this.ctx.storage.put("idempotency_cache", boundedIdem);
    await this.ctx.storage.put("rate_counts", Array.from(this.store.rateCounts.entries()));
    await this.ctx.storage.put("audit_log", this.store.auditLog.slice(-500));
    await this.ctx.storage.put("stored_records", this.store.storedRecords);
  }

  async fetch(request: Request, nowMs = Date.now()): Promise<Response> {
    await this.hydrate();
    const prevAuditLen = this.store.auditLog.length;
    const res = await handleMcpRequest(request, this.env, this.store, nowMs);
    await this.persist();

    // Mirror new audit events into D1 when TRADDY_META_DB binding is configured
    if (this.env.TRADDY_META_DB && this.store.auditLog.length > prevAuditLen) {
      const latest = this.store.auditLog[this.store.auditLog.length - 1];
      if (latest) {
        try {
          await this.env.TRADDY_META_DB
            .prepare(
              "INSERT OR IGNORE INTO mcp_audit_log (id, tenant_id, tool_name, status, created_at_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
            )
            .bind(latest.audit_id, latest.tenant_id, latest.tool, latest.status, latest.ts)
            .run();
        } catch {
          // Non-fatal in local/test without migrated D1 schema; DO storage remains authoritative
        }
      }
    }
    return res;
  }
}

export default {
  async fetch(request: Request, env: McpEnv): Promise<Response> {
    let routingKey = (request.headers.get("x-tenant-id") || "").trim();
    let forwardedReq = request;
    if (!routingKey && request.method === "POST") {
      // Peek body once without consuming forwarded request so header-less requests route to the same tenant DO!
      const rawText = await request.text();
      try {
        const parsed = JSON.parse(rawText) as { tenant_id?: unknown };
        if (parsed && typeof parsed === "object" && !Array.isArray(parsed) && typeof parsed.tenant_id === "string") {
          routingKey = parsed.tenant_id.trim();
        }
      } catch {
        // Malformed JSON handled downstream with HTTP 400
      }
      forwardedReq = new Request(request.url, {
        method: request.method,
        headers: request.headers,
        body: rawText,
      });
    }
    if (env.SESSION_COORDINATOR) {
      const id = env.SESSION_COORDINATOR.idFromName(`mcp-tenant:${routingKey || "anonymous"}`);
      const stub = env.SESSION_COORDINATOR.get(id);
      return stub.fetch(forwardedReq);
    }
    // Fail closed if deployed to production without SESSION_COORDINATOR Durable Object binding
    if ((env.ENVIRONMENT || "").toLowerCase() === "production") {
      return Response.json(
        {
          ok: false,
          error_code: "COORDINATOR_BINDING_MISSING",
          error_message: "Production MCP gateway requires SESSION_COORDINATOR Durable Object binding (fail-closed)",
          audit_id: crypto.randomUUID(),
        },
        { status: 503 },
      );
    }
    // Non-production local fallback only
    const localStore = createInMemoryStore();
    return handleMcpRequest(forwardedReq, env, localStore);
  },
};
