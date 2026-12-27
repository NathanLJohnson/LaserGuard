# LaserGuard: Laser & CNC Pre-Flight

Local-first industrial fiber laser & CNC G-code pre-flight auditor, interactive TUI/GUI toolpath inspector, safe GRBL serial streamer, and offline/online shop-floor toolkit built in Rust (`edition = "2024"`).

## Download & Run (No Compiling Required)

Grab the ready-to-run bundle for your OS from the **[Latest Release](https://github.com/NathanLJohnson/LaserGuard/releases/latest)**—unzip and run immediately with zero installation or host clutter (`profiles/`, `fixtures/`, and `logs/` auto-detect beside the binaries in Portable Mode):

- **Windows 10 / 11 / Pro (`x86_64`):** Download `laser-guard-v1.1.0-windows-x86_64.zip`, extract, and run:
  ```powershell
  .\lg-cli.exe status --force-offline
  .\lg-cli.exe check fixtures\fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  .\lg-cli.exe tui fixtures\invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml
  .\lg-gui.exe fixtures\fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  ```
- **Any `x86_64` Linux (Ubuntu, Debian, Fedora, Mint, Arch, Omarchy, RHEL):** Download `laser-guard-v1.1.0-linux-x86_64.tar.gz`, extract, and run (`lg-cli` is statically linked against `musl` with zero `glibc` dependency):
  ```bash
  tar -xzf laser-guard-v1.1.0-linux-x86_64.tar.gz && cd laser-guard-linux-x86_64
  ./lg-cli status --force-offline
  ./lg-cli tui fixtures/invalid_oob_and_power.nc -p laser_sys2_6kw_hybrid.toml
  ./lg-gui fixtures/fusion360_30kw_flange.nc -p laser_sys1_30kw.toml
  ```
- **Universal USB Thumb Drive (Windows + Linux + Offline Termux):** Download `laser-guard-v1.1.0-portable-multi-os.zip` and extract straight onto a USB stick.
- **Android / Termux (`aarch64-linux-android`):** Run `bash ./install-termux.sh` from the multi-OS bundle, or clone and run `cargo install --path crates/lg-cli --locked --no-default-features --features ai`.

## Workspace Architecture

- **`crates/lg-core`** — 100% pure-Rust auditing engine (`gcode 0.7.0`), TOML machine profile validator, RS-274 modal state tracker (`G20`/`G21`, `G90`/`G91`, `G90.1`/`G91.1`, `G0`–`G4`, `G28`/`G30`, `G53`, `M3`/`M4`/`M5`, `M7`/`M8`/`M9`), exact swept-arc cardinal extrema bounds checking, `M4 S0` dynamic power handling, `G4` pierce dwells, portable path resolution, embedded 6 kW / 30 kW material cut-chart, and deterministic offline auto-fixer.
- **`crates/lg-cli`** — Multi-platform CLI & `ratatui 0.30.2` interactive TUI (`check`, `tui`, `status`, `cutchart`, `fix`, `sync`, plus feature-gated `ports`, `stream` with `Ctrl+C` E-stop `M5`+`0x21`+`0x18`, and `ask` for local Ollama diagnostics).
- **`crates/lg-gui`** — Native 60 FPS `eframe 0.38.1` desktop 2D toolpath viewer (isolated from `default-members` so Android Termux / headless builds stay lightweight).
- **`profiles/`** — Shipped TOML machine envelopes (`laser_sys1_30kw.toml` 5×20 ft 30 kW flatbed, `laser_sys2_6kw_hybrid.toml` 5×10 ft 6 kW flatbed + rotary tube).
- **`fixtures/`** — Verified G-code fixtures (Fusion 360 30 kW flange, LaserGRBL dynamic `M4 S0`, 6 kW rotary tube notch, valid bracket, and multi-violation safety test).
- **`scripts/`** — Multi-OS portable packagers (`package-portable.sh`, `package-portable.ps1`), offline Android Termux installer (`install-termux.sh`), and live PTY GRBL / 50k–100k stress bench suite (`bench_stress_suite.py`).

## Build From Source

```bash
git clone https://github.com/NathanLJohnson/LaserGuard.git
cd LaserGuard

# Verify all feature combinations
cargo test --workspace --all-features
cargo test --workspace --no-default-features

# Assemble multi-OS portable USB bundle
bash scripts/package-portable.sh
```

## License

Released under the [MIT License](LICENSE). Anyone is welcome to view, download, clone, fork, and build atop this foundation; direct pushes to `master` are restricted to the repository owner.
