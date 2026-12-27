#[cfg(feature = "ai")]
mod ai;
mod mode;
#[cfg(feature = "serial")]
mod serial;
mod tui;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use lg_core::{
    AuditReport, FixAction, MachineProfile, PortablePaths, Severity, audit_file, query_cut_chart,
    suggest_fixes,
};

use crate::mode::{
    ModeController, ModeOverride, RuntimeMode, count_pending_sync, flush_pending_sync,
    queue_offline_audit,
};

#[derive(Debug, Parser)]
#[command(
    name = "lg-cli",
    version,
    about = "laser-guard: Local-first fiber laser & CNC G-code pre-flight auditor"
)]
struct Cli {
    /// Force Offline runtime mode (bench testing / air-gapped shop floor)
    #[arg(long, global = true, conflicts_with = "force_online")]
    force_offline: bool,

    /// Force Online runtime mode (bench testing sync/remote subsystems)
    #[arg(long, global = true, conflicts_with = "force_offline")]
    force_online: bool,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Audit a G-code file against a machine profile before running a job
    Check {
        /// Path to the G-code file (.nc, .gcode, .tap)
        file: PathBuf,

        /// Path to the TOML machine profile (or filename inside portable profiles/)
        #[arg(short, long)]
        profile: PathBuf,

        /// Output the full AuditReport as formatted JSON
        #[arg(long)]
        json: bool,

        /// Treat warnings as failures (exit code 1)
        #[arg(long)]
        strict: bool,
    },

    /// Launch the interactive ratatui dashboard with 2D XY toolpath preview
    Tui {
        /// Path to the G-code file (.nc, .gcode, .tap)
        file: PathBuf,

        /// Path to the TOML machine profile (or filename inside portable profiles/)
        #[arg(short, long)]
        profile: PathBuf,
    },

    /// Show Portable Mode root, Offline/Online state, active modules, and pending sync count
    Status,

    /// Query the embedded offline fiber-laser material cut-chart reference
    Cutchart {
        /// Laser power class in kilowatts (6 or 30)
        #[arg(long)]
        power: u32,

        /// Material name filter (e.g. "Mild Steel", "Stainless 304", "Aluminum")
        #[arg(long)]
        material: String,

        /// Optional material thickness in millimeters
        #[arg(long)]
        thickness: Option<f64>,
    },

    /// Run deterministic offline rule-based G-code auto-fixer (zero AI / zero internet)
    Fix {
        /// Path to the G-code file (.nc, .gcode, .tap)
        file: PathBuf,

        /// Path to the TOML machine profile (or filename inside portable profiles/)
        #[arg(short, long)]
        profile: PathBuf,
    },

    /// Flush queued offline audit logs from logs/pending_sync/ into logs/synced/ when Online
    Sync,

    /// List available serial ports (COM / /dev/tty*)
    #[cfg(feature = "serial")]
    Ports,

    /// Stream pre-flight-verified G-code over serial with line handshaking and E-stop
    #[cfg(feature = "serial")]
    Stream {
        /// Path to the G-code file (.nc, .gcode, .tap)
        file: PathBuf,

        /// Path to the TOML machine profile (or filename inside portable profiles/)
        #[arg(short, long)]
        profile: PathBuf,

        /// Serial port name (e.g. COM3, /dev/ttyUSB0, or MOCK with --dry-run)
        #[arg(long)]
        port: String,

        /// Serial baud rate
        #[arg(long, default_value_t = 115_200)]
        baud: u32,

        /// Simulate streaming without opening a physical serial port
        #[arg(long)]
        dry_run: bool,

        /// Bypass the pre-flight safety gate even if audit errors exist
        #[arg(long)]
        force: bool,
    },

