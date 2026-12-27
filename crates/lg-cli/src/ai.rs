use std::fmt::Write as _;
use std::io::{self, Write};
use std::path::Path;

use anyhow::{Context, Result, anyhow};
use lg_core::{AuditReport, MachineProfile, Severity, audit_file};
use ollama_rs::Ollama;
use ollama_rs::generation::chat::ChatMessage;
use ollama_rs::generation::chat::request::ChatMessageRequest;
use tokio_stream::StreamExt;

const DEFAULT_OLLAMA_HOST: &str = "http://localhost:11434";
const MAX_DIAGNOSTICS_IN_PROMPT: usize = 25;
const CONTEXT_RADIUS_LINES: usize = 2;

/// Build deterministic, grounded `(system_prompt, user_prompt)` strings for local LLM diagnostics.
#[must_use]
pub fn build_diagnostic_prompt(
    report: &AuditReport,
    profile: &MachineProfile,
    user_question: Option<&str>,
) -> (String, String) {
    let system_prompt = "\
You are an industrial fiber laser and CNC G-code safety engineer. \
Analyze the provided machine profile, pre-flight audit report, job telemetry, and flagged G-code context. \
STRICT GROUNDING RULES: \
1. ONLY reference the exact machine envelope, safety limits, telemetry, line numbers, and G-code lines provided in the user message. \
2. NEVER invent G-code lines, machine capabilities, or material cut parameters that were not provided. \
3. Explain the physical root cause of each Error/Warning and provide concrete, corrected G-code snippets referencing exact 1-indexed line numbers."
        .to_string();

    let mut user = String::new();
    let env = &profile.envelope;
    let lim = &profile.limits;

    let _ = writeln!(user, "## Active Machine Profile");
    let _ = writeln!(
        user,
        "- Name: {} ({}, {} W)",
        profile.machine.name, profile.machine.machine_type, profile.machine.power_watts
    );
    let _ = writeln!(
        user,
        "- Travel Envelope (mm): X[{:.2}, {:.2}], Y[{:.2}, {:.2}], Z[{:.2}, {:.2}]",
        env.x_min_mm, env.x_max_mm, env.y_min_mm, env.y_max_mm, env.z_min_mm, env.z_max_mm
    );
    let _ = writeln!(
        user,
        "- Limits: max_power_s={:.1}, max_feedrate={:.1} mm/min, require_air_assist={}, require_home_before_cut={}",
        lim.max_power_s_value,
        lim.max_feedrate_mm_min,
        lim.require_air_assist_code,
        lim.require_home_before_cut
    );
    let _ = writeln!(
        user,
        "- Rotary Axis Enabled: {}",
        profile.machine.has_rotary
    );
    if let Some(rotary) = &profile.rotary {
        let _ = writeln!(
            user,
            "- Rotary Limits: max_tube_length={:.1} mm, chuck_clearance_min={:.1} mm, continuous_rotation={}",
            rotary.max_tube_length_mm, rotary.chuck_clearance_min_mm, rotary.continuous_rotation
        );
    }

    let tel = &report.telemetry;
    let _ = writeln!(user);
    let _ = writeln!(user, "## Job Telemetry & Audit Summary");
    let _ = writeln!(
        user,
        "- Audit Result: {} ({} error(s), {} warning(s), {} block(s))",
        if report.passed { "PASS" } else { "FAIL" },
        report.error_count,
        report.warning_count,
        tel.total_blocks
    );
    if let Some(bb) = tel.bounding_box {
        let _ = writeln!(
            user,
            "- Job Bounding Box (mm): X[{:.2}, {:.2}], Y[{:.2}, {:.2}], Z[{:.2}, {:.2}]",
            bb.x_min_mm, bb.x_max_mm, bb.y_min_mm, bb.y_max_mm, bb.z_min_mm, bb.z_max_mm
        );
    }
    let _ = writeln!(
        user,
        "- Distances & Pierces: cut={:.2} mm, rapid={:.2} mm, pierces={}, est_time={:.2} s",
        tel.cut_distance_mm, tel.rapid_distance_mm, tel.pierce_count, tel.estimated_time_sec
    );
    let _ = writeln!(
        user,
        "- Peaks: max_S={:.1}, max_F={:.1} mm/min",
        tel.max_power_seen, tel.max_feedrate_seen_mm_min
    );

    let _ = writeln!(user);
    let _ = writeln!(user, "## Flagged Diagnostics & G-Code Context");
    if report.violations.is_empty() {
        let _ = writeln!(user, "No errors or warnings were flagged by laser-guard.");
    } else {
        let total = report.violations.len();
        let shown = total.min(MAX_DIAGNOSTICS_IN_PROMPT);
        let _ = writeln!(
            user,
            "Showing {shown} of {total} diagnostic(s) with +/-{CONTEXT_RADIUS_LINES} lines of context:"
        );
        for (idx, v) in report.violations.iter().take(shown).enumerate() {
            let sev = match v.severity {
                Severity::Error => "ERROR",
                Severity::Warning => "WARNING",
            };
            let _ = writeln!(
                user,
                "\n{}. [{}] Line {} ({:?}): {}",
                idx + 1,
                sev,
                v.line,
                v.rule,
                v.message
            );
            if !report.source_lines.is_empty() {
                let target_0 = v
                    .line
                    .saturating_sub(1)
                    .min(report.source_lines.len().saturating_sub(1));
                let start = target_0.saturating_sub(CONTEXT_RADIUS_LINES);
                let end = (target_0 + CONTEXT_RADIUS_LINES)
                    .min(report.source_lines.len().saturating_sub(1));
                let _ = writeln!(user, "```gcode");
                for (i, src_line) in report
                    .source_lines
                    .iter()
                    .enumerate()
                    .take(end + 1)
                    .skip(start)
                {
                    let marker = if i == target_0 { ">>>" } else { "   " };
                    let _ = writeln!(user, "{marker} {:>4} | {src_line}", i + 1);
                }
                let _ = writeln!(user, "```");
            }
        }
    }

    let _ = writeln!(user);
    let _ = writeln!(user, "## Request");
    if let Some(q) = user_question.filter(|s| !s.trim().is_empty()) {
        let _ = writeln!(user, "{q}");
    } else {
        let _ = writeln!(
            user,
            "Provide a concise root-cause diagnosis for each flagged violation and concrete G-code fixes safe for this machine profile."
        );
    }

    (system_prompt, user)
}

