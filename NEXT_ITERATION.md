# Next Iteration Directives (`NEXT_ITERATION.md`)

Updated: `2026-12-29T04:49:00Z` · Verified Code Commit: **`f8c9c25`**

**Self-Sufficient Recovery & Resume Command (Fail-Closed, Bounded Retries):**
```bash
python3 scripts/traddy_checkpoint_gate.py --mode quick --verify-claims --check-live-daemon
# Full workspace Clippy + 206-test Rust pass:
python3 scripts/traddy_checkpoint_gate.py --mode full --verify-claims --check-live-daemon
```

**Protocol §14 & §15 Independent Completion Gate SATISFIED — Stop Condition: `HALT_CLEAN_EXTERNAL_HUMAN_BLOCKERS_ONLY`:**

- **Automated Verification (`241/241` PASSED at `f8c9c25`):** `206` Rust workspace tests across 18 crates (incl. `vibe_upgrade_gate` `4/4` with bit-for-bit `docs/openapi.json == GET /api/openapi.json` parity, `traddy-risk` `25/25` incl. Brinson–Fachler/Carino & Value-Only Rebalance, `perf_and_concurrency_gate` `1/1`, live PostgreSQL `16.16` `pg16_live_rls_worm_gate` `1/1`, `enterprise_identity_wave2` `1/1`, `enterprise_multitenancy_security` `5/5`, `failure_injection` `22/22`), `27` Vitest UI tests (incl. OWASP CSV formula-injection neutralization), `8` Cloudflare MCP worker tests, `0` strict Clippy warnings, `0` TypeScript errors, `18`-crate acyclic DAG (`0` violations), `6/6` Z3 SMT `PROVED_UNSAT`, **`20/20` (`100%`) Tier-1 safety mutations killed** (`68.8s`), CycloneDX 1.5 **SBOM v11** (`363` components), `33/33` verified requirements in `REQUIREMENTS_MATRIX.json`, and native `./target/release/traddy-mcp` (**26 tools** advertised on stdio & HTTP `/mcp`, live orders structurally barred `-32601`).
- **Live 14-Workspace Browser E2E (`evidence/browser_bench_exp019.json` — `passed: true`):** Verified across Dark `1440×900` and Light `1024×768` (`14/14` interactive checks PASS incl. Brinson–Fachler & Carino `Residual 0.0000%`, `VALUE-ONLY PROPOSAL · ZERO ORDERS` `executes_orders=false`, Backtest `Export Fills CSV`, and `26 Tools` Local MCP Hub; `0` console/page errors, `0 px` Dark/Light page overflow, `Draw 0.4ms · p50 0.4 · p95 2.1ms`, `rAF p99 16.8ms`, `workspace_nav_p50_ms 85.69ms`, `chromium_js_heap_used_mb 13.63 MB`).
- **Live Subagent & Worktree Reconciliation (`AGENT_ASSIGNMENTS.json`):** Single clean Git worktree on local `main` (ahead of `origin/main` pending explicit push approval); `0` running subagents; live paper-only release supervisor daemon running on `127.0.0.1:8787` (`/api/livez` `200`, `/api/readyz` `200`, `/api/health` `HEALTHY_PAPER_ONLY`, `allow_live_proposals=false`, `allow_automated_live_submission=false`).

### Remaining External Human-Gated Inputs (`BLOCKERS.md`)
1. **Missing Authorized Instructor Sources (`BLOCKER-01`):** Supply original Sami videos/PDFs, SCI originals, and Cue Banks WallStreet Academy materials locally under `/home/antigravity/.traddy_private/` (never committed to Git).
2. **2026 TradingView Confirmation (`BLOCKER-02`):** Confirm current 2026 TradingView chart colors, indicator scripts, and templates (`config/chart_profiles.json`).
3. **Apple Silicon Mac 240 Hz Verification (`BLOCKER-03`):** On target Apple Silicon macOS with a 240 Hz display, run `./setup.sh`, `cargo run --release --bin traddy-render-bench`, and `cargo tauri build --target aarch64-apple-darwin`.
4. **Licensed Live Market Data & Demo Credentials (`BLOCKER-04`):** Import real multi-month OHLCV CSVs (`POST /api/market/import-csv`) or connect licensed feeds & authorized demo accounts.
5. **Explicit Human Authorization (`BLOCKER-06`):** Local commits on `main` are ready for review. No `git push`, branch merge, production deployment, paid API spend (`$0.00` default), permission change, or real-money order submission has been performed since `50ea996`. Minimal reviewable next step: review local commits (`f8c9c25` + receipts commit) and authorize any `git push` or external inputs.
