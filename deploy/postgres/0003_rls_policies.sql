-- Traddy Enterprise — PostgreSQL 16+ FORCE ROW LEVEL SECURITY & SEC 17a-4 WORM Triggers (0003_rls_policies.sql)
-- Guarantees fail-closed DB-level multi-tenant isolation (`SET LOCAL app.current_tenant_id = '<tid>'`)
-- so even a missing WHERE clause in application code returns ZERO cross-tenant rows.

BEGIN;

-- Fail-closed tenant context reader: returns NULL when unset or empty, matching ZERO rows!
CREATE OR REPLACE FUNCTION traddy_current_tenant_id() RETURNS TEXT
LANGUAGE sql STABLE AS $$
    SELECT NULLIF(current_setting('app.current_tenant_id', true), '');
$$;

-- Apply ENABLE + FORCE ROW LEVEL SECURITY and strict tenant isolation policy to EVERY tenant table
DO $$
DECLARE
    tbl TEXT;
    tenant_tables TEXT[] := ARRAY[
        'auth_api_keys',
        'auth_revoked_tokens',
        'kms_tenant_deks',
        'governance_proposals',
        'audit_legal_holds',
        'audit_retention_policy',
        'siem_outbox',
        'audit_events',
        'audit_events_default',
        'audit_retention_anchors',
        'paper_orders',
        'paper_positions',
        'paper_account_metrics_v2',
        'paper_closed_trades',
        'hindsight_memories',
        'supervisor_kv',
        'actual_broker_fills',
        'ralph_iterations',
        'forward_tv_alerts',
        'mt_readonly_snapshots',
        'provider_policies',
        'journal_annotations',
        'playbooks',
        'blind_practice_sessions',
        'raw_ingest_manifests',
        'ingested_rule_cards'
    ];
BEGIN
    FOREACH tbl IN ARRAY tenant_tables LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY;', tbl);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY;', tbl);
        EXECUTE format('DROP POLICY IF EXISTS tenant_isolation_%I ON %I;', tbl, tbl);
        EXECUTE format(
            'CREATE POLICY tenant_isolation_%I ON %I
             USING (tenant_id = traddy_current_tenant_id())
             WITH CHECK (tenant_id = traddy_current_tenant_id());',
            tbl, tbl
        );
    END LOOP;
END
$$;

-- Least-privilege table grants for traddy_app & traddy_compliance_ro
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA public TO traddy_app;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA public TO traddy_app;
GRANT SELECT ON ALL TABLES IN SCHEMA public TO traddy_compliance_ro;

-- SEC 17a-4(f) WORM Immutability: traddy_app can NEVER UPDATE, DELETE, or TRUNCATE audit_events!
REVOKE UPDATE, DELETE, TRUNCATE ON audit_events FROM traddy_app;
REVOKE UPDATE, DELETE, TRUNCATE ON audit_events_default FROM traddy_app;
REVOKE UPDATE, DELETE, TRUNCATE ON audit_retention_anchors FROM traddy_app;

-- Database-level WORM trigger enforcing Legal Hold & Statutory Retention Floor even against elevated maintenance roles
CREATE OR REPLACE FUNCTION traddy_enforce_audit_worm() RETURNS TRIGGER
LANGUAGE plpgsql AS $$
DECLARE
    has_hold BOOLEAN;
    min_ret_ms BIGINT;
    now_ms BIGINT;
BEGIN
    IF TG_OP = 'UPDATE' THEN
        RAISE EXCEPTION 'SEC 17a-4 WORM violation: UPDATE on audit_events is permanently forbidden';
    END IF;

    IF TG_OP = 'DELETE' THEN
        SELECT EXISTS(
            SELECT 1 FROM audit_legal_holds
            WHERE tenant_id = OLD.tenant_id AND active = TRUE
        ) INTO has_hold;

        IF has_hold THEN
            RAISE EXCEPTION 'Legal Hold violation: cannot delete audit_events for tenant % while active legal hold exists', OLD.tenant_id;
        END IF;

        SELECT COALESCE(min_retention_ms, 0)
        INTO min_ret_ms
        FROM audit_retention_policy
        WHERE tenant_id = OLD.tenant_id;

        now_ms := (EXTRACT(EPOCH FROM clock_timestamp()) * 1000)::BIGINT;
        IF (now_ms - OLD.timestamp_ms) < COALESCE(min_ret_ms, 0) THEN
            RAISE EXCEPTION 'Statutory retention floor violation for tenant %: event age %ms < min_retention %ms',
                OLD.tenant_id, (now_ms - OLD.timestamp_ms), min_ret_ms;
        END IF;
        RETURN OLD;
    END IF;
    RETURN NULL;
END;
$$;

DROP TRIGGER IF EXISTS trg_audit_events_worm_guard ON audit_events;
CREATE TRIGGER trg_audit_events_worm_guard
    BEFORE UPDATE OR DELETE ON audit_events
    FOR EACH ROW EXECUTE FUNCTION traddy_enforce_audit_worm();

-- Self-audit view: returns ANY public table having a `tenant_id` column missing ENABLE or FORCE RLS (must return 0 rows!)
CREATE OR REPLACE VIEW v_rls_coverage_violations AS
SELECT c.relname AS table_name, c.relrowsecurity AS rls_enabled, c.relforcerowsecurity AS rls_forced
FROM pg_class c
JOIN pg_namespace n ON n.oid = c.relnamespace
JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'tenant_id' AND NOT a.attisdropped
WHERE n.nspname = 'public'
  AND c.relkind IN ('r', 'p')
  AND c.relname <> 'tenants'
  AND (NOT c.relrowsecurity OR NOT c.relforcerowsecurity);

COMMIT;
