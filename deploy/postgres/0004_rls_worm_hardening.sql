-- Traddy Enterprise — PostgreSQL 16+ Runtime RLS, SEC 17a-4 WORM Hardening & Schema Reconciliation (0004_rls_worm_hardening.sql)
-- Fixes:
--   1. SECURITY DEFINER WORM trigger (`traddy_enforce_audit_worm`) immune to RLS blindness when `app.current_tenant_id` is unset,
--      enforcing active `audit_legal_holds` (`SEC_17A4_WORM_LEGAL_HOLD_ACTIVE`) and statutory `retention_days` / `min_retention_ms`
--      floor (`SEC_17A4_WORM_RETENTION_FLOOR_UNMET`, fail-closed 2190-day / 6-year SEC 17a-4 default when unconfigured).
--   2. Pre-tenant-context API key authenticator `traddy_lookup_api_key_by_hash(TEXT)` (`SECURITY DEFINER`) under `FORCE RLS`.
--   3. `REVOKE DELETE ON tenants, kms_tenant_deks FROM traddy_app;` preventing hard deletion of tenant directory or KMS audit metadata.
--   4. Per-tenant serialized hash-chain head table `tenant_audit_heads` with `ENABLE` + `FORCE ROW LEVEL SECURITY`.
--   5. Full schema column & composite index reconciliation across all 26+ enterprise tables on PostgreSQL 16.

BEGIN;

-- 1. Reconcile schema columns & defaults across operational tables
ALTER TABLE audit_retention_policy
    ALTER COLUMN min_retention_ms SET DEFAULT 0;
ALTER TABLE audit_retention_policy
    ALTER COLUMN updated_at_ms SET DEFAULT (EXTRACT(EPOCH FROM clock_timestamp()) * 1000)::BIGINT;
ALTER TABLE audit_retention_policy
    ADD COLUMN IF NOT EXISTS retention_days INTEGER CHECK (retention_days IS NULL OR retention_days >= 0);

ALTER TABLE paper_orders
    ADD COLUMN IF NOT EXISTS symbol TEXT NOT NULL DEFAULT 'XAUUSD';
ALTER TABLE paper_orders
    ADD COLUMN IF NOT EXISTS side TEXT NOT NULL DEFAULT 'BUY';
ALTER TABLE paper_orders
    ADD COLUMN IF NOT EXISTS status TEXT NOT NULL DEFAULT 'WORKING';

ALTER TABLE actual_broker_fills
    ALTER COLUMN created_at_ms SET DEFAULT 0;
ALTER TABLE actual_broker_fills
    ADD COLUMN IF NOT EXISTS seq BIGSERIAL;
ALTER TABLE actual_broker_fills
    ADD COLUMN IF NOT EXISTS filled_at_ms BIGINT NOT NULL DEFAULT 0;

ALTER TABLE forward_tv_alerts
    ALTER COLUMN arrival_time_ms SET DEFAULT 0;
ALTER TABLE forward_tv_alerts
    ADD COLUMN IF NOT EXISTS seq BIGSERIAL;
ALTER TABLE forward_tv_alerts
    ADD COLUMN IF NOT EXISTS received_at_ms BIGINT NOT NULL DEFAULT 0;

ALTER TABLE mt_readonly_snapshots
    ALTER COLUMN account_id SET DEFAULT '';
ALTER TABLE mt_readonly_snapshots
    ALTER COLUMN symbol SET DEFAULT 'XAUUSD';
ALTER TABLE mt_readonly_snapshots
    ALTER COLUMN timestamp_ms SET DEFAULT 0;
ALTER TABLE mt_readonly_snapshots
    ADD COLUMN IF NOT EXISTS seq BIGSERIAL;
ALTER TABLE mt_readonly_snapshots
    ADD COLUMN IF NOT EXISTS captured_at_ms BIGINT NOT NULL DEFAULT 0;

ALTER TABLE journal_annotations
    ADD COLUMN IF NOT EXISTS updated_at_ms BIGINT NOT NULL DEFAULT 0;

ALTER TABLE playbooks
    ADD COLUMN IF NOT EXISTS updated_at_ms BIGINT NOT NULL DEFAULT 0;

ALTER TABLE blind_practice_sessions
    ALTER COLUMN created_at_ms SET DEFAULT 0;
ALTER TABLE blind_practice_sessions
    ADD COLUMN IF NOT EXISTS seq BIGSERIAL;
ALTER TABLE blind_practice_sessions
    ADD COLUMN IF NOT EXISTS completed_at_ms BIGINT NOT NULL DEFAULT 0;