/// Parse an Ollama URL (e.g. `http://localhost:11434`, `192.168.1.5:11434`) into `(host, port)`.
pub fn parse_ollama_host(raw: &str) -> Result<(String, u16)> {
    let trimmed = raw.trim().trim_end_matches('/');
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{trimmed}")
    };

    let (scheme, rest) = with_scheme
        .split_once("://")
        .ok_or_else(|| anyhow!("invalid Ollama host URL '{raw}'"))?;

    let authority = rest.split('/').next().unwrap_or(rest);
    if authority.is_empty() {
        return Err(anyhow!("empty hostname in Ollama URL '{raw}'"));
    }

    let default_port: u16 = if scheme.eq_ignore_ascii_case("https") {
        443
    } else {
        11_434
    };

    if let Some((host_part, port_str)) = authority.rsplit_once(':')
        && !host_part.is_empty()
        && !port_str.contains(']')
    {
        let port: u16 = port_str
            .parse()
            .with_context(|| format!("invalid port '{port_str}' in Ollama URL '{raw}'"))?;
        return Ok((format!("{scheme}://{host_part}"), port));
    }

    Ok((format!("{scheme}://{authority}"), default_port))
}

/// Entry point for `lg-cli ask`.
pub fn run_ask(
    file: &Path,
    profile_path: &Path,
    model: &str,
    host_arg: Option<&str>,
    question: Option<&str>,
) -> Result<()> {
    let profile = MachineProfile::from_path(profile_path)
        .with_context(|| format!("could not load profile '{}'", profile_path.display()))?;
    let report = audit_file(file, &profile)
        .with_context(|| format!("could not audit G-code '{}'", file.display()))?;

    let env_host = std::env::var("OLLAMA_HOST").ok();
    let raw_host = host_arg
        .or(env_host.as_deref())
        .unwrap_or(DEFAULT_OLLAMA_HOST);
    let (host, port) = parse_ollama_host(raw_host)?;

    let (system_prompt, user_prompt) = build_diagnostic_prompt(&report, &profile, question);

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("failed to initialize Tokio runtime for Ollama client")?;

    rt.block_on(stream_ollama_response(
        &host,
        port,
        raw_host,
        model,
        system_prompt,
        user_prompt,
    ))
}

