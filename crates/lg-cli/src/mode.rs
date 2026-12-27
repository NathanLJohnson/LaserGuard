use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
use lg_core::{AuditReport, PortablePaths};

const PROBE_TIMEOUT: Duration = Duration::from_millis(500);

/// Operating connectivity mode for dynamic Offline ↔ Online subsystem switching.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeMode {
    Offline,
    Online,
}

impl RuntimeMode {
    #[must_use]
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Offline => "[OFFLINE]",
            Self::Online => "[ONLINE]",
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Offline => "OFFLINE",
            Self::Online => "ONLINE",
        }
    }
}

/// CLI override for bench-testing offline/online transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ModeOverride {
    #[default]
    Auto,
    ForceOffline,
    ForceOnline,
}

impl ModeOverride {
    #[must_use]
    pub const fn from_flags(force_offline: bool, force_online: bool) -> Self {
        if force_offline {
            Self::ForceOffline
        } else if force_online {
            Self::ForceOnline
        } else {
            Self::Auto
        }
    }
}

/// Testable network connectivity probe abstraction.
pub trait ConnectivityProbe: Send + Sync {
    fn is_online(&self) -> bool;
}

/// Fast non-blocking-bounded TCP connectivity probe (500 ms max timeout).
pub struct TcpConnectivityProbe {
    target: SocketAddr,
    timeout: Duration,
}

impl Default for TcpConnectivityProbe {
    fn default() -> Self {
        Self {
            target: SocketAddr::new(IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)), 443),
            timeout: PROBE_TIMEOUT,
        }
    }
}

impl ConnectivityProbe for TcpConnectivityProbe {
    fn is_online(&self) -> bool {
        TcpStream::connect_timeout(&self.target, self.timeout).is_ok()
    }
}

/// Dynamic Offline ↔ Online mode controller with an atomic streaming safety lock.
pub struct ModeController {
    mode: RuntimeMode,
    override_mode: ModeOverride,
    streaming_locked: Arc<AtomicBool>,
    probe: Box<dyn ConnectivityProbe>,
}

impl ModeController {
    /// Construct a controller with the default 500 ms TCP probe and immediately evaluate initial mode.
    #[must_use]
    pub fn new(override_mode: ModeOverride) -> Self {
        Self::with_probe(override_mode, Box::new(TcpConnectivityProbe::default()))
    }

    /// Construct a controller with a custom `ConnectivityProbe` (for deterministic testing).
    #[must_use]
    pub fn with_probe(override_mode: ModeOverride, probe: Box<dyn ConnectivityProbe>) -> Self {
        let mut ctrl = Self {
            mode: RuntimeMode::Offline,
            override_mode,
            streaming_locked: Arc::new(AtomicBool::new(false)),
            probe,
        };
        ctrl.poll();
        ctrl
    }