ALTER TABLE raw_ingest_manifests
    ALTER COLUMN symbol SET DEFAULT 'UNKNOWN';
ALTER TABLE raw_ingest_manifests
    ALTER COLUMN ingested_at_ms SET DEFAULT 0;

ALTER TABLE ingested_rule_cards
    ALTER COLUMN created_at_ms SET DEFAULT 0;

-- 2. Serialized Per-Tenant Hash-Chain Head State (`FOR UPDATE` concurrency control)
CREATE TABLE IF NOT EXISTS tenant_audit_heads (
    tenant_id TEXT PRIMARY KEY REFERENCES tenants(tenant_id) ON DELETE RESTRICT,
    last_seq BIGINT NOT NULL CHECK (last_seq >= 0),
    last_hash TEXT NOT NULL,
    updated_at_ms BIGINT NOT NULL CHECK (updated_at_ms >= 0)
);

ALTER TABLE tenant_audit_heads ENABLE ROW LEVEL SECURITY;
ALTER TABLE tenant_audit_heads FORCE ROW LEVEL SECURITY;

DROP POLICY IF EXISTS tenant_isolation_tenant_audit_heads ON tenant_audit_heads;
DROP POLICY IF EXISTS tenant_isolation_policy ON tenant_audit_heads;
CREATE POLICY tenant_isolation_policy ON tenant_audit_heads
    USING (tenant_id = traddy_current_tenant_id())
    WITH CHECK (tenant_id = traddy_current_tenant_id());

REVOKE ALL ON tenant_audit_heads FROM traddy_app;
GRANT SELECT, INSERT, UPDATE ON tenant_audit_heads TO traddy_app;
GRANT SELECT ON tenant_audit_heads TO traddy_compliance_ro;

-- 3. Hardened SEC 17a-4(f) WORM Trigger (`SECURITY DEFINER` prevents RLS blindness when `app.current_tenant_id` is unset)
CREATE OR REPLACE FUNCTION traddy_enforce_audit_worm() RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
DECLARE
    has_hold BOOLEAN;
    pol_min_ms BIGINT;
    pol_days INTEGER;
    effective_floor_ms BIGINT;
    now_ms BIGINT;
    age_ms BIGINT;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        RAISE EXCEPTION 'SEC_17A4_WORM_IMMUTABLE: UPDATE on audit_events is permanently forbidden (tenant=%, seq=%)',
            OLD.tenant_id, OLD.seq;
    END IF;

    IF TG_OP = 'DELETE' THEN
        SELECT EXISTS(
            SELECT 1
            FROM public.audit_legal_holds
            WHERE tenant_id = OLD.tenant_id
              AND active = TRUE
        ) INTO has_hold;

        IF has_hold THEN
            RAISE EXCEPTION 'SEC_17A4_WORM_LEGAL_HOLD_ACTIVE: cannot delete audit_events for tenant % while active legal hold exists',
                OLD.tenant_id;
        END IF;

        SELECT min_retention_ms, retention_days
        INTO pol_min_ms, pol_days
        FROM public.audit_retention_policy
        WHERE tenant_id = OLD.tenant_id;

        IF NOT FOUND THEN
            -- Fail-closed SEC 17a-4(b)(4) 6-year statutory retention floor (2190 days) when no custom policy row exists
            effective_floor_ms := 2190::BIGINT * 86400000::BIGINT;
        ELSE
            effective_floor_ms := GREATEST(
                COALESCE(pol_min_ms, 0),
                COALESCE(pol_days, 0)::BIGINT * 86400000::BIGINT
            );
        END IF;

        now_ms := (EXTRACT(EPOCH FROM clock_timestamp()) * 1000)::BIGINT;
        age_ms := now_ms - OLD.timestamp_ms;
        IF age_ms < effective_floor_ms THEN
            RAISE EXCEPTION 'SEC_17A4_WORM_RETENTION_FLOOR_UNMET: tenant % event seq % age %ms < statutory retention floor %ms',
                OLD.tenant_id, OLD.seq, age_ms, effective_floor_ms;
        END IF;

        RETURN OLD;
    END IF;

    RETURN NULL;
END;
$$;

CREATE OR REPLACE FUNCTION traddy_forbid_audit_truncate() RETURNS TRIGGER
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
BEGIN
    RAISE EXCEPTION 'SEC_17A4_WORM_TRUNCATE_FORBIDDEN: TRUNCATE on audit_events is permanently forbidden';
END;
$$;

DROP TRIGGER IF EXISTS trg_audit_events_worm_guard ON audit_events;
CREATE TRIGGER trg_audit_events_worm_guard
    BEFORE UPDATE OR DELETE ON audit_events
    FOR EACH ROW EXECUTE FUNCTION traddy_enforce_audit_worm();

