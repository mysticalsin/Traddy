#!/usr/bin/env bash
# =============================================================================
# Traddy Enterprise On-Premises / Air-Gapped Release Packager
# Produces a deterministic, offline-verifiable transfer bundle containing:
#   - OCI container image tarball (traddy-enterprise.tar.gz)
#   - Hardened Helm chart + air-gapped values overlay
#   - PostgreSQL 16+ FORCE RLS & WORM migrations
#   - Canonical config.schema.json + config.toml
#   - SHA-256 checksum manifest (SHA256SUMS.txt) + optional cosign/GPG hook
# =============================================================================
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
IMAGE_TAG="${1:-traddy-enterprise:0.8.0}"
OUT_DIR="${2:-/tmp/traddy-airgap-bundle-0.8.0}"

rm -rf "${OUT_DIR}"
mkdir -p "${OUT_DIR}/charts" "${OUT_DIR}/postgres" "${OUT_DIR}/config" "${OUT_DIR}/images"

echo "[1/5] Exporting OCI image '${IMAGE_TAG}'..."
docker save "${IMAGE_TAG}" | gzip -n > "${OUT_DIR}/images/traddy-enterprise.tar.gz"

echo "[2/5] Copying Helm chart & air-gapped overlay..."
cp -R "${ROOT_DIR}/deploy/helm/traddy" "${OUT_DIR}/charts/traddy"

echo "[3/5] Copying PostgreSQL 16+ FORCE RLS migrations..."
cp "${ROOT_DIR}"/deploy/postgres/*.sql "${OUT_DIR}/postgres/"

echo "[4/5] Copying configuration schema and default manifest..."
cp "${ROOT_DIR}/config.schema.json" "${OUT_DIR}/config/"
cp "${ROOT_DIR}/config.example.toml" "${OUT_DIR}/config/"
cp "${ROOT_DIR}/config/chart_profiles.json" "${OUT_DIR}/config/"

echo "[5/5] Generating deterministic SHA-256 manifest..."
(
  cd "${OUT_DIR}"
  find . -type f ! -name 'SHA256SUMS.txt' | sort | xargs sha256sum > SHA256SUMS.txt
)

cat <<EOF > "${OUT_DIR}/INSTALL_AIRGAP.md"
# Traddy Enterprise Air-Gapped Installation Runbook
1. Verify checksums: \`bash verify_airgap_bundle.sh ${OUT_DIR}\`
2. Load OCI image into internal registry: \`docker load < images/traddy-enterprise.tar.gz\`
3. Apply PostgreSQL 16+ migrations: \`psql -f postgres/0001_enterprise_core.sql && psql -f postgres/0002_indexes_and_constraints.sql && psql -f postgres/0003_rls_policies.sql\`
4. Provision Kubernetes Secret \`traddy-hsm-pkcs11-secrets\` with \`TRADDY_JWT_HS256_SECRET\` & \`TRADDY_MASTER_KEK_MATERIAL\`.
5. Install via Helm: \`helm upgrade --install traddy charts/traddy -f charts/traddy/values-onprem-airgapped.yaml\`
EOF

echo "Air-gap bundle ready at: ${OUT_DIR}"
