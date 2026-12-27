#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

BUNDLE_DIR="${ROOT_DIR}/dist/laser-guard-portable"

echo "==> Building release binaries (lg-cli + lg-gui)..."
cargo build --release -p lg-cli -p lg-gui

echo "==> Assembling portable bundle at ${BUNDLE_DIR}..."
rm -rf "${BUNDLE_DIR}"
mkdir -p \
  "${BUNDLE_DIR}/profiles" \
  "${BUNDLE_DIR}/fixtures" \
  "${BUNDLE_DIR}/data" \
  "${BUNDLE_DIR}/logs/pending_sync" \
  "${BUNDLE_DIR}/logs/synced"

install -m 755 "${ROOT_DIR}/target/release/lg-cli" "${BUNDLE_DIR}/lg-cli"
install -m 755 "${ROOT_DIR}/target/release/lg-gui" "${BUNDLE_DIR}/lg-gui"
cp "${ROOT_DIR}"/profiles/*.toml "${BUNDLE_DIR}/profiles/"
cp "${ROOT_DIR}"/fixtures/*.nc "${BUNDLE_DIR}/fixtures/"

cat <<'EOF' > "${BUNDLE_DIR}/README_PORTABLE.txt"
======================================================================
laser-guard Portable Bundle (v1.0.0-portable)
======================================================================
Copy this entire `laser-guard-portable/` folder onto a USB thumb drive
or local shop-floor workstation. Because `profiles/` sits next to the
binaries, Portable Mode activates automatically with zero host clutter.

Quick-Start (Omarchy / Linux):
  ./lg-cli status
  ./lg-cli status --force-offline
  ./lg-cli check fixtures/fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  ./lg-cli fix fixtures/invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml
  ./lg-cli cutchart --power 30 --material "Mild Steel" --thickness 12
  ./lg-cli tui fixtures/invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml
  ./lg-gui fixtures/fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  ./lg-cli sync --force-online

Quick-Start (Windows 11 — build from source with `cargo build --release -p lg-cli -p lg-gui`):
  .\lg-cli.exe status
  .\lg-cli.exe check fixtures\fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  .\lg-cli.exe tui fixtures\invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml
  .\lg-gui.exe fixtures\fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  .\lg-cli.exe ask fixtures\invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml --model qwen2.5-coder:7b

Dynamic Offline / Online Mode:
  - Offline: Embedded cut-chart, deterministic auto-fixer, local audit
    queueing in logs/pending_sync/, and local Ollama (localhost:11434).
  - Online:  Flushes logs/pending_sync/ into logs/synced/ via `lg-cli sync`
    and routes remote/LAN Ollama hosts.
  - Safety:  Mode transitions are atomically locked during active serial streaming.
EOF

echo "==> Running portable self-test..."
STATUS_OUT="$("${BUNDLE_DIR}/lg-cli" status --force-offline)"
echo "${STATUS_OUT}"

if ! echo "${STATUS_OUT}" | grep -q "Portable Mode: ACTIVE"; then
  echo "ERROR: Portable Mode did not activate inside bundle!" >&2
  exit 1
fi
if ! echo "${STATUS_OUT}" | grep -q "Runtime Mode:  OFFLINE"; then
  echo "ERROR: --force-offline did not report OFFLINE mode!" >&2
  exit 1
fi

echo "==> Portable bundle verified successfully at ${BUNDLE_DIR}!"
