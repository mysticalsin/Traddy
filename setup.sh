#!/usr/bin/env bash
# Reproducible local bootstrap & verification script for Traddy — Neon Swarm V8.
# Safe by default: never pushes git, never deploys to cloud, never submits live orders,
# never modifies OS accessibility permissions, and keeps incremental AI API spend at $0.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$ROOT_DIR"

echo "=== [1/5] Read-only preflight inventory ==="
./preflight.sh

echo ""
echo "=== [2/5] Checking required toolchains ==="
for req in cargo rustc node pnpm; do
  if ! command -v "$req" >/dev/null 2>&1; then
    echo "ERROR: Missing required tool '$req'. Install it and re-run ./setup.sh." >&2
    exit 1
  fi
done

echo ""
echo "=== [3/5] Installing frontend & Cloudflare MCP dependencies (frozen/local) ==="
pnpm --dir apps/workstation install --frozen-lockfile || pnpm --dir apps/workstation install
pnpm --dir services/cloudflare-mcp install --frozen-lockfile || pnpm --dir services/cloudflare-mcp install

echo ""
echo "=== [4/5] Building & verifying Rust workspace + Workstation UI + MCP Worker ==="
cargo test --workspace
pnpm --dir apps/workstation test
pnpm --dir apps/workstation build
pnpm --dir services/cloudflare-mcp test

echo ""
echo "=== [5/5] Building release supervisor binary ==="
cargo build --release --bin traddy-supervisor --bin traddy-render-bench

echo ""
echo "Setup complete! Launch paper-only workstation locally via:"
echo "  TRADDY_ROOT=\"$ROOT_DIR\" TRADDY_DATA_DIR=\"\$HOME/.traddy_private/wal\" ./target/release/traddy-supervisor"
