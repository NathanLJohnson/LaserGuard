#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "${ROOT_DIR}"

BUNDLE_DIR="${ROOT_DIR}/dist/laser-guard-portable"
MUSL_TARGET="x86_64-unknown-linux-musl"
WIN_TARGET="x86_64-pc-windows-gnu"

echo "==> Building universal static Linux lg-cli (${MUSL_TARGET})..."
if command -v cargo-zigbuild >/dev/null 2>&1 && command -v zig >/dev/null 2>&1; then
  cargo zigbuild --release --target "${MUSL_TARGET}" -p lg-cli
  LINUX_CLI_BIN="${ROOT_DIR}/target/${MUSL_TARGET}/release/lg-cli"
else
  echo "WARN: cargo-zigbuild/zig not found; falling back to native Linux lg-cli build." >&2
  cargo build --release -p lg-cli
  LINUX_CLI_BIN="${ROOT_DIR}/target/release/lg-cli"
fi

echo "==> Building native Linux lg-gui..."
cargo build --release -p lg-gui
LINUX_GUI_BIN="${ROOT_DIR}/target/release/lg-gui"

echo "==> Cross-compiling Windows 10/11/Pro binaries (${WIN_TARGET})..."
WIN_BUILT=0
if command -v cargo-zigbuild >/dev/null 2>&1 && command -v zig >/dev/null 2>&1; then
  cargo zigbuild --release --target "${WIN_TARGET}" -p lg-cli -p lg-gui
  WIN_CLI_BIN="${ROOT_DIR}/target/${WIN_TARGET}/release/lg-cli.exe"
  WIN_GUI_BIN="${ROOT_DIR}/target/${WIN_TARGET}/release/lg-gui.exe"
  WIN_BUILT=1
elif command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1; then
  cargo build --release --target "${WIN_TARGET}" -p lg-cli -p lg-gui
  WIN_CLI_BIN="${ROOT_DIR}/target/${WIN_TARGET}/release/lg-cli.exe"
  WIN_GUI_BIN="${ROOT_DIR}/target/${WIN_TARGET}/release/lg-gui.exe"
  WIN_BUILT=1
else
  echo "WARN: No Windows cross-compiler found; skipping .exe build." >&2
fi

echo "==> Assembling multi-OS portable bundle at ${BUNDLE_DIR}..."
rm -rf "${BUNDLE_DIR}"
mkdir -p \
  "${BUNDLE_DIR}/profiles" \
  "${BUNDLE_DIR}/fixtures" \
  "${BUNDLE_DIR}/data" \
  "${BUNDLE_DIR}/logs/pending_sync" \
  "${BUNDLE_DIR}/logs/synced"

install -m 755 "${LINUX_CLI_BIN}" "${BUNDLE_DIR}/lg-cli"
install -m 755 "${LINUX_GUI_BIN}" "${BUNDLE_DIR}/lg-gui"
if [[ "${WIN_BUILT}" -eq 1 ]]; then
  install -m 755 "${WIN_CLI_BIN}" "${BUNDLE_DIR}/lg-cli.exe"
  install -m 755 "${WIN_GUI_BIN}" "${BUNDLE_DIR}/lg-gui.exe"
fi

cp "${ROOT_DIR}"/profiles/*.toml "${BUNDLE_DIR}/profiles/"
cp "${ROOT_DIR}"/fixtures/*.nc "${BUNDLE_DIR}/fixtures/"
install -m 755 "${ROOT_DIR}/scripts/install-termux.sh" "${BUNDLE_DIR}/install-termux.sh"

echo "==> Creating complete offline Git repository backup bundle..."
git bundle create "${BUNDLE_DIR}/laser-guard.bundle" --all

cat <<'EOF' > "${BUNDLE_DIR}/README_PORTABLE.txt"
======================================================================
LaserGuard: Laser & CNC Pre-Flight — Portable Bundle (v1.1.0-multi-os)
======================================================================
Drop-in shop-floor tool for Windows 10/11/Pro, Any x86_64 Linux, and
Android/Termux. All OS binaries share the exact same profiles/,
fixtures/, data/, and logs/ folders with zero host-OS clutter.

----------------------------------------------------------------------
1. WINDOWS 10 / 11 / PRO (PowerShell or Command Prompt)
----------------------------------------------------------------------
  .\lg-cli.exe status
  .\lg-cli.exe status --force-offline
  .\lg-cli.exe check fixtures\fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  .\lg-cli.exe fix fixtures\invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml
  .\lg-cli.exe cutchart --power 30 --material "Mild Steel" --thickness 12
  .\lg-cli.exe tui fixtures\invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml
  .\lg-gui.exe fixtures\fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  .\lg-cli.exe ports
  .\lg-cli.exe stream fixtures\valid_5x10_bracket.nc -p laser_sys2_6kw_hybrid.toml --port COM3 --dry-run
  .\lg-cli.exe ask fixtures\invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml --model qwen2.5-coder:7b

----------------------------------------------------------------------
2. ANY x86_64 LINUX (Omarchy, Arch, Ubuntu, Debian, Fedora, Mint, RHEL)
----------------------------------------------------------------------
  `lg-cli` is statically linked against musl (zero glibc dependency).
  Note: If a Linux host mounts an exFAT/FAT32 USB drive with `noexec`,
  copy `laser-guard-portable/` to ~/ or /tmp first.

  ./lg-cli status
  ./lg-cli status --force-offline
  ./lg-cli check fixtures/fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  ./lg-cli fix fixtures/invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml
  ./lg-cli cutchart --power 30 --material "Mild Steel" --thickness 12
  ./lg-cli tui fixtures/invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml
  ./lg-gui fixtures/fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  ./lg-cli sync --force-online

----------------------------------------------------------------------
3. ANDROID / TERMUX (aarch64-linux-android, e.g. RedMagic 11 Pro)
----------------------------------------------------------------------
  Copy `laser-guard-portable/` onto your phone and run:
    bash ./install-termux.sh

  This clones offline from `laser-guard.bundle` into ~/laser-guard and
  installs `lg-cli` with `--no-default-features --features ai`.

----------------------------------------------------------------------
4. FULL GIT REPO BACKUP
----------------------------------------------------------------------
  Restore the full Git history (all branches & tags) anywhere offline:
    git clone laser-guard.bundle laser-guard
EOF

echo "==> Verifying binary formats & linkage..."
file "${BUNDLE_DIR}/lg-cli" "${BUNDLE_DIR}/lg-gui"
(ldd "${BUNDLE_DIR}/lg-cli" 2>&1 || true)
if [[ "${WIN_BUILT}" -eq 1 ]]; then
  file "${BUNDLE_DIR}/lg-cli.exe" "${BUNDLE_DIR}/lg-gui.exe"
fi
git bundle verify "${BUNDLE_DIR}/laser-guard.bundle"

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

echo "==> Universal multi-OS portable bundle verified at ${BUNDLE_DIR}!"