async fn stream_ollama_response(
    host: &str,
    port: u16,
    display_host: &str,
    model: &str,
    system_prompt: String,
    user_prompt: String,
) -> Result<()> {
    let ollama = Ollama::builder().host(host).port(port).build();
    let request = ChatMessageRequest::new(
        model.to_string(),
        vec![
            ChatMessage::system(system_prompt),
            ChatMessage::user(user_prompt),
        ],
    );

    let mut stream = ollama
        .send_chat_messages_stream(request)
        .await
        .map_err(|err| {
            anyhow!(
                "Could not connect to Ollama at {display_host}. Is `ollama serve` running? ({err})"
            )
        })?;

    let mut stdout = io::stdout();
    while let Some(chunk) = stream.next().await {
        let resp = chunk.map_err(|err| {
            anyhow!("Ollama stream error from {display_host} (model '{model}'): {err}")
        })?;
        if !resp.message.content.is_empty() {
            stdout
                .write_all(resp.message.content.as_bytes())
                .context("failed writing Ollama response token to stdout")?;
            stdout
                .flush()
                .context("failed flushing stdout during Ollama stream")?;
        }
    }
    writeln!(stdout).context("failed writing trailing newline")?;
    stdout.flush().context("failed final stdout flush")?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn workspace_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf()
    }

    #[test]
    fn diagnostic_prompt_includes_envelope_violations_and_context() {
        let root = workspace_root();
        let profile =
            MachineProfile::from_path(&root.join("profiles").join("laser_sys2_6kw_hybrid.toml"))
                .unwrap();
        let report = audit_file(
            &root.join("fixtures").join("invalid_oob_and_power.nc"),
            &profile,
        )
        .unwrap();

        let (system, user) =
            build_diagnostic_prompt(&report, &profile, Some("Why did line 11 fail?"));

        assert!(system.contains("industrial fiber laser"));
        assert!(user.contains("X[0.00, 1524.00]"));
        assert!(user.contains("Y[0.00, 3048.00]"));
        assert!(user.contains("max_power_s=6000.0"));
        assert!(user.contains("Line 7"));
        assert!(user.contains("Line 11"));
        assert!(user.contains("Line 13"));
        assert!(user.contains(">>>    7 | M3 S8500"));
        assert!(user.contains(">>>   11 | G1 X1600.0 Y3200.0"));
        // Surrounding ±2 lines of context around line 7 (e.g. line 5) and line 11 (e.g. line 9)
        assert!(user.contains("   5 | G0 X100.0 Y100.0 Z5.0"));
        assert!(user.contains("   9 | G1 X500.0 Y500.0 F50000"));
        assert!(user.contains("Why did line 11 fail?"));
    }

    #[test]
    fn parse_ollama_host_handles_urls_and_defaults() {
        let (h, p) = parse_ollama_host("http://localhost:11434").unwrap();
        assert_eq!(h, "http://localhost");
        assert_eq!(p, 11434);

        let (h, p) = parse_ollama_host("192.168.1.42:11435").unwrap();
        assert_eq!(h, "http://192.168.1.42");
        assert_eq!(p, 11435);

        let (h, p) = parse_ollama_host("http://localhost/").unwrap();
        assert_eq!(h, "http://localhost");
        assert_eq!(p, 11434);
    }
}
