use std::f64::consts::{PI, TAU};
use std::path::PathBuf;

use lg_core::{
    ArcCenterMode, MachineProfile, PositioningMode, RuleCode, SegmentKind, Severity, audit_file,
    audit_gcode,
};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn load_profile(name: &str) -> MachineProfile {
    MachineProfile::from_path(&workspace_root().join("profiles").join(name)).unwrap()
}

#[test]
fn partial_arc_bulge_past_rail_is_caught_even_when_endpoints_are_in_bounds() {
    let profile = load_profile("laser_sys2_6kw_hybrid.toml");
    // Start (1500, 500) and End (1500, 600) are both <= 1524 mm,
    // but CCW G3 around center (1500, 550) with R=50 bulges right to X=1550 mm!
    let gcode = "\
G21 G90
M8
G0 X1500.0 Y500.0
M3 S3000
G3 X1500.0 Y600.0 I0.0 J50.0 F4000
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
            && v.message.contains("1550.00")
    }));

    // Bounding box must include the 1550 mm bulge.
    let bb = report.telemetry.bounding_box.unwrap();
    assert!((bb.x_max_mm - 1550.0).abs() < 1e-6);

    // Exact semicircle arc length = pi * R = 50 * pi.
    assert!((report.telemetry.cut_distance_mm - (PI * 50.0)).abs() < 1e-6);

    // All discretized segments of the offending arc must be marked Violation.
    let arc_segs: Vec<_> = report
        .segments
        .iter()
        .filter(|s| s.line_number == 5)
        .collect();
    assert!(!arc_segs.is_empty());
    assert!(arc_segs.iter().all(|s| s.kind == SegmentKind::Violation));
}

#[test]
fn full_circle_arc_checks_all_four_cardinals_and_exact_2pi_r_length() {
    let profile = load_profile("laser_sys2_6kw_hybrid.toml");

    // 1. Safe full circle with omitted X/Y (center at (500, 500), R=25)
    let safe = "\
G21 G90
M8
G0 X525.0 Y500.0
M3 S4000
G2 I-25.0 J0.0 F5000
M5
M9
M30
";
    let ok_rep = audit_gcode(safe, &profile).unwrap();
    assert!(
        ok_rep.passed,
        "expected safe full circle to pass: {ok_rep:#?}"
    );
    assert!((ok_rep.telemetry.cut_distance_mm - (TAU * 25.0)).abs() < 1e-6);
    let bb = ok_rep.telemetry.bounding_box.unwrap();
    assert!((bb.x_min_mm - 0.0).abs() < 1e-6);
    assert!((bb.x_max_mm - 525.0).abs() < 1e-6);
    assert!((bb.y_max_mm - 525.0).abs() < 1e-6);

    // 2. Full circle starting/ending safely at (1470, 500) with center (1500, 500), R=30
    //    Right cardinal point hits X=1530 > 1524 mm!
    let oob_circle = "\
G21 G90
M8
G0 X1470.0 Y500.0
M3 S4000
G2 X1470.0 Y500.0 I30.0 J0.0 F5000
M5
M9
M30
";
    let fail_rep = audit_gcode(oob_circle, &profile).unwrap();
    assert!(!fail_rep.passed);
    assert!(fail_rep.violations.iter().any(|v| {
        v.severity == Severity::Error
            && v.rule == RuleCode::TravelEnvelopeViolation
            && v.line == 5
            && v.message.contains("1530.00")
    }));
    assert!((fail_rep.telemetry.cut_distance_mm - (TAU * 30.0)).abs() < 1e-6);
}

#[test]
fn absolute_arc_center_g90_1_computes_exact_circle_geometry() {
    let profile = load_profile("laser_sys2_6kw_hybrid.toml");
    // Absolute center at (200, 200), start at (210, 200) -> R=10, full circle = 20*pi
    let gcode = "\
G21 G90 G90.1
M8
G0 X210.0 Y200.0
M3 S3000
G2 X210.0 Y200.0 I200.0 J200.0 F3000
M5
M9
M30
";
    let report = audit_gcode(gcode, &profile).unwrap();
    assert!(report.passed);
    assert_eq!(report.final_state.arc_center_mode, ArcCenterMode::Absolute);
    assert!((report.telemetry.cut_distance_mm - (TAU * 10.0)).abs() < 1e-6);
    let bb = report.telemetry.bounding_box.unwrap();
    assert!((bb.x_max_mm - 210.0).abs() < 1e-6);
    assert!((bb.y_max_mm - 210.0).abs() < 1e-6);
}

