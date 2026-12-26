-- Traddy Enterprise — PostgreSQL 16+ Composite Multi-Tenant Indexes (0002_indexes_and_constraints.sql)
-- Eliminates sequential scans and external temp sorts across every tenant-scoped query path.

BEGIN;

-- Auth & KMS indexes
CREATE INDEX IF NOT EXISTS idx_pg_auth_api_keys_tenant_active
    ON auth_api_keys (tenant_id, created_at_ms DESC)
    WHERE revoked_at_ms IS NULL;

CREATE INDEX IF NOT EXISTS idx_pg_auth_revoked_exp
    ON auth_revoked_tokens (expires_at_ms);

CREATE INDEX IF NOT EXISTS idx_pg_kms_tenant_class_active
    ON kms_tenant_deks (tenant_id, dek_class, dek_version DESC)
    WHERE is_active = TRUE AND shredded = FALSE;

-- Governance, Legal Hold, SIEM indexes
CREATE INDEX IF NOT EXISTS idx_pg_gov_proposals_pending
    ON governance_proposals (tenant_id, created_at_ms DESC)
    WHERE status = 'PENDING_APPROVAL';

CREATE INDEX IF NOT EXISTS idx_pg_gov_proposals_tenant_status_created
    ON governance_proposals (tenant_id, status, created_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_legal_holds_active
    ON audit_legal_holds (tenant_id, placed_at_ms DESC)
    WHERE active = TRUE;

CREATE INDEX IF NOT EXISTS idx_pg_siem_outbox_undelivered
    ON siem_outbox (tenant_id, created_at_ms ASC)
    WHERE delivered = FALSE;

-- Audit Ledger indexes
CREATE INDEX IF NOT EXISTS idx_pg_audit_events_tenant_seq
    ON audit_events (tenant_id, seq DESC);

CREATE INDEX IF NOT EXISTS idx_pg_audit_events_tenant_cat_seq
    ON audit_events (tenant_id, category, seq DESC);

CREATE INDEX IF NOT EXISTS idx_pg_audit_events_tenant_actor_seq
    ON audit_events (tenant_id, actor, seq DESC);

-- Paper Broker indexes
CREATE INDEX IF NOT EXISTS idx_pg_paper_orders_tenant_updated
    ON paper_orders (tenant_id, updated_at_ms ASC);

CREATE INDEX IF NOT EXISTS idx_pg_paper_orders_tenant_acct_updated
    ON paper_orders (tenant_id, account_id, updated_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_paper_positions_tenant_updated
    ON paper_positions (tenant_id, updated_at_ms ASC);

CREATE INDEX IF NOT EXISTS idx_pg_paper_positions_tenant_acct_sym
    ON paper_positions (tenant_id, account_id, symbol);

CREATE INDEX IF NOT EXISTS idx_pg_paper_closed_trades_tenant_exit
    ON paper_closed_trades (tenant_id, exit_time_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_paper_closed_trades_tenant_acct_exit
    ON paper_closed_trades (tenant_id, account_id, exit_time_ms DESC);

-- Hindsight Memory indexes
CREATE INDEX IF NOT EXISTS idx_pg_hindsight_tenant_event_time
    ON hindsight_memories (tenant_id, event_time_ms ASC);

CREATE INDEX IF NOT EXISTS idx_pg_hindsight_tenant_bank_temporal
    ON hindsight_memories (tenant_id, bank, outcome_available_at_ms, event_time_ms DESC);

-- Supervisor Operational State indexes
CREATE INDEX IF NOT EXISTS idx_pg_actual_fills_tenant_created
    ON actual_broker_fills (tenant_id, created_at_ms ASC);

CREATE INDEX IF NOT EXISTS idx_pg_forward_tv_tenant_arrival
    ON forward_tv_alerts (tenant_id, arrival_time_ms ASC);

CREATE INDEX IF NOT EXISTS idx_pg_mt_snapshots_tenant_acct_sym_ts
    ON mt_readonly_snapshots (tenant_id, account_id, symbol, timestamp_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_blind_sessions_tenant_created
    ON blind_practice_sessions (tenant_id, created_at_ms ASC);

CREATE INDEX IF NOT EXISTS idx_pg_ingest_manifests_tenant_sym_ts
    ON raw_ingest_manifests (tenant_id, symbol, ingested_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_rule_cards_tenant_created
    ON ingested_rule_cards (tenant_id, created_at_ms ASC);

COMMIT;
