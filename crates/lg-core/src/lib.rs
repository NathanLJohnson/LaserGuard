//! Core pure-Rust auditing library for `laser-guard`.
//!
//! Provides TOML machine profile loading, RS-274 modal G-code state tracking,
//! safety interlock auditing, and job telemetry computation with zero OS or
//! hardware dependencies.

pub mod auditor;
pub mod autofix;
pub mod cutchart;
pub mod error;
pub mod portable;
pub mod profile;
pub mod state;

pub use auditor::{
    AuditReport, BoundingBox, RuleCode, SegmentKind, Severity, SourceSpan, Telemetry,
    ToolpathSegment, Violation, audit_file, audit_gcode,
};
pub use autofix::{FixAction, FixSuggestion, suggest_fixes};
pub use cutchart::{CutChartEntry, EMBEDDED_CUT_CHART, query_cut_chart};
pub use error::{LgError, Result};
pub use portable::PortablePaths;
pub use profile::{MachineInfo, MachineProfile, RotaryConfig, SafetyLimits, TravelEnvelope};
pub use state::{
    ArcCenterMode, LaserState, MM_PER_INCH, ModalState, MotionMode, Position, PositioningMode,
    Units,
};

#[cfg(test)]
mod tests {
    use super::*;

    fn test_profile() -> MachineProfile {
        MachineProfile::from_toml_str(
            r#"
[machine]
name = "Test 6kW Hybrid"
machine_type = "Hybrid Fiber Laser"
power_watts = 6000
has_rotary = true

[envelope]
x_min_mm = 0.0
x_max_mm = 1524.0
y_min_mm = 0.0
y_max_mm = 3048.0
z_min_mm = 0.0
z_max_mm = 200.0

[rotary]
max_tube_length_mm = 3000.0
chuck_clearance_min_mm = 120.0
continuous_rotation = true

[limits]
max_feedrate_mm_min = 40000.0
rapid_feedrate_mm_min = 80000.0
max_power_s_value = 6000.0
require_air_assist_code = true
air_assist_codes = [7, 8]
require_home_before_cut = false
"#,
        )
        .unwrap()
    }

    #[test]
    fn g20_inch_conversion_and_oob() {
        let profile = test_profile();
        // 60 inches = 1524.0 mm (in bounds), 61 inches = 1549.4 mm (out of bounds X)
        let gcode = "\
G20 G90
M8
G0 X60.0 Y10.0
M3 S3000
G1 X61.0 Y10.0 F100
M5
M9
M30
";
        let report = audit_gcode(gcode, &profile).unwrap();
        assert!(!report.passed);
        assert!(report.violations.iter().any(|v| {
            v.severity == Severity::Error
                && v.rule == RuleCode::TravelEnvelopeViolation
                && v.line == 5
                && v.message.contains("1549.40")
        }));
        // 100 in/min = 2540 mm/min
        assert!((report.telemetry.max_feedrate_seen_mm_min - 2540.0).abs() < 1e-3);
    }

    #[test]
    fn g91_incremental_accumulation_triggers_oob() {
        let profile = test_profile();
        // Start at 1000, +400 -> 1400 (ok), +200 -> 1600 (OOB > 1524)
        let gcode = "\
G21 G90
M8
G0 X1000.0 Y500.0
G91
M3 S2000
G1 X400.0 F3000
G1 X200.0
M5
M9
M30
";
        let report = audit_gcode(gcode, &profile).unwrap();
        assert!(!report.passed);
        assert_eq!(report.error_count, 1);
        let err = report
            .violations
            .iter()
            .find(|v| v.severity == Severity::Error)
            .unwrap();
        assert_eq!(err.line, 7);
        assert_eq!(err.rule, RuleCode::TravelEnvelopeViolation);
        assert!((report.final_state.position.x_mm - 1600.0).abs() < 1e-6);
    }

    #[test]
    fn laser_on_during_rapid_is_flagged() {
        let profile = test_profile();
        let gcode = "\
G21 G90
M8
G0 X100.0 Y100.0
M3 S2500
G1 X200.0 Y100.0 F4000
G0 X300.0 Y300.0
M5
M9
M30
";
        let report = audit_gcode(gcode, &profile).unwrap();
        assert!(!report.passed);
        assert!(report.violations.iter().any(|v| {
            v.severity == Severity::Error && v.rule == RuleCode::LaserOnDuringRapid && v.line == 6
        }));
    }