#[test]
fn g4_pierce_dwell_supports_seconds_and_millis_without_moving_x() {
    let mut profile = load_profile("laser_sys2_6kw_hybrid.toml");
    let gcode = "\
G21 G90
M8
G0 X100.0 Y100.0
M3 S3000
G4 P0.5
G4 X0.25
G1 X200.0 Y100.0 F6000
M5
M9
M30
";
    // Default dwell_in_millis == false (seconds)
    assert!(!profile.dwell_in_millis);
    let rep_sec = audit_gcode(gcode, &profile).unwrap();
    assert!(rep_sec.passed);
    assert!((rep_sec.telemetry.total_dwell_sec - 0.75).abs() < 1e-6);
    // Cut 100mm at 6000 mm/min = 1.0s + 0.75s dwell + tiny rapid time
    assert!(rep_sec.telemetry.estimated_time_sec > 1.75);
    // G4 X0.25 must NOT move X coordinate to 0.25 mm!
    assert!((rep_sec.line_states[5].position.x_mm - 100.0).abs() < 1e-6);
    assert!((rep_sec.telemetry.cut_distance_mm - 100.0).abs() < 1e-6);

    // Millisecond mode (Fanuc P500 = 0.5s, P1500 = 1.5s)
    profile.dwell_in_millis = true;
    let gcode_ms = "\
G21 G90
M8
G0 X100.0 Y100.0
M3 S3000
G4 P500
G4 P1500
G1 X200.0 Y100.0 F6000
M5
M9
M30
";
    let rep_ms = audit_gcode(gcode_ms, &profile).unwrap();
    assert!(rep_ms.passed);
    assert!((rep_ms.telemetry.total_dwell_sec - 2.0).abs() < 1e-6);
}

#[test]
fn m4_s0_travel_does_not_false_positive_while_active_s_rapid_still_errors() {
    let profile = load_profile("laser_sys2_6kw_hybrid.toml");
    let fixture = workspace_root()
        .join("fixtures")
        .join("lasergrbl_dynamic_m4.nc");
    let ok_rep = audit_file(&fixture, &profile).unwrap();
    assert!(
        ok_rep.passed,
        "expected LaserGRBL M4 S0 fixture to pass: {ok_rep:#?}"
    );
    assert_eq!(ok_rep.error_count, 0);
    assert_eq!(ok_rep.warning_count, 0);
    // Two separate S0 -> S>0 transitions = 2 pierces.
    assert_eq!(ok_rep.telemetry.pierce_count, 2);
    // 100x100 square (400mm) + 50x50 square (200mm) = 600mm exact cut distance.
    assert!((ok_rep.telemetry.cut_distance_mm - 600.0).abs() < 1e-6);

    // Now verify M4 with S>0 during G0 STILL triggers LaserOnDuringRapid!
    let unsafe_m4 = "\
G21 G90
M8
M4 S3000
G0 X200.0 Y200.0
M5
M9
M30
";
    let fail_rep = audit_gcode(unsafe_m4, &profile).unwrap();
    assert!(!fail_rep.passed);
    assert!(fail_rep.violations.iter().any(|v| {
        v.severity == Severity::Error && v.rule == RuleCode::LaserOnDuringRapid && v.line == 4
    }));
}

#[test]
fn fusion360_30kw_flange_fixture_passes_with_exact_analytical_telemetry() {
    let profile = load_profile("laser_sys1_30kw.toml");
    let fixture = workspace_root()
        .join("fixtures")
        .join("fusion360_30kw_flange.nc");
    let report = audit_file(&fixture, &profile).unwrap();
    assert!(
        report.passed,
        "expected Fusion 360 flange to pass: {report:#?}"
    );
    assert_eq!(report.error_count, 0);
    assert_eq!(report.warning_count, 0);
    assert_eq!(report.telemetry.pierce_count, 3);
    assert_eq!(report.final_state.positioning, PositioningMode::Absolute);
    assert_eq!(
        report.final_state.arc_center_mode,
        ArcCenterMode::Incremental
    );

    // Exact cut distance: 2*pi*20 + 2*pi*15 + 4*400 (1600mm outer square)
    let expected_cut = TAU * 20.0 + TAU * 15.0 + 1600.0;
    assert!(
        (report.telemetry.cut_distance_mm - expected_cut).abs() < 1e-4,
        "got {}, expected {expected_cut}",
        report.telemetry.cut_distance_mm
    );
    // Exact pierce dwell total: 0.35 + 0.35 + 0.50 = 1.20 s
    assert!((report.telemetry.total_dwell_sec - 1.20).abs() < 1e-6);
}

