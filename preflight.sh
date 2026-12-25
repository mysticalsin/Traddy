#!/usr/bin/env bash
# Read-only hardware, OS, and CLI preflight inventory for Neon Swarm V8 (macOS & Linux).
# Performs zero installs, zero credential extraction, and zero trades.
set -euo pipefail

echo "=== NEON SWARM V8 READ-ONLY PREFLIGHT INVENTORY ==="
echo "OS:       $(uname -s) $(uname -r)"
echo "Arch:     $(uname -m)"
if [[ "$(uname -s)" == "Darwin" ]]; then
  sw_vers
  echo "RAM:      $(( $(sysctl -n hw.memsize) / 1073741824 )) GiB"
  echo "Displays: $(system_profiler SPDisplaysDataType 2>/dev/null | grep -E 'Resolution|Refresh|Chipset' || true)"
else
  echo "Note:     Not macOS — native Metal 240Hz display verification requires target Apple Silicon Mac."
  free -h | head -n 2
fi
df -h "$HOME" | tail -n 1

echo ""
echo "=== TOOLCHAIN & AI CLI DISCOVERY (READ-ONLY) ==="
for cmd in git cargo rustc go node pnpm python3 duckdb sqlite3 claude codex gemini ollama llama-cli wrangler; do
  if command -v "$cmd" >/dev/null 2>&1; then
    printf "  [FOUND]     %-12s -> %s\n" "$cmd" "$(command -v "$cmd")"
  else
    printf "  [MISSING]   %-12s\n" "$cmd"
  fi
done

echo ""
echo "Read-only inventory complete. No installs, permissions, or trades performed."
