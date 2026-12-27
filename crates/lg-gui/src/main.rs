mod app;
mod viewport;

use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use clap::Parser;
use eframe::egui;
use lg_core::{MachineProfile, PortablePaths, audit_file};

use crate::app::LaserGuardApp;

#[derive(Debug, Parser)]
#[command(
    name = "lg-gui",
    version,
    about = "laser-guard: Native 2D fiber laser & CNC toolpath viewer"
)]
struct Cli {
    /// Path to the G-code file (.nc, .gcode, .tap)
    file: PathBuf,

    /// Path to the TOML machine profile (or filename inside portable profiles/)
    #[arg(short, long)]
    profile: PathBuf,

    /// Force Offline mode badge
    #[arg(long, conflicts_with = "force_online")]
    force_offline: bool,

    /// Force Online mode badge
    #[arg(long, conflicts_with = "force_offline")]
    force_online: bool,
}

fn detect_online(force_offline: bool, force_online: bool) -> bool {
    if force_offline {
        return false;
    }
    if force_online {
        return true;
    }
    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 443);
    TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_ok()
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    let paths = PortablePaths::detect();
    let resolved_profile = paths.resolve_profile_path(&cli.profile);
    let is_online = detect_online(cli.force_offline, cli.force_online);

    let profile = MachineProfile::from_path(&resolved_profile)
        .with_context(|| format!("could not load profile '{}'", resolved_profile.display()))?;
    let report = audit_file(&cli.file, &profile)
        .with_context(|| format!("could not audit G-code '{}'", cli.file.display()))?;

    let file_name = cli
        .file
        .file_name()
        .and_then(|n| n.to_str())
        .map(ToString::to_string)
        .unwrap_or_else(|| cli.file.display().to_string());

    let window_title = format!("laser-guard — {file_name}");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([720.0, 480.0]),
        ..Default::default()
    };

    eframe::run_native(
        &window_title,
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            Ok(Box::new(LaserGuardApp::new(
                file_name, is_online, profile, report,
            )))
        }),
    )
    .map_err(|err| anyhow!("failed running native GUI window: {err}"))
}