#[test]
fn rotary_tube_fixture_passes_and_chuck_zone_crash_is_caught() {
    let profile = load_profile("laser_sys2_6kw_hybrid.toml");
    let fixture = workspace_root()
        .join("fixtures")
        .join("rotary_6kw_tube_notch.nc");
    let ok_rep = audit_file(&fixture, &profile).unwrap();
    assert!(
        ok_rep.passed,
        "expected safe rotary fixture to pass: {ok_rep:#?}"
    );
    assert_eq!(ok_rep.error_count, 0);
    assert_eq!(ok_rep.warning_count, 0);
    assert!(ok_rep.final_state.rotary_used);

    // Move into chuck clearance zone (Y=80 < 120mm) with A-axis active -> MUST error!
    let crash = "\
G21 G90
M8
G0 X0.0 Y200.0 A0.0
M3 S3000
G1 Y80.0 A90.0 F3000
M5
M9
M30
";
    let fail_rep = audit_gcode(crash, &profile).unwrap();
    assert!(!fail_rep.passed);
    assert!(fail_rep.violations.iter().any(|v| {
        v.severity == Severity::Error && v.rule == RuleCode::RotaryChuckClearance && v.line == 5
    }));
}

#[test]
fn mid_job_g20_to_g21_unit_switch_and_g28_g91_z0_retract_stay_exact() {
    let profile = load_profile("laser_sys1_30kw.toml");
    // Start in inches (G20): move to X=10 in (254 mm), retract Z via G28 G91 Z0,
    // switch back to G90 G21 mm, cut +100 mm in X to 354 mm.
    let gcode = "\
G20 G90
G28 G91 Z0
G90
M8
G0 X10.0 Y10.0
M3 S15000
G21
G1 X354.0 Y254.0 F6000
M5
G28 G91 Z0
G90
M9
M30
";
    let report = audit_gcode(gcode, &profile).unwrap();
    assert!(
        report.passed,
        "expected mixed-unit safe program to pass: {report:#?}"
    );
    assert_eq!(report.error_count, 0);
    assert!((report.telemetry.cut_distance_mm - 100.0).abs() < 1e-4);
    // After final G28 G91 Z0, X and Y must still be at (354, 254), while Z retracted to 0.
    assert!((report.final_state.position.x_mm - 354.0).abs() < 1e-4);
    assert!((report.final_state.position.y_mm - 254.0).abs() < 1e-4);
    assert!((report.final_state.position.z_mm - 0.0).abs() < 1e-4);
    assert_eq!(report.final_state.positioning, PositioningMode::Absolute);
}

#[test]
fn utf8_bom_crlf_and_negative_power_or_feedrate_are_handled() {
    let profile = load_profile("laser_sys2_6kw_hybrid.toml");
    let bom_crlf = "\u{feff}G21\r\nG90\r\nM8\r\nG0 X10 Y10\r\nM3 S3000\r\nG1 X60 Y10 F4000\r\nM5\r\nM9\r\nM30\r\n";
    let ok_rep = audit_gcode(bom_crlf, &profile).unwrap();
    assert!(ok_rep.passed, "UTF-8 BOM + CRLF should pass: {ok_rep:#?}");
    assert!((ok_rep.telemetry.cut_distance_mm - 50.0).abs() < 1e-6);

    let neg_sf = "G21 G90\nM8\nM3 S-200\nG1 X50 Y10 F-500\nM5\nM9\nM30\n";
    let bad_rep = audit_gcode(neg_sf, &profile).unwrap();
    assert!(!bad_rep.passed);
    assert!(
        bad_rep
            .violations
            .iter()
            .any(|v| { v.severity == Severity::Error && v.rule == RuleCode::PowerLimitExceeded })
    );
    assert!(
        bad_rep
            .violations
            .iter()
            .any(|v| { v.severity == Severity::Error && v.rule == RuleCode::FeedrateExceeded })
    );
}
