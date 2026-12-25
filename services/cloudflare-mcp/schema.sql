-- Neon Swarm V8 Cloudflare D1 Metadata Schema (No raw secrets or unlicensed course payloads)
CREATE TABLE IF NOT EXISTS mcp_audit_log (
  id TEXT PRIMARY KEY,
  tenant_id TEXT NOT NULL,
  tool_name TEXT NOT NULL,
  idempotency_key TEXT,
  status TEXT NOT NULL,
  reason TEXT,
  created_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS mcp_idempotency (
  tenant_id TEXT NOT NULL,
  idempotency_key TEXT NOT NULL,
  response_json TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  PRIMARY KEY (tenant_id, idempotency_key)
);

CREATE TABLE IF NOT EXISTS research_hypotheses (
  id TEXT PRIMARY KEY,
  tenant_id TEXT NOT NULL,
  strategy_version TEXT NOT NULL,
  hypothesis_text TEXT NOT NULL,
  status TEXT NOT NULL DEFAULT 'PENDING_OOS_VALIDATION',
  created_at_ms INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS paper_results (
  id TEXT PRIMARY KEY,
  tenant_id TEXT NOT NULL,
  account_alias TEXT NOT NULL,
  symbol TEXT NOT NULL,
  net_pnl_usd REAL NOT NULL,
  dataset_sha256 TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL
);
