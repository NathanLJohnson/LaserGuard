#[cfg(feature = "ai")]
mod ai;
#[cfg(feature = "serial")]
mod serial;
mod tui;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use lg_core::{AuditReport, MachineProfile, Severity, audit_file};

#[derive(Debug, Parser)]
#[command(
    name = "lg-cli",
    version,
    about = "laser-guard: Local-first fiber laser & CNC G-code pre-flight auditor"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Debug, Subcommand)]
enum Commands {
    /// Audit a G-code file against a machine profile before running a job
    Check {
        /// Path to the G-code file (.nc, .gcode, .tap)
        file: PathBuf,

        /// Path to the TOML machine profile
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

        /// Path to the TOML machine profile
        #[arg(short, long)]
        profile: PathBuf,
    },

    /// List available serial ports (COM / /dev/tty*)
    #[cfg(feature = "serial")]
    Ports,

    /// Stream pre-flight-verified G-code over serial with line handshaking and E-stop
    #[cfg(feature = "serial")]
    Stream {
        /// Path to the G-code file (.nc, .gcode, .tap)
        file: PathBuf,

        /// Path to the TOML machine profile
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

        /// Path to the TOML machine profile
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

    match cli.command {
        Commands::Check {
            file,
            profile,
            json,
            strict,
        } => {
            let machine_profile = MachineProfile::from_path(&profile)
                .with_context(|| format!("could not load profile '{}'", profile.display()))?;
            let report = audit_file(&file, &machine_profile)
                .with_context(|| format!("could not audit G-code '{}'", file.display()))?;

            if json {
                let serialized = serde_json::to_string_pretty(&report)
                    .context("failed to serialize AuditReport to JSON")?;
                println!("{serialized}");
            } else {
                print_human_report(&file, &report, strict);
            }

            let failed = report.error_count > 0 || (strict && report.warning_count > 0);
            if failed {
                Ok(ExitCode::from(1))
            } else {
                Ok(ExitCode::SUCCESS)
            }
        }
        Commands::Tui { file, profile } => {
            let machine_profile = MachineProfile::from_path(&profile)
                .with_context(|| format!("could not load profile '{}'", profile.display()))?;
            let report = audit_file(&file, &machine_profile)
                .with_context(|| format!("could not audit G-code '{}'", file.display()))?;
            let file_name = file
                .file_name()
                .and_then(|n| n.to_str())
                .map(ToString::to_string)
                .unwrap_or_else(|| file.display().to_string());

            tui::run_tui(report, machine_profile, file_name)?;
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
        } => serial::run_stream(&file, &profile, &port, baud, dry_run, force),
        #[cfg(feature = "ai")]
        Commands::Ask {
            file,
            profile,
            model,
            host,
            question,
        } => {
            ai::run_ask(
                &file,
                &profile,
                &model,
                host.as_deref(),
                question.as_deref(),
            )?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn print_human_report(file: &std::path::Path, report: &AuditReport, strict: bool) {
    let effective_pass = report.error_count == 0 && (!strict || report.warning_count == 0);
    let status = if effective_pass { "PASS" } else { "FAIL" };

    println!("=== laser-guard Pre-Flight Audit: {status} ===");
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
