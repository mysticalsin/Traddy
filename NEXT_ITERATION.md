# Next Iteration Directives (`NEXT_ITERATION.md`)

**Wave 18A Verification Gate Passed — Ready for Wave 18B Section 14 Pass 4 Independent Final Audits:** All Waves 11–17 institutional gap closures have been implemented and verified across **123/123** automated tests (`98/98` Rust across 15 crates: `77` unit + `21` failure-injection integration tests, `19/19` behavioral Vitest, `6/6` Cloudflare MCP), `0` strict Clippy warnings, `0` `tsc` errors, SBOM v6 (**268** compiled components), WGSL instanced candlestick shader validation (`32B` layout parity), fresh `BENCHMARKS.json`, and dual-theme Playwright E2E (`EXP-019` / `EXP-020`: `passed: true` across both Dark `1440×900` and Light `1024×768` with `0` console/page errors, `0` horizontal overflow, and `6/6` Wave 17 interactive checks PASS).

Running `target/release/traddy_ralph --root . --max-iters 3 --out evidence/ralph_orchestrator_report.json` confirms Protocol §12 Anti-Stagnation halts cleanly at Iteration #2 (`HALTED_EXTERNAL_BLOCKERS_ONLY`).

### Active Gate (Wave 18B)
- Launch fresh independent Section 14 Pass 4 Code/Security/Quant/Perf Auditor AND Visual/Interactive Browser QA Auditor against commit HEAD and live `http://127.0.0.1:8787`, remediate any findings, and record final `PASS` (0/0/0/0) sign-off in `evidence/QA_AUDIT_REPORT.md`.

### External Human-Gated Blockers (`BLOCKERS.md`)
1. **Missing Authorized Instructor Sources:** Supply original Sami course videos/PDFs, SCI course originals, and Cue Banks WallStreet Academy materials locally (under `/home/antigravity/.traddy_private/`, NEVER committed to public Git) or ingest via Course Library's dual-reviewer local study workflow.
2. **2026 TradingView Confirmation:** Confirm current 2026 TradingView chart colors, indicator scripts, and templates to upgrade the provisional Sep 2021 Drive markup + 13 Fib recovery (`config/chart_profiles.json`).
3. **Real Multi-Month Historical OHLCV CSVs / Licensed Live Feeds:** Import real exported TradingView or MT4/MT5 OHLCV CSV files in **`Market State`** (`POST /api/market/import-csv`) or connect licensed historical market-data feeds to evaluate strategies on multi-month real bars (`n >= 30` trades per regime).
4. **Apple Silicon Mac 240 Hz Verification:** On target Apple Silicon macOS hardware with a 240 Hz display, run `./setup.sh`, `cargo run --release --bin traddy-render-bench`, and `cargo tauri build --target aarch64-apple-darwin` (`docs/INSTALL_AND_RECOVERY.md`).
5. **Explicit Authorization (Optional):** Authorize pushing the local commits on `main` to `mysticalsin/Traddy` on GitHub or deploying `services/cloudflare-mcp` (`wrangler deploy`) when ready.
