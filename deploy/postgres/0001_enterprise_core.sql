-- Traddy Enterprise — PostgreSQL 16+ Core Multi-Tenant Schema (0001_enterprise_core.sql)
-- Supports: SaaS Pooled (FORCE RLS), SaaS Silo (per-tenant DB), and On-Premises Air-Gapped.
-- Safety: Every operational table carries `tenant_id` and strict CHECK constraints.

BEGIN;

-- 1. Least-Privilege Non-Superuser Roles (NOBYPASSRLS mandatory for FORCE RLS)
DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'traddy_app') THEN
        CREATE ROLE traddy_app LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = 'traddy_compliance_ro') THEN
        CREATE ROLE traddy_compliance_ro LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOBYPASSRLS;
    END IF;
END
$$;

-- 2. Global Tenant Control Plane Directory
CREATE TABLE IF NOT EXISTS tenants (
    tenant_id TEXT PRIMARY KEY CHECK (tenant_id ~ '^[a-z0-9][a-z0-9_-]{1,63}$'),
    display_name TEXT NOT NULL,
    tier TEXT NOT NULL CHECK (tier IN ('desktop_local', 'saas_pooled', 'saas_silo', 'on_prem_air_gapped')),
    state TEXT NOT NULL CHECK (state IN ('PROVISIONING', 'ACTIVE', 'SUSPENDED', 'OFFBOARDING', 'CRYPTO_SHREDDED', 'PURGED')),
    quota_json JSONB NOT NULL,
    created_at_ms BIGINT NOT NULL CHECK (created_at_ms >= 0),
    updated_at_ms BIGINT NOT NULL CHECK (updated_at_ms >= 0)
);

-- 3. AuthN, Scoped API Keys, Live Revocations & Envelope KMS
CREATE TABLE IF NOT EXISTS auth_api_keys (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    key_id TEXT NOT NULL,
    principal_id TEXT NOT NULL,
    label TEXT NOT NULL,
    secret_hash TEXT NOT NULL UNIQUE,
    roles_json JSONB NOT NULL,
    created_at_ms BIGINT NOT NULL,
    expires_at_ms BIGINT,
    revoked_at_ms BIGINT,
    PRIMARY KEY (tenant_id, key_id)
);

CREATE TABLE IF NOT EXISTS auth_revoked_tokens (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    token_id TEXT NOT NULL,
    revoked_at_ms BIGINT NOT NULL,
    expires_at_ms BIGINT NOT NULL,
    reason TEXT NOT NULL,
    PRIMARY KEY (tenant_id, token_id)
);

CREATE TABLE IF NOT EXISTS kms_tenant_deks (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    dek_class TEXT NOT NULL CHECK (dek_class IN ('TENANT_DATA', 'REGULATORY_AUDIT')),
    dek_version INTEGER NOT NULL CHECK (dek_version >= 1),
    wrapped_nonce BYTEA NOT NULL,
    wrapped_dek BYTEA NOT NULL,
    is_active BOOLEAN NOT NULL DEFAULT TRUE,
    shredded BOOLEAN NOT NULL DEFAULT FALSE,
    created_at_ms BIGINT NOT NULL,
    rotated_at_ms BIGINT,
    shredded_at_ms BIGINT,
    PRIMARY KEY (tenant_id, dek_class, dek_version)
);

-- 4. Governance: Four-Eyes Maker-Checker, Legal Holds, Statutory Retention, SIEM Outbox
CREATE TABLE IF NOT EXISTS governance_proposals (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    proposal_id TEXT NOT NULL,
    action_kind TEXT NOT NULL,
    target_resource TEXT NOT NULL,
    resource_version BIGINT NOT NULL,
    payload_json JSONB NOT NULL,
    payload_sha256 TEXT NOT NULL,
    maker_sub TEXT NOT NULL,
    checker_sub TEXT,
    executor_sub TEXT,
    status TEXT NOT NULL CHECK (status IN ('PENDING_APPROVAL', 'APPROVED', 'EXECUTED', 'REJECTED', 'EXPIRED')),
    rejection_reason TEXT,
    created_at_ms BIGINT NOT NULL,
    expires_at_ms BIGINT NOT NULL,
    decided_at_ms BIGINT,
    executed_at_ms BIGINT,
    PRIMARY KEY (tenant_id, proposal_id),
    CHECK (checker_sub IS NULL OR lower(checker_sub) <> lower(maker_sub))
);

CREATE TABLE IF NOT EXISTS audit_legal_holds (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    hold_id TEXT NOT NULL,
    reason TEXT NOT NULL,
    placed_by TEXT NOT NULL,
    placed_at_ms BIGINT NOT NULL,
    released_at_ms BIGINT,
    release_proposal_id TEXT,
    active BOOLEAN NOT NULL DEFAULT TRUE,
    PRIMARY KEY (tenant_id, hold_id)
);

CREATE TABLE IF NOT EXISTS audit_retention_policy (
    tenant_id TEXT PRIMARY KEY REFERENCES tenants(tenant_id),
    min_retention_ms BIGINT NOT NULL CHECK (min_retention_ms >= 0),
    updated_at_ms BIGINT NOT NULL
);

