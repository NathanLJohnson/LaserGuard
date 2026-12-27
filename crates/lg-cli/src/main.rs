mod tui;

use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use lg_core::{AuditReport, MachineProfile, Severity, audit_file, audit_gcode};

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
            let source = std::fs::read_to_string(&file)
                .with_context(|| format!("could not read G-code '{}'", file.display()))?;
            let report = audit_gcode(&source, &machine_profile)
                .with_context(|| format!("could not audit G-code '{}'", file.display()))?;

            let app = tui::TuiApp::new(&file, &source, machine_profile, report);
            app.run_terminal()?;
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
