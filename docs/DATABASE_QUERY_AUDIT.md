# Traddy — Complete API Route & Database Query/Index Audit (`docs/DATABASE_QUERY_AUDIT.md`)

Exhaustive trace of **all 24 database tables** (20 SQLite WAL tables across 4 DBs + 1 ephemeral SQLite/DuckDB `bars` table + 3 Cloudflare D1 tables) and **all 77 Supervisor HTTP/WS routes + Cloudflare MCP routes**, identifying every missing index, full table scan (`SCAN`), temporary sort (`USE TEMP B-TREE`), N+1 write loop, multi-table crash-consistency gap, and cross-tenant data leak — plus the exact remediations verified by automated `EXPLAIN QUERY PLAN` gates.

---

## 1. Critical Database & Query-Plan Findings

| Sev | Finding | Locations | Root Cause & Fix |
|---|---|---|---|
| **P0** | **Full-table `audit.verify_chain()` SHA-256 scan under global Mutex on `/api/health`, `/api/ops/security-status`, and every 2s per `/ws/stream` client** | `crates/supervisor/src/lib.rs:2332,4751,6672`; `crates/audit/src/lib.rs:236` | `SCAN audit_events` + SHA-256 over 100% of rows on every liveness/WS tick. **Fix:** Maintain O(1) cached `AuditChainHeadState` (`verified_count`, `tip_seq`, `tip_hash`) updated on `init`/`append`/`prune`; serve `/api/livez`, `/api/readyz`, `/api/health`, and `/ws/stream` in O(1); expose full verify on RBAC-gated `POST /api/v1/compliance/audit/verify`. |
| **P0** | **Missing SQLite WAL PRAGMAs across all 4 DB crates** | `paper-broker:252`, `audit:68`, `memory:264`, `supervisor:125` | Only `journal_mode=WAL` was set (`synchronous=FULL` fsync per statement, `busy_timeout=0`, `foreign_keys=OFF`). **Fix:** Unified `traddy_tenancy::configure_sqlite_connection` setting `WAL`, `synchronous=NORMAL`, `busy_timeout=5000`, `foreign_keys=ON`, `temp_store=MEMORY`, `cache_size=-64000`, `wal_autocheckpoint=1000`. |
| **P0** | **Missing `tenant_id` & composite `(tenant_id, ...)` secondary indexes on 23 of 24 tables + dead `idx_hindsight_bank_time`** | All 4 SQLite DBs + `services/cloudflare-mcp/migrations/0001_mcp_schema.sql` | Startup queries ran `SCAN` + `USE TEMP B-TREE FOR ORDER BY`; `prune_retention` ran 3 full table scans (`COUNT(*)`, unindexed `WHERE timestamp_ms < ?`, `OFFSET`); `idx_hindsight_bank_time(bank, event_time_ms)` was completely unused by `ORDER BY event_time_ms ASC`. **Fix:** Add `tenant_id` + composite indexes on every table (SQLite + D1 `0002_mcp_indexes.sql` + PostgreSQL 16+ `FORCE RLS`) and enforce via automated `EXPLAIN QUERY PLAN` regression gate. |
| **P0** | **N+1 unbatched autocommit write loops & multi-table crash tears** | `supervisor:1713` (CSV import), `6354` (rule ingest), `2704` (multi-bar step); `paper-broker:811,1030,1142,1540`; `market-data:2150`; `cloudflare-mcp:1268` | 5,000-row CSV import executed 5,000 separate autocommit fsyncs holding the global lock; `close_position` ran `delete_position` + `persist_metrics_for` + `record_closed_trade` without a transaction (crash tear); MCP queue consumer ran N sequential D1 `.run()` calls. **Fix:** Wrap all multi-row/multi-table writes in `BEGIN IMMEDIATE ... COMMIT` with `prepare_cached`, and batch MCP queue D1 writes with `TRADDY_META_DB.batch()`. |
| **P0** | **Cloudflare MCP DO 4-blob KV rewrite on every request + 128 KiB crash + broken idempotency past 256 keys** | `services/cloudflare-mcp/src/index.ts:746-812,1200-1237` | Every call (including `GET /health` and 401s) rewrote 4 JSON KV blobs; `stored_records`/`idempotency_cache` exceed 128 KiB KV cap; D1 `mcp_records` never queried on cache miss. **Fix:** Short-circuit `/health` at Worker edge; migrate `SessionCoordinator` to DO SQLite (`ctx.storage.sql`); check D1 `mcp_records` on miss; stop swallowing D1 errors. |
| **P1** | **Non-portable `ORDER BY rowid ASC`, `INSERT OR REPLACE` seq churn, and hot-path O(N) RAM clones** | `supervisor:209,236,289,341,496,3063,4482,4746,4765`; `paper-broker:504,570,1202`; `market-data:846,1057,2056` | `ORDER BY rowid` fails in PostgreSQL; `INSERT OR REPLACE` on `AUTOINCREMENT` churns `seq`; `/ws/stream` cloned all bars + cloned/sorted all orders every 2s just for `.last()`/`.len()`; `post_memory_reflect` cloned/sorted all memories to `.find()` 1 ID; `run_historical_sql_query` double-encoded Parquet, spawned `duckdb --version` uncached, and allowed `WITH RECURSIVE`/`ZEROBLOB` DoS. **Fix:** Explicit `created_at_ms`/`ingested_at_ms` columns, `ON CONFLICT DO UPDATE`, O(1) `order_count()`/`get_position()`/`get_record()`/`current_bar()`, `partition_point`, `VecDeque::push_front`, `OnceLock` DuckDB probe, SQLite `progress_handler` timeout + `RECURSIVE`/`ZEROBLOB` block, and `spawn_blocking` offload. |

