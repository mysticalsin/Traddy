/**
 * Neon Swarm V8 — Cloudflare Workers Authenticated MCP Gateway, JSON-RPC 2.0 Transport,
 * Durable Object Coordinator, and D1 / R2 / Queue Pipeline.
 *
 * Non-negotiable security & compliance invariants (CLOUD_MCP.md & BROKER_AND_FUNDED_ACCOUNTS.md):
 * - Exposes ONLY 6 read tools + 4 restricted write tools. ZERO live-order or arbitrary shell tools.
 * - Supports standard MCP JSON-RPC 2.0 (`POST /mcp`: `initialize`, `tools/list`, `tools/call`)
 *   and legacy `POST /mcp/invoke`, both sharing identical security middleware.
 * - Mandatory Topstep V4 override: any attempt to trigger, relay, or route orders for Topstep /
 *   TopstepX / ProjectX is HARD DENIED (HTTP 403 / JSON-RPC -32003).
 * - Web Crypto constant-time token comparison & revocation checks (HMAC-SHA256; zero `===` compares).
 * - Per-tool strict JSON Schema argument validation (`additionalProperties: false`).
 * - Strict tenant isolation, ±60s replay-window protection, per-tenant sliding-window rate limits,
 *   write idempotency persistence in Durable Objects + D1/R2/Queue mirroring, and prompt-injection defense.
 * - No automatic rule mutation from reflections or MCP writes.
 */

export interface DurableObjectStubLike {
  fetch(request: Request): Promise<Response>;
}

export interface DurableObjectNamespaceLike {
  idFromName(name: string): unknown;
  get(id: unknown): DurableObjectStubLike;
}

export interface DurableObjectSqlCursorLike<T = Record<string, unknown>> {
  toArray(): T[];
}

export interface DurableObjectSqlStorageLike {
  exec<T = Record<string, unknown>>(query: string, ...bindings: unknown[]): DurableObjectSqlCursorLike<T>;
}

export interface DurableObjectStorageLike {
  get<T = unknown>(key: string): Promise<T | undefined>;
  put<T = unknown>(key: string, value: T): Promise<void>;
  sql?: DurableObjectSqlStorageLike;
}

export interface DurableObjectContextLike {
  storage?: DurableObjectStorageLike;
}

export interface D1ResultLike<T = Record<string, unknown>> {
  results?: T[];
  success?: boolean;
}

export interface D1StatementLike {
  bind(...values: unknown[]): D1StatementLike;
  run(): Promise<unknown>;
  all?<T = Record<string, unknown>>(): Promise<D1ResultLike<T>>;
  first?<T = Record<string, unknown>>(): Promise<T | null>;
}

export interface D1DatabaseLike {
  prepare(sql: string): D1StatementLike;
  batch?(statements: D1StatementLike[]): Promise<unknown[]>;
}

export interface R2PutOptionsLike {
  httpMetadata?: { contentType?: string };
  customMetadata?: Record<string, string>;
}

export interface R2BucketLike {
  put(key: string, value: string | ArrayBuffer | Uint8Array, options?: R2PutOptionsLike): Promise<unknown>;
  get(key: string): Promise<{ text(): Promise<string> } | null>;
}

export interface QueueMessageLike<T = unknown> {
  id: string;
  body: T;
  ack(): void;
  retry(): void;
}

export interface QueueBatchLike<T = unknown> {
  queue: string;
  messages: ReadonlyArray<QueueMessageLike<T>>;
}

export interface QueueLike<T = unknown> {
  send(body: T): Promise<void>;
}

export interface IngestionQueueMessage {
  audit_id: string;
  tenant_id: string;
  tool: WriteToolName;
  idempotency_key: string;
  r2_key: string | null;
  payload: Record<string, unknown>;
  ts: number;
}

export interface McpEnv {
  MCP_SCOPED_TOKEN: string;
  /** Optional strictly read-only token; denied with 403 INSUFFICIENT_SCOPE on write tools. */
  MCP_READONLY_TOKEN?: string;
  /** Optional JSON map of per-tenant credentials `{ "<tenant_id>": { "token": "...", "scope": "read_write" | "read_only" } }`. */
  MCP_TENANT_TOKENS_JSON?: string;
  /** Optional HMAC-SHA256 signing secret for tenant-bound `trd_cf.<payload_b64url>.<sig_hex>` tokens. */
  MCP_TOKEN_SIGNING_SECRET?: string;
  /** Optional comma-separated list of revoked tokens or JTIs (checked constant-time -> 401 TOKEN_REVOKED). */
  REVOKED_TOKENS?: string;
  /** Optional HMAC-SHA256 signing secret for verifying `x-mcp-signature` hex header over raw body. */
  MCP_SIGNING_SECRET?: string;
  /** When "true" (or ENVIRONMENT === "production"), D1 persistence errors fail closed instead of being ignored. */
  FAIL_CLOSED_D1?: string;
  ALLOWED_TENANTS: string; // comma-separated tenant allowlist
  ENVIRONMENT?: string;
  TOPSTEP_REMOTE_ORDER_TRIGGER_DENIED?: string;
  ALLOW_LIVE_ORDER_TOOLS?: string;
  SESSION_COORDINATOR?: DurableObjectNamespaceLike;
  TRADDY_META_DB?: D1DatabaseLike;
  TRADDY_ARTIFACTS_R2?: R2BucketLike;
  INGESTION_QUEUE?: QueueLike<IngestionQueueMessage>;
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

export type TokenScope = "read_write" | "read_only";

export interface JsonSchemaProp {
  type: "string" | "number" | "boolean" | "object" | "array";
  description: string;
  enum?: readonly string[];
  maxLength?: number;
  minimum?: number;
}

export interface McpToolDefinition {
  name: AllowedToolName;
  description: string;
  access: "read" | "write";
  inputSchema: {
    type: "object";
    additionalProperties: false;
    required: readonly string[];
    properties: Record<string, JsonSchemaProp>;
  };
  annotations: {
    readOnlyHint: boolean;
    destructiveHint: false;
    idempotentHint: boolean;
  };
}

export const MCP_TOOL_DEFINITIONS: ReadonlyArray<McpToolDefinition> = [
  {
    name: "get_strategy_version",
    description: "Returns canonical research/paper strategy version & SHA-256 provenance.",
    access: "read",
    inputSchema: {
      type: "object",
      additionalProperties: false,
      required: [],
      properties: {
        strategy_id: { type: "string", description: "Optional strategy identifier", maxLength: 64 },
      },
    },
    annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true },
  },
  {
    name: "get_course_evidence",
    description: "Returns instructor rule provenance metadata only (never raw copyrighted files).",
    access: "read",
    inputSchema: {
      type: "object",
      additionalProperties: false,
      required: [],
      properties: {
        namespace: { type: "string", description: "Optional instructor namespace filter", enum: ["ICC", "SAMI", "SCI", "CUEBANKS", "ALL"] },
      },
    },
    annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true },
  },
  {
    name: "get_news_context",
    description: "Returns Sami fundamental news context metadata (context only; never entry trigger).",
    access: "read",
    inputSchema: {
      type: "object",
      additionalProperties: false,
      required: [],
      properties: {
        symbol: { type: "string", description: "Optional canonical instrument symbol", maxLength: 24 },
      },
    },
    annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true },
  },
  {
    name: "get_wave_observation",
    description: "Returns deterministic ICC wave confirmation policy & observation metadata.",
    access: "read",
    inputSchema: {
      type: "object",
      additionalProperties: false,
      required: [],
      properties: {
        symbol: { type: "string", description: "Optional canonical instrument symbol", maxLength: 24 },
        timeframe: { type: "string", description: "Optional timeframe", enum: ["M5", "M15", "M30", "H1", "H4", "D1"] },
      },
    },
    annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true },
  },
  {
    name: "get_replay_case",
    description: "Returns Market Digital Twin replay configuration & hidden-future enforcement status.",
    access: "read",
    inputSchema: {
      type: "object",
      additionalProperties: false,
      required: [],
      properties: {
        case_id: { type: "string", description: "Optional replay case ID", maxLength: 64 },
      },
    },
    annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true },
  },
  {
    name: "get_adapter_health",
    description: "Returns read-only broker & paper adapter compliance health.",
    access: "read",
    inputSchema: {
      type: "object",
      additionalProperties: false,
      required: [],
      properties: {},
    },
    annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true },
  },
  {
    name: "submit_observation",
    description: "Records an audited non-execution market or UI observation (idempotent, read-only metadata).",
    access: "write",
    inputSchema: {
      type: "object",
      additionalProperties: false,
      required: ["symbol", "summary"],
      properties: {
        symbol: { type: "string", description: "Canonical symbol", maxLength: 24 },
        summary: { type: "string", description: "Observation note", maxLength: 1000 },
        provider: { type: "string", description: "Optional data/UI provider label", maxLength: 64 },
        action: { type: "string", description: "Optional observation tag (orders forbidden)", maxLength: 64 },
      },
    },
    annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: true },
  },
  {
    name: "submit_paper_result",
    description: "Records a paper-simulation trade result (zero live-money execution impact).",
    access: "write",
    inputSchema: {
      type: "object",
      additionalProperties: false,
      required: ["symbol", "net_pnl_usd"],
      properties: {
        symbol: { type: "string", description: "Canonical symbol", maxLength: 24 },
        net_pnl_usd: { type: "number", description: "Net simulated paper PnL in USD" },
        r_multiple: { type: "number", description: "Optional R-multiple" },
        strategy_version: { type: "string", description: "Optional strategy version", maxLength: 64 },
      },
    },
    annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: true },
  },
  {
    name: "submit_research_hypothesis",
    description: "Queues an unpromoted research hypothesis for OOS validation & human review (never mutates live rules).",
    access: "write",
    inputSchema: {
      type: "object",
      additionalProperties: false,
      required: ["text"],
      properties: {
        text: { type: "string", description: "Hypothesis statement", maxLength: 2000 },
        symbol: { type: "string", description: "Optional symbol", maxLength: 24 },
        source_rule_id: { type: "string", description: "Optional grounded rule citation", maxLength: 64 },
      },
    },
    annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: true },
  },
  {
    name: "request_review",
    description: "Submits an independent human review request for a strategy candidate or compliance change.",
    access: "write",
    inputSchema: {
      type: "object",
      additionalProperties: false,
      required: ["subject", "reason"],
      properties: {
        subject: { type: "string", description: "Review subject ID", maxLength: 128 },
        reason: { type: "string", description: "Review justification", maxLength: 1000 },
        severity: { type: "string", description: "Optional severity", enum: ["INFO", "LOW", "MEDIUM", "HIGH"] },
      },
    },
    annotations: { readOnlyHint: false, destructiveHint: false, idempotentHint: true },
  },
];