    #[test]
    fn over_power_and_missing_feedrate_are_flagged() {
        let profile = test_profile();
        let gcode = "\
G21 G90
M8
G0 X10.0 Y10.0
M3 S7500
G1 X50.0 Y10.0
M5
M9
M30
";
        let report = audit_gcode(gcode, &profile).unwrap();
        assert!(!report.passed);
        assert!(report.violations.iter().any(|v| {
            v.severity == Severity::Error && v.rule == RuleCode::PowerLimitExceeded && v.line == 4
        }));
        assert!(report.violations.iter().any(|v| {
            v.severity == Severity::Error
                && v.rule == RuleCode::LaserOnWithoutFeedrate
                && v.line == 5
        }));
    }

    #[test]
    fn missing_safety_framing_emits_warnings_only() {
        let mut profile = test_profile();
        profile.limits.require_air_assist_code = false;
        let gcode = "\
G0 X10.0 Y10.0
M3 S1000
G1 X50.0 Y10.0 F1200
";
        let report = audit_gcode(gcode, &profile).unwrap();
        assert!(report.passed);
        assert_eq!(report.error_count, 0);
        assert_eq!(report.warning_count, 4);
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.rule == RuleCode::MissingUnitsDeclaration)
        );
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.rule == RuleCode::MissingPositioningDeclaration)
        );
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.rule == RuleCode::LaserLeftOnAtEnd)
        );
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.rule == RuleCode::MissingProgramEnd)
        );
    }

    #[test]
    fn telemetry_tracks_distances_pierces_and_bounds() {
        let profile = test_profile();
        let gcode = "\
G21 G90
M8
G0 X100.0 Y200.0
M3 S3000
G1 X200.0 Y200.0 F6000
G1 X200.0 Y300.0
M5
G0 X0.0 Y0.0
M9
M30
";
        let report = audit_gcode(gcode, &profile).unwrap();
        assert!(report.passed);
        assert_eq!(report.error_count, 0);
        assert_eq!(report.warning_count, 0);
        assert_eq!(report.telemetry.pierce_count, 1);
        assert!((report.telemetry.cut_distance_mm - 200.0).abs() < 1e-6);
        let bb = report.telemetry.bounding_box.unwrap();
        assert!((bb.x_min_mm - 0.0).abs() < 1e-6);
        assert!((bb.x_max_mm - 200.0).abs() < 1e-6);
        assert!((bb.y_min_mm - 0.0).abs() < 1e-6);
        assert!((bb.y_max_mm - 300.0).abs() < 1e-6);
    }

    #[test]
    fn rotary_on_non_rotary_machine_is_rejected() {
        let mut profile = test_profile();
        profile.machine.has_rotary = false;
        let gcode = "\
G21 G90
M8
G0 X100.0 Y200.0 A90.0
M9
M30
";
        let report = audit_gcode(gcode, &profile).unwrap();
        assert!(!report.passed);
        assert!(
            report
                .violations
                .iter()
                .any(|v| v.rule == RuleCode::RotaryNotSupported && v.line == 3)
        );
    }

    #[test]
    fn line_states_match_source_lines_and_arc_segments_populate() {
        let profile = test_profile();
        let gcode = "\
; header comment
G21 G90
M8
G0 X120.0 Y100.0
M3 S3000
G2 X120.0 Y100.0 I-20.0 J0.0 F4000
M5
M9
M30
";
        let report = audit_gcode(gcode, &profile).unwrap();
        assert!(report.passed);
        assert_eq!(report.line_states.len(), report.source_lines.len());
        assert_eq!(report.source_lines.len(), 9);

        // Full 360° circle on 1-indexed line 6 should discretize into 36 Cut segments.
        let arc_segs: Vec<_> = report
            .segments
            .iter()
            .filter(|s| s.line_number == 6)
            .collect();
        assert_eq!(arc_segs.len(), 36);
        assert!(arc_segs.iter().all(|s| s.kind == SegmentKind::Cut));

        // O(1) state lookup by 0-indexed line.
        assert!(!report.line_states[3].laser.is_on());
        assert!((report.line_states[3].position.x_mm - 120.0).abs() < 1e-6);
        assert!(report.line_states[4].laser.is_on());
        assert!((report.line_states[4].power_s - 3000.0).abs() < 1e-6);
        assert!(!report.line_states[6].laser.is_on());
    }
}
