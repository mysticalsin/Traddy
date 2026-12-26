#!/usr/bin/env bash
# Builds Traddy the way a trader's computer does, starts it in an empty folder and checks that it answers.
set -euo pipefail
cd "$(dirname "$0")/.."

scripts/build-engine.sh
(cd ui && npm ci --no-audit --no-fund && npm run build)
cargo build --release --locked -p traddy

data=$(mktemp -d)
port=${PORT:-4899}
./target/release/traddy serve --port "$port" --data "$data" &
server=$!
trap 'kill "$server" 2>/dev/null || true; rm -rf "$data"' EXIT

ask() {
  curl -sS --fail -H 'content-type: application/json' -H 'x-traddy: 1' -d "{\"method\":\"$1\",\"params\":${2:-{\}}}" "http://127.0.0.1:$port/api/rpc"
}
want() { # want <what it proves> <text that must be in the answer> <answer>
  case "$3" in
    *"$2"*) echo "ok    $1" ;;
    *) echo "FAIL  $1"; printf '%s\n' "$3" | head -c 600; exit 1 ;;
  esac
}

for _ in $(seq 1 50); do curl -s "http://127.0.0.1:$port/api/health" >/dev/null && break; sleep 0.2; done

want "the page is served" "<title>" "$(curl -sS "http://127.0.0.1:$port/")"
want "it is paper only" '"mode":"paper"' "$(ask system.status)"
want "sample markets load" '"ok":true' "$(ask system.load_sample)"
want "they are labelled synthetic" '"synthetic"' "$(ask data.list)"
want "every market gets a decision" '"decision"' "$(ask market.watch)"
want "the audit log is intact" '"ok":true,"checked"' "$(ask system.verify_audit)"
uname -a
