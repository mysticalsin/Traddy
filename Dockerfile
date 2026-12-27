# syntax=docker/dockerfile:1.7
# =============================================================================
# Traddy Enterprise — 5-Stage BuildKit Layer-Cached Multi-Stage Dockerfile
# =============================================================================
# Cache invalidation guarantees:
#   - Stage 1 (ui-deps):      Invalidated ONLY when apps/workstation/package.json or pnpm-lock.yaml changes.
#   - Stage 2 (ui-builder):   Invalidated ONLY when apps/workstation/ source changes (isolated from Rust).
#   - Stage 3 (rust-deps):    Invalidated ONLY when Cargo.toml, Cargo.lock, or crates/*/Cargo.toml changes.
#   - Stage 4 (rust-builder): Recompiles ONLY workspace crates when crates/**/*.rs changes.
#   - Stage 5 (runtime):      Distroless non-root (UID 65532), zero shell, native binary HEALTHCHECK.
# =============================================================================

# --- Stage 1: Frontend dependency installation (cached by pnpm-lock.yaml) ---
FROM node:22-slim AS ui-deps
WORKDIR /ui
RUN corepack enable && corepack prepare pnpm@9.15.4 --activate
COPY apps/workstation/package.json apps/workstation/pnpm-lock.yaml ./
RUN --mount=type=cache,id=traddy-pnpm-store,target=/root/.local/share/pnpm/store \
    pnpm install --frozen-lockfile --prefer-offline

# --- Stage 2: Frontend production bundle (isolated from Rust source edits) ---
FROM ui-deps AS ui-builder
COPY apps/workstation/tsconfig.json apps/workstation/vite.config.ts apps/workstation/index.html ./
COPY apps/workstation/src ./src
RUN pnpm build

# --- Stage 3: Rust third-party dependency compilation (cached by Cargo.lock) ---
FROM rust:1-bookworm AS rust-deps
WORKDIR /app

COPY Cargo.toml Cargo.lock ./
COPY crates/domain/Cargo.toml crates/domain/Cargo.toml
COPY crates/tenancy/Cargo.toml crates/tenancy/Cargo.toml
COPY crates/market-data/Cargo.toml crates/market-data/Cargo.toml
COPY crates/indicators/Cargo.toml crates/indicators/Cargo.toml
COPY crates/strategy/Cargo.toml crates/strategy/Cargo.toml
COPY crates/risk/Cargo.toml crates/risk/Cargo.toml
COPY crates/replay/Cargo.toml crates/replay/Cargo.toml
COPY crates/paper-broker/Cargo.toml crates/paper-broker/Cargo.toml
COPY crates/memory/Cargo.toml crates/memory/Cargo.toml
COPY crates/inference/Cargo.toml crates/inference/Cargo.toml
COPY crates/observation/Cargo.toml crates/observation/Cargo.toml
COPY crates/adapter/Cargo.toml crates/adapter/Cargo.toml
COPY crates/audit/Cargo.toml crates/audit/Cargo.toml
COPY crates/governance/Cargo.toml crates/governance/Cargo.toml
COPY crates/supervisor/Cargo.toml crates/supervisor/Cargo.toml
COPY crates/render-bench/Cargo.toml crates/render-bench/Cargo.toml
COPY crates/desktop/Cargo.toml crates/desktop/Cargo.toml
COPY crates/dst-harness/Cargo.toml crates/dst-harness/Cargo.toml

# Synthesize minimal dummy targets so Cargo resolves and compiles ALL ~180 third-party
# crates into a reusable Docker layer without reading any real application source files.
RUN set -eux; \
    for c in domain tenancy market-data indicators strategy risk replay paper-broker memory inference observation adapter audit governance supervisor render-bench desktop dst-harness; do \
        mkdir -p "crates/$c/src"; \
        echo "" > "crates/$c/src/lib.rs"; \
    done; \
    for b in supervisor render-bench desktop dst-harness; do \
        echo "fn main() {}" > "crates/$b/src/main.rs"; \
    done; \
    mkdir -p crates/supervisor/src/bin; \
    echo "fn main() {}" > crates/supervisor/src/bin/traddy_mcp.rs

RUN --mount=type=cache,id=traddy-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=traddy-cargo-git,target=/usr/local/cargo/git \
    cargo build --release --locked -p traddy-supervisor --bin traddy-supervisor --bin traddy-mcp

# --- Stage 4: Workspace Rust build (recompiles ONLY workspace crates on code edits) ---
FROM rust-deps AS rust-builder
RUN rm -rf crates/*/src
COPY crates ./crates
COPY config.example.toml config.schema.json ./
COPY config ./config

# Ensure workspace source mtimes are strictly newer than cached dummy artifacts
RUN find crates -type f -name '*.rs' -exec touch {} + && \
    mkdir -p /runtime/data && chown 65532:65532 /runtime/data

RUN --mount=type=cache,id=traddy-cargo-registry,target=/usr/local/cargo/registry \
    --mount=type=cache,id=traddy-cargo-git,target=/usr/local/cargo/git \
    cargo build --release --locked -p traddy-supervisor --bin traddy-supervisor --bin traddy-mcp && \
    strip /app/target/release/traddy-supervisor /app/target/release/traddy-mcp

# --- Stage 5: Hardened Distroless Non-Root Runtime (UID 65532, zero shell) ---
FROM gcr.io/distroless/cc-debian12:nonroot AS runtime
LABEL org.opencontainers.image.title="Traddy Enterprise Trading Intelligence Supervisor" \
      org.opencontainers.image.version="0.8.0" \
      org.opencontainers.image.vendor="Traddy" \
      org.opencontainers.image.licenses="MIT"

WORKDIR /srv/traddy

COPY --from=rust-builder --chown=65532:65532 /app/target/release/traddy-supervisor /usr/local/bin/traddy-supervisor
COPY --from=rust-builder --chown=65532:65532 /app/target/release/traddy-mcp /usr/local/bin/traddy-mcp
COPY --from=rust-builder --chown=65532:65532 /app/config.example.toml /srv/traddy/config.example.toml
COPY --from=rust-builder --chown=65532:65532 /app/config.schema.json /srv/traddy/config.schema.json
COPY --from=rust-builder --chown=65532:65532 /app/config /srv/traddy/config
COPY --from=ui-builder --chown=65532:65532 /ui/dist /srv/traddy/apps/workstation/dist
COPY --from=rust-builder --chown=65532:65532 /runtime/data /var/lib/traddy

ENV TRADDY_ROOT=/srv/traddy \
    TRADDY_DATA_DIR=/var/lib/traddy \
    TRADDY_BIND_ADDR=0.0.0.0:8787 \
    TRADDY_PORT=8787 \
    TRADDY_LOG_FORMAT=json \
    RUST_LOG=info

USER nonroot:nonroot
EXPOSE 8787

HEALTHCHECK --interval=15s --timeout=3s --start-period=5s --retries=3 \
    CMD ["/usr/local/bin/traddy-supervisor", "--healthcheck"]

ENTRYPOINT ["/usr/local/bin/traddy-supervisor"]