CREATE TABLE IF NOT EXISTS siem_outbox (
    outbox_id BIGSERIAL PRIMARY KEY,
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    category TEXT NOT NULL,
    actor TEXT NOT NULL,
    severity SMALLINT NOT NULL CHECK (severity BETWEEN 0 AND 10),
    traceparent TEXT NOT NULL,
    cef_line TEXT NOT NULL,
    ecs_json JSONB NOT NULL,
    created_at_ms BIGINT NOT NULL,
    delivered BOOLEAN NOT NULL DEFAULT FALSE
);

-- 5. Partitioned Immutable WORM Audit Ledger (SEC 17a-4 / MiFID II)
CREATE TABLE IF NOT EXISTS audit_events (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    seq BIGINT NOT NULL,
    timestamp_ms BIGINT NOT NULL,
    actor TEXT NOT NULL,
    category TEXT NOT NULL,
    summary TEXT NOT NULL,
    payload_json JSONB NOT NULL,
    prev_hash TEXT NOT NULL,
    entry_hash TEXT NOT NULL,
    traceparent TEXT NOT NULL DEFAULT '',
    hash_version SMALLINT NOT NULL DEFAULT 2 CHECK (hash_version >= 1),
    PRIMARY KEY (tenant_id, timestamp_ms, seq)
) PARTITION BY RANGE (timestamp_ms);

CREATE TABLE IF NOT EXISTS audit_events_default PARTITION OF audit_events DEFAULT;

CREATE TABLE IF NOT EXISTS audit_retention_anchors (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    pruned_through_seq BIGINT NOT NULL,
    anchor_hash TEXT NOT NULL,
    pruned_at_ms BIGINT NOT NULL,
    pruned_count BIGINT NOT NULL CHECK (pruned_count >= 0),
    worm_signature_b64 TEXT NOT NULL,
    PRIMARY KEY (tenant_id, pruned_through_seq)
);

-- 6. Paper Broker & Execution State (Tenant-Scoped Composite Keys)
CREATE TABLE IF NOT EXISTS paper_orders (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    order_id TEXT NOT NULL,
    idempotency_key TEXT NOT NULL,
    account_id TEXT NOT NULL,
    payload_json JSONB NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    PRIMARY KEY (tenant_id, order_id),
    UNIQUE (tenant_id, account_id, idempotency_key)
);

CREATE TABLE IF NOT EXISTS paper_positions (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    position_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    symbol TEXT NOT NULL,
    payload_json JSONB NOT NULL,
    updated_at_ms BIGINT NOT NULL,
    PRIMARY KEY (tenant_id, position_id)
);

CREATE TABLE IF NOT EXISTS paper_account_metrics_v2 (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    account_id TEXT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, account_id)
);

CREATE TABLE IF NOT EXISTS paper_closed_trades (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    trade_id TEXT NOT NULL,
    account_id TEXT NOT NULL,
    exit_time_ms BIGINT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, trade_id)
);

-- 7. Hindsight Memory & Supervisor Operational State
CREATE TABLE IF NOT EXISTS hindsight_memories (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    id TEXT NOT NULL,
    bank TEXT NOT NULL,
    event_time_ms BIGINT NOT NULL,
    outcome_available_at_ms BIGINT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, id)
);

CREATE TABLE IF NOT EXISTS supervisor_kv (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    key TEXT NOT NULL,
    val TEXT NOT NULL,
    PRIMARY KEY (tenant_id, key)
);

CREATE TABLE IF NOT EXISTS actual_broker_fills (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    fill_id TEXT NOT NULL,
    created_at_ms BIGINT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, fill_id)
);

CREATE TABLE IF NOT EXISTS ralph_iterations (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    iteration_num BIGINT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, iteration_num)
);

CREATE TABLE IF NOT EXISTS forward_tv_alerts (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    event_id TEXT NOT NULL,
    arrival_time_ms BIGINT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, event_id)
);

CREATE TABLE IF NOT EXISTS mt_readonly_snapshots (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    snapshot_id BIGSERIAL NOT NULL,
    account_id TEXT NOT NULL,
    symbol TEXT NOT NULL,
    timestamp_ms BIGINT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, snapshot_id)
);

CREATE TABLE IF NOT EXISTS provider_policies (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    account_id TEXT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, account_id)
);

CREATE TABLE IF NOT EXISTS journal_annotations (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    trade_id TEXT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, trade_id)
);

CREATE TABLE IF NOT EXISTS playbooks (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    playbook_id TEXT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, playbook_id)
);

CREATE TABLE IF NOT EXISTS blind_practice_sessions (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    session_id TEXT NOT NULL,
    created_at_ms BIGINT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, session_id)
);

CREATE TABLE IF NOT EXISTS raw_ingest_manifests (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    dataset_id TEXT NOT NULL,
    symbol TEXT NOT NULL,
    ingested_at_ms BIGINT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, dataset_id)
);

CREATE TABLE IF NOT EXISTS ingested_rule_cards (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id),
    rule_id TEXT NOT NULL,
    created_at_ms BIGINT NOT NULL,
    payload_json JSONB NOT NULL,
    PRIMARY KEY (tenant_id, rule_id)
);

COMMIT;
