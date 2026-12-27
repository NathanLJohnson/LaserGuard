#!/usr/bin/env bash
set -euo pipefail

# Offline Android / Termux installer for laser-guard (aarch64-linux-android)
# Uses the bundled laser-guard.bundle Git archive — zero internet required for git clone.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BUNDLE_FILE="${SCRIPT_DIR}/laser-guard.bundle"
TARGET_DIR="${HOME}/laser-guard"

echo "=== laser-guard Termux Offline Installer ==="

if ! command -v git >/dev/null 2>&1; then
  echo "ERROR: 'git' not found. Install it in Termux with: pkg install git" >&2
  exit 1
fi
if ! command -v cargo >/dev/null 2>&1; then
  echo "ERROR: 'cargo' not found. Install Rust in Termux with: pkg install rust" >&2
  exit 1
fi

if [[ -d "${TARGET_DIR}/.git" ]]; then
  echo "==> Existing repo found at ${TARGET_DIR}; updating from bundle..."
  if [[ -f "${BUNDLE_FILE}" ]]; then
    git -C "${TARGET_DIR}" fetch "${BUNDLE_FILE}" 'refs/heads/*:refs/remotes/bundle/*' --tags
    git -C "${TARGET_DIR}" checkout -B master bundle/master 2>/dev/null || true
  fi
else
  if [[ ! -f "${BUNDLE_FILE}" ]]; then
    echo "ERROR: Expected Git bundle at '${BUNDLE_FILE}'." >&2
    echo "Copy the entire laser-guard-portable/ folder onto your device first." >&2
    exit 1
  fi
  echo "==> Cloning offline from ${BUNDLE_FILE} into ${TARGET_DIR}..."
  git clone "${BUNDLE_FILE}" "${TARGET_DIR}"
fi

echo "==> Building & installing lg-cli for Termux (--no-default-features --features ai)..."
cd "${TARGET_DIR}"
cargo install --path crates/lg-cli --locked --no-default-features --features ai

echo ""
echo "=== laser-guard installed cleanly on Termux! ==="
echo "Try it now:"
echo "  lg-cli status --force-offline"
echo "  lg-cli tui ~/laser-guard/fixtures/valid_5x10_bracket.nc --profile ~/laser-guard/profiles/laser_sys2_6kw_hybrid.toml"
echo "  lg-cli ask ~/laser-guard/fixtures/invalid_oob_and_power.nc --profile ~/laser-guard/profiles/laser_sys2_6kw_hybrid.toml --host http://<win11-lan-ip>:11434"
