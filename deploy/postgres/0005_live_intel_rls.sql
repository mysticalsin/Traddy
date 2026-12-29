-- Traddy / Vesper Enterprise — PostgreSQL 16+ Live Multi-Platform Intelligence & Bar Tables (0005_live_intel_rls.sql)
-- Adds 4 strictly tenant-scoped live market & macro intelligence tables with ENABLE + FORCE ROW LEVEL SECURITY
-- and composite multi-tenant B-tree indexes (bringing total FORCE RLS tenant tables to 31).

BEGIN;

CREATE TABLE IF NOT EXISTS live_news_vintages (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id) ON DELETE RESTRICT,
    event_key TEXT NOT NULL,
    vintage_time_ms BIGINT NOT NULL CHECK (vintage_time_ms >= 0),
    release_time_ms BIGINT NOT NULL CHECK (release_time_ms >= 0),
    country TEXT NOT NULL,
    title TEXT NOT NULL,
    impact TEXT NOT NULL,
    actual_raw TEXT NOT NULL DEFAULT '',
    forecast_raw TEXT NOT NULL DEFAULT '',
    previous_raw TEXT NOT NULL DEFAULT '',
    payload_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    PRIMARY KEY (tenant_id, event_key, vintage_time_ms)
);

CREATE TABLE IF NOT EXISTS live_news_headlines (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id) ON DELETE RESTRICT,
    headline_id TEXT NOT NULL,
    published_at_ms BIGINT NOT NULL CHECK (published_at_ms >= 0),
    source_id TEXT NOT NULL,
    category TEXT NOT NULL,
    title TEXT NOT NULL,
    link TEXT NOT NULL DEFAULT '',
    payload_json JSONB NOT NULL DEFAULT '{}'::jsonb,
    PRIMARY KEY (tenant_id, headline_id)
);

CREATE TABLE IF NOT EXISTS live_orderflow_levels (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id) ON DELETE RESTRICT,
    level_id TEXT NOT NULL,
    symbol TEXT NOT NULL,
    published_at_ms BIGINT NOT NULL CHECK (published_at_ms >= 0),
    kind TEXT NOT NULL,
    price TEXT NOT NULL,
    note TEXT NOT NULL DEFAULT '',
    source_url TEXT NOT NULL DEFAULT '',
    PRIMARY KEY (tenant_id, level_id)
);

CREATE TABLE IF NOT EXISTS live_market_bars (
    tenant_id TEXT NOT NULL REFERENCES tenants(tenant_id) ON DELETE RESTRICT,
    symbol TEXT NOT NULL,
    timeframe TEXT NOT NULL,
    open_time_ms BIGINT NOT NULL CHECK (open_time_ms >= 0),
    close_time_ms BIGINT NOT NULL CHECK (close_time_ms >= 0),
    open TEXT NOT NULL,
    high TEXT NOT NULL,
    low TEXT NOT NULL,
    close TEXT NOT NULL,
    volume TEXT NOT NULL DEFAULT '0',
    source TEXT NOT NULL DEFAULT 'YAHOO_PUBLIC_DELAYED',
    PRIMARY KEY (tenant_id, symbol, timeframe, open_time_ms)
);

-- Composite Multi-Tenant Covering Indexes Aligned with RLS Predicate Pushdown
CREATE INDEX IF NOT EXISTS idx_pg_live_news_vintages_tenant_release
    ON live_news_vintages (tenant_id, release_time_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_live_news_headlines_tenant_cat_pub
    ON live_news_headlines (tenant_id, category, published_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_live_news_headlines_tenant_pub
    ON live_news_headlines (tenant_id, published_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_live_orderflow_levels_tenant_sym_pub
    ON live_orderflow_levels (tenant_id, symbol, published_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_live_orderflow_levels_tenant_pub
    ON live_orderflow_levels (tenant_id, published_at_ms DESC);

CREATE INDEX IF NOT EXISTS idx_pg_live_market_bars_tenant_sym_tf_close
    ON live_market_bars (tenant_id, symbol, timeframe, close_time_ms DESC);

-- Enforce ENABLE + FORCE ROW LEVEL SECURITY and least-privilege grants across all 4 live_* tables
DO $$
DECLARE
    tbl TEXT;
    live_tables TEXT[] := ARRAY[
        'live_news_vintages',
        'live_news_headlines',
        'live_orderflow_levels',
        'live_market_bars'
    ];
BEGIN
    FOREACH tbl IN ARRAY live_tables LOOP
        EXECUTE format('ALTER TABLE %I ENABLE ROW LEVEL SECURITY;', tbl);
        EXECUTE format('ALTER TABLE %I FORCE ROW LEVEL SECURITY;', tbl);
        EXECUTE format('DROP POLICY IF EXISTS tenant_isolation_%I ON %I;', tbl, tbl);
        EXECUTE format('DROP POLICY IF EXISTS tenant_isolation_policy ON %I;', tbl);
        EXECUTE format(
            'CREATE POLICY tenant_isolation_%I ON %I
             USING (tenant_id = traddy_current_tenant_id())
             WITH CHECK (tenant_id = traddy_current_tenant_id());',
            tbl, tbl
        );
        EXECUTE format('REVOKE ALL ON %I FROM traddy_app;', tbl);
        EXECUTE format('GRANT SELECT, INSERT, UPDATE, DELETE ON %I TO traddy_app;', tbl);
        EXECUTE format('GRANT SELECT ON %I TO traddy_compliance_ro;', tbl);
    END LOOP;
END
$$;

COMMIT;
