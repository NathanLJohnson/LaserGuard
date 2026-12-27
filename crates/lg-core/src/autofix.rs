use serde::{Deserialize, Serialize};

use crate::auditor::{AuditReport, RuleCode};
use crate::profile::MachineProfile;
use crate::state::LaserState;

/// Kind of edit proposed by the deterministic offline auto-fixer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixAction {
    ReplaceLine,
    InsertBefore,
    InsertHeader,
    AppendFooter,
    ManualGeometryAdjust,
}

/// Concrete, deterministic G-code fix suggestion produced without an LLM.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixSuggestion {
    /// 1-indexed line number targeted by this fix.
    pub line: usize,
    pub rule: RuleCode,
    pub action: FixAction,
    pub description: String,
    pub original_line: Option<String>,
    pub suggested_gcode: String,
}

/// Generate concrete, line-numbered deterministic fixes for an `AuditReport` without any AI/network.
#[must_use]
pub fn suggest_fixes(report: &AuditReport, profile: &MachineProfile) -> Vec<FixSuggestion> {
    let mut fixes = Vec::new();

    for violation in &report.violations {
        let raw_line = report
            .source_lines
            .get(violation.line.saturating_sub(1))
            .cloned();

        match violation.rule {
            RuleCode::PowerLimitExceeded => {
                let clamped = format!("{:.0}", profile.limits.max_power_s_value);
                let replaced = raw_line
                    .as_deref()
                    .map(|l| replace_gcode_word(l, 'S', &clamped))
                    .unwrap_or_else(|| format!("S{clamped}"));
                fixes.push(FixSuggestion {
                    line: violation.line,
                    rule: violation.rule,
                    action: FixAction::ReplaceLine,
                    description: format!(
                        "Clamp laser power S to profile maximum S{:.0}",
                        profile.limits.max_power_s_value
                    ),
                    original_line: raw_line,
                    suggested_gcode: replaced,
                });
            }
            RuleCode::FeedrateExceeded => {
                let clamped = format!("{:.0}", profile.limits.max_feedrate_mm_min);
                let replaced = raw_line
                    .as_deref()
                    .map(|l| replace_gcode_word(l, 'F', &clamped))
                    .unwrap_or_else(|| format!("F{clamped}"));
                fixes.push(FixSuggestion {
                    line: violation.line,
                    rule: violation.rule,
                    action: FixAction::ReplaceLine,
                    description: format!(
                        "Clamp feedrate F to profile maximum F{:.0} mm/min",
                        profile.limits.max_feedrate_mm_min
                    ),
                    original_line: raw_line,
                    suggested_gcode: replaced,
                });
            }
            RuleCode::LaserOnDuringRapid => {
                let is_dynamic = report
                    .line_states
                    .get(violation.line.saturating_sub(1))
                    .is_some_and(|st| st.laser == LaserState::OnDynamic);
                let insert_cmd = if is_dynamic { "S0" } else { "M5" };
                let desc = if is_dynamic {
                    "Insert S0 before rapid move to extinguish M4 dynamic beam".to_string()
                } else {
                    "Insert M5 (laser off) before rapid positioning move (G0)".to_string()
                };
                fixes.push(FixSuggestion {
                    line: violation.line,
                    rule: violation.rule,
                    action: FixAction::InsertBefore,
                    description: desc,
                    original_line: raw_line,
                    suggested_gcode: insert_cmd.to_string(),
                });
            }
            RuleCode::LaserOnWithoutFeedrate => {
                let safe_feed = profile.limits.max_feedrate_mm_min.min(3_000.0);
                let updated = raw_line
                    .as_deref()
                    .map(|l| format!("{} F{safe_feed:.0}", l.trim_end()))
                    .unwrap_or_else(|| format!("F{safe_feed:.0}"));
                fixes.push(FixSuggestion {
                    line: violation.line,
                    rule: violation.rule,
                    action: FixAction::ReplaceLine,
                    description: format!(
                        "Add explicit positive feedrate F{safe_feed:.0} mm/min to cutting block"
                    ),
                    original_line: raw_line,
                    suggested_gcode: updated,
                });
            }
            RuleCode::MissingUnitsDeclaration => {
                fixes.push(FixSuggestion {
                    line: 1,
                    rule: violation.rule,
                    action: FixAction::InsertHeader,
                    description: "Declare millimeter units explicitly at program header"
                        .to_string(),
                    original_line: None,
                    suggested_gcode: "G21".to_string(),
                });
            }
            RuleCode::MissingPositioningDeclaration => {
                fixes.push(FixSuggestion {
                    line: 1,
                    rule: violation.rule,
                    action: FixAction::InsertHeader,
                    description: "Declare absolute positioning mode explicitly at program header"
                        .to_string(),
                    original_line: None,
                    suggested_gcode: "G90".to_string(),
                });
            }
            RuleCode::LaserLeftOnAtEnd => {
                fixes.push(FixSuggestion {
                    line: violation.line,
                    rule: violation.rule,
                    action: FixAction::AppendFooter,
                    description: "Turn laser off before program termination".to_string(),
                    original_line: None,
                    suggested_gcode: "M5".to_string(),
                });
            }
            RuleCode::MissingProgramEnd => {
                fixes.push(FixSuggestion {
                    line: violation.line,
                    rule: violation.rule,
                    action: FixAction::AppendFooter,
                    description: "Add explicit program end code at footer".to_string(),
                    original_line: None,
                    suggested_gcode: "M30".to_string(),
                });
            }
            RuleCode::MissingHomeBeforeCut => {
                fixes.push(FixSuggestion {
                    line: violation.line,
                    rule: violation.rule,
                    action: FixAction::InsertBefore,
                    description: "Home machine before enabling laser emission".to_string(),
                    original_line: raw_line,
                    suggested_gcode: "G28".to_string(),
                });
            }
            RuleCode::MissingAirAssist => {
                let code = profile
                    .limits
                    .air_assist_codes
                    .first()
                    .copied()
                    .unwrap_or(8);
                fixes.push(FixSuggestion {
                    line: violation.line,
                    rule: violation.rule,
                    action: FixAction::InsertBefore,
                    description: format!("Enable assist gas (M{code}) before firing laser"),
                    original_line: raw_line,
                    suggested_gcode: format!("M{code}"),
                });
            }
            RuleCode::TravelEnvelopeViolation
            | RuleCode::RotaryNotSupported
            | RuleCode::RotaryChuckClearance
            | RuleCode::RotaryLimitViolation => {
                let env = &profile.envelope;
                fixes.push(FixSuggestion {
                    line: violation.line,
                    rule: violation.rule,
                    action: FixAction::ManualGeometryAdjust,
                    description: format!(
                        "Re-nest or offset part in CAM to fit envelope X[{:.0}..{:.0}] Y[{:.0}..{:.0}] Z[{:.0}..{:.0}] mm ({})",
                        env.x_min_mm,
                        env.x_max_mm,
                        env.y_min_mm,
                        env.y_max_mm,
                        env.z_min_mm,
                        env.z_max_mm,
                        violation.message
                    ),
                    original_line: raw_line,
                    suggested_gcode: format!("; ADJUST CAM ORIGIN/NEST FOR LINE {}", violation.line),
                });
            }
            RuleCode::UnresolvedVariable => {}
        }
    }

    fixes
}

