# Traddy — Installation, Configuration, Backup & Crash Recovery Runbook

## 1. Prerequisites

- **Rust toolchain:** 1.85+ (`cargo`, `rustc`, `clippy`)
- **Node.js & pnpm:** Node 22+ and `pnpm` 9+
- **Python 3.12+** (optional, for Playwright E2E checks and preflight JSON export)
- **Optional Local Tools (auto-discovered read-only):** `duckdb`, `ollama`, `llama-cli`, `claude`, `codex`, `gemini`, `wrangler`

> **Public Repository Hygiene:** Never place private course files (`.pdf`, `.xlsx`, `.tpl`, `.ex4`, `.ex5`), SQLite `.db`/`.sqlite` WAL files, or `.env`/secret keys inside the Git working tree. Store all private WAL state outside the repo (e.g., `~/.traddy_private/wal`).

## 2. One-Command Bootstrap & Verification

```bash
chmod +x preflight.sh setup.sh
./setup.sh
```

Or run each verification gate individually:

```bash
./preflight.sh --json evidence/discovery.json
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
pnpm --dir apps/workstation test
pnpm --dir apps/workstation build
pnpm --dir services/cloudflare-mcp test
```

## 3. Configuration (`config.toml` & `config.schema.json`)

1. Copy [`config.example.toml`](../config.example.toml) to `~/.traddy_private/config.toml` (outside the public repo).
2. Review and explicitly set all `[risk]` limits (`max_position_quantity`, `max_risk_pct_per_trade`, `max_trade_loss_usd`, `max_daily_loss_pct`, `max_total_drawdown_pct`, `max_exposure_usd`, `max_leverage`, `max_quote_age_ms`, `max_spread_ticks`, `max_slippage_ticks`). Missing limits fail closed by design.
3. Resolve `NASDAQ_UNRESOLVED` in `[market].instruments` to your actual broker contract (`MNQ`, `NQ`, `NAS100`, or `QQQ`).
4. Never set `allow_automated_live_submission = true` or `topstep_remote_order_trigger = true` — the supervisor validates [`config.schema.json`](../config.schema.json) invariants at boot and aborts fail-closed on tampering.

## 4. Running Locally (Paper-Only Default)

```bash
TRADDY_ROOT="$(pwd)" \
TRADDY_DATA_DIR="$HOME/.traddy_private/wal" \
TRADDY_PORT=8787 \
./target/release/traddy-supervisor
```

### Optional Hardened Flags
- **Structured JSON Logs:** `TRADDY_LOG_FORMAT=json`
- **Scoped Loopback Bearer Auth:** Set `TRADDY_API_TOKEN` (admin read+write), `TRADDY_READONLY_TOKEN` (GET-only; POST returns HTTP `403`), and optional comma-separated `TRADDY_REVOKED_TOKENS` (returns HTTP `401`).

## 5. Encrypted AEAD WAL Backup & Restore Verification

Traddy uses **RFC 8439 ChaCha20-Poly1305 AEAD** (`TRDYENC1` header + 16-byte salt + 12-byte OS CSPRNG nonce + 16-byte Poly1305 tag + SHA-256 per-file manifest):

```bash
# Create authenticated encrypted backup of all SQLite WAL files
curl -sS -X POST http://127.0.0.1:8787/api/ops/backup \
  -H 'content-type: application/json' \
  -d '{"passphrase":"<your-strong-passphrase>"}' > ~/.traddy_private/backup_latest.json

# Independently verify decryption, Poly1305 tag, and per-file SHA-256 checksums
BACKUP_HEX="$(jq -r .backup_hex ~/.traddy_private/backup_latest.json)"
curl -sS -X POST http://127.0.0.1:8787/api/ops/restore-verify \
  -H 'content-type: application/json' \
  -d "{\"passphrase\":\"<your-strong-passphrase>\",\"backup_hex\":\"$BACKUP_HEX\"}"
```

## 6. Crash Recovery & Reconciliation Procedure

1. All critical state (paper orders/positions/cash, idempotency keys, hash-chained audit ledger, Hindsight memory records, kill switch flag, funded account policies, raw ingest manifests, journal annotations/playbooks, and reviewed draft rules) is written to **SQLite WAL** under `TRADDY_DATA_DIR`.
2. After an unexpected process crash or power loss, simply restart `traddy-supervisor` pointing at the same `TRADDY_DATA_DIR`.
3. Verify audit hash-chain integrity and broker reconciliation immediately after restart:
   - `GET /api/ops/security-status` -> verify `audit_chain_verified_entries` is non-null.
   - `POST /api/ops/reconcile` -> confirm `status: "RECONCILED_CLEAN"` and `account_locked_unknown: false`.
   - If any order ended in `Unknown` state, the affected account stays fail-closed locked until explicitly reconciled.

## 7. Native macOS Tauri v2 Desktop App & DMG (`Vesper.app` / `Vesper_0.8.0_aarch64.dmg`)

### Installing a Downloaded Unsigned CI Build (Apple Silicon macOS 14+)

CI builds of `Vesper_0.8.0_aarch64.dmg` use an ad-hoc arm64 signature (no paid Apple Developer ID / notarization). macOS Gatekeeper attaches `com.apple.quarantine` to downloaded DMGs and may block the first launch:

1. Open `Vesper_0.8.0_aarch64.dmg` and drag **Vesper** into **Applications**.
2. Verify checksum against `SHA256SUMS.txt`: `shasum -a 256 -c SHA256SUMS.txt`.
3. On first launch, either approve via **System Settings → Privacy & Security → Open Anyway**, or clear the download quarantine attribute explicitly:
   ```bash
   xattr -dr com.apple.quarantine /Applications/Vesper.app
   ```
4. If port `127.0.0.1:8787` is occupied by a non-Vesper process, Vesper fails closed and writes a diagnostic log to `~/Library/Application Support/com.vesper.workstation/wal/vesper-boot.log`.

### Building Locally on macOS (`Darwin`)

With Xcode Command Line Tools installed:

```bash
pnpm --dir apps/workstation build
npx @tauri-apps/cli@2 build --bundles app,dmg --target aarch64-apple-darwin
```

> Note: Native Apple Metal 240 Hz display-to-glass latency must be benchmarked directly on an Apple Silicon Mac connected to a 240 Hz ProMotion/external monitor; headless Linux benchmarks cover CPU LOD batching, WGSL shader structural validation, and RGBA8 software rasterization only.
