-- Neon Swarm V8 Cloudflare MCP Gateway D1 Metadata & Audit Schema
-- Synchronized verbatim with migrations/0001_mcp_schema.sql + migrations/0002_mcp_indexes.sql.
-- Strictly metadata, research hypotheses, paper observations, and audit logs.
-- NEVER store copyrighted course binaries or live broker credentials in D1.

CREATE TABLE IF NOT EXISTS mcp_audit_log (
    id TEXT PRIMARY KEY,
    tenant_id TEXT NOT NULL,
    tool_name TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_mcp_audit_tenant_ts
    ON mcp_audit_log (tenant_id, created_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_mcp_audit_tenant_status_ts
    ON mcp_audit_log (tenant_id, status, created_at_ms DESC);

CREATE TABLE IF NOT EXISTS mcp_records (
    audit_id TEXT PRIMARY KEY,
    tenant_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    idempotency_key TEXT NOT NULL,
    r2_key TEXT,
    payload_json TEXT NOT NULL,
    created_at_ms INTEGER NOT NULL
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_mcp_records_tenant_idem
    ON mcp_records (tenant_id, idempotency_key);

CREATE INDEX IF NOT EXISTS idx_mcp_records_tenant_kind_ts
    ON mcp_records (tenant_id, kind, created_at_ms DESC);

CREATE TABLE IF NOT EXISTS mcp_ingestion_status (
    audit_id TEXT PRIMARY KEY,
    tenant_id TEXT NOT NULL,
    tool_name TEXT NOT NULL,
    status TEXT NOT NULL,
    processed_at_ms INTEGER NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_mcp_ingestion_tenant_status_ts
    ON mcp_ingestion_status (tenant_id, status, processed_at_ms DESC);
