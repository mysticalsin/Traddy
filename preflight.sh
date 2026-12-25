#!/usr/bin/env bash
# Read-only hardware, OS, and CLI preflight inventory for Neon Swarm V8 (macOS & Linux).
# Performs zero installs, zero credential extraction, and zero trades.
# Usage:
#   ./preflight.sh                  # Human-readable terminal summary
#   ./preflight.sh --json           # Print machine-readable discovery JSON to stdout
#   ./preflight.sh --json out.json  # Write machine-readable discovery JSON to out.json
set -euo pipefail

JSON_MODE=0
JSON_OUT=""
if [[ "${1:-}" == "--json" ]]; then
  JSON_MODE=1
  JSON_OUT="${2:-}"
fi

OS_NAME="$(uname -s)"
OS_REL="$(uname -r)"
ARCH="$(uname -m)"
CPU_CORES="$(nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 1)"

if [[ "$OS_NAME" == "Darwin" ]]; then
  RAM_GB="$(( $(sysctl -n hw.memsize) / 1073741824 ))"
  GPU_INFO="$(system_profiler SPDisplaysDataType 2>/dev/null | grep -E 'Chipset|Resolution|Refresh' | tr '\n' '; ' || echo 'macOS display probe unavailable')"
  DISPLAY_240HZ_NOTE="macOS host detected — inspect Refresh rate above for native 240Hz Metal verification."
else
  RAM_GB="$(awk '/MemTotal/ { printf "%.1f", $2/1048576 }' /proc/meminfo 2>/dev/null || echo '0')"
  GPU_INFO="$(lspci 2>/dev/null | grep -iE 'vga|3d|nvidia|amd|metal' | head -n 2 | tr '\n' '; ' || echo 'Headless Linux VM (no physical GPU/240Hz monitor)')"
  [[ -z "${GPU_INFO// }" ]] && GPU_INFO="Headless Linux VM (no physical GPU/240Hz monitor)"
  DISPLAY_240HZ_NOTE="Not macOS — native Metal 240Hz display-to-glass verification requires target Apple Silicon Mac."
fi
DISK_FREE_GB="$(df -BG "$HOME" 2>/dev/null | awk 'NR==2 { gsub(/G/, "", $4); print $4 }' || echo 'unknown')"

CMDS=(git cargo rustc go node pnpm python3 duckdb sqlite3 claude codex gemini ollama llama-cli wrangler)

if [[ "$JSON_MODE" -eq 0 ]]; then
  echo "=== NEON SWARM V8 READ-ONLY PREFLIGHT INVENTORY ==="
  echo "OS:       $OS_NAME $OS_REL ($ARCH)"
  echo "CPU:      $CPU_CORES cores"
  echo "RAM:      ${RAM_GB} GiB"
  echo "DiskFree: ${DISK_FREE_GB} GiB ($HOME)"
  echo "GPU:      $GPU_INFO"
  echo "Note:     $DISPLAY_240HZ_NOTE"
  echo ""
  echo "=== TOOLCHAIN & AI CLI DISCOVERY (READ-ONLY) ==="
  for cmd in "${CMDS[@]}"; do
    if command -v "$cmd" >/dev/null 2>&1; then
      p="$(command -v "$cmd")"
      ver="$("$cmd" --version 2>/dev/null | head -n 1 | tr -d '\r' || echo 'version-unknown')"
      printf "  [FOUND]     %-12s -> %-32s (%s)\n" "$cmd" "$p" "$ver"
    else
      printf "  [MISSING]   %-12s\n" "$cmd"
    fi
  done
  echo ""
  echo "Read-only inventory complete. No installs, permissions, or trades performed."
  exit 0
fi

python3 - "$OS_NAME" "$OS_REL" "$ARCH" "$CPU_CORES" "$RAM_GB" "$DISK_FREE_GB" "$GPU_INFO" "$DISPLAY_240HZ_NOTE" "$JSON_OUT" "${CMDS[@]}" <<'PYEOF'
import json, shutil, subprocess, sys, datetime

os_name, os_rel, arch, cores, ram_gb, disk_gb, gpu_info, note, out_path = sys.argv[1:10]
cmds = sys.argv[10:]

tools = {}
for c in cmds:
    path = shutil.which(c)
    if path:
        try:
            ver = subprocess.check_output([c, "--version"], stderr=subprocess.STDOUT, timeout=3, text=True).splitlines()[0].strip()
        except Exception:
            ver = "detected"
        tools[c] = {"found": True, "path": path, "version": ver}
    else:
        tools[c] = {"found": False, "path": None, "version": None}

payload = {
    "schema_version": "2.0.0",
    "generated_at_utc": datetime.datetime.now(datetime.timezone.utc).isoformat(),
    "host": {
        "os": os_name,
        "release": os_rel,
        "arch": arch,
        "cpu_cores": int(cores) if cores.isdigit() else cores,
        "ram_gib": ram_gb,
        "home_disk_free_gib": disk_gb,
        "gpu_display": gpu_info.strip(),
        "metal_240hz_note": note,
    },
    "toolchains_and_clis": tools,
    "upstream_pinned_commits": {
        "promptadvisers/hover": "cfbc3a775b2f",
        "hindsightai/hindsight": "fc7ea87f381d",
        "NVIDIA/NOCA": "0807956d52a0",
        "conda/rattler": "58c76cae6b07",
    },
    "policy": {
        "read_only_probe": True,
        "credentials_extracted": False,
        "default_incremental_api_budget_usd": 0.0,
    },
}

out_str = json.dumps(payload, indent=2) + "\n"
if out_path:
    with open(out_path, "w", encoding="utf-8") as f:
        f.write(out_str)
    print(f"Wrote discovery inventory to {out_path}")
else:
    print(out_str)
PYEOF
