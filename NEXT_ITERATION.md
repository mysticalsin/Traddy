# Next Iteration Directives (`NEXT_ITERATION.md`)

Updated: `2026-12-29T05:50:00Z` · Verified Code Commit: **`df1df7a`**

**Self-Sufficient Recovery & Resume Command (Fail-Closed, Bounded Retries):**
```bash
python3 scripts/traddy_checkpoint_gate.py --mode quick --verify-claims --check-live-daemon
# Full workspace Clippy + 206-test Rust pass:
python3 scripts/traddy_checkpoint_gate.py --mode full --verify-claims --check-live-daemon
```

**Protocol §14 & §15 Independent E2E QA Remediation Verified — Local `main` (`df1df7a`):**

- **Automated Verification (`243/243` PASSED at `df1df7a`):** `206` Rust workspace tests across 18 crates (incl. `vibe_upgrade_gate` `4/4` with exhaustive live route-mount parity across all `45` OpenAPI paths / `50` ops, `/api/*` JSON 404, fail-closed `403` on live-order attempts on `POST /api/paper/order`, and `403` untrusted `Origin` guard on `traddy-mcp --transport http`; `traddy-risk` `25/25`; `perf_and_concurrency_gate` `1/1`; live PostgreSQL `16.16` `pg16_live_rls_worm_gate` `1/1` with clean-tree temp report write by default; `enterprise_identity_wave2` `1/1`; `enterprise_multitenancy_security` `5/5`; `failure_injection` `22/22`), `29` Vitest UI tests, `8` Cloudflare MCP worker tests, `0` strict Clippy warnings, `0` TypeScript errors, `18`-crate acyclic DAG (`0` violations), `6/6` Z3 SMT `PROVED_UNSAT`, **`20/20` (`100%`) Tier-1 safety mutations killed at `df1df7a`** (`61.45s`), CycloneDX 1.5 **SBOM v12** (`599` components across `Cargo.lock` + `src-tauri/Cargo.lock` + `npm`), `33/33` verified requirements in `REQUIREMENTS_MATRIX.json`, and clean-worktree `evidence/checkpoint_receipt.json` (`8/8 PASS`).
- **Live 14-Workspace Browser E2E (`evidence/browser_bench_exp019.json` — `passed: true`):** Verified across Dark `1440×900` and Light `1024×768` (`14/14` interactive checks PASS, sub-second `cold_boot_to_kpis_ms 981.86ms`, `0` console/page errors, `0 px` Dark/Light page overflow, `Draw 0.4ms · p50 0.5 · p95 3.3ms`, `95`-sample `rAF p99 16.8ms`, `workspace_nav_p50_ms 113.16ms`, `chromium_js_heap_used_mb 16.21 MB`, `/api/benchmarks 1.24ms`).
- **macOS Desktop Hardening (`src-tauri/` + `b66d80c` DMG CI + `df1df7a` fixes):** Committed `src-tauri/Cargo.lock` (`583` locked packages), race-free `WebviewWindowBuilder` creation after `/api/health` identity verification, port-8787 foreign-process hijack protection, `RunEvent::Exit` SQLite WAL checkpointing, `script-src 'self'` CSP, WKWebView-safe exports, WS auto-reconnect, MCP HTTP snippet port `9200`, and fixed macOS CI `rust-cache`.

### Remaining External Human-Gated Inputs (`BLOCKERS.md`)
1. **Missing Authorized Instructor Sources (`BLOCKER-01`):** Supply original Sami videos/PDFs, SCI originals, and Cue Banks WallStreet Academy materials locally under `/home/antigravity/.traddy_private/` (never committed to Git).
2. **2026 TradingView Confirmation (`BLOCKER-02`):** Confirm current 2026 TradingView chart colors, indicator scripts, and templates (`config/chart_profiles.json`).
3. **Apple Silicon Mac 240 Hz & Signing (`BLOCKER-03`):** Verify Apple Metal 240 Hz display-to-glass latency & Gatekeeper/Developer ID signing on Apple Silicon hardware (`docs/INSTALL_AND_RECOVERY.md` §7).
4. **Licensed Live Market Data & Demo Credentials (`BLOCKER-04`):** Import real multi-month OHLCV CSVs (`POST /api/market/import-csv`) or connect licensed feeds & authorized demo accounts.
5. **Explicit Human Authorization (`BLOCKER-06`):** Local `df1df7a` hardening commits on `main` are ready to push and trigger an updated `Vesper_0.8.0_aarch64.dmg` build once authorized; live orders remain structurally barred.
