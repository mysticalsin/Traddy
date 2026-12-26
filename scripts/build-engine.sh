#!/usr/bin/env bash
# Builds Traddy's engine for the browser and puts it where the interface looks for it:
#   ui/src/api/engine/engine.wasm      for the development server and normal builds
#   ui/src/api/engine/engine.embed.js  the same, compressed and written as text, for builds with VITE_EMBED_ENGINE=1
# With --check it also builds the same code for this computer and compares the answers of the two.
set -euo pipefail
cd "$(dirname "$0")/.."

say() { printf '%s\n' "$*"; }
stop() { printf 'build-engine: %s\n' "$*" >&2; exit 1; }

command -v cargo >/dev/null 2>&1 || stop "cargo was not found. Install Rust from https://rustup.rs, then run this again."
command -v node >/dev/null 2>&1 || stop "node was not found. Install Node.js 22 or newer, then run this again."
if command -v rustup >/dev/null 2>&1 && ! rustup target list --installed | grep -q '^wasm32-unknown-unknown$'; then
  say "Adding the WebAssembly target to Rust."
  rustup target add wasm32-unknown-unknown
fi

jobs=""
if [ -n "${JOBS:-}" ]; then jobs="-j $JOBS"; fi
# shellcheck disable=SC2086 # empty means no option at all
cargo build -p traddy-wasm --lib --target wasm32-unknown-unknown --profile wasm $jobs

built="${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/wasm/traddy_wasm.wasm"
[ -f "$built" ] || stop "cargo finished, but $built is not there."

node - "$built" ui/src/api/engine <<'JS'
const { readFileSync, writeFileSync, renameSync } = require("node:fs");
const { gzipSync } = require("node:zlib");
const [, , from, to] = process.argv;
const wasm = readFileSync(from);
const gz = gzipSync(wasm, { level: 9 });
// Written beside the target and moved, so a running development server never sees half a file.
const put = (name, data) => {
  writeFileSync(`${to}/${name}.new`, data);
  renameSync(`${to}/${name}.new`, `${to}/${name}`);
};
put("engine.wasm", wasm);
put("engine.embed.js", `// Written by scripts/build-engine.sh: engine.wasm, gzipped, as base64 text.\nexport default "${gz.toString("base64")}";\n`);
const mb = (n) => `${(n / 1e6).toFixed(2)} MB`;
console.log(`engine.wasm: ${mb(wasm.length)}, ${mb(gz.length)} compressed.`);
if (wasm.length > 6e6) console.log("That is over the 6 MB we aim for. Look at what was added last.");
JS

if [ "${1:-}" = "--check" ]; then
  # shellcheck disable=SC2086
  cargo build -p traddy-wasm --example native --release $jobs
  native="$(cd "${CARGO_TARGET_DIR:-target}" && pwd)/release/examples/native"
  (cd ui && TRADDY_NATIVE="$native" npx vitest run src/api/engine)
fi
