#!/usr/bin/env bash
# =============================================================================
# Traddy Enterprise On-Premises / Air-Gapped Bundle Verifier
# Independently validates SHA-256 integrity, required artifacts, and strict
# zero-egress configuration before air-gapped transfer or installation.
# =============================================================================
set -euo pipefail

BUNDLE_DIR="${1:?Usage: verify_airgap_bundle.sh <bundle_dir>}"

echo "[1/4] Verifying SHA-256 checksum manifest..."
(cd "${BUNDLE_DIR}" && sha256sum -c SHA256SUMS.txt)

echo "[2/4] Verifying required enterprise artifacts..."
for f in \
  "images/traddy-enterprise.tar.gz" \
  "charts/traddy/Chart.yaml" \
  "charts/traddy/values-onprem-airgapped.yaml" \
  "postgres/0001_enterprise_core.sql" \
  "postgres/0002_indexes_and_constraints.sql" \
  "postgres/0003_rls_policies.sql" \
  "config/config.schema.json"; do
  test -s "${BUNDLE_DIR}/${f}" || { echo "MISSING required artifact: ${f}"; exit 1; }
done

echo "[3/4] Verifying air-gapped zero-egress policy settings..."
grep -q "deploymentMode: on_prem_air_gapped" "${BUNDLE_DIR}/charts/traddy/values-onprem-airgapped.yaml"
grep -q "externalEgressEnabled: false" "${BUNDLE_DIR}/charts/traddy/values-onprem-airgapped.yaml"
grep -q "airGappedDenyAllEgress: true" "${BUNDLE_DIR}/charts/traddy/values-onprem-airgapped.yaml"
grep -q "pullPolicy: Never" "${BUNDLE_DIR}/charts/traddy/values-onprem-airgapped.yaml"

echo "[4/4] Verifying PostgreSQL 16+ FORCE ROW LEVEL SECURITY presence..."
grep -q "FORCE ROW LEVEL SECURITY" "${BUNDLE_DIR}/postgres/0003_rls_policies.sql"

echo "PASS: Air-gap bundle '${BUNDLE_DIR}' verified 100% intact and compliant."
