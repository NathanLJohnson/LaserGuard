use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use lg_core::{AuditReport, MachineProfile, PortablePaths, Severity, audit_file};
use serialport::{SerialPort, SerialPortType};

/// GRBL real-time feed-hold command byte (`!`).
pub const GRBL_FEED_HOLD: u8 = 0x21;
/// GRBL real-time soft-reset command byte (`Ctrl-X`).
pub const GRBL_SOFT_RESET: u8 = 0x18;

const RESPONSE_POLL_SLICE: Duration = Duration::from_millis(250);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(5);

/// Testable serial transport abstraction for G-code streaming.
pub trait SerialTransport {
    fn write_line(&mut self, line: &str) -> Result<()>;
    fn read_line(&mut self) -> Result<String>;
    fn send_raw_byte(&mut self, byte: u8) -> Result<()>;
}

/// Summary of a completed serial streaming session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StreamSummary {
    pub lines_sent: usize,
    pub total_source_lines: usize,
}

/// Wrapper around a real `serialport::SerialPort` with buffered line reading.
pub struct HardwareSerialTransport {
    writer: Box<dyn SerialPort>,
    reader: BufReader<Box<dyn SerialPort>>,
}

impl HardwareSerialTransport {
    pub fn open(port_name: &str, baud: u32) -> Result<Self> {
        let writer = serialport::new(port_name, baud)
            .timeout(RESPONSE_POLL_SLICE)
            .open()
            .with_context(|| format!("failed to open serial port '{port_name}' at {baud} baud"))?;
        let reader_port = writer
            .try_clone()
            .with_context(|| format!("failed to clone serial port handle for '{port_name}'"))?;
        Ok(Self {
            writer,
            reader: BufReader::new(reader_port),
        })
    }
}

impl SerialTransport for HardwareSerialTransport {
    fn write_line(&mut self, line: &str) -> Result<()> {
        self.writer
            .write_all(line.as_bytes())
            .context("failed writing G-code line to serial port")?;
        self.writer
            .write_all(b"\n")
            .context("failed writing newline to serial port")?;
        self.writer
            .flush()
            .context("failed flushing serial port after write_line")?;
        Ok(())
    }

    fn read_line(&mut self) -> Result<String> {
        let mut buf = String::new();
        self.reader
            .read_line(&mut buf)
            .context("failed reading response line from serial port")?;
        Ok(buf)
    }

    fn send_raw_byte(&mut self, byte: u8) -> Result<()> {
        self.writer
            .write_all(&[byte])
            .with_context(|| format!("failed writing raw byte 0x{byte:02x} to serial port"))?;
        self.writer
            .flush()
            .context("failed flushing serial port after send_raw_byte")?;
        Ok(())
    }
}

/// Simulated transport used when `--dry-run` is active (never opens physical hardware).
pub struct DryRunTransport {
    port_label: String,
    baud: u32,
}

impl DryRunTransport {
    #[must_use]
    pub fn new(port_label: impl Into<String>, baud: u32) -> Self {
        Self {
            port_label: port_label.into(),
            baud,
        }
    }
}

impl SerialTransport for DryRunTransport {
    fn write_line(&mut self, line: &str) -> Result<()> {
        eprintln!("[dry-run {} @ {}] TX: {line}", self.port_label, self.baud);
        Ok(())
    }

    fn read_line(&mut self) -> Result<String> {
        Ok("ok\n".to_string())
    }

    fn send_raw_byte(&mut self, byte: u8) -> Result<()> {
        eprintln!(
            "[dry-run {} @ {}] TX RAW: 0x{byte:02X}",
            self.port_label, self.baud
        );
        Ok(())
    }
}

