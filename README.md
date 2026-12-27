# `laser-guard`

Local-first industrial fiber laser & CNC G-code pre-flight auditor, interactive TUI/GUI toolpath inspector, safe GRBL serial streamer, and offline/online shop-floor toolkit built in Rust (`edition = "2024"`).

## Workspace Architecture

- **`crates/lg-core`** — 100% pure-Rust auditing engine (`gcode 0.7.0`), TOML machine profile validator, RS-274 modal state tracker (`G20`/`G21`, `G90`/`G91`, `G90.1`/`G91.1`, `G0`–`G4`, `G28`/`G30`, `G53`, `M3`/`M4`/`M5`, `M7`/`M8`/`M9`), exact swept-arc cardinal extrema bounds checking, `M4 S0` dynamic power handling, `G4` pierce dwells, portable path resolution, embedded 6 kW / 30 kW material cut-chart, and deterministic offline auto-fixer.
- **`crates/lg-cli`** — Multi-platform CLI & `ratatui 0.30.2` interactive TUI (`check`, `tui`, `status`, `cutchart`, `fix`, `sync`, plus feature-gated `ports`, `stream` with `Ctrl+C` E-stop `M5`+`0x21`+`0x18`, and `ask` for local Ollama diagnostics).
- **`crates/lg-gui`** — Native 60 FPS `eframe 0.38.1` desktop 2D toolpath viewer (isolated from `default-members` so Android Termux / headless builds stay lightweight).
- **`profiles/`** — Shipped TOML machine envelopes (`laser_sys1_30kw.toml` 5×20 ft 30 kW flatbed, `laser_sys2_6kw_hybrid.toml` 5×10 ft 6 kW flatbed + rotary tube).
- **`fixtures/`** — Verified G-code fixtures (Fusion 360 30 kW flange, LaserGRBL dynamic `M4 S0`, 6 kW rotary tube notch, valid bracket, and multi-violation safety test).
- **`scripts/`** — Multi-OS portable packagers (`package-portable.sh`, `package-portable.ps1`), offline Android Termux installer (`install-termux.sh`), and live PTY GRBL / 50k–100k stress bench suite (`bench_stress_suite.py`).

## Quick Start

```bash
# Pre-flight audit (exit 0 on pass, exit 1 on violation)
lg-cli check fixtures/fusion360_30kw_flange.nc --profile profiles/laser_sys1_30kw.toml

# Deterministic offline auto-fixer & embedded 6 kW / 30 kW cut-chart
lg-cli fix fixtures/invalid_oob_and_power.nc --profile profiles/laser_sys2_6kw_hybrid.toml
lg-cli cutchart --power 30 --material "Mild Steel" --thickness 12

# Interactive Braille 2D TUI (desktop & Termux)
lg-cli tui fixtures/invalid_oob_and_power.nc --profile profiles/laser_sys2_6kw_hybrid.toml

# Native 60 FPS desktop 2D viewer
lg-gui fixtures/fusion360_30kw_flange.nc --profile profiles/laser_sys1_30kw.toml

# Safe serial streaming (mandatory pre-flight gate + Ctrl+C E-stop)
lg-cli stream fixtures/valid_5x10_bracket.nc --profile profiles/laser_sys2_6kw_hybrid.toml --port /dev/ttyUSB0 --dry-run

# Local Ollama root-cause diagnostics
lg-cli ask fixtures/invalid_oob_and_power.nc --profile profiles/laser_sys2_6kw_hybrid.toml --model qwen2.5-coder:7b
```

## Build & Package

```bash
# Test all feature combinations
cargo test --workspace --all-features
cargo test --workspace --no-default-features

# Assemble multi-OS portable USB bundle (Linux static musl + Windows .exe + Termux bundle)
bash scripts/package-portable.sh
```