/// Replace the numeric argument of a G-code word letter (outside comments) in `line`.
fn replace_gcode_word(line: &str, target_letter: char, new_value: &str) -> String {
    let target_upper = target_letter.to_ascii_uppercase();
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len() + new_value.len());
    let mut idx = 0;
    let mut in_paren = false;
    let mut in_semicolon = false;

    while idx < chars.len() {
        let ch = chars[idx];
        if ch == ';' && !in_paren {
            in_semicolon = true;
        } else if ch == '(' && !in_semicolon {
            in_paren = true;
        } else if ch == ')' && in_paren {
            in_paren = false;
        }

        if !in_paren && !in_semicolon && ch.to_ascii_uppercase() == target_upper {
            let mut end = idx + 1;
            if end < chars.len() && matches!(chars[end], '+' | '-') {
                end += 1;
            }
            let num_start = end;
            while end < chars.len() && (chars[end].is_ascii_digit() || chars[end] == '.') {
                end += 1;
            }
            if end > num_start {
                out.push(ch);
                out.push_str(new_value);
                idx = end;
                continue;
            }
        }

        out.push(ch);
        idx += 1;
    }

    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::{audit_file, audit_gcode};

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
    fn suggests_deterministic_fixes_for_invalid_fixture() {
        let root = workspace_root();
        let profile =
            MachineProfile::from_path(&root.join("profiles").join("laser_sys2_6kw_hybrid.toml"))
                .unwrap();
        let report = audit_file(
            &root.join("fixtures").join("invalid_oob_and_power.nc"),
            &profile,
        )
        .unwrap();

        let fixes = suggest_fixes(&report, &profile);
        assert!(fixes.iter().any(|f| {
            f.rule == RuleCode::PowerLimitExceeded && f.line == 7 && f.suggested_gcode == "M3 S6000"
        }));
        assert!(fixes.iter().any(|f| {
            f.rule == RuleCode::FeedrateExceeded
                && f.line == 9
                && f.suggested_gcode == "G1 X500.0 Y500.0 F40000"
        }));
        assert!(fixes.iter().any(|f| {
            f.rule == RuleCode::LaserOnDuringRapid
                && f.line == 13
                && f.action == FixAction::InsertBefore
                && f.suggested_gcode == "M5"
        }));
    }

    #[test]
    fn suggests_header_footer_and_m4_s0_fixes() {
        let root = workspace_root();
        let mut profile =
            MachineProfile::from_path(&root.join("profiles").join("laser_sys2_6kw_hybrid.toml"))
                .unwrap();
        profile.limits.require_air_assist_code = false;

        let gcode = "M4 S2000\nG0 X100.0 Y100.0\n";
        let report = audit_gcode(gcode, &profile).unwrap();
        let fixes = suggest_fixes(&report, &profile);

        assert!(
            fixes
                .iter()
                .any(|f| { f.rule == RuleCode::LaserOnDuringRapid && f.suggested_gcode == "S0" })
        );
        assert!(fixes.iter().any(|f| {
            f.rule == RuleCode::MissingUnitsDeclaration && f.suggested_gcode == "G21"
        }));
        assert!(fixes.iter().any(|f| {
            f.rule == RuleCode::MissingPositioningDeclaration && f.suggested_gcode == "G90"
        }));
        assert!(
            fixes
                .iter()
                .any(|f| { f.rule == RuleCode::LaserLeftOnAtEnd && f.suggested_gcode == "M5" })
        );
        assert!(
            fixes
                .iter()
                .any(|f| { f.rule == RuleCode::MissingProgramEnd && f.suggested_gcode == "M30" })
        );
    }
}