/// List all available serial ports detected on this host.
pub fn list_ports() -> Result<()> {
    let ports = serialport::available_ports().context("failed to enumerate serial ports")?;
    if ports.is_empty() {
        println!("No serial ports detected.");
        return Ok(());
    }

    println!("Available serial ports ({}):", ports.len());
    for port in ports {
        match port.port_type {
            SerialPortType::UsbPort(info) => {
                let mfg = info.manufacturer.as_deref().unwrap_or("unknown");
                let prod = info.product.as_deref().unwrap_or("USB Serial");
                println!(
                    "  {}  [USB VID:{:04x} PID:{:04x}] {} - {}",
                    port.port_name, info.vid, info.pid, mfg, prod
                );
            }
            SerialPortType::PciPort => println!("  {}  [PCI]", port.port_name),
            SerialPortType::BluetoothPort => println!("  {}  [Bluetooth]", port.port_name),
            SerialPortType::Unknown => println!("  {}  [Unknown]", port.port_name),
        }
    }
    Ok(())
}

/// Mandatory pre-flight safety check before any serial port is opened.
///
/// Returns `Ok(())` when streaming is permitted, or `Err` explaining why streaming was blocked.
pub fn check_preflight_gate(report: &AuditReport, force: bool) -> Result<()> {
    if report.error_count > 0 && !force {
        bail!(
            "PRE-FLIGHT GATE BLOCKED STREAMING: {} error(s) detected against profile '{}'. \
             Fix violations before running on hardware (or pass --force to override).",
            report.error_count,
            report.profile_name
        );
    }
    Ok(())
}

/// Strip UTF-8 BOM, inline `(...)` and `;...` comments, and non-executable tape framing
/// (`%` delimiters and bare `O<digits>` program headers) that would trip GRBL `error:20`.
#[must_use]
pub fn strip_gcode_comments(raw: &str) -> String {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut out = String::with_capacity(raw.len());
    let mut paren_depth = 0_usize;

    for ch in raw.chars() {
        match ch {
            ';' if paren_depth == 0 => break,
            '(' => paren_depth += 1,
            ')' => paren_depth = paren_depth.saturating_sub(1),
            _ if paren_depth == 0 => out.push(ch),
            _ => {}
        }
    }

    let trimmed = out.trim();
    if trimmed == "%" {
        return String::new();
    }
    if let Some(rest) = trimmed
        .strip_prefix('O')
        .or_else(|| trimmed.strip_prefix('o'))
        && !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_digit())
    {
        return String::new();
    }

    trimmed.to_string()
}

/// Immediately issue laser-off + GRBL feed-hold + soft-reset on the transport.
pub fn trigger_estop<T: SerialTransport>(transport: &mut T) {
    let _ = transport.write_line("M5");
    let _ = transport.send_raw_byte(GRBL_FEED_HOLD);
    let _ = transport.send_raw_byte(GRBL_SOFT_RESET);
}

/// Stream cleaned G-code lines over `transport` with line-by-line `ok` handshaking and E-stop support.
pub fn stream_gcode<T: SerialTransport>(
    source_lines: &[String],
    transport: &mut T,
    abort: &AtomicBool,
) -> Result<StreamSummary> {
    let cleaned: Vec<(usize, String)> = source_lines
        .iter()
        .enumerate()
        .filter_map(|(idx, raw)| {
            let line = strip_gcode_comments(raw);
            if line.is_empty() {
                None
            } else {
                Some((idx + 1, line))
            }
        })
        .collect();

    let total_sendable = cleaned.len();
    let mut sent = 0_usize;

    for (line_num, line) in &cleaned {
        if abort.load(Ordering::SeqCst) {
            trigger_estop(transport);
            bail!(
                "E-STOP TRIGGERED before line {line_num} ({sent}/{total_sendable} sent): \
                 sent M5, feed-hold (0x21), and soft-reset (0x18)"
            );
        }

        transport
            .write_line(line)
            .with_context(|| format!("failed transmitting line {line_num}: '{line}'"))?;
        sent += 1;
        eprintln!("[{sent}/{total_sendable}] line {line_num}: {line}");

        let deadline = Instant::now() + RESPONSE_TIMEOUT;
        loop {
            if abort.load(Ordering::SeqCst) {
                trigger_estop(transport);
                bail!(
                    "E-STOP TRIGGERED while waiting for controller ack on line {line_num}: \
                     sent M5, feed-hold (0x21), and soft-reset (0x18)"
                );
            }

            match transport.read_line() {
                Ok(resp) => {
                    let trimmed = resp.trim();
                    if trimmed.is_empty() {
                        if Instant::now() >= deadline {
                            let _ = transport.write_line("M5");
                            bail!(
                                "controller response timeout on line {line_num} ('{line}'); sent M5"
                            );
                        }
                        continue;
                    }

                    let lower = trimmed.to_ascii_lowercase();
                    if lower.starts_with("ok") {
                        break;
                    }
                    if lower.starts_with("error") || lower.starts_with("alarm") {
                        let _ = transport.write_line("M5");
                        bail!(
                            "controller rejected line {line_num} ('{line}') with '{trimmed}'; \
                             halted streaming and sent M5"
                        );
                    }
                }
                Err(err) => {
                    let is_timeout = err
                        .chain()
                        .filter_map(|cause| cause.downcast_ref::<io::Error>())
                        .any(|io_err| io_err.kind() == io::ErrorKind::TimedOut);

                    if is_timeout && Instant::now() < deadline {
                        continue;
                    }

                    let _ = transport.write_line("M5");
                    return Err(err).with_context(|| {
                        format!("serial read failure waiting for ack on line {line_num}; sent M5")
                    });
                }
            }
        }
    }

    Ok(StreamSummary {
        lines_sent: sent,
        total_source_lines: source_lines.len(),
    })
}