    /// Shared atomic lock flag; while `true`, `poll()` is a no-op and refuses mode transitions.
    #[cfg(any(feature = "serial", test))]
    #[must_use]
    pub fn streaming_locked_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.streaming_locked)
    }

    /// Return the currently active `RuntimeMode`.
    #[must_use]
    pub const fn mode(&self) -> RuntimeMode {
        self.mode
    }

    /// Re-evaluate connectivity and switch mode if unlocked.
    ///
    /// While `streaming_locked` is `true`, this is strictly a no-op so an active laser
    /// streaming job is never interrupted or reconfigured mid-cut.
    pub fn poll(&mut self) -> RuntimeMode {
        if self.streaming_locked.load(Ordering::SeqCst) {
            return self.mode;
        }
        self.mode = match self.override_mode {
            ModeOverride::ForceOffline => RuntimeMode::Offline,
            ModeOverride::ForceOnline => RuntimeMode::Online,
            ModeOverride::Auto => {
                if self.probe.is_online() {
                    RuntimeMode::Online
                } else {
                    RuntimeMode::Offline
                }
            }
        };
        self.mode
    }

    /// Subsystems currently booted for the active mode.
    #[must_use]
    pub fn active_modules(&self) -> Vec<&'static str> {
        match self.mode {
            RuntimeMode::Offline => vec![
                "lg-core pre-flight auditor & TUI",
                "embedded offline cut-chart (lg-cli cutchart)",
                "deterministic rule-based auto-fixer (lg-cli fix)",
                "local audit queue (logs/pending_sync/)",
                "local Ollama loopback (http://localhost:11434, if running)",
            ],
            RuntimeMode::Online => vec![
                "lg-core pre-flight auditor & TUI",
                "remote sync flush (lg-cli sync -> logs/synced/)",
                "remote/LAN Ollama & WAN LLM host routing (lg-cli ask)",
            ],
        }
    }

    /// Subsystems powered down in the active mode.
    #[must_use]
    pub fn powered_down_modules(&self) -> Vec<&'static str> {
        match self.mode {
            RuntimeMode::Offline => vec![
                "remote sync flush (lg-cli sync — queued locally)",
                "remote cloud/WAN endpoints",
            ],
            RuntimeMode::Online => {
                vec!["offline-only fallback queueing (use --force-offline to force local queue)"]
            }
        }
    }
}

/// Count queued JSON audit files waiting in `logs/pending_sync/`.
#[must_use]
pub fn count_pending_sync(paths: &PortablePaths) -> usize {
    let Ok(entries) = std::fs::read_dir(&paths.pending_sync_dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "json"))
        .count()
}

/// Queue a compact JSON audit record into `logs/pending_sync/` while running in `Offline` mode.
pub fn queue_offline_audit(
    paths: &PortablePaths,
    file_name: &str,
    report: &AuditReport,
) -> Result<PathBuf> {
    std::fs::create_dir_all(&paths.pending_sync_dir).with_context(|| {
        format!(
            "failed to create pending sync directory '{}'",
            paths.pending_sync_dir.display()
        )
    })?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let safe_name: String = file_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();

    let out_path = paths
        .pending_sync_dir
        .join(format!("audit_{ts}_{safe_name}.json"));
    let payload = serde_json::json!({
        "timestamp_ms": ts,
        "file": file_name,
        "profile_name": report.profile_name,
        "passed": report.passed,
        "error_count": report.error_count,
        "warning_count": report.warning_count,
        "telemetry": report.telemetry,
        "violations": report.violations,
    });
    let json =
        serde_json::to_string_pretty(&payload).context("failed to serialize offline audit log")?;
    std::fs::write(&out_path, json).with_context(|| {
        format!(
            "failed to write offline audit log to '{}'",
            out_path.display()
        )
    })?;

    Ok(out_path)
}

/// Flush queued JSON logs from `logs/pending_sync/` into `logs/synced/` when `Online`.
pub fn flush_pending_sync(paths: &PortablePaths, mode: RuntimeMode) -> Result<usize> {
    if mode == RuntimeMode::Offline {
        let pending = count_pending_sync(paths);
        bail!(
            "Cannot sync while in [OFFLINE] mode ({pending} queued audit log(s) waiting in '{}'). \
             Connect to a network or pass --force-online to flush.",
            paths.pending_sync_dir.display()
        );
    }

    if !paths.pending_sync_dir.exists() {
        return Ok(0);
    }

    std::fs::create_dir_all(&paths.synced_dir).with_context(|| {
        format!(
            "failed to create synced logs directory '{}'",
            paths.synced_dir.display()
        )
    })?;

    let entries = std::fs::read_dir(&paths.pending_sync_dir).with_context(|| {
        format!(
            "failed to read pending sync directory '{}'",
            paths.pending_sync_dir.display()
        )
    })?;

    let mut flushed = 0_usize;
    for entry in entries {
        let entry = entry.context("failed reading pending sync entry")?;
        let src = entry.path();
        if src.extension().is_some_and(|ext| ext == "json")
            && let Some(file_name) = src.file_name()
        {
            let dst = paths.synced_dir.join(file_name);
            std::fs::rename(&src, &dst).with_context(|| {
                format!("failed moving '{}' to '{}'", src.display(), dst.display())
            })?;
            flushed += 1;
        }
    }

    Ok(flushed)
}