    /// Ask a local Ollama model to diagnose audit violations and suggest G-code fixes
    #[cfg(feature = "ai")]
    Ask {
        /// Path to the G-code file (.nc, .gcode, .tap)
        file: PathBuf,

        /// Path to the TOML machine profile (or filename inside portable profiles/)
        #[arg(short, long)]
        profile: PathBuf,

        /// Local Ollama model tag
        #[arg(long, default_value = "qwen2.5-coder:7b")]
        model: String,

        /// Ollama server URL (defaults to OLLAMA_HOST or http://localhost:11434)
        #[arg(long)]
        host: Option<String>,

        /// Optional specific question about the job or violations
        #[arg(long)]
        question: Option<String>,
    },
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<ExitCode> {
    let cli = Cli::parse();
    let paths = PortablePaths::detect();
    let mode_override = ModeOverride::from_flags(cli.force_offline, cli.force_online);
    let mode_ctrl = ModeController::new(mode_override);
    let runtime_mode = mode_ctrl.mode();

    match cli.command {
        Commands::Check {
            file,
            profile,
            json,
            strict,
        } => {
            let resolved_profile = paths.resolve_profile_path(&profile);
            let machine_profile =
                MachineProfile::from_path(&resolved_profile).with_context(|| {
                    format!("could not load profile '{}'", resolved_profile.display())
                })?;
            let report = audit_file(&file, &machine_profile)
                .with_context(|| format!("could not audit G-code '{}'", file.display()))?;

            if runtime_mode == RuntimeMode::Offline && paths.is_portable {
                let name = file
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("job.nc");
                let _ = queue_offline_audit(&paths, name, &report);
            }

            if json {
                let serialized = serde_json::to_string_pretty(&report)
                    .context("failed to serialize AuditReport to JSON")?;
                println!("{serialized}");
            } else {
                print_human_report(&file, &report, strict, runtime_mode);
            }

            let failed = report.error_count > 0 || (strict && report.warning_count > 0);
            if failed {
                Ok(ExitCode::from(1))
            } else {
                Ok(ExitCode::SUCCESS)
            }
        }
        Commands::Tui { file, profile } => {
            let resolved_profile = paths.resolve_profile_path(&profile);
            let machine_profile =
                MachineProfile::from_path(&resolved_profile).with_context(|| {
                    format!("could not load profile '{}'", resolved_profile.display())
                })?;
            let report = audit_file(&file, &machine_profile)
                .with_context(|| format!("could not audit G-code '{}'", file.display()))?;
            let file_name = file
                .file_name()
                .and_then(|n| n.to_str())
                .map(ToString::to_string)
                .unwrap_or_else(|| file.display().to_string());

            tui::run_tui(report, machine_profile, file_name, runtime_mode)?;
            Ok(ExitCode::SUCCESS)
        }
        Commands::Status => {
            let pending = count_pending_sync(&paths);
            println!("=== laser-guard Runtime Status ===");
            println!(
                "Portable Mode: {}",
                if paths.is_portable {
                    "ACTIVE"
                } else {
                    "INACTIVE (using working directory)"
                }
            );
            println!("Root Dir:      {}", paths.root_dir.display());
            println!("Profiles Dir:  {}", paths.profiles_dir.display());
            println!("Logs Dir:      {}", paths.logs_dir.display());
            println!("Pending Sync:  {pending} queued audit log(s)");
            println!("Runtime Mode:  {}", runtime_mode.label());
            println!();
            println!("Active Modules:");
            for m in mode_ctrl.active_modules() {
                println!("  + {m}");
            }
            println!();
            println!("Powered-Down Modules:");
            for m in mode_ctrl.powered_down_modules() {
                println!("  - {m}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Cutchart {
            power,
            material,
            thickness,
        } => {
            println!(
                "=== Embedded Offline Cut-Chart ({} | {} kW | '{}') ===",
                runtime_mode.badge(),
                power,
                material
            );
            let entries = query_cut_chart(power, &material, thickness);
            if entries.is_empty() {
                println!(
                    "No cut-chart entries matched power={power} kW, material='{material}'. \
                     Available power classes: 6 kW, 30 kW; materials: Mild Steel, Stainless 304, Aluminum 5052/6061."
                );
                return Ok(ExitCode::from(1));
            }
            println!(
                "{:<20} {:>6} {:>5} {:>8} {:>8} {:>11} {:>7}",
                "Material", "Thk", "Gas", "Press", "Dwell", "Feedrate", "Kerf"
            );
            println!(
                "{:<20} {:>6} {:>5} {:>8} {:>8} {:>11} {:>7}",
                "--------", "(mm)", "---", "(bar)", "(s)", "(mm/min)", "(mm)"
            );
            for e in entries {
                println!(
                    "{:<20} {:>6.1} {:>5} {:>8.2} {:>8.2} {:>11.0} {:>7.2}",
                    e.material,
                    e.thickness_mm,
                    e.assist_gas,
                    e.pressure_bar,
                    e.pierce_dwell_s,
                    e.feedrate_mm_min,
                    e.kerf_width_mm
                );
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Fix { file, profile } => {
            let resolved_profile = paths.resolve_profile_path(&profile);
            let machine_profile =
                MachineProfile::from_path(&resolved_profile).with_context(|| {
                    format!("could not load profile '{}'", resolved_profile.display())
                })?;
            let report = audit_file(&file, &machine_profile)
                .with_context(|| format!("could not audit G-code '{}'", file.display()))?;

            let fixes = suggest_fixes(&report, &machine_profile);
            println!(
                "=== Deterministic Offline Auto-Fixer ({}) ===",
                runtime_mode.badge()
            );
            println!("File:    {}", file.display());
            println!("Profile: {}", report.profile_name);
            if fixes.is_empty() {
                println!("No fixes needed — program passed with zero violations.");
                return Ok(ExitCode::SUCCESS);
            }
            println!("Suggested Fixes ({}):", fixes.len());
            for (idx, fix) in fixes.iter().enumerate() {
                let action_label = match fix.action {
                    FixAction::ReplaceLine => "REPLACE LINE",
                    FixAction::InsertBefore => "INSERT BEFORE",
                    FixAction::InsertHeader => "INSERT HEADER",
                    FixAction::AppendFooter => "APPEND FOOTER",
                    FixAction::ManualGeometryAdjust => "CAM ADJUST",
                };
                println!(
                    "\n  {}. [{action_label}] line {}: {}",
                    idx + 1,
                    fix.line,
                    fix.description
                );
                if let Some(orig) = &fix.original_line {
                    println!("     - {orig}");
                }
                println!("     + {}", fix.suggested_gcode);
            }
            Ok(ExitCode::SUCCESS)
        }
        Commands::Sync => {
            let flushed = flush_pending_sync(&paths, runtime_mode)?;
            println!(
                "[ONLINE] Sync complete: flushed {flushed} queued audit log(s) to '{}'.",
                paths.synced_dir.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        #[cfg(feature = "serial")]
        Commands::Ports => {
            serial::list_ports()?;
            Ok(ExitCode::SUCCESS)
        }
        #[cfg(feature = "serial")]
        Commands::Stream {
            file,
            profile,
            port,
            baud,
            dry_run,
            force,
        } => serial::run_stream(
            &file,
            &profile,
            &port,
            baud,
            dry_run,
            force,
            &paths,
            mode_ctrl.streaming_locked_handle(),
        ),
        #[cfg(feature = "ai")]
        Commands::Ask {
            file,
            profile,
            model,
            host,
            question,
        } => {
            let resolved_profile = paths.resolve_profile_path(&profile);
            ai::run_ask(
                &file,
                &resolved_profile,
                &model,
                host.as_deref(),
                question.as_deref(),
            )?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn print_human_report(
    file: &std::path::Path,
    report: &AuditReport,
    strict: bool,
    runtime_mode: RuntimeMode,
) {
    let effective_pass = report.error_count == 0 && (!strict || report.warning_count == 0);
    let status = if effective_pass { "PASS" } else { "FAIL" };

    println!(
        "=== laser-guard Pre-Flight Audit: {status} {} ===",
        runtime_mode.badge()
    );
    println!("File:    {}", file.display());
    println!("Profile: {}", report.profile_name);
    println!(
        "Summary: {} error(s), {} warning(s) across {} block(s)",
        report.error_count, report.warning_count, report.telemetry.total_blocks
    );

    println!();
    println!("--- Job Telemetry ---");
    if let Some(bb) = report.telemetry.bounding_box {
        println!(
            "Bounds:  X[{:.2}, {:.2}] mm | Y[{:.2}, {:.2}] mm | Z[{:.2}, {:.2}] mm",
            bb.x_min_mm, bb.x_max_mm, bb.y_min_mm, bb.y_max_mm, bb.z_min_mm, bb.z_max_mm
        );
    } else {
        println!("Bounds:  (no motion coordinates)");
    }
    println!(
        "Travel:  cut {:.2} mm | rapid {:.2} mm | pierces: {}",
        report.telemetry.cut_distance_mm,
        report.telemetry.rapid_distance_mm,
        report.telemetry.pierce_count
    );
    println!(
        "Peak:    S{:.1} | F{:.1} mm/min | est. cycle time: {:.2} s",
        report.telemetry.max_power_seen,
        report.telemetry.max_feedrate_seen_mm_min,
        report.telemetry.estimated_time_sec
    );

    if !report.violations.is_empty() {
        println!();
        println!("--- Violations ---");
        for v in &report.violations {
            let tag = match v.severity {
                Severity::Error => "ERROR",
                Severity::Warning => "WARN ",
            };
            println!("  [{tag}] line {:>4}: {}", v.line, v.message);
            if !v.block_text.is_empty() {
                println!("           | {}", v.block_text);
            }
        }
    }
}
