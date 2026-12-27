# LaserGuard: Laser & CNC Pre-Flight

Local-first industrial fiber laser & CNC G-code pre-flight auditor, interactive TUI/GUI toolpath inspector, safe GRBL serial streamer, and offline/online shop-floor toolkit built in Rust (`edition = "2024"`).

---

## Table of Contents

- [Choose Your Download](#choose-your-download)
- [Option A: Windows 10 / 11 / Pro (`x86_64`) — Step-by-Step](#option-a-windows-10--11--pro-x86_64--step-by-step)
- [Option B: Any `x86_64` Linux (Ubuntu, Debian, Fedora, Mint, Arch, Omarchy, RHEL) — Step-by-Step](#option-b-any-x86_64-linux-ubuntu-debian-fedora-mint-arch-omarchy-rhel--step-by-step)
- [Option C: Universal USB Thumb Drive (Windows + Linux + Offline Android/Termux) — Step-by-Step](#option-c-universal-usb-thumb-drive-windows--linux--offline-androidtermux--step-by-step)
- [Verification & Compatibility Matrix (Tested vs. Not Yet Tested)](#verification--compatibility-matrix-tested-vs-not-yet-tested)
- [Workspace Architecture](#workspace-architecture)
- [Build From Source](#build-from-source)
- [License](#license)

---

## Choose Your Download

Every bundle runs in **Portable Mode** — no installer, no registry edits, and no hidden system files. Simply download, unzip, and run (`profiles/`, `fixtures/`, `data/`, and `logs/` are auto-detected right beside the executable).

| Target Machine | File to Download from [Latest Release](https://github.com/NathanLJohnson/LaserGuard/releases/latest) | Best Extraction App | Jump to Guide |
| :--- | :--- | :--- | :--- |
| **Windows 10 / 11 / Pro (`x86_64`)** | [`laser-guard-v1.1.0-windows-x86_64.zip`](https://github.com/NathanLJohnson/LaserGuard/releases/download/v1.1.0-multi-os/laser-guard-v1.1.0-windows-x86_64.zip) | Windows File Explorer (*Extract All*) or **7-Zip** | [Windows Steps](#option-a-windows-10--11--pro-x86_64--step-by-step) |
| **Any `x86_64` Linux** (Ubuntu, Debian, Fedora, Mint, Arch, Omarchy, RHEL) | [`laser-guard-v1.1.0-linux-x86_64.tar.gz`](https://github.com/NathanLJohnson/LaserGuard/releases/download/v1.1.0-multi-os/laser-guard-v1.1.0-linux-x86_64.tar.gz) | Built-in `tar` (terminal) or File Roller / Engrampa / Ark | [Linux Steps](#option-b-any-x86_64-linux-ubuntu-debian-fedora-mint-arch-omarchy-rhel--step-by-step) |
| **Universal USB Thumb Drive** (Windows + Linux + Offline Android/Termux) | [`laser-guard-v1.1.0-portable-multi-os.zip`](https://github.com/NathanLJohnson/LaserGuard/releases/download/v1.1.0-multi-os/laser-guard-v1.1.0-portable-multi-os.zip) | **7-Zip** (Windows), `unzip` / `bsdtar` (Linux), `unzip` (Termux) | [USB & Termux Steps](#option-c-universal-usb-thumb-drive-windows--linux--offline-androidtermux--step-by-step) |
| **Checksum Verification** (Optional, all OSes) | [`SHA256SUMS.txt`](https://github.com/NathanLJohnson/LaserGuard/releases/download/v1.1.0-multi-os/SHA256SUMS.txt) | `Get-FileHash` (Windows) / `sha256sum` (Linux) | Included in each section |

---

## Option A: Windows 10 / 11 / Pro (`x86_64`) — Step-by-Step

Follow these steps in exact order from download to first audit:

### Step 1: Download the Windows ZIP File
1. Open the **[Latest Release page](https://github.com/NathanLJohnson/LaserGuard/releases/latest)** in your browser.
2. Scroll down to the **Assets** section.
3. Click **`laser-guard-v1.1.0-windows-x86_64.zip`** (~13 MB). Wait for the download to finish in your `Downloads` folder.
4. *(Optional security check)* Download **`SHA256SUMS.txt`** from the same Assets list, then verify the hash in PowerShell:
   ```powershell
   Get-FileHash "$HOME\Downloads\laser-guard-v1.1.0-windows-x86_64.zip" -Algorithm SHA256
   ```
   Confirm the printed hash matches the `laser-guard-v1.1.0-windows-x86_64.zip` line in `SHA256SUMS.txt`.

### Step 2: Unzip the File (Best Apps & Exact Method)
**Best apps to unzip on Windows:**
1. **Windows Built-in File Explorer** *(recommended — already installed on Windows 10, 11, and Pro)*.
2. **[7-Zip](https://www.7-zip.org/)** *(free, open-source, fastest and most reliable for all `.zip` and `.tar.gz` archives)*.
3. **PeaZip** or **WinRAR** *(also supported)*.

> **Important:** You **must** extract the ZIP file completely before running anything. Do **not** double-click `.exe` files from inside the zipped preview window, or Portable Mode will not be able to see the `profiles\` folder.

**To unzip using File Explorer (GUI):**
1. Open **File Explorer** and go to your **Downloads** folder.
2. Right-click **`laser-guard-v1.1.0-windows-x86_64.zip`** and select **Extract All...** *(or **7-Zip → Extract files...** if using 7-Zip)*.
3. Choose a permanent folder (for example, `C:\Tools\LaserGuard` or your `Desktop`) and click **Extract**.

**Or unzip using PowerShell (1 command):**
```powershell
Expand-Archive -Path "$HOME\Downloads\laser-guard-v1.1.0-windows-x86_64.zip" -DestinationPath "$HOME\LaserGuard" -Force
```

### Step 3: Open the Extracted Folder & Launch PowerShell
1. Open the extracted **`laser-guard-windows-x86_64`** folder. Inside you will see:
   - `lg-cli.exe` (CLI auditor, interactive 2D TUI, cut-chart, auto-fixer, serial streamer, local Ollama AI)
   - `lg-gui.exe` (native 60 FPS desktop 2D toolpath viewer)
   - `profiles\`, `fixtures\`, `data\`, `logs\`, `LICENSE`, `README_PORTABLE.txt`
2. Open PowerShell inside that folder:
   - **Windows 11:** Right-click an empty area inside the folder → click **Open in Terminal**.
   - **Windows 10 / 11 / Pro (works everywhere):** Click the File Explorer address bar at the top, type `powershell`, and press **Enter**.
3. *(First-run Windows SmartScreen note)* Because these open-source binaries are not commercially code-signed, Windows SmartScreen may pop up *"Windows protected your PC"*. Click **More info → Run anyway**, or clear the download flag once in PowerShell:
   ```powershell
   Unblock-File .\lg-cli.exe, .\lg-gui.exe
   ```

### Step 4: Verify & Run Your First Pre-Flight Checks (Exact Order)
Run these commands in order inside PowerShell:

```powershell
# 1. Confirm Portable Mode detected profiles\ and logs\ beside the binary
.\lg-cli.exe status --force-offline

# 2. Audit a valid 30 kW Fusion 360 G-code job (expects PASS, exit code 0)
.\lg-cli.exe check fixtures\fusion360_30kw_flange.nc -p laser_sys1_30kw.toml

# 3. Audit a job with power, feedrate, OOB, and laser-on-rapid errors (expects FAIL, exit code 1)
.\lg-cli.exe check fixtures\invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml

# 4. Open the interactive terminal 2D viewer (j/k: scroll, n/N: next/prev issue, z: zoom, q: quit)
.\lg-cli.exe tui fixtures\invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml

# 5. Launch the native desktop 2D GUI viewer (drag to pan, scroll wheel to zoom)
.\lg-gui.exe fixtures\fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
```

### Step 5: Audit Your Own G-Code & Customize Machine Profiles
- To audit your own `.nc`, `.gcode`, or `.tap` file:
  ```powershell
  .\lg-cli.exe check "C:\Path\To\YourPart.nc" -p laser_sys2_6kw_hybrid.toml
  ```
- To match your own laser/CNC table, copy one of the `.toml` files in `profiles\` (e.g., `profiles\my_machine.toml`), edit its X/Y/Z bed bounds, max `S` power, and max `F` feedrate, and pass `-p my_machine.toml`.

---

## Option B: Any `x86_64` Linux (Ubuntu, Debian, Fedora, Mint, Arch, Omarchy, RHEL) — Step-by-Step

`lg-cli` is compiled as a **100% static `musl` binary** (`not a dynamic executable`) with zero `glibc` dependency, so it runs directly on virtually any 64-bit Linux distribution.

Follow these steps in exact order:

### Step 1: Download the Linux `.tar.gz` Archive
**Option 1 — Using your web browser:**
1. Open the **[Latest Release page](https://github.com/NathanLJohnson/LaserGuard/releases/latest)**.
2. Under **Assets**, click **`laser-guard-v1.1.0-linux-x86_64.tar.gz`** (~12.3 MB) to save it to `~/Downloads`.

**Option 2 — Directly from your terminal (`curl`):**
```bash
mkdir -p ~/Downloads && cd ~/Downloads
curl -LO https://github.com/NathanLJohnson/LaserGuard/releases/download/v1.1.0-multi-os/laser-guard-v1.1.0-linux-x86_64.tar.gz
```

*(Optional integrity check)*
```bash
curl -LO https://github.com/NathanLJohnson/LaserGuard/releases/download/v1.1.0-multi-os/SHA256SUMS.txt
sha256sum --ignore-missing -c SHA256SUMS.txt
```

### Step 2: Extract the Archive (Best Apps & Exact Method)
**Best apps to extract `.tar.gz` on Linux:**
1. **`tar` (command line — recommended):** Pre-installed on Ubuntu, Debian, Fedora, Mint, Arch, Omarchy, and RHEL, and guaranteed to preserve executable (`+x`) file permissions.
2. **Desktop GUI Archive Managers:** **File Roller** (Ubuntu/Debian/Fedora GNOME), **Engrampa** (Linux Mint), or **Ark** (KDE) — right-click `laser-guard-v1.1.0-linux-x86_64.tar.gz` → **Extract Here**.

**Extract via terminal (works on all distros):**
```bash
tar -xzf ~/Downloads/laser-guard-v1.1.0-linux-x86_64.tar.gz -C ~
cd ~/laser-guard-linux-x86_64
```
*(If a GUI extractor ever strips executable permissions, restore them with `chmod +x lg-cli lg-gui`.)*

### Step 3: Verify & Run Your First Commands (Exact Order)
```bash
# 1. Verify Portable Mode is active
./lg-cli status --force-offline

# 2. Audit a valid 5x10 bracket job (expects PASS, exit code 0)
./lg-cli check fixtures/valid_5x10_bracket.nc -p laser_sys2_6kw_hybrid.toml

# 3. Audit an unsafe G-code file (expects FAIL with exact line numbers, exit code 1)
./lg-cli check fixtures/invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml

# 4. Open the interactive 2D Braille TUI viewer (works on ALL Linux distros & over SSH)
./lg-cli tui fixtures/invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml

# 5. Query the offline embedded cut-chart & deterministic auto-fixer
./lg-cli cutchart --power 30 --material mild --thickness 10
./lg-cli fix fixtures/invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml
```

### Step 4: Launch the Native 2D Desktop GUI (`lg-gui`)
- **Arch Linux, Omarchy Linux, and Fedora 45+ (`glibc >= 2.44`):** Run the pre-built `lg-gui` directly:
  ```bash
  ./lg-gui fixtures/fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  ```
- **Ubuntu 22.04/24.04, Debian 12, Linux Mint 21.3, and RHEL 9 (`glibc 2.34–2.39`):**
  - Use **`./lg-cli tui`** directly out of the box (includes the full interactive 2D XY toolpath preview and runs with zero dependencies).
  - The pre-built `v1.1.0` `lg-gui` binary requires `GLIBC_2.43/2.44`. If you want the mouse-driven `lg-gui` window on older `glibc` distros, compile just `lg-gui` locally with Rust:
    ```bash
    git clone https://github.com/NathanLJohnson/LaserGuard.git && cd LaserGuard
    cargo build --release -p lg-gui
    ./target/release/lg-gui fixtures/fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
    ```

### Step 5: Optional — Make `lg-cli` Available Everywhere + Enable Serial Ports
- **Symlink onto your `PATH`** (keeps Portable Mode pointed at `~/laser-guard-linux-x86_64/profiles/`):
  ```bash
  mkdir -p ~/.local/bin
  ln -sf ~/laser-guard-linux-x86_64/lg-cli ~/.local/bin/lg-cli
  ```
- **Allow USB serial streaming (`/dev/ttyUSB0`, `/dev/ttyACM0`) without `sudo`:**
  - Ubuntu / Debian / Mint / Fedora / RHEL: `sudo usermod -aG dialout "$USER"` (then log out and back in)
  - Arch / Omarchy: `sudo usermod -aG uucp "$USER"` (then log out and back in)

---

## Option C: Universal USB Thumb Drive (Windows + Linux + Offline Android/Termux) — Step-by-Step

One folder (`laser-guard-portable/`) holds the Windows `.exe` binaries, Linux binaries, shared machine `profiles/`, sample `fixtures/`, and an offline Android/Termux installer (`install-termux.sh` + `laser-guard.bundle`).

### Step 1: Download the Multi-OS Portable ZIP
1. Open the **[Latest Release page](https://github.com/NathanLJohnson/LaserGuard/releases/latest)**.
2. Under **Assets**, download **`laser-guard-v1.1.0-portable-multi-os.zip`** (~26 MB).

### Step 2: Unzip Straight Onto Your USB Drive (Best Apps & Exact Method)
- **Recommended USB filesystem:** **exFAT** (supported natively by Windows, Linux, and Android; safe to store alongside existing files such as CAD installers).
- **Best apps to unzip:**
  - **Windows:** **[7-Zip](https://www.7-zip.org/)** (recommended) or built-in **File Explorer → Extract All...**.
  - **Linux:** **`unzip`** (`sudo apt install unzip` / `sudo dnf install unzip` / `sudo pacman -S unzip`), **`bsdtar`**, or **File Roller / Engrampa / Ark**.
  - **Android / Termux:** `pkg install unzip` → `unzip laser-guard-v1.1.0-portable-multi-os.zip`.

**Extract into a dedicated `laser-guard-portable/` folder on your USB stick (never overwrites other folders):**
- **From Windows:**
  1. Right-click **`laser-guard-v1.1.0-portable-multi-os.zip`** → **Extract All...**.
  2. Set the destination to your USB drive root (for example, `E:\`) and click **Extract**. This creates **`E:\laser-guard-portable\`**.
  3. Safely eject the USB drive before unplugging.
- **From Linux:**
  ```bash
  unzip ~/Downloads/laser-guard-v1.1.0-portable-multi-os.zip -d /run/media/$USER/<YOUR-USB-LABEL>/
  sync
  ```

### Step 3: Run From the USB Drive on Any Machine

#### On Windows 10 / 11 / Pro
1. Plug in the USB drive and open **`E:\laser-guard-portable\`** (replace `E:` with your USB drive letter).
2. Click the File Explorer address bar, type `powershell`, and press **Enter**.
3. Run:
   ```powershell
   .\lg-cli.exe status --force-offline
   .\lg-cli.exe check fixtures\valid_5x10_bracket.nc -p laser_sys2_6kw_hybrid.toml
   .\lg-gui.exe fixtures\fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
   ```

#### On Any `x86_64` Linux Machine
1. Plug in the USB drive and open a terminal inside **`laser-guard-portable/`**:
   ```bash
   cd /run/media/$USER/<YOUR-USB-LABEL>/laser-guard-portable
   ./lg-cli status --force-offline
   ```
2. **Important `noexec` tip for exFAT / FAT32 USB drives on Linux:** Some Linux distros automatically mount exFAT/FAT32 drives with the `noexec` flag, causing `Permission denied` if you run binaries directly from the USB stick. If that happens, copy the folder to your home directory or `/tmp` and run it from there (Portable Mode still auto-detects `profiles/` inside the copied folder):
   ```bash
   cp -r /run/media/$USER/<YOUR-USB-LABEL>/laser-guard-portable ~/laser-guard-portable
   cd ~/laser-guard-portable && chmod +x lg-cli lg-gui
   ./lg-cli status --force-offline
   ```

#### On Android / Termux (`aarch64-linux-android` — Offline Installer)
1. Install **Termux** from **[F-Droid](https://f-droid.org/en/packages/com.termux/)** *(do not use the deprecated Google Play Store build)*.
2. One-time prerequisite setup while online:
   ```bash
   termux-setup-storage
   pkg update && pkg install git rust unzip
   ```
3. Copy `laser-guard-portable/` from your USB drive (via USB-OTG or `~/storage/downloads/`) into Termux home (`~/laser-guard-portable`), then run the offline installer:
   ```bash
   cd ~/laser-guard-portable
   bash ./install-termux.sh
   ```
   This clones offline from `./laser-guard.bundle` (no internet needed for Git) and installs `lg-cli` with `--no-default-features --features ai` (excluding desktop serial dependencies).
4. Verify and run on your phone:
   ```bash
   lg-cli status --force-offline
   lg-cli tui ~/laser-guard/fixtures/valid_5x10_bracket.nc -p ~/laser-guard/profiles/laser_sys2_6kw_hybrid.toml
   ```

> **Always safely eject (`Eject` on Windows, or `sync && umount /run/media/$USER/<YOUR-USB-LABEL>` on Linux) before unplugging your thumb drive.**

---

## Verification & Compatibility Matrix (Tested vs. Not Yet Tested)

All verification below was performed directly against the published **`v1.1.0-multi-os`** GitHub Release archives (`laser-guard-v1.1.0-linux-x86_64.tar.gz`, `laser-guard-v1.1.0-portable-multi-os.zip`, `laser-guard-v1.1.0-windows-x86_64.zip`, and `SHA256SUMS.txt`).

### Tested Environments

| OS / Platform | Test Method | `lg-cli` (CLI + 2D TUI) | `lg-gui` (Native 2D GUI) | Notes |
| :--- | :--- | :---: | :---: | :--- |
| **Windows 11 Pro 26H2 (`x86_64`, Build 26300.10253)** | Native Windows host (README Option A end-to-end) | **PASS** | **PASS** | Exact SHA-256 match on ZIP + both `.exe`s, `Unblock-File`, `Portable Mode: ACTIVE`, all 4 valid fixtures (exit `0`) + invalid fixture (exit `1`), `cutchart`, `fix`, `logs\pending_sync\` persistence, and native Win32 `lg-gui.exe` window launch & graceful close with zero stderr. |
| **Omarchy Linux (`x86_64`, glibc 2.44)** | Native host test + non-root `tar` & `unzip` | **PASS** | **PASS** | Full release archive, USB deploy, PTY E-stop, 100k-block stress suite, and `lg-gui` verified. |
| **Arch Linux (`x86_64`, glibc 2.44)** | Virtual container (`podman`, `archlinux:latest`) | **PASS** | **PASS** (`--help`) | Both `.tar.gz` and multi-OS `.zip` (`bsdtar`) tested; Portable Mode & audits passed. |
| **Fedora Linux 45 (`x86_64`, glibc 2.44)** | Virtual container (`podman`, `fedora:latest`) | **PASS** | **PASS** (`--help`) | Portable Mode, `check` (exit 0 & 1), `cutchart`, `fix`, and `lg-gui --help` passed. |
| **Ubuntu 24.04.5 LTS (`x86_64`, glibc 2.39)** | Virtual container (`podman`, `ubuntu:24.04`) | **PASS** | **Needs source build** | Static `lg-cli` + 2D TUI pass 100%. Pre-built `lg-gui` needs `GLIBC_2.43+` (see Step 4). |
| **Ubuntu 22.04.5 LTS (`x86_64`, glibc 2.35)** | Virtual container (`podman`, `ubuntu:22.04`) | **PASS** | **Needs source build** | Static `lg-cli` + 2D TUI pass 100%. Pre-built `lg-gui` needs `GLIBC_2.43+`. |
| **Debian 12 Bookworm (`x86_64`, glibc 2.36)** | Virtual container (`podman`, `debian:bookworm-slim`) | **PASS** | **Needs source build** | Static `lg-cli` + 2D TUI pass 100%. Pre-built `lg-gui` needs `GLIBC_2.43+`. |
| **Linux Mint 21.3 (`x86_64`, glibc 2.35)** | Virtual container (`podman`, `linuxmintd/mint21.3-amd64`) | **PASS** | **Needs source build** | Static `lg-cli` + 2D TUI pass 100%. Pre-built `lg-gui` needs `GLIBC_2.43+`. |
| **Red Hat Enterprise Linux 9.9 (`x86_64`, glibc 2.34)** | Virtual container (`podman`, `ubi9/ubi`) | **PASS** | **Needs source build** | Static `lg-cli` + 2D TUI pass 100%. Pre-built `lg-gui` needs `GLIBC_2.35/2.43+`. |
| **Alpine Linux v3.25 (`x86_64`, musl libc)** | Virtual container (`podman`, `alpine:latest`) | **PASS** | **Not supported (musl)** | Confirms `lg-cli` runs with zero `glibc` installed. |

*Every tested Windows and Linux environment verified: `SHA256SUMS.txt` match, archive extraction, `lg-cli status --force-offline` (`Portable Mode: ACTIVE`), valid fixture audits (exit `0`), invalid fixture audit (exit `1`), offline `cutchart` lookup, and deterministic `fix` output. During non-root Linux `unzip` verification, a `0600` directory permission bug in the initial ZIP archives was caught, fixed to `0755`, re-verified, and re-uploaded to `v1.1.0-multi-os`.*

### Not Yet Tested (Live Execution Pending)

| OS / Platform | Current Verification Status | What Remains Untested |
| :--- | :--- | :--- |
| **Windows 10 (`x86_64`)** | **Same `PE32+ x86-64` binaries verified live on Windows 11 Pro (`Build 26300.10253`).** | Not yet executed separately on a Windows 10 machine. |
| **Android / Termux (`aarch64-linux-android`)** | **Partially verified (Linux host):** `laser-guard.bundle` offline `git clone` and `--no-default-features --features ai` Cargo build & tests verified on `x86_64` Linux. | **Live ARM64 Android/Termux hardware execution not yet tested** (no Android emulator / `qemu-aarch64` installed on the test machine). |
| **macOS (`x86_64` / Apple Silicon `arm64`)** | **Not built or tested.** | No pre-built macOS release binaries; use [Build From Source](#build-from-source) if trying on macOS. |

---

## Workspace Architecture

- **`crates/lg-core`** — 100% pure-Rust auditing engine (`gcode 0.7.0`), TOML machine profile validator, RS-274 modal state tracker (`G20`/`G21`, `G90`/`G91`, `G90.1`/`G91.1`, `G0`–`G4`, `G28`/`G30`, `G53`, `M3`/`M4`/`M5`, `M7`/`M8`/`M9`), exact swept-arc cardinal extrema bounds checking, `M4 S0` dynamic power handling, `G4` pierce dwells, portable path resolution, embedded 6 kW / 30 kW material cut-chart, and deterministic offline auto-fixer.
- **`crates/lg-cli`** — Multi-platform CLI & `ratatui 0.30.2` interactive TUI (`check`, `tui`, `status`, `cutchart`, `fix`, `sync`, plus feature-gated `ports`, `stream` with `Ctrl+C` E-stop `M5`+`0x21`+`0x18`, and `ask` for local Ollama diagnostics).
- **`crates/lg-gui`** — Native 60 FPS `eframe 0.38.1` desktop 2D toolpath viewer (isolated from `default-members` so Android Termux / headless builds stay lightweight).
- **`profiles/`** — Shipped TOML machine envelopes (`laser_sys1_30kw.toml` 5×20 ft 30 kW flatbed, `laser_sys2_6kw_hybrid.toml` 5×10 ft 6 kW flatbed + rotary tube).
- **`fixtures/`** — Verified G-code fixtures (Fusion 360 30 kW flange, LaserGRBL dynamic `M4 S0`, 6 kW rotary tube notch, valid bracket, and multi-violation safety test).
- **`scripts/`** — Multi-OS portable packagers (`package-portable.sh`, `package-portable.ps1`), offline Android Termux installer (`install-termux.sh`), and live PTY GRBL / 50k–100k stress bench suite (`bench_stress_suite.py`).

---

## Build From Source

Requires Rust `1.85+` (edition `2024`; `1.95+` for `lg-gui`):

```bash
git clone https://github.com/NathanLJohnson/LaserGuard.git
cd LaserGuard

# Verify all feature combinations
cargo test --workspace --all-features
cargo test --workspace --no-default-features

# Build CLI (desktop) or Termux-minimal (no serial)
cargo build --release -p lg-cli
cargo build --release -p lg-cli --no-default-features --features ai

# Build native 2D GUI
cargo build --release -p lg-gui

# Assemble multi-OS portable USB bundle
bash scripts/package-portable.sh
```

---

## License

Released under the [MIT License](LICENSE). Anyone is welcome to view, download, clone, fork, and build atop this foundation; direct pushes to `master` are restricted to the repository owner.