DROP TRIGGER IF EXISTS trg_audit_events_forbid_truncate ON audit_events;
CREATE TRIGGER trg_audit_events_forbid_truncate
    BEFORE TRUNCATE ON audit_events
    FOR EACH STATEMENT EXECUTE FUNCTION traddy_forbid_audit_truncate();

DROP TRIGGER IF EXISTS trg_audit_events_default_forbid_truncate ON audit_events_default;
CREATE TRIGGER trg_audit_events_default_forbid_truncate
    BEFORE TRUNCATE ON audit_events_default
    FOR EACH STATEMENT EXECUTE FUNCTION traddy_forbid_audit_truncate();

-- 4. Pre-Context API Key Hash Lookup under `FORCE ROW LEVEL SECURITY`
CREATE OR REPLACE FUNCTION traddy_lookup_api_key_by_hash(p_secret_hash TEXT)
RETURNS SETOF public.auth_api_keys
LANGUAGE sql
STABLE
SECURITY DEFINER
SET search_path = public, pg_temp
AS $$
    SELECT *
    FROM public.auth_api_keys
    WHERE p_secret_hash IS NOT NULL
      AND p_secret_hash <> ''
      AND secret_hash = p_secret_hash
    LIMIT 1;
$$;

REVOKE ALL ON FUNCTION traddy_lookup_api_key_by_hash(TEXT) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION traddy_lookup_api_key_by_hash(TEXT) TO traddy_app;

-- 5. Least-Privilege Hard-Delete Revocations on Root Tenant Directory & KMS DEK Metadata
REVOKE DELETE ON tenants, kms_tenant_deks FROM traddy_app;
REVOKE TRUNCATE ON tenants, kms_tenant_deks FROM traddy_app;
REVOKE UPDATE, DELETE, TRUNCATE ON audit_events, audit_events_default, audit_retention_anchors FROM traddy_app;

-- 6. Composite Multi-Tenant Covering Indexes Aligned with RLS Predicate Pushdown (`tenant_id = traddy_current_tenant_id()`)
CREATE INDEX IF NOT EXISTS idx_pg_tenants_state_updated
    ON tenants (state, updated_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_auth_api_keys_tenant_created
    ON auth_api_keys (tenant_id, created_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_auth_revoked_tenant_revoked
    ON auth_revoked_tokens (tenant_id, revoked_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_auth_revoked_tenant_exp
    ON auth_revoked_tokens (tenant_id, expires_at_ms);

CREATE INDEX IF NOT EXISTS idx_pg_gov_proposals_tenant_created
    ON governance_proposals (tenant_id, created_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_legal_holds_tenant_active_placed
    ON audit_legal_holds (tenant_id, active, placed_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_siem_outbox_tenant_created
    ON siem_outbox (tenant_id, created_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_audit_events_tenant_ts_desc
    ON audit_events (tenant_id, timestamp_ms DESC, seq DESC);

CREATE INDEX IF NOT EXISTS idx_pg_paper_orders_tenant_updated_desc
    ON paper_orders (tenant_id, updated_at_ms DESC)
    INCLUDE (order_id, symbol, status);

CREATE INDEX IF NOT EXISTS idx_pg_paper_orders_tenant_sym_status_updated
    ON paper_orders (tenant_id, symbol, status, updated_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_hindsight_tenant_bank_outcome_desc
    ON hindsight_memories (tenant_id, bank, outcome_available_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_actual_fills_tenant_seq
    ON actual_broker_fills (tenant_id, seq ASC);

CREATE INDEX IF NOT EXISTS idx_pg_forward_tv_tenant_seq
    ON forward_tv_alerts (tenant_id, seq ASC);

CREATE INDEX IF NOT EXISTS idx_pg_mt_snapshots_tenant_seq
    ON mt_readonly_snapshots (tenant_id, seq ASC);

CREATE INDEX IF NOT EXISTS idx_pg_mt_snapshots_tenant_acct_seq_desc
    ON mt_readonly_snapshots (tenant_id, account_id, seq DESC);

CREATE INDEX IF NOT EXISTS idx_pg_blind_sessions_tenant_seq
    ON blind_practice_sessions (tenant_id, seq ASC);

CREATE INDEX IF NOT EXISTS idx_pg_journal_annotations_tenant_updated
    ON journal_annotations (tenant_id, updated_at_ms DESC);

-- Ensure sequences created by BIGSERIAL reconciliation columns are usable by `traddy_app`
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO traddy_app;

COMMIT;