---

## 2. Complete Index Matrix (SQLite WAL + Cloudflare D1 + PostgreSQL 16+ RLS)

### SQLite WAL (`paper_broker.db`, `audit_ledger.db`, `hindsight_memory.db`, `supervisor_state.db`, `governance.db`)
- `paper_orders`: `idx_paper_orders_tenant_updated (tenant_id, updated_at_ms ASC)`, `idx_paper_orders_tenant_acct_updated (tenant_id, account_id, updated_at_ms DESC)`, `idx_paper_orders_tenant_idem (tenant_id, idempotency_key)`
- `paper_positions`: `idx_paper_positions_tenant_updated (tenant_id, updated_at_ms ASC)`, `idx_paper_positions_tenant_acct_sym (tenant_id, account_id, symbol)`
- `paper_account_metrics_v2`: `PRIMARY KEY (tenant_id, account_id)`
- `paper_closed_trades`: `idx_paper_closed_tenant_exit (tenant_id, exit_time_ms DESC)`, `idx_paper_closed_tenant_acct_exit (tenant_id, account_id, exit_time_ms DESC)`
- `audit_events`: `idx_audit_events_tenant_ts_seq (tenant_id, timestamp_ms, seq)`, `idx_audit_events_tenant_cat_seq (tenant_id, category, seq DESC)`, `idx_audit_events_tenant_actor_seq (tenant_id, actor, seq DESC)`
- `audit_retention_anchors`: `idx_audit_anchors_tenant_seq (tenant_id, pruned_through_seq DESC)`
- `hindsight_memories`: `idx_hindsight_tenant_event_time (tenant_id, event_time_ms ASC)`, `idx_hindsight_tenant_bank_temporal (tenant_id, bank, outcome_available_at_ms, event_time_ms DESC)`
- `supervisor_state.db`: composite `(tenant_id, ...)` indexes on `actual_broker_fills`, `forward_tv_alerts`, `mt_readonly_snapshots (tenant_id, symbol, timestamp_utc DESC)`, `provider_policies`, `journal_annotations`, `playbooks`, `blind_practice_sessions`, `raw_ingest_manifests (tenant_id, symbol, ingested_at_ms DESC)`, `ingested_rule_cards (tenant_id, created_at_ms ASC)`
- `governance.db`: indexed `maker_checker_proposals (tenant_id, state, created_at_ms DESC)`, `legal_holds (tenant_id, released_at_ms, start_ms)`, `api_keys (tenant_id, revoked_at_ms)`, `revoked_tokens (token_hash)`, `siem_outbox (tenant_id, delivered_at_ms, created_at_ms ASC)`
- Ephemeral `bars` SQLite analytics table: `BEGIN IMMEDIATE ... COMMIT` bulk insert, then post-insert `idx_bars_time (open_time_ms)` + `idx_bars_session (session)`.

### Cloudflare D1 (`services/cloudflare-mcp/migrations/0002_mcp_indexes.sql`)
- `idx_mcp_audit_tenant_status_ts (tenant_id, status, created_at_ms DESC)`
- `idx_mcp_audit_tenant_tool_ts (tenant_id, tool_name, created_at_ms DESC)`
- `idx_mcp_records_tenant_created (tenant_id, created_at_ms DESC)`
- `idx_mcp_records_tenant_kind_created (tenant_id, kind, created_at_ms DESC)`
- `idx_mcp_ingestion_tenant_ts (tenant_id, processed_at_ms DESC)`
- `idx_mcp_ingestion_tenant_status_ts (tenant_id, status, processed_at_ms DESC)`

### PostgreSQL 16+ Enterprise Multi-Tenant RLS (`deploy/postgres/`)
- Every tenant table enforces `ENABLE ROW LEVEL SECURITY` + `FORCE ROW LEVEL SECURITY` with non-superuser `traddy_app` (`NOBYPASSRLS`) and fail-closed policy `tenant_id = NULLIF(current_setting('app.current_tenant_id', true), '')::uuid`.
- `audit_events` enforces `REVOKE UPDATE, DELETE, TRUNCATE FROM traddy_app` + WORM `BEFORE UPDATE OR DELETE` trigger blocking mutation when active `legal_holds` exist or statutory retention floor has not elapsed.