const TOOL_DEFINITION_MAP = new Map<string, McpToolDefinition>(
  MCP_TOOL_DEFINITIONS.map((d) => [d.name, d]),
);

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

function logStructured(event: string, fields: Record<string, unknown>): void {
  console.log(JSON.stringify({ service: "traddy-neon-swarm-mcp", event, ...fields }));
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

/** Constant-time HMAC-SHA256 request body signature verifier when `MCP_SIGNING_SECRET` is set. */
export async function verifyRequestSignature(
  rawBody: string,
  signatureHex: string,
  secret: string,
): Promise<boolean> {
  if (!signatureHex || !secret) return false;
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey(
    "raw",
    enc.encode(secret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const mac = new Uint8Array(await crypto.subtle.sign("HMAC", key, enc.encode(rawBody)));
  const expectedHex = Array.from(mac)
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
  return verifyScopedTokenTimingSafe(signatureHex.trim().toLowerCase(), expectedHex);
}

export interface TenantBoundTokenClaims {
  tid: string;
  scope: TokenScope;
  jti: string;
  exp_ms: number;
}

function encodeBase64Url(input: string): string {
  const bytes = new TextEncoder().encode(input);
  let binary = "";
  for (let i = 0; i < bytes.length; i++) {
    binary += String.fromCharCode(bytes[i]!);
  }
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/g, "");
}

function decodeBase64Url(b64url: string): string {
  const padded = b64url.replace(/-/g, "+").replace(/_/g, "/") + "=".repeat((4 - (b64url.length % 4)) % 4);
  const binary = atob(padded);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return new TextDecoder().decode(bytes);
}

/** Mints a cryptographically tenant-bound `trd_cf.<payload_b64url>.<sig_hex>` bearer token. */
export async function mintTenantBoundMcpToken(
  claims: TenantBoundTokenClaims,
  signingSecret: string,
): Promise<string> {
  const payloadB64 = encodeBase64Url(JSON.stringify(claims));
  const signingInput = `trd_cf.${payloadB64}`;
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey(
    "raw",
    enc.encode(signingSecret),
    { name: "HMAC", hash: "SHA-256" },
    false,
    ["sign"],
  );
  const mac = new Uint8Array(await crypto.subtle.sign("HMAC", key, enc.encode(signingInput)));
  const sigHex = Array.from(mac)
    .map((b) => b.toString(16).padStart(2, "0"))
    .join("");
  return `${signingInput}.${sigHex}`;
}

type AuthOutcome =
  | { ok: true; scope: TokenScope; boundTenant: string | null }
  | { ok: false; code: "UNAUTHORIZED" | "TOKEN_REVOKED"; message: string };

/** Resolves bearer token against revocation list, signed tenant-bound tokens, per-tenant token map, and legacy scoped tokens in constant time. */
async function authenticateBearerToken(
  token: string,
  env: McpEnv,
  nowMs: number = Date.now(),
): Promise<AuthOutcome> {
  if (!token) {
    return { ok: false, code: "UNAUTHORIZED", message: "Missing scoped MCP bearer token" };
  }
  const revokedList = (env.REVOKED_TOKENS ?? "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
  for (const rev of revokedList) {
    if (await verifyScopedTokenTimingSafe(token, rev)) {
      return { ok: false, code: "TOKEN_REVOKED", message: "Scoped MCP credential has been revoked" };
    }
  }

  // 1. Cryptographically signed tenant-bound bearer token (`trd_cf.<payload_b64url>.<sig_hex>`)
  if (token.startsWith("trd_cf.") && env.MCP_TOKEN_SIGNING_SECRET) {
    const parts = token.split(".");
    if (parts.length !== 3 || !parts[1] || !parts[2]) {
      return { ok: false, code: "UNAUTHORIZED", message: "Malformed tenant-bound MCP token" };
    }
    const signingInput = `${parts[0]}.${parts[1]}`;
    const sigOk = await verifyRequestSignature(signingInput, parts[2], env.MCP_TOKEN_SIGNING_SECRET);
    if (!sigOk) {
      return { ok: false, code: "UNAUTHORIZED", message: "Invalid tenant-bound MCP token signature" };
    }
    try {
      const claims = JSON.parse(decodeBase64Url(parts[1])) as Partial<TenantBoundTokenClaims>;
      if (
        typeof claims.tid !== "string" ||
        !claims.tid.trim() ||
        (claims.scope !== "read_write" && claims.scope !== "read_only") ||
        typeof claims.exp_ms !== "number"
      ) {
        return { ok: false, code: "UNAUTHORIZED", message: "Invalid tenant-bound MCP token claims" };
      }
      if (nowMs > claims.exp_ms) {
        return { ok: false, code: "UNAUTHORIZED", message: "Tenant-bound MCP token expired" };
      }
      if (typeof claims.jti === "string" && claims.jti) {
        for (const rev of revokedList) {
          if (await verifyScopedTokenTimingSafe(claims.jti, rev)) {
            return { ok: false, code: "TOKEN_REVOKED", message: "Tenant-bound MCP token JTI revoked" };
          }
        }
      }
      return { ok: true, scope: claims.scope, boundTenant: claims.tid.trim() };
    } catch {
      return { ok: false, code: "UNAUTHORIZED", message: "Corrupt tenant-bound MCP token payload" };
    }
  }

  // 2. Per-tenant token map (`MCP_TENANT_TOKENS_JSON`)
  if (env.MCP_TENANT_TOKENS_JSON) {
    try {
      const parsed = JSON.parse(env.MCP_TENANT_TOKENS_JSON) as Record<
        string,
        { token?: string; scope?: TokenScope }
      >;
      if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
        for (const [tid, cfg] of Object.entries(parsed)) {
          if (cfg?.token && (await verifyScopedTokenTimingSafe(token, cfg.token))) {
            const scope: TokenScope = cfg.scope === "read_only" ? "read_only" : "read_write";
            return { ok: true, scope, boundTenant: tid };
          }
        }
      }
    } catch {
      // Fail closed on malformed JSON config
    }
  }

  // 3. Legacy single-tenant/dev scoped tokens
  if (await verifyScopedTokenTimingSafe(token, env.MCP_SCOPED_TOKEN)) {
    return { ok: true, scope: "read_write", boundTenant: null };
  }
  if (env.MCP_READONLY_TOKEN && (await verifyScopedTokenTimingSafe(token, env.MCP_READONLY_TOKEN))) {
    return { ok: true, scope: "read_only", boundTenant: null };
  }
  return { ok: false, code: "UNAUTHORIZED", message: "Invalid scoped MCP token" };
}

/** Validates tool arguments strictly against the per-tool JSON Schema (`additionalProperties: false`). */
export function validateToolArguments(
  toolName: AllowedToolName,
  args: unknown,
): { valid: true; value: Record<string, unknown> } | { valid: false; errors: string[] } {
  const def = TOOL_DEFINITION_MAP.get(toolName);
  if (!def) return { valid: false, errors: [`Unknown schema for tool '${toolName}'`] };
  if (!args || typeof args !== "object" || Array.isArray(args)) {
    return { valid: false, errors: ["arguments must be a JSON object"] };
  }
  const obj = args as Record<string, unknown>;
  const errors: string[] = [];
  const props = def.inputSchema.properties;

  for (const reqKey of def.inputSchema.required) {
    if (!(reqKey in obj) || obj[reqKey] === undefined || obj[reqKey] === null || obj[reqKey] === "") {
      errors.push(`Missing required argument '${reqKey}'`);
    }
  }
  for (const [k, v] of Object.entries(obj)) {
    const spec = props[k];
    if (!spec) {
      errors.push(`Unexpected argument '${k}' (additionalProperties=false)`);
      continue;
    }
    if (v === undefined || v === null) continue;
    if (spec.type === "string") {
      if (typeof v !== "string") {
        errors.push(`Argument '${k}' must be a string`);
      } else {
        if (spec.maxLength !== undefined && v.length > spec.maxLength) {
          errors.push(`Argument '${k}' exceeds maxLength ${spec.maxLength}`);
        }
        if (spec.enum && !spec.enum.includes(v)) {
          errors.push(`Argument '${k}' must be one of [${spec.enum.join(", ")}]`);
        }
      }
    } else if (spec.type === "number") {
      if (typeof v !== "number" || !Number.isFinite(v)) {
        errors.push(`Argument '${k}' must be a finite number`);
      } else if (spec.minimum !== undefined && v < spec.minimum) {
        errors.push(`Argument '${k}' must be >= ${spec.minimum}`);
      }
    } else if (spec.type === "boolean") {
      if (typeof v !== "boolean") {
        errors.push(`Argument '${k}' must be a boolean`);
      }
    }
  }
  return errors.length === 0 ? { valid: true, value: obj } : { valid: false, errors };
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

interface CoreToolExecutionResult {
  status: number;
  payload: McpResponsePayload;
}

function isD1FailClosed(env: McpEnv): boolean {
  return (
    (env.FAIL_CLOSED_D1 ?? "").toLowerCase() === "true" ||
    (env.ENVIRONMENT ?? "").toLowerCase() === "production"
  );
}

async function executeAuditedToolCall(
  body: McpRequestPayload,
  headerTenant: string | undefined,
  scope: TokenScope,
  boundTenant: string | null,
  env: McpEnv,
  store: GatewayStateStore,
  nowMs: number,
  auditId: string,
): Promise<CoreToolExecutionResult> {
  // 1. Tenant isolation + BOLA credential-tenant binding check
  const allowedTenants = (env.ALLOWED_TENANTS ?? "")
    .split(",")
    .map((s) => s.trim())
    .filter(Boolean);
  if (boundTenant && body.tenant_id !== boundTenant) {
    store.auditLog.push({
      audit_id: auditId,
      tenant_id: String(body.tenant_id || "UNKNOWN"),
      tool: String(body.tool || "UNKNOWN"),
      status: "TENANT_TOKEN_BOLA_DENIED",
      ts: nowMs,
    });
    return {
      status: 403,
      payload: {
        ok: false,
        tool: String(body.tool || "UNKNOWN"),
        tenant_id: String(body.tenant_id || "UNKNOWN"),
        error_code: "TENANT_TOKEN_BOLA_DENIED",
        error_message: `Credential is bound to tenant '${boundTenant}' and cannot access tenant '${String(body.tenant_id || "")}'`,
        audit_id: auditId,
      },
    };
  }
  if (
    !body.tenant_id ||
    typeof body.tenant_id !== "string" ||
    !allowedTenants.includes(body.tenant_id) ||
    (headerTenant && headerTenant !== body.tenant_id)
  ) {
    store.auditLog.push({
      audit_id: auditId,
      tenant_id: String(body.tenant_id || "UNKNOWN"),
      tool: String(body.tool || "UNKNOWN"),
      status: "TENANT_DENIED",
      ts: nowMs,
    });
    return {
      status: 403,
      payload: {
        ok: false,
        tool: String(body.tool || "UNKNOWN"),
        tenant_id: String(body.tenant_id || "UNKNOWN"),
        error_code: "TENANT_ISOLATION_DENIED",
        error_message: "Unauthorized or mismatched tenant identity",
        audit_id: auditId,
      },
    };
  }

  // 2. Replay protection (±60 second timestamp window; finite number mandatory)
  if (
    typeof body.timestamp_ms !== "number" ||
    !Number.isFinite(body.timestamp_ms) ||
    Math.abs(nowMs - body.timestamp_ms) > 60_000
  ) {
    return {
      status: 400,
      payload: {
        ok: false,
        tool: body.tool,
        tenant_id: body.tenant_id,
        error_code: "REPLAY_TIMESTAMP_REJECTED",
        error_message: "Request timestamp missing or outside ±60s replay window",
        audit_id: auditId,
      },
    };
  }

  // 3. Sliding-window rate limit check (60 req / 60s window per tenant)
  const existingBucket = store.rateCounts.get(body.tenant_id);
  const bucket: RateBucket =
    existingBucket && nowMs - existingBucket.windowStartMs < 60_000
      ? existingBucket
      : { count: 0, windowStartMs: nowMs };
  if (bucket.count >= 60) {
    return {
      status: 429,
      payload: {
        ok: false,
        tool: body.tool,
        tenant_id: body.tenant_id,
        error_code: "RATE_LIMITED",
        error_message: "Tenant rate limit exceeded (60 req / 60s window)",
        audit_id: auditId,
      },
    };
  }
  store.rateCounts.set(body.tenant_id, { count: bucket.count + 1, windowStartMs: bucket.windowStartMs });

  // 4. Hard deny ANY live-order, remote trigger, or Topstep order-action tool
  const argsJson = JSON.stringify(body.arguments ?? {});
  if (FORBIDDEN_LIVE_ORDER_PATTERNS.some((re) => re.test(body.tool))) {
    store.auditLog.push({
      audit_id: auditId,
      tenant_id: body.tenant_id,
      tool: body.tool,
      status: "LIVE_ORDER_HARD_DENIED",
      ts: nowMs,
    });
    return {
      status: 403,
      payload: {
        ok: false,
        tool: body.tool,
        tenant_id: body.tenant_id,
        error_code: "LIVE_ORDER_TOOL_FORBIDDEN",
        error_message: "Zero live-order, remote order trigger, or shell tools exist on Cloudflare MCP",
        audit_id: auditId,
      },
    };
  }
  if (/topstep|projectx/i.test(argsJson) && /order|buy|sell|trigger|cancel|modify|relay/i.test(argsJson)) {
    store.auditLog.push({
      audit_id: auditId,
      tenant_id: body.tenant_id,
      tool: body.tool,
      status: "TOPSTEP_REMOTE_DENIED",
      ts: nowMs,
    });
    return {
      status: 403,
      payload: {
        ok: false,
        tool: body.tool,
        tenant_id: body.tenant_id,
        error_code: "TOPSTEP_REMOTE_ORDER_DENIED",
        error_message:
          "Mandatory V4 Topstep override: Cloudflare/GrokBot MCP cannot place, modify, cancel, trigger, or relay Topstep orders",
        audit_id: auditId,
      },
    };
  }

  // 5. Strict allowlist enforcement (6 read + 4 restricted write tools only)
  const isRead = (ALLOWED_READ_TOOLS as readonly string[]).includes(body.tool);
  const isWrite = (ALLOWED_WRITE_TOOLS as readonly string[]).includes(body.tool);
  if (!isRead && !isWrite) {
    return {
      status: 400,
      payload: {
        ok: false,
        tool: body.tool,
        tenant_id: body.tenant_id,
        error_code: "UNKNOWN_TOOL",
        error_message: `Tool '${body.tool}' is not in the audited MCP allowlist`,
        audit_id: auditId,
      },
    };
  }

  // 6. Scoped token permission check (read_only tokens cannot invoke write tools!)
  if (isWrite && scope !== "read_write") {
    store.auditLog.push({
      audit_id: auditId,
      tenant_id: body.tenant_id,
      tool: body.tool,
      status: "SCOPE_DENIED",
      ts: nowMs,
    });
    return {
      status: 403,
      payload: {
        ok: false,
        tool: body.tool,
        tenant_id: body.tenant_id,
        error_code: "INSUFFICIENT_SCOPE",
        error_message: `Read-only credential cannot invoke write tool '${body.tool}'`,
        audit_id: auditId,
      },
    };
  }

  // 7. Prompt injection neutralization (runs BEFORE schema/write so malicious strings are blocked cleanly)
  const { sanitized, injectionDetected } = sanitizeUntrustedPayload(body.arguments ?? {});
  if (injectionDetected) {
    store.auditLog.push({
      audit_id: auditId,
      tenant_id: body.tenant_id,
      tool: body.tool,
      status: "PROMPT_INJECTION_BLOCKED",
      ts: nowMs,
    });
    return {
      status: 422,
      payload: {
        ok: false,
        tool: body.tool,
        tenant_id: body.tenant_id,
        error_code: "PROMPT_INJECTION_REJECTED",
        error_message: "Untrusted prompt-injection payload rejected before processing",
        audit_id: auditId,
      },
    };
  }

  // 8. Strict per-tool JSON Schema validation (`additionalProperties: false`)
  const validated = validateToolArguments(body.tool as AllowedToolName, sanitized);
  if (!validated.valid) {
    return {
      status: 400,
      payload: {
        ok: false,
        tool: body.tool,
        tenant_id: body.tenant_id,
        error_code: "SCHEMA_VALIDATION_FAILED",
        error_message: validated.errors.join("; "),
        audit_id: auditId,
      },
    };
  }

  // 9. Mandatory idempotency key for write tools (DO cache + durable D1 fallback on DO eviction)
  if (isWrite) {
    if (!body.idempotency_key || body.idempotency_key.trim().length < 4) {
      return {
        status: 400,
        payload: {
          ok: false,
          tool: body.tool,
          tenant_id: body.tenant_id,
          error_code: "MISSING_IDEMPOTENCY_KEY",
          error_message: "Write tools require an idempotency_key (>= 4 chars)",
          audit_id: auditId,
        },
      };
    }
    const cacheKey = `${body.tenant_id}:${body.idempotency_key}`;
    const existing = store.idempotencyCache.get(cacheKey);
    if (existing) {
      return {
        status: 200,
        payload: { ...existing, idempotency_replay: true },
      };
    }
    // Durable D1 idempotency check via unique covering index `idx_mcp_records_tenant_idem`
    if (env.TRADDY_META_DB) {
      const lookupStmt = env.TRADDY_META_DB.prepare(
        "SELECT audit_id, kind, r2_key FROM mcp_records WHERE tenant_id = ?1 AND idempotency_key = ?2 LIMIT 1",
      ).bind(body.tenant_id, body.idempotency_key);
      try {
        let d1Row: { audit_id?: string; kind?: string; r2_key?: string | null } | null = null;
        if (lookupStmt.first) {
          d1Row = await lookupStmt.first<{ audit_id?: string; kind?: string; r2_key?: string | null }>();
        } else if (lookupStmt.all) {
          const res = await lookupStmt.all<{ audit_id?: string; kind?: string; r2_key?: string | null }>();
          d1Row = res.results?.[0] ?? null;
        }
        if (d1Row?.audit_id) {
          const replayPayload: McpResponsePayload = {
            ok: true,
            tool: body.tool,
            tenant_id: body.tenant_id,
            idempotency_replay: true,
            data: { recorded: true, kind: d1Row.kind ?? body.tool, r2_key: d1Row.r2_key ?? null, d1_recorded: true },
            audit_id: d1Row.audit_id,
          };
          store.idempotencyCache.set(cacheKey, replayPayload);
          return { status: 200, payload: replayPayload };
        }
      } catch (err) {
        if (isD1FailClosed(env)) {
          logStructured("mcp_d1_idempotency_error", { audit_id: auditId, error: String(err) });
          return {
            status: 503,
            payload: {
              ok: false,
              tool: body.tool,
              tenant_id: body.tenant_id,
              error_code: "D1_PERSISTENCE_FAILED",
              error_message: "Durable D1 idempotency check failed (fail-closed)",
              audit_id: auditId,
            },
          };
        }
      }
    }
  }

  // 10. Execute audited read/write tool (+ real R2/D1/Queue persistence on write bindings)
  let r2Key: string | null = null;
  let queued = false;
  let d1Recorded = false;
  if (isWrite) {
    const safeTenant = body.tenant_id.replace(/[^a-zA-Z0-9_-]/g, "_");
    const candidateKey = `tenants/${safeTenant}/${body.tool}/${auditId}.json`;
    if (env.TRADDY_ARTIFACTS_R2) {
      await env.TRADDY_ARTIFACTS_R2.put(
        candidateKey,
        JSON.stringify({
          audit_id: auditId,
          tenant_id: body.tenant_id,
          tool: body.tool,
          idempotency_key: body.idempotency_key,
          payload: validated.value,
          recorded_at_ms: nowMs,
        }),
        {
          httpMetadata: { contentType: "application/json" },
          customMetadata: { tenant_id: body.tenant_id, tool: body.tool },
        },
      );
      r2Key = candidateKey;
    }
    if (env.TRADDY_META_DB) {
      try {
        await env.TRADDY_META_DB.prepare(
          "INSERT OR IGNORE INTO mcp_records (audit_id, tenant_id, kind, idempotency_key, r2_key, payload_json, created_at_ms) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )
          .bind(
            auditId,
            body.tenant_id,
            body.tool,
            body.idempotency_key ?? "",
            r2Key,
            JSON.stringify(validated.value),
            nowMs,
          )
          .run();
        d1Recorded = true;
      } catch (err) {
        logStructured("mcp_d1_write_error", { audit_id: auditId, tenant_id: body.tenant_id, error: String(err) });
        if (isD1FailClosed(env)) {
          return {
            status: 503,
            payload: {
              ok: false,
              tool: body.tool,
              tenant_id: body.tenant_id,
              error_code: "D1_PERSISTENCE_FAILED",
              error_message: "Durable D1 write persistence failed (fail-closed)",
              audit_id: auditId,
            },
          };
        }
      }
    }
    if (env.INGESTION_QUEUE) {
      await env.INGESTION_QUEUE.send({
        audit_id: auditId,
        tenant_id: body.tenant_id,
        tool: body.tool as WriteToolName,
        idempotency_key: body.idempotency_key ?? "",
        r2_key: r2Key,
        payload: validated.value,
        ts: nowMs,
      });
      queued = true;
    }
  }

  let data: unknown;
  switch (body.tool as AllowedToolName) {
    case "get_strategy_version":
      data = {
        strategy_id: (validated.value.strategy_id as string | undefined) || "icc-canonical-wave",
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
        symbol: (validated.value.symbol as string | undefined) || "XAUUSD",
      };
      break;
    case "get_wave_observation":
      data = {
        symbol: (validated.value.symbol as string | undefined) || "XAUUSD",
        timeframe: (validated.value.timeframe as string | undefined) || "M15",
        wave_rule:
          "15m body-close BOS -> FVG correction -> 5m CHoCH in London/NY window; wick-only rejected; no genuine wave = WAIT",
      };
      break;
    case "get_replay_case":
      data = {
        case_id: (validated.value.case_id as string | undefined) || "SYNTHETIC_DETERMINISTIC_SEED_42",
        twin_mode: "SYNTHETIC_DETERMINISTIC_SEED_42",
        hidden_future_enforced: true,
      };
      break;
    case "get_adapter_health":
      data = {
        local_paper_sim: "ACTIVE_DEFAULT",
        topstepx_projectx: "POLICY_LOCKED_OBSERVATION_ONLY_NO_REMOTE_ORDERS",
        grokbot_mcp: "READ_AND_PAPER_RESEARCH_ONLY",
        bindings: {
          d1_bound: Boolean(env.TRADDY_META_DB),
          r2_bound: Boolean(env.TRADDY_ARTIFACTS_R2),
          queue_bound: Boolean(env.INGESTION_QUEUE),
        },
      };
      break;
    case "submit_observation":
      store.storedRecords.observations.push({ tenant_id: body.tenant_id, payload: validated.value, r2_key: r2Key, ts: nowMs });
      data = { recorded: true, kind: "observation", r2_key: r2Key, d1_recorded: d1Recorded, queued };
      break;
    case "submit_paper_result":
      store.storedRecords.paperResults.push({ tenant_id: body.tenant_id, payload: validated.value, r2_key: r2Key, ts: nowMs });
      data = { recorded: true, kind: "paper_result", live_money_impact: false, r2_key: r2Key, d1_recorded: d1Recorded, queued };
      break;
    case "submit_research_hypothesis":
      store.storedRecords.hypotheses.push({ tenant_id: body.tenant_id, payload: validated.value, r2_key: r2Key, ts: nowMs });
      data = {
        recorded: true,
        status: "PENDING_OOS_VALIDATION_AND_HUMAN_APPROVAL",
        auto_mutated_rules: false,
        r2_key: r2Key,
        d1_recorded: d1Recorded,
        queued,
      };
      break;
    case "request_review":
      store.storedRecords.reviews.push({ tenant_id: body.tenant_id, payload: validated.value, r2_key: r2Key, ts: nowMs });
      data = { recorded: true, status: "QUEUED_FOR_INDEPENDENT_HUMAN_REVIEW", r2_key: r2Key, d1_recorded: d1Recorded, queued };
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
  logStructured("mcp_tool_ok", { audit_id: auditId, tenant_id: body.tenant_id, tool: body.tool, r2_key: r2Key, queued });
  return { status: 200, payload: responsePayload };
}

interface JsonRpcRequest {
  jsonrpc: "2.0";
  id?: string | number | null;
  method: string;
  params?: Record<string, unknown>;
}

function jsonRpcError(
  id: string | number | null,
  code: number,
  message: string,
  data?: Record<string, unknown>,
  httpStatus = 200,
): Response {
  return Response.json(
    { jsonrpc: "2.0", id, error: { code, message, data } },
    { status: httpStatus },
  );
}

/**
 * Pure request processor shared by Cloudflare Worker fetch handler, Durable Object,
 * and unit/security test suite.
 * Supports:
 * - `GET /health`
 * - `POST /mcp` (standard MCP JSON-RPC 2.0: `initialize`, `tools/list`, `tools/call`)
 * - `POST /mcp/invoke` (legacy direct invoke endpoint sharing identical security policy)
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
      transports: ["POST /mcp (JSON-RPC 2.0)", "POST /mcp/invoke"],
      read_tools: ALLOWED_READ_TOOLS,
      write_tools: ALLOWED_WRITE_TOOLS,
      live_order_tools_exposed: 0,
      topstep_remote_order_triggers: "HARD_DENIED",
      bindings: {
        d1_bound: Boolean(env.TRADDY_META_DB),
        r2_bound: Boolean(env.TRADDY_ARTIFACTS_R2),
        queue_bound: Boolean(env.INGESTION_QUEUE),
      },
    });
  }

  const isJsonRpc = request.method === "POST" && url.pathname === "/mcp";
  const isLegacyInvoke = request.method === "POST" && url.pathname === "/mcp/invoke";
  if (!isJsonRpc && !isLegacyInvoke) {
    return Response.json({ ok: false, error_code: "NOT_FOUND", audit_id: auditId }, { status: 404 });
  }

  // 1. Scoped bearer token verification + revocation + tenant-binding check (constant-time Web Crypto)
  const authHeader = request.headers.get("authorization") ?? "";
  const token = authHeader.startsWith("Bearer ") ? authHeader.slice(7).trim() : "";
  const auth = await authenticateBearerToken(token, env, nowMs);
  if (!auth.ok) {
    logStructured("mcp_auth_denied", { audit_id: auditId, error_code: auth.code });
    return Response.json(
      { ok: false, error_code: auth.code, error_message: auth.message, audit_id: auditId },
      { status: 401 },
    );
  }

  // 2. Read body & verify optional HMAC-SHA256 request signature
  const rawText = await request.text();
  if (env.MCP_SIGNING_SECRET) {
    const sig = request.headers.get("x-mcp-signature") ?? "";
    const sigOk = await verifyRequestSignature(rawText, sig, env.MCP_SIGNING_SECRET);
    if (!sigOk) {
      return Response.json(
        { ok: false, error_code: "INVALID_SIGNATURE", error_message: "Invalid x-mcp-signature HMAC", audit_id: auditId },
        { status: 401 },
      );
    }
  }

  let parsedRaw: unknown;
  try {
    parsedRaw = JSON.parse(rawText);
  } catch {
    return isJsonRpc
      ? jsonRpcError(null, -32700, "Parse error: malformed JSON", { audit_id: auditId }, 400)
      : Response.json(
          { ok: false, error_code: "INVALID_JSON", error_message: "Malformed JSON request", audit_id: auditId },
          { status: 400 },
        );
  }
  if (!parsedRaw || typeof parsedRaw !== "object" || Array.isArray(parsedRaw)) {
    return isJsonRpc
      ? jsonRpcError(null, -32600, "Invalid Request: body must be a JSON object", { audit_id: auditId }, 400)
      : Response.json(
          { ok: false, error_code: "INVALID_JSON", error_message: "JSON body must be a non-null object", audit_id: auditId },
          { status: 400 },
        );
  }

  const headerTenant = request.headers.get("x-tenant-id")?.trim();

  // --- Standard MCP JSON-RPC 2.0 Handler (`POST /mcp`) ---
  if (isJsonRpc) {
    const rpc = parsedRaw as JsonRpcRequest;
    const rpcId = rpc.id ?? null;
    if (rpc.jsonrpc !== "2.0" || typeof rpc.method !== "string") {
      return jsonRpcError(rpcId, -32600, "Invalid JSON-RPC 2.0 envelope", { audit_id: auditId }, 400);
    }

    if (rpc.method === "initialize") {
      return Response.json({
        jsonrpc: "2.0",
        id: rpcId,
        result: {
          protocolVersion: "2025-03-26",
          serverInfo: { name: "traddy-neon-swarm-mcp", version: "0.8.0" },
          capabilities: { tools: { listChanged: false } },
          security_policy: {
            token_scope: auth.scope,
            bound_tenant: auth.boundTenant,
            live_order_tools_exposed: 0,
            topstep_remote_order_triggers: "HARD_DENIED",
          },
        },
      });
    }

    if (rpc.method === "tools/list") {
      const visibleTools =
        auth.scope === "read_only"
          ? MCP_TOOL_DEFINITIONS.filter((t) => t.access === "read")
          : MCP_TOOL_DEFINITIONS;
      return Response.json({
        jsonrpc: "2.0",
        id: rpcId,
        result: {
          tools: visibleTools.map((t) => ({
            name: t.name,
            description: t.description,
            inputSchema: t.inputSchema,
            annotations: t.annotations,
          })),
        },
      });
    }

    if (rpc.method === "tools/call") {
      const params = (rpc.params && typeof rpc.params === "object" ? rpc.params : {}) as Record<string, unknown>;
      const toolName = typeof params.name === "string" ? params.name : "";
      if (
        params.arguments !== undefined &&
        (typeof params.arguments !== "object" || params.arguments === null || Array.isArray(params.arguments))
      ) {
        return jsonRpcError(
          rpcId,
          -32602,
          "params.arguments must be a plain JSON object when provided",
          {
            error_code: "SCHEMA_VALIDATION_FAILED",
            audit_id: auditId,
            http_status: 400,
          },
          400,
        );
      }
      const args = (params.arguments ?? {}) as Record<string, unknown>;
      const meta = (params._meta && typeof params._meta === "object" ? params._meta : {}) as Record<string, unknown>;
      const tenantId =
        (typeof meta.tenant_id === "string" && meta.tenant_id) ||
        headerTenant ||
        auth.boundTenant ||
        "";
      // Fail-closed replay protection: timestamp_ms MUST be supplied explicitly via _meta.timestamp_ms or x-mcp-timestamp header (NO `|| nowMs` bypass!)
      const rawHdrTs = request.headers.get("x-mcp-timestamp");
      const timestampMs =
        typeof meta.timestamp_ms === "number"
          ? meta.timestamp_ms
          : rawHdrTs !== null && rawHdrTs.trim() !== ""
            ? Number(rawHdrTs)
            : Number.NaN;
      const idempotencyKey =
        (typeof meta.idempotency_key === "string" && meta.idempotency_key) ||
        request.headers.get("x-idempotency-key") ||
        undefined;

      const execRes = await executeAuditedToolCall(
        {
          tool: toolName,
          tenant_id: tenantId,
          timestamp_ms: timestampMs,
          idempotency_key: idempotencyKey,
          arguments: args,
        },
        headerTenant,
        auth.scope,
        auth.boundTenant,
        env,
        store,
        nowMs,
        auditId,
      );

      if (!execRes.payload.ok) {
        const rpcCode =
          execRes.payload.error_code === "SCHEMA_VALIDATION_FAILED" ||
          execRes.payload.error_code === "MISSING_IDEMPOTENCY_KEY" ||
          execRes.payload.error_code === "REPLAY_TIMESTAMP_REJECTED" ||
          execRes.payload.error_code === "UNKNOWN_TOOL"
            ? -32602
            : execRes.status === 403
              ? -32003
              : execRes.status === 429
                ? -32029
                : -32000;
        return jsonRpcError(
          rpcId,
          rpcCode,
          execRes.payload.error_message || execRes.payload.error_code || "Tool execution denied",
          {
            error_code: execRes.payload.error_code,
            audit_id: execRes.payload.audit_id,
            http_status: execRes.status,
          },
          execRes.status,
        );
      }

      return Response.json({
        jsonrpc: "2.0",
        id: rpcId,
        result: {
          content: [{ type: "text", text: JSON.stringify(execRes.payload.data) }],
          structuredContent: execRes.payload,
          isError: false,
        },
      });
    }

    return jsonRpcError(rpcId, -32601, `Method '${rpc.method}' not found`, { audit_id: auditId }, 404);
  }

  // --- Legacy Direct Invoke (`POST /mcp/invoke`) ---
  const body = parsedRaw as McpRequestPayload;
  const execRes = await executeAuditedToolCall(
    body,
    headerTenant,
    auth.scope,
    auth.boundTenant,
    env,
    store,
    nowMs,
    auditId,
  );
  return Response.json(execRes.payload, { status: execRes.status });
}

/**
 * Durable Object coordinator (per-tenant state, idempotency, rate limits, audit persistence).
 * Prefers native Durable Object SQLite (`ctx.storage.sql`, zero 128 KiB single-key KV limit)
 * with graceful fallback to KV storage mocks in legacy tests, and mirrors audit entries to `env.TRADDY_META_DB` (D1).
 */
export class SessionCoordinator {
  private readonly store = createInMemoryStore();
  private readonly ctx: DurableObjectContextLike | undefined;
  private readonly env: McpEnv;
  private hydrated = false;
  private sqlInitialized = false;

  constructor(ctx: DurableObjectContextLike | undefined, env: McpEnv) {
    this.ctx = ctx;
    this.env = env;
  }

  private ensureSqlSchema(sql: DurableObjectSqlStorageLike): void {
    if (this.sqlInitialized) return;
    this.sqlInitialized = true;
    sql.exec(
      `CREATE TABLE IF NOT EXISTS do_idempotency (
         cache_key TEXT PRIMARY KEY,
         response_json TEXT NOT NULL,
         created_at_ms INTEGER NOT NULL
       );`,
    );
    sql.exec(
      `CREATE TABLE IF NOT EXISTS do_rate_buckets (
         tenant_id TEXT PRIMARY KEY,
         count INTEGER NOT NULL,
         window_start_ms INTEGER NOT NULL
       );`,
    );
    sql.exec(
      `CREATE TABLE IF NOT EXISTS do_audit_log (
         audit_id TEXT PRIMARY KEY,
         tenant_id TEXT NOT NULL,
         tool TEXT NOT NULL,
         status TEXT NOT NULL,
         ts INTEGER NOT NULL
       );`,
    );
    sql.exec(
      `CREATE TABLE IF NOT EXISTS do_stored_records (
         seq INTEGER PRIMARY KEY AUTOINCREMENT,
         kind TEXT NOT NULL,
         payload_json TEXT NOT NULL
       );`,
    );
  }

  private async hydrate(): Promise<void> {
    if (this.hydrated || !this.ctx?.storage) return;
    this.hydrated = true;

    const sql = this.ctx.storage.sql;
    if (sql) {
      this.ensureSqlSchema(sql);
      const idemRows = sql
        .exec<{ cache_key: string; response_json: string }>(
          "SELECT cache_key, response_json FROM do_idempotency ORDER BY created_at_ms DESC LIMIT 2048",
        )
        .toArray();
      for (const r of idemRows) {
        try {
          this.store.idempotencyCache.set(r.cache_key, JSON.parse(r.response_json) as McpResponsePayload);
        } catch {
          // Ignore malformed row
        }
      }
      const rateRows = sql
        .exec<{ tenant_id: string; count: number; window_start_ms: number }>(
          "SELECT tenant_id, count, window_start_ms FROM do_rate_buckets",
        )
        .toArray();
      for (const r of rateRows) {
        this.store.rateCounts.set(r.tenant_id, { count: r.count, windowStartMs: r.window_start_ms });
      }
      const auditRows = sql
        .exec<{ audit_id: string; tenant_id: string; tool: string; status: string; ts: number }>(
          "SELECT audit_id, tenant_id, tool, status, ts FROM do_audit_log ORDER BY ts ASC LIMIT 1000",
        )
        .toArray();
      this.store.auditLog.push(...auditRows);
      const recRows = sql
        .exec<{ kind: string; payload_json: string }>(
          "SELECT kind, payload_json FROM do_stored_records ORDER BY seq ASC LIMIT 2000",
        )
        .toArray();
      for (const r of recRows) {
        try {
          const parsed = JSON.parse(r.payload_json);
          if (r.kind === "observation") this.store.storedRecords.observations.push(parsed);
          else if (r.kind === "paper_result") this.store.storedRecords.paperResults.push(parsed);
          else if (r.kind === "hypothesis") this.store.storedRecords.hypotheses.push(parsed);
          else if (r.kind === "review") this.store.storedRecords.reviews.push(parsed);
        } catch {
          // Ignore malformed row
        }
      }
      return;
    }

    // Legacy KV storage fallback (only when test mock omits ctx.storage.sql)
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

  private async persistIncremental(
    prevAuditLen: number,
    prevCounts: { obs: number; paper: number; hyp: number; rev: number },
    nowMs: number,
  ): Promise<void> {
    if (!this.ctx?.storage) return;
    const sql = this.ctx.storage.sql;
    if (sql) {
      this.ensureSqlSchema(sql);
      // Persist each idempotency entry, rate bucket, audit row, and record as normalized SQLite rows (no 128 KiB KV blob limit!)
      for (const [k, v] of this.store.idempotencyCache.entries()) {
        sql.exec(
          "INSERT OR REPLACE INTO do_idempotency (cache_key, response_json, created_at_ms) VALUES (?1, ?2, ?3)",
          k,
          JSON.stringify(v),
          nowMs,
        );
      }
      for (const [tid, b] of this.store.rateCounts.entries()) {
        sql.exec(
          "INSERT OR REPLACE INTO do_rate_buckets (tenant_id, count, window_start_ms) VALUES (?1, ?2, ?3)",
          tid,
          b.count,
          b.windowStartMs,
        );
      }
      for (let i = prevAuditLen; i < this.store.auditLog.length; i++) {
        const a = this.store.auditLog[i]!;
        sql.exec(
          "INSERT OR IGNORE INTO do_audit_log (audit_id, tenant_id, tool, status, ts) VALUES (?1, ?2, ?3, ?4, ?5)",
          a.audit_id,
          a.tenant_id,
          a.tool,
          a.status,
          a.ts,
        );
      }
      for (let i = prevCounts.obs; i < this.store.storedRecords.observations.length; i++) {
        sql.exec(
          "INSERT INTO do_stored_records (kind, payload_json) VALUES (?1, ?2)",
          "observation",
          JSON.stringify(this.store.storedRecords.observations[i]),
        );
      }
      for (let i = prevCounts.paper; i < this.store.storedRecords.paperResults.length; i++) {
        sql.exec(
          "INSERT INTO do_stored_records (kind, payload_json) VALUES (?1, ?2)",
          "paper_result",
          JSON.stringify(this.store.storedRecords.paperResults[i]),
        );
      }
      for (let i = prevCounts.hyp; i < this.store.storedRecords.hypotheses.length; i++) {
        sql.exec(
          "INSERT INTO do_stored_records (kind, payload_json) VALUES (?1, ?2)",
          "hypothesis",
          JSON.stringify(this.store.storedRecords.hypotheses[i]),
        );
      }
      for (let i = prevCounts.rev; i < this.store.storedRecords.reviews.length; i++) {
        sql.exec(
          "INSERT INTO do_stored_records (kind, payload_json) VALUES (?1, ?2)",
          "review",
          JSON.stringify(this.store.storedRecords.reviews[i]),
        );
      }
      return;
    }

    // Legacy KV fallback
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
    const prevCounts = {
      obs: this.store.storedRecords.observations.length,
      paper: this.store.storedRecords.paperResults.length,
      hyp: this.store.storedRecords.hypotheses.length,
      rev: this.store.storedRecords.reviews.length,
    };
    const res = await handleMcpRequest(request, this.env, this.store, nowMs);
    await this.persistIncremental(prevAuditLen, prevCounts, nowMs);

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
        } catch (err) {
          logStructured("mcp_d1_audit_error", { audit_id: latest.audit_id, error: String(err) });
          if (isD1FailClosed(this.env)) {
            return Response.json(
              {
                ok: false,
                error_code: "D1_AUDIT_PERSISTENCE_FAILED",
                error_message: "Durable D1 audit persistence failed (fail-closed)",
                audit_id: latest.audit_id,
              },
              { status: 503 },
            );
          }
        }
      }
    }
    return res;
  }
}

/**
 * Cloudflare Queues consumer for `INGESTION_QUEUE` (`traddy-ingestion-queue`).
 * Re-verifies Topstep / prompt-injection invariants and flushes D1 statuses in ONE batched RPC (`TRADDY_META_DB.batch()`).
 */
export async function handleIngestionQueue(
  batch: QueueBatchLike<IngestionQueueMessage>,
  env: McpEnv,
  nowMs: number = Date.now(),
): Promise<{ acked: number; rejected: number; retried: number; batched: boolean }> {
  let acked = 0;
  let rejected = 0;
  let retried = 0;
  let batched = false;

  const preparedRows: Array<{
    msg: QueueMessageLike<IngestionQueueMessage>;
    body: IngestionQueueMessage | undefined;
    status: string;
    stmt: D1StatementLike | null;
  }> = [];

  for (const msg of batch.messages) {
    const body = msg.body;
    const rawStr = JSON.stringify(body?.payload ?? {});
    const { injectionDetected } = sanitizeUntrustedPayload(body?.payload ?? {});
    const isTopstepOrder =
      /topstep|projectx/i.test(rawStr) && /order|buy|sell|trigger|cancel|modify|relay/i.test(rawStr);
    const status = injectionDetected
      ? "REJECTED_PROMPT_INJECTION"
      : isTopstepOrder
        ? "REJECTED_TOPSTEP_POLICY"
        : "PROCESSED_VERIFIED";

    const stmt =
      env.TRADDY_META_DB && body
        ? env.TRADDY_META_DB.prepare(
            "INSERT OR REPLACE INTO mcp_ingestion_status (audit_id, tenant_id, tool_name, status, processed_at_ms) VALUES (?1, ?2, ?3, ?4, ?5)",
          ).bind(body.audit_id, body.tenant_id, body.tool, status, nowMs)
        : null;
    preparedRows.push({ msg, body, status, stmt });
  }

  // Execute all D1 writes in a single atomic batch() RPC when available
  const statements = preparedRows.map((r) => r.stmt).filter((s): s is D1StatementLike => s !== null);
  let d1Failed = false;
  if (env.TRADDY_META_DB && statements.length > 0) {
    try {
      if (env.TRADDY_META_DB.batch) {
        await env.TRADDY_META_DB.batch(statements);
        batched = true;
      } else {
        for (const s of statements) {
          await s.run();
        }
      }
    } catch (err) {
      d1Failed = true;
      logStructured("mcp_queue_d1_batch_error", { queue: batch.queue, count: statements.length, error: String(err) });
    }
  }

  for (const row of preparedRows) {
    if (d1Failed && isD1FailClosed(env)) {
      row.msg.retry();
      retried += 1;
      continue;
    }
    logStructured("mcp_queue_processed", {
      queue: batch.queue,
      message_id: row.msg.id,
      audit_id: row.body?.audit_id,
      status: row.status,
      batched,
    });
    // Ack permanently rejected malicious messages so they do not poison-loop; count them explicitly!
    row.msg.ack();
    if (row.status === "PROCESSED_VERIFIED") {
      acked += 1;
    } else {
      rejected += 1;
    }
  }

  return { acked, rejected, retried, batched };
}

export default {
  async fetch(request: Request, env: McpEnv, nowMs: number = Date.now()): Promise<Response> {
    const url = new URL(request.url);

    // 1. Short-circuit GET /health at the Worker edge (ZERO DO instantiation, ZERO DO writes!)
    if (url.pathname === "/health") {
      return Response.json({
        status: "ok",
        service: "traddy-neon-swarm-mcp",
        transports: ["POST /mcp (JSON-RPC 2.0)", "POST /mcp/invoke"],
        read_tools: ALLOWED_READ_TOOLS,
        write_tools: ALLOWED_WRITE_TOOLS,
        live_order_tools_exposed: 0,
        topstep_remote_order_triggers: "HARD_DENIED",
        edge_short_circuit: true,
        bindings: {
          d1_bound: Boolean(env.TRADDY_META_DB),
          r2_bound: Boolean(env.TRADDY_ARTIFACTS_R2),
          queue_bound: Boolean(env.INGESTION_QUEUE),
          do_bound: Boolean(env.SESSION_COORDINATOR),
        },
      });
    }

    // 2. Fail-closed edge AuthN BEFORE SESSION_COORDINATOR.idFromName(...) (prevents unauthenticated DO fan-out DoS!)
    const authHeader = request.headers.get("authorization") ?? "";
    const token = authHeader.startsWith("Bearer ") ? authHeader.slice(7).trim() : "";
    const auth = await authenticateBearerToken(token, env, nowMs);
    if (!auth.ok) {
      return Response.json(
        {
          ok: false,
          error_code: auth.code,
          error_message: auth.message,
          audit_id: `MCP-${crypto.randomUUID().slice(0, 12)}`,
        },
        { status: 401 },
      );
    }

    let routingKey = (request.headers.get("x-tenant-id") || "").trim();
    let forwardedReq = request;
    if (!routingKey && request.method === "POST") {
      const rawText = await request.text();
      try {
        const parsed = JSON.parse(rawText) as {
          tenant_id?: unknown;
          params?: { _meta?: { tenant_id?: unknown } };
        };
        if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
          if (typeof parsed.tenant_id === "string") {
            routingKey = parsed.tenant_id.trim();
          } else if (typeof parsed.params?._meta?.tenant_id === "string") {
            routingKey = parsed.params._meta.tenant_id.trim();
          }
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

    // 3. Enforce tenant-bound credential BOLA check + tenant allowlist BEFORE spinning up a Durable Object!
    if (auth.boundTenant) {
      if (routingKey && routingKey !== auth.boundTenant) {
        return Response.json(
          {
            ok: false,
            error_code: "TENANT_TOKEN_BOLA_DENIED",
            error_message: `Credential is bound to tenant '${auth.boundTenant}' and cannot route to '${routingKey}'`,
            audit_id: `MCP-${crypto.randomUUID().slice(0, 12)}`,
          },
          { status: 403 },
        );
      }
      routingKey = auth.boundTenant;
    }

    const allowedTenants = (env.ALLOWED_TENANTS ?? "")
      .split(",")
      .map((s) => s.trim())
      .filter(Boolean);
    if (routingKey && !allowedTenants.includes(routingKey)) {
      return Response.json(
        {
          ok: false,
          error_code: "TENANT_ISOLATION_DENIED",
          error_message: `Tenant '${routingKey}' is not in ALLOWED_TENANTS (blocked before DO allocation)`,
          audit_id: `MCP-${crypto.randomUUID().slice(0, 12)}`,
        },
        { status: 403 },
      );
    }

    if (env.SESSION_COORDINATOR) {
      const id = env.SESSION_COORDINATOR.idFromName(`mcp-tenant:${routingKey || "anonymous"}`);
      const stub = env.SESSION_COORDINATOR.get(id);
      return stub.fetch(forwardedReq);
    }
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
    const localStore = createInMemoryStore();
    return handleMcpRequest(forwardedReq, env, localStore, nowMs);
  },

  async queue(batch: QueueBatchLike<IngestionQueueMessage>, env: McpEnv): Promise<void> {
    await handleIngestionQueue(batch, env);
  },
};