/// RAII guard that locks Offline ↔ Online mode transitions while serial streaming is active.
struct StreamingLockGuard(Arc<AtomicBool>);

impl StreamingLockGuard {
    fn acquire(flag: Arc<AtomicBool>) -> Self {
        flag.store(true, Ordering::SeqCst);
        Self(flag)
    }
}

impl Drop for StreamingLockGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

/// Entry point for `lg-cli stream`.
#[allow(clippy::too_many_arguments)]
pub fn run_stream(
    file: &Path,
    profile_path: &Path,
    port: &str,
    baud: u32,
    dry_run: bool,
    force: bool,
    paths: &PortablePaths,
    streaming_locked: Arc<AtomicBool>,
) -> Result<ExitCode> {
    let resolved_profile = paths.resolve_profile_path(profile_path);
    let profile = MachineProfile::from_path(&resolved_profile)
        .with_context(|| format!("could not load profile '{}'", resolved_profile.display()))?;
    let report = audit_file(file, &profile)
        .with_context(|| format!("could not audit G-code '{}'", file.display()))?;

    if let Err(gate_err) = check_preflight_gate(&report, force) {
        eprintln!("{gate_err}");
        for v in report
            .violations
            .iter()
            .filter(|v| v.severity == Severity::Error)
        {
            eprintln!("  [ERROR] line {:>4}: {}", v.line, v.message);
        }
        return Ok(ExitCode::from(1));
    }

    if report.error_count > 0 && force {
        eprintln!(
            "WARNING: --force specified; bypassing {} pre-flight audit error(s)!",
            report.error_count
        );
    }

    let _mode_lock = StreamingLockGuard::acquire(streaming_locked);

    let abort = Arc::new(AtomicBool::new(false));
    let abort_signal = Arc::clone(&abort);
    if let Err(err) = ctrlc::set_handler(move || {
        abort_signal.store(true, Ordering::SeqCst);
    }) {
        return Err(anyhow!("failed to install Ctrl+C E-stop handler: {err}"));
    }

    let summary = if dry_run {
        let mut transport = DryRunTransport::new(port, baud);
        stream_gcode(&report.source_lines, &mut transport, &abort)?
    } else {
        let mut transport = HardwareSerialTransport::open(port, baud)?;
        stream_gcode(&report.source_lines, &mut transport, &abort)?
    };

    println!(
        "Stream complete ({}): sent {} G-code block(s) from {} source line(s).",
        if dry_run { "dry-run" } else { port },
        summary.lines_sent,
        summary.total_source_lines
    );
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::path::PathBuf;

    use super::*;

    struct MockTransport {
        sent_lines: Vec<String>,
        sent_raw_bytes: Vec<u8>,
        responses: VecDeque<String>,
    }

    impl MockTransport {
        fn with_ok_responses(count: usize) -> Self {
            Self {
                sent_lines: Vec::new(),
                sent_raw_bytes: Vec::new(),
                responses: (0..count).map(|_| "ok\n".to_string()).collect(),
            }
        }

        fn with_responses(responses: Vec<&str>) -> Self {
            Self {
                sent_lines: Vec::new(),
                sent_raw_bytes: Vec::new(),
                responses: responses.into_iter().map(ToString::to_string).collect(),
            }
        }
    }

    impl SerialTransport for MockTransport {
        fn write_line(&mut self, line: &str) -> Result<()> {
            self.sent_lines.push(line.to_string());
            Ok(())
        }

        fn read_line(&mut self) -> Result<String> {
            Ok(self
                .responses
                .pop_front()
                .unwrap_or_else(|| "ok\n".to_string()))
        }

        fn send_raw_byte(&mut self, byte: u8) -> Result<()> {
            self.sent_raw_bytes.push(byte);
            Ok(())
        }
    }

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    #[test]
    fn stream_gcode_succeeds_on_valid_fixture_and_strips_comments() {
        let root = workspace_root();
        let profile =
            MachineProfile::from_path(&root.join("profiles").join("laser_sys2_6kw_hybrid.toml"))
                .unwrap();
        let report = audit_file(
            &root.join("fixtures").join("valid_5x10_bracket.nc"),
            &profile,
        )
        .unwrap();

        assert!(check_preflight_gate(&report, false).is_ok());

        let mut mock = MockTransport::with_ok_responses(64);
        let abort = AtomicBool::new(false);
        let summary = stream_gcode(&report.source_lines, &mut mock, &abort).unwrap();

        assert!(summary.lines_sent > 0);
        assert!(summary.lines_sent < report.source_lines.len());
        assert_eq!(mock.sent_lines.len(), summary.lines_sent);
        assert!(
            mock.sent_lines
                .iter()
                .all(|l| !l.is_empty() && !l.contains(';') && !l.contains('('))
        );
    }

    #[test]
    fn stream_gcode_aborts_and_sends_m5_on_controller_error() {
        let lines = vec![
            "G21 (metric)".to_string(),
            "G90".to_string(),
            "G1 X10 Y10 F1000".to_string(),
        ];
        let mut mock = MockTransport::with_responses(vec!["ok\n", "error:20\n"]);
        let abort = AtomicBool::new(false);

        let err = stream_gcode(&lines, &mut mock, &abort).unwrap_err();
        let msg = format!("{err:#}");
        assert!(msg.contains("line 2"));
        assert!(msg.contains("error:20"));
        assert_eq!(mock.sent_lines.last().map(String::as_str), Some("M5"));
    }

    #[test]
    fn stream_gcode_triggers_estop_when_abort_flag_is_set() {
        let lines = vec!["G21".to_string(), "G0 X10 Y10".to_string()];
        let mut mock = MockTransport::with_ok_responses(4);
        let abort = AtomicBool::new(true);

        let err = stream_gcode(&lines, &mut mock, &abort).unwrap_err();
        assert!(format!("{err:#}").contains("E-STOP TRIGGERED"));
        assert_eq!(mock.sent_lines, vec!["M5".to_string()]);
        assert_eq!(mock.sent_raw_bytes, vec![GRBL_FEED_HOLD, GRBL_SOFT_RESET]);
    }

    #[test]
    fn preflight_gate_refuses_invalid_fixture_without_force() {
        let root = workspace_root();
        let profile =
            MachineProfile::from_path(&root.join("profiles").join("laser_sys2_6kw_hybrid.toml"))
                .unwrap();
        let report = audit_file(
            &root.join("fixtures").join("invalid_oob_and_power.nc"),
            &profile,
        )
        .unwrap();

        assert!(check_preflight_gate(&report, false).is_err());
        assert!(check_preflight_gate(&report, true).is_ok());
    }

    #[test]
    fn strip_gcode_comments_strips_bom_percent_and_program_headers() {
        assert_eq!(strip_gcode_comments("\u{feff}G21 (metric)"), "G21");
        assert_eq!(strip_gcode_comments("%"), "");
        assert_eq!(strip_gcode_comments("O1001 (FLANGE PART)"), "");
        assert_eq!(
            strip_gcode_comments("N10 G01 X10 Y20 ; cut"),
            "N10 G01 X10 Y20"
        );
    }
}
