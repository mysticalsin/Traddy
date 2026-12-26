#!/usr/bin/env bash
# Starts Traddy: builds what changed, runs the local server and opens the browser.
# Usage: scripts/start.sh [options for "traddy serve", for example --port 4871 or --data DIR]
# Works with the bash 3.2 that comes with macOS. Installs no programs.
set -eu
cd "$(dirname "$0")/.."

say() { printf '%s\n' "$*"; }
have() { command -v "$1" >/dev/null 2>&1; }

mac=no
[ "$(uname -s)" = Darwin ] && mac=yes

# Rust and Node are often installed for this user only, in places a new terminal may not know yet.
for d in "$HOME/.cargo/bin" /opt/homebrew/bin /usr/local/bin; do
  case ":$PATH:" in *":$d:"*) ;; *) [ -d "$d" ] && PATH="$PATH:$d" ;; esac
done

missing=0
need() { # name, how to get it
  [ "$missing" = 0 ] && say "Traddy needs a few free tools that are not on this computer yet:" && say ""
  missing=1
  say "  $1"
  say "      $2"
}

if ! have cargo; then
  need "Rust" "Install it from https://rustup.rs, then open a new terminal."
elif v=$(cargo --version | sed 's/^cargo 1\.\([0-9]*\).*/\1/') && [ "$v" -lt 90 ] 2>/dev/null; then
  need "Rust 1.90 or newer (this is 1.$v)" "Run: rustup update"
fi
if ! have node || ! have npm; then
  need "Node.js 22 or newer" "Install it from https://nodejs.org, then open a new terminal."
elif v=$(node --version | sed 's/^v\([0-9]*\).*/\1/') && [ "$v" -lt 22 ] 2>/dev/null; then
  need "Node.js 22 or newer (this is $v)" "Install the current version from https://nodejs.org."
fi
# On a Mac, "cc" exists even without the tools and only opens a dialog, so the tools themselves are looked for.
if [ "$mac" = yes ]; then
  xcode-select -p >/dev/null 2>&1 || need "Apple's command line tools" "Run: xcode-select --install"
elif ! have cc; then
  need "A C compiler" "On Debian or Ubuntu run: sudo apt install build-essential. On Fedora: sudo dnf install gcc"
fi
if [ "$missing" = 1 ]; then
  say ""
  say "Nothing was installed or changed. Get the tools above, then run scripts/start.sh again."
  exit 1
fi

# True when $1 is missing or something in the other arguments is newer.
older() {
  target=$1
  shift
  [ -e "$target" ] || return 0
  for p in "$@"; do
    [ -e "$p" ] || continue
    [ -z "$(find "$p" -newer "$target" -type f -print 2>/dev/null | head -n 1)" ] || return 0
  done
  return 1
}

if older ui/node_modules/.package-lock.json ui/package-lock.json; then
  say "Fetching the interface's libraries into this folder..."
  (cd ui && npm ci --no-audit --no-fund --loglevel=error)
  touch ui/node_modules/.package-lock.json
fi

# The pages can also carry their own copy of the engine, for use without this server. It is optional here, needs
# one more part of Rust, and is left out when that part is not installed.
engine=ui/src/api/engine/engine.wasm
if [ -f scripts/build-engine.sh ] && rustc --print target-libdir --target wasm32-unknown-unknown 2>/dev/null | { read -r d && [ -d "$d" ]; }; then
  # shellcheck disable=SC2046 # folder names here have no spaces
  if older "$engine" Cargo.lock $(ls -d crates/* | grep -v /server); then
    say "Building the engine for the pages..."
    bash scripts/build-engine.sh || say "That did not work. Traddy does not need it to run on this computer, so this goes on."
  fi
fi

if older ui/dist/index.html ui/src ui/public ui/index.html ui/package-lock.json ui/vite.config.ts ui/tsconfig.json; then
  say "Building the interface..."
  # Built beside the old one, so a failed build never leaves half an interface.
  (cd ui && npx vite build --logLevel warn --outDir dist.new --emptyOutDir)
  rm -rf ui/dist
  mv ui/dist.new ui/dist
fi

bin=${CARGO_TARGET_DIR:-target}/release/traddy
if older "$bin" crates Cargo.toml Cargo.lock ui/dist; then
  say "Building Traddy. The first time takes a few minutes..."
  cargo build --release --locked --quiet -p traddy
  touch "$bin"
fi

exec "$bin" serve --open ${1+"$@"}
