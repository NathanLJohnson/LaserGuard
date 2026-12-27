use std::path::PathBuf;

use lg_core::{MachineProfile, RuleCode, SegmentKind, Severity, audit_file};

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn both_shipped_profiles_load_and_validate() {
    let root = workspace_root();
    let p1 =
        MachineProfile::from_path(&root.join("profiles").join("laser_sys1_30kw.toml")).unwrap();
    assert_eq!(p1.machine.power_watts, 30_000);
    assert!(!p1.machine.has_rotary);

    let p2 = MachineProfile::from_path(&root.join("profiles").join("laser_sys2_6kw_hybrid.toml"))
        .unwrap();
    assert_eq!(p2.machine.power_watts, 6_000);
    assert!(p2.machine.has_rotary);
}

#[test]
fn valid_fixture_passes_6kw_hybrid_profile() {
    let root = workspace_root();
    let profile =
        MachineProfile::from_path(&root.join("profiles").join("laser_sys2_6kw_hybrid.toml"))
            .unwrap();
    let report = audit_file(
        &root.join("fixtures").join("valid_5x10_bracket.nc"),
        &profile,
    )
    .unwrap();

    assert!(report.passed, "expected valid fixture to pass: {report:#?}");
    assert_eq!(report.error_count, 0);
    assert_eq!(report.warning_count, 0);
    assert_eq!(report.telemetry.pierce_count, 2);
    assert!(report.telemetry.cut_distance_mm > 2000.0);
}

#[test]
fn invalid_fixture_triggers_oob_power_and_rapid_laser_errors() {
    let root = workspace_root();
    let profile =
        MachineProfile::from_path(&root.join("profiles").join("laser_sys2_6kw_hybrid.toml"))
            .unwrap();
    let report = audit_file(
        &root.join("fixtures").join("invalid_oob_and_power.nc"),
        &profile,
    )
    .unwrap();

    assert!(!report.passed);
    assert!(report.error_count >= 4);

    assert!(
        report
            .violations
            .iter()
            .any(|v| { v.severity == Severity::Error && v.rule == RuleCode::PowerLimitExceeded })
    );
    assert!(
        report.violations.iter().any(|v| {
            v.severity == Severity::Error && v.rule == RuleCode::TravelEnvelopeViolation
        })
    );
    assert!(
        report
            .violations
            .iter()
            .any(|v| { v.severity == Severity::Error && v.rule == RuleCode::LaserOnDuringRapid })
    );
    assert!(
        report
            .violations
            .iter()
            .any(|v| { v.severity == Severity::Warning && v.rule == RuleCode::FeedrateExceeded })
    );
    assert_eq!(report.line_states.len(), report.source_lines.len());
    assert!(
        report
            .segments
            .iter()
            .any(|s| s.kind == SegmentKind::Violation),
        "expected at least one SegmentKind::Violation in invalid fixture"
    );
}
