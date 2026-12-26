-- Traddy Enterprise Cloudflare MCP Gateway — Composite Tenant Indexes (0002_mcp_indexes.sql)
-- Eliminates full-table scans and temp sorts on tenant-scoped audit, records, and queue ingestion queries.

CREATE INDEX IF NOT EXISTS idx_mcp_records_tenant_kind_ts
    ON mcp_records (tenant_id, kind, created_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_mcp_ingestion_tenant_status_ts
    ON mcp_ingestion_status (tenant_id, status, processed_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_mcp_audit_tenant_status_ts
    ON mcp_audit_log (tenant_id, status, created_at_ms DESC);