#[cfg(test)]
mod tests {
    use lg_core::{MachineProfile, audit_gcode};

    use super::*;

    struct MockProbe {
        online: Arc<AtomicBool>,
    }

    impl ConnectivityProbe for MockProbe {
        fn is_online(&self) -> bool {
            self.online.load(Ordering::SeqCst)
        }
    }

    fn make_temp_portable_root(tag: &str) -> PortablePaths {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("lg_mode_test_{tag}_{}_{nanos}", std::process::id()));
        std::fs::create_dir_all(root.join("profiles")).unwrap();
        PortablePaths::from_exe_path(&root.join("lg-cli"), &root)
    }

    #[test]
    fn transitions_dynamically_and_locks_during_active_streaming() {
        let online_flag = Arc::new(AtomicBool::new(false));
        let mut ctrl = ModeController::with_probe(
            ModeOverride::Auto,
            Box::new(MockProbe {
                online: Arc::clone(&online_flag),
            }),
        );
        assert_eq!(ctrl.mode(), RuntimeMode::Offline);

        // Flip online while unlocked -> transitions to Online.
        online_flag.store(true, Ordering::SeqCst);
        assert_eq!(ctrl.poll(), RuntimeMode::Online);

        // Lock streaming -> flipping offline MUST NOT change mode.
        let lock = ctrl.streaming_locked_handle();
        lock.store(true, Ordering::SeqCst);
        online_flag.store(false, Ordering::SeqCst);
        assert_eq!(ctrl.poll(), RuntimeMode::Online);

        // Unlock streaming -> next poll transitions cleanly to Offline.
        lock.store(false, Ordering::SeqCst);
        assert_eq!(ctrl.poll(), RuntimeMode::Offline);
    }

    #[test]
    fn force_flags_override_probe() {
        let online_flag = Arc::new(AtomicBool::new(true));
        let mut ctrl = ModeController::with_probe(
            ModeOverride::ForceOffline,
            Box::new(MockProbe {
                online: Arc::clone(&online_flag),
            }),
        );
        assert_eq!(ctrl.mode(), RuntimeMode::Offline);
        assert_eq!(ctrl.poll(), RuntimeMode::Offline);
    }

    #[test]
    fn offline_audit_queue_flushes_only_when_online() {
        let paths = make_temp_portable_root("sync");
        let profile = MachineProfile::from_toml_str(
            r#"
[machine]
name = "Test 6kW"
machine_type = "Fiber Laser"
power_watts = 6000
has_rotary = false

[envelope]
x_min_mm = 0.0
x_max_mm = 1524.0
y_min_mm = 0.0
y_max_mm = 3048.0
z_min_mm = 0.0
z_max_mm = 200.0

[limits]
max_feedrate_mm_min = 40000.0
max_power_s_value = 6000.0
"#,
        )
        .unwrap();
        let report = audit_gcode("G21 G90\nG0 X10 Y10\nM30\n", &profile).unwrap();

        let queued = queue_offline_audit(&paths, "part.nc", &report).unwrap();
        assert!(queued.exists());
        assert_eq!(count_pending_sync(&paths), 1);

        // Refuses sync in Offline mode.
        assert!(flush_pending_sync(&paths, RuntimeMode::Offline).is_err());
        assert_eq!(count_pending_sync(&paths), 1);

        // Flushes cleanly in Online mode.
        let flushed = flush_pending_sync(&paths, RuntimeMode::Online).unwrap();
        assert_eq!(flushed, 1);
        assert_eq!(count_pending_sync(&paths), 0);
        assert!(paths.synced_dir.exists());

        let _ = std::fs::remove_dir_all(&paths.root_dir);
    }
}
