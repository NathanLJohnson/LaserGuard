use std::f64::consts::TAU;
use std::path::Path;

use gcode::{Code, Value};
use serde::{Deserialize, Serialize};

use crate::error::{LgError, Result};
use crate::profile::MachineProfile;
use crate::state::{LaserState, ModalState, MotionMode, PositioningMode, Units};

/// Violation severity level.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum Severity {
    Error,
    Warning,
}

/// Machine-readable rule identifier for each audit finding.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuleCode {
    TravelEnvelopeViolation,
    RotaryNotSupported,
    RotaryChuckClearance,
    RotaryLimitViolation,
    PowerLimitExceeded,
    LaserOnDuringRapid,
    LaserOnWithoutFeedrate,
    MissingHomeBeforeCut,
    MissingAirAssist,
    FeedrateExceeded,
    MissingUnitsDeclaration,
    MissingPositioningDeclaration,
    LaserLeftOnAtEnd,
    MissingProgramEnd,
    UnresolvedVariable,
}

/// Byte span in the original G-code source.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceSpan {
    pub start: usize,
    pub end: usize,
}

/// Single audit violation tied to a 1-indexed source line number.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Violation {
    /// 1-indexed line number in the source file.
    pub line: usize,
    pub span: SourceSpan,
    pub severity: Severity,
    pub rule: RuleCode,
    pub message: String,
    pub block_text: String,
}

/// Axis-aligned bounding box of all visited coordinates in millimeters.
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct BoundingBox {
    pub x_min_mm: f64,
    pub x_max_mm: f64,
    pub y_min_mm: f64,
    pub y_max_mm: f64,
    pub z_min_mm: f64,
    pub z_max_mm: f64,
}

impl BoundingBox {
    fn from_point(x: f64, y: f64, z: f64) -> Self {
        Self {
            x_min_mm: x,
            x_max_mm: x,
            y_min_mm: y,
            y_max_mm: y,
            z_min_mm: z,
            z_max_mm: z,
        }
    }

    fn include(&mut self, x: f64, y: f64, z: f64) {
        self.x_min_mm = self.x_min_mm.min(x);
        self.x_max_mm = self.x_max_mm.max(x);
        self.y_min_mm = self.y_min_mm.min(y);
        self.y_max_mm = self.y_max_mm.max(y);
        self.z_min_mm = self.z_min_mm.min(z);
        self.z_max_mm = self.z_max_mm.max(z);
    }
}

/// Computed physical job telemetry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Telemetry {
    pub total_blocks: usize,
    pub bounding_box: Option<BoundingBox>,
    pub rapid_distance_mm: f64,
    pub cut_distance_mm: f64,
    pub pierce_count: usize,
    pub estimated_time_sec: f64,
    pub max_power_seen: f64,
    pub max_feedrate_seen_mm_min: f64,
}

/// Snapshot of the machine modal state after executing a G-code block.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LineSnapshot {
    /// 1-indexed line number in the source file.
    pub line: usize,
    pub state: ModalState,
}

/// Classification of a 2D XY toolpath motion segment.
#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SegmentKind {
    /// Rapid positioning move (`G0`).
    Rapid,
    /// Interpolated cutting move (`G1`/`G2`/`G3`) with laser ON.
    Cut,
    /// Interpolated move (`G1`/`G2`/`G3`) with laser OFF.
    TravelLaserOff,
}

/// A single 2D XY polyline segment (in millimeters) for toolpath visualization.
#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolpathSegment {
    /// 1-indexed source line number that generated this segment.
    pub line: usize,
    pub x1_mm: f64,
    pub y1_mm: f64,
    pub x2_mm: f64,
    pub y2_mm: f64,
    pub kind: SegmentKind,
    pub has_error: bool,
    pub has_warning: bool,
}

/// Complete output of auditing a G-code program against a `MachineProfile`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AuditReport {
    pub profile_name: String,
    pub passed: bool,
    pub error_count: usize,
    pub warning_count: usize,
    pub violations: Vec<Violation>,
    pub telemetry: Telemetry,
    pub final_state: ModalState,
    #[serde(default)]
    pub line_snapshots: Vec<LineSnapshot>,
    #[serde(default)]
    pub toolpath: Vec<ToolpathSegment>,
}

impl AuditReport {
    /// Return the active modal state at a 1-indexed source line number.
    #[must_use]
    pub fn state_at_line(&self, line_1_indexed: usize) -> ModalState {
        let idx = self
            .line_snapshots
            .partition_point(|snap| snap.line <= line_1_indexed);
        if idx == 0 {
            ModalState::default()
        } else {
            self.line_snapshots[idx - 1].state.clone()
        }
    }
}

#[derive(Default)]
struct BlockWords {
    x: Option<f64>,
    y: Option<f64>,
    z: Option<f64>,
    a: Option<f64>,
    i: Option<f64>,
    j: Option<f64>,
    k: Option<f64>,
    r: Option<f64>,
    f: Option<f64>,
    s: Option<f64>,
    unresolved_vars: Vec<(char, String, SourceSpan)>,
}

impl BlockWords {
    fn record(&mut self, letter: char, value: &Value, span: SourceSpan) {
        let upper = letter.to_ascii_uppercase();
        match value {
            Value::Literal(v) => {
                let v = f64::from(*v);
                match upper {
                    'X' => self.x = Some(v),
                    'Y' => self.y = Some(v),
                    'Z' => self.z = Some(v),
                    'A' => self.a = Some(v),
                    'I' => self.i = Some(v),
                    'J' => self.j = Some(v),
                    'K' => self.k = Some(v),
                    'R' => self.r = Some(v),
                    'F' => self.f = Some(v),
                    'S' => self.s = Some(v),
                    _ => {}
                }
            }
            Value::Variable(name) => {
                self.unresolved_vars.push((upper, name.clone(), span));
            }
            _ => {}
        }
    }

    const fn has_motion_axes(&self) -> bool {
        self.x.is_some() || self.y.is_some() || self.z.is_some() || self.a.is_some()
    }
}

/// Audit a G-code file on disk against the provided `MachineProfile`.
pub fn audit_file(path: &Path, profile: &MachineProfile) -> Result<AuditReport> {
    let source = std::fs::read_to_string(path).map_err(|source| LgError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    audit_gcode(&source, profile)
}

/// Audit raw G-code source text against the provided `MachineProfile`.
pub fn audit_gcode(source: &str, profile: &MachineProfile) -> Result<AuditReport> {
    profile.validate()?;

    let program = gcode::parse(source).map_err(|diags| {
        let items = diags.into_inner();
        let count = items.len();
        let details = items
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        LgError::GcodeParse { count, details }
    })?;

    let lines: Vec<&str> = source.lines().collect();
    let mut state = ModalState::default();
    let mut violations = Vec::new();
    let mut line_snapshots = Vec::with_capacity(program.blocks.len());
    let mut toolpath = Vec::new();

    let mut bounding_box: Option<BoundingBox> = None;
    let mut rapid_distance_mm = 0.0_f64;
    let mut cut_distance_mm = 0.0_f64;
    let mut pierce_count = 0_usize;
    let mut estimated_time_sec = 0.0_f64;
    let mut max_power_seen = 0.0_f64;
    let mut max_feedrate_seen_mm_min = 0.0_f64;
    let mut saw_program_end = false;

    for block in &program.blocks {
        let line_idx = block.span.line;
        let line_num = line_idx + 1;
        let violations_before_block = violations.len();
        let block_span = SourceSpan {
            start: block.span.start,
            end: block.span.end(),
        };
        let block_text = lines
            .get(line_idx)
            .copied()
            .unwrap_or_default()
            .trim()
            .to_string();

        let mut words = BlockWords::default();
        let mut g_codes: Vec<u32> = Vec::new();
        let mut m_codes: Vec<u32> = Vec::new();

        for code in &block.codes {
            match code {
                Code::General(g) => {
                    if g.number.minor().is_none() {
                        g_codes.push(g.number.major());
                    }
                    for arg in &g.args {
                        words.record(
                            arg.letter,
                            &arg.value,
                            SourceSpan {
                                start: arg.span.start,
                                end: arg.span.end(),
                            },
                        );
                    }
                }
                Code::Miscellaneous(m) => {
                    if m.number.minor().is_none() {
                        m_codes.push(m.number.major());
                    }
                    for arg in &m.args {
                        words.record(
                            arg.letter,
                            &arg.value,
                            SourceSpan {
                                start: arg.span.start,
                                end: arg.span.end(),
                            },
                        );
                    }
                }
                Code::ToolChange(t) => {
                    for arg in &t.args {
                        words.record(
                            arg.letter,
                            &arg.value,
                            SourceSpan {
                                start: arg.span.start,
                                end: arg.span.end(),
                            },
                        );
                    }
                }
                _ => {}
            }
        }

        for word in &block.word_addresses {
            words.record(
                word.letter,
                &word.value,
                SourceSpan {
                    start: word.span.start,
                    end: word.span.end(),
                },
            );
        }

        for (letter, var_name, span) in &words.unresolved_vars {
            violations.push(Violation {
                line: line_num,
                span: *span,
                severity: Severity::Warning,
                rule: RuleCode::UnresolvedVariable,
                message: format!(
                    "Unresolved variable '#{var_name}' on word '{letter}'; cannot statically verify bounds"
                ),
                block_text: block_text.clone(),
            });
        }

        // 1. Units (G20/G21) and Positioning (G90/G91) apply before coordinates on the same block.
        let mut is_homing_block = false;
        for &g in &g_codes {
            match g {
                20 => {
                    state.units = Units::Inches;
                    state.units_declared = true;
                }
                21 => {
                    state.units = Units::Millimeters;
                    state.units_declared = true;
                }
                90 => {
                    state.positioning = PositioningMode::Absolute;
                    state.positioning_declared = true;
                }
                91 => {
                    state.positioning = PositioningMode::Incremental;
                    state.positioning_declared = true;
                }
                28 | 30 => {
                    state.is_homed = true;
                    is_homing_block = true;
                }
                0 => state.motion = MotionMode::Rapid,
                1 => state.motion = MotionMode::Linear,
                2 => state.motion = MotionMode::ArcCw,
                3 => state.motion = MotionMode::ArcCcw,
                _ => {}
            }
        }

        // 2. Feedrate (F) and Power (S) words apply before motion and interlock checks.
        if let Some(raw_f) = words.f {
            let f_mm_min = state.units.to_mm(raw_f);
            state.feedrate_mm_min = f_mm_min;
            if f_mm_min > max_feedrate_seen_mm_min {
                max_feedrate_seen_mm_min = f_mm_min;
            }
            if f_mm_min > profile.limits.max_feedrate_mm_min {
                violations.push(Violation {
                    line: line_num,
                    span: block_span,
                    severity: Severity::Warning,
                    rule: RuleCode::FeedrateExceeded,
                    message: format!(
                        "Feedrate {f_mm_min:.1} mm/min exceeds profile limit {:.1} mm/min",
                        profile.limits.max_feedrate_mm_min
                    ),
                    block_text: block_text.clone(),
                });
            }
        }

        if let Some(s_val) = words.s {
            state.power_s = s_val;
            if s_val > max_power_seen {
                max_power_seen = s_val;
            }
            if s_val > profile.limits.max_power_s_value {
                violations.push(Violation {
                    line: line_num,
                    span: block_span,
                    severity: Severity::Error,
                    rule: RuleCode::PowerLimitExceeded,
                    message: format!(
                        "Laser power S{s_val:.1} exceeds profile maximum S{:.1}",
                        profile.limits.max_power_s_value
                    ),
                    block_text: block_text.clone(),
                });
            }
        }

        // 3. M-codes: air assist, laser on/off, program end.
        let mut laser_turned_on_this_block = false;
        for &m in &m_codes {
            if profile.limits.air_assist_codes.contains(&m) {
                state.air_assist_on = true;
            }
            match m {
                9 => state.air_assist_on = false,
                3 => {
                    if !state.laser.is_on() {
                        pierce_count += 1;
                        laser_turned_on_this_block = true;
                    }
                    state.laser = LaserState::OnConstant;
                }
                4 => {
                    if !state.laser.is_on() {
                        pierce_count += 1;
                        laser_turned_on_this_block = true;
                    }
                    state.laser = LaserState::OnDynamic;
                }
                5 => {
                    state.laser = LaserState::Off;
                }
                2 | 30 => {
                    saw_program_end = true;
                }
                _ => {}
            }
        }

        // Check safety interlocks immediately when laser turns on.
        if laser_turned_on_this_block {
            if profile.limits.require_home_before_cut && !state.is_homed {
                violations.push(Violation {
                    line: line_num,
                    span: block_span,
                    severity: Severity::Error,
                    rule: RuleCode::MissingHomeBeforeCut,
                    message: "Laser enabled (M3/M4) before machine homing (G28/G30)".to_string(),
                    block_text: block_text.clone(),
                });
            }
            if profile.limits.require_air_assist_code && !state.air_assist_on {
                violations.push(Violation {
                    line: line_num,
                    span: block_span,
                    severity: Severity::Error,
                    rule: RuleCode::MissingAirAssist,
                    message: format!(
                        "Laser enabled (M3/M4) without active air assist (expected one of M{:?})",
                        profile.limits.air_assist_codes
                    ),
                    block_text: block_text.clone(),
                });
            }
        }

        // 4. Motion & coordinate envelope validation.
        if is_homing_block && !words.has_motion_axes() {
            let prev = state.position;
            state.position.x_mm = profile.envelope.x_min_mm;
            state.position.y_mm = profile.envelope.y_min_mm;
            state.position.z_mm = profile.envelope.z_min_mm;
            let (block_has_error, block_has_warning) =
                block_severity_flags(&violations[violations_before_block..]);
            if (prev.x_mm - state.position.x_mm).hypot(prev.y_mm - state.position.y_mm) > 1e-6 {
                toolpath.push(ToolpathSegment {
                    line: line_num,
                    x1_mm: prev.x_mm,
                    y1_mm: prev.y_mm,
                    x2_mm: state.position.x_mm,
                    y2_mm: state.position.y_mm,
                    kind: SegmentKind::Rapid,
                    has_error: block_has_error,
                    has_warning: block_has_warning,
                });
            }
            line_snapshots.push(LineSnapshot {
                line: line_num,
                state: state.clone(),
            });
            continue;
        }

        if words.has_motion_axes() {
            if words.a.is_some() {
                if !profile.machine.has_rotary {
                    violations.push(Violation {
                        line: line_num,
                        span: block_span,
                        severity: Severity::Error,
                        rule: RuleCode::RotaryNotSupported,
                        message: format!(
                            "Rotary A-axis command issued on '{}' which has rotary disabled",
                            profile.machine.name
                        ),
                        block_text: block_text.clone(),
                    });
                } else {
                    state.rotary_used = true;
                }
            }

            let prev = state.position;
            let next = state.resolve_target(words.x, words.y, words.z, words.a);

            // Rule 1: Hard Travel Envelope Violations
            check_axis_bounds(
                "X",
                next.x_mm,
                profile.envelope.x_min_mm,
                profile.envelope.x_max_mm,
                line_num,
                block_span,
                &block_text,
                &mut violations,
            );
            check_axis_bounds(
                "Y",
                next.y_mm,
                profile.envelope.y_min_mm,
                profile.envelope.y_max_mm,
                line_num,
                block_span,
                &block_text,
                &mut violations,
            );
            check_axis_bounds(
                "Z",
                next.z_mm,
                profile.envelope.z_min_mm,
                profile.envelope.z_max_mm,
                line_num,
                block_span,
                &block_text,
                &mut violations,
            );

            // Rotary chuck-clearance & A-axis limits when rotary is enabled and active
            if profile.machine.has_rotary
                && state.rotary_used
                && let Some(rotary) = &profile.rotary
            {
                if words.y.is_some() || words.a.is_some() {
                    if next.y_mm < rotary.chuck_clearance_min_mm {
                        violations.push(Violation {
                            line: line_num,
                            span: block_span,
                            severity: Severity::Error,
                            rule: RuleCode::RotaryChuckClearance,
                            message: format!(
                                "Rotary move at Y={:.2} mm enters chuck clearance zone (< {:.2} mm)",
                                next.y_mm, rotary.chuck_clearance_min_mm
                            ),
                            block_text: block_text.clone(),
                        });
                    }
                    if next.y_mm > rotary.max_tube_length_mm {
                        violations.push(Violation {
                            line: line_num,
                            span: block_span,
                            severity: Severity::Error,
                            rule: RuleCode::RotaryLimitViolation,
                            message: format!(
                                "Rotary move at Y={:.2} mm exceeds max tube length {:.2} mm",
                                next.y_mm, rotary.max_tube_length_mm
                            ),
                            block_text: block_text.clone(),
                        });
                    }
                }
                if !rotary.continuous_rotation {
                    if let Some(a_min) = rotary.a_min_deg
                        && next.a_deg < a_min
                    {
                        violations.push(Violation {
                            line: line_num,
                            span: block_span,
                            severity: Severity::Error,
                            rule: RuleCode::RotaryLimitViolation,
                            message: format!(
                                "Rotary axis A={:.2} deg below minimum {:.2} deg",
                                next.a_deg, a_min
                            ),
                            block_text: block_text.clone(),
                        });
                    }
                    if let Some(a_max) = rotary.a_max_deg
                        && next.a_deg > a_max
                    {
                        violations.push(Violation {
                            line: line_num,
                            span: block_span,
                            severity: Severity::Error,
                            rule: RuleCode::RotaryLimitViolation,
                            message: format!(
                                "Rotary axis A={:.2} deg exceeds maximum {:.2} deg",
                                next.a_deg, a_max
                            ),
                            block_text: block_text.clone(),
                        });
                    }
                }
            }

            // Rule 2: Laser Interlock Violations on motion
            if state.laser.is_on() {
                if state.motion == MotionMode::Rapid {
                    violations.push(Violation {
                        line: line_num,
                        span: block_span,
                        severity: Severity::Error,
                        rule: RuleCode::LaserOnDuringRapid,
                        message: "Laser is ON (M3/M4) during a rapid positioning move (G0)"
                            .to_string(),
                        block_text: block_text.clone(),
                    });
                } else if state.motion.is_cutting() && state.feedrate_mm_min <= 0.0 {
                    violations.push(Violation {
                        line: line_num,
                        span: block_span,
                        severity: Severity::Error,
                        rule: RuleCode::LaserOnWithoutFeedrate,
                        message: "Cutting move with laser ON without a positive feedrate (F <= 0)"
                            .to_string(),
                        block_text: block_text.clone(),
                    });
                }
            }

            // Rule 5: Telemetry (bounding box, distance, cycle time)
            match &mut bounding_box {
                Some(bb) => bb.include(next.x_mm, next.y_mm, next.z_mm),
                None => {
                    let mut bb = BoundingBox::from_point(prev.x_mm, prev.y_mm, prev.z_mm);
                    bb.include(next.x_mm, next.y_mm, next.z_mm);
                    bounding_box = Some(bb);
                }
            }

            let i_mm = words.i.map(|v| state.units.to_mm(v));
            let j_mm = words.j.map(|v| state.units.to_mm(v));
            let k_mm = words.k.map(|v| state.units.to_mm(v));
            let r_mm = words.r.map(|v| state.units.to_mm(v));

            let dist = compute_segment_distance(state.motion, prev, next, i_mm, j_mm, k_mm, r_mm);

            if state.motion == MotionMode::Rapid {
                rapid_distance_mm += dist;
                estimated_time_sec += (dist / profile.limits.rapid_feedrate_mm_min) * 60.0;
            } else {
                cut_distance_mm += dist;
                if state.feedrate_mm_min > 0.0 {
                    estimated_time_sec += (dist / state.feedrate_mm_min) * 60.0;
                }
            }

            let segment_kind = if state.motion == MotionMode::Rapid {
                SegmentKind::Rapid
            } else if state.laser.is_on() {
                SegmentKind::Cut
            } else {
                SegmentKind::TravelLaserOff
            };
            let (block_has_error, block_has_warning) =
                block_severity_flags(&violations[violations_before_block..]);
            push_toolpath_segments(
                &mut toolpath,
                line_num,
                state.motion,
                prev,
                next,
                i_mm,
                j_mm,
                r_mm,
                segment_kind,
                block_has_error,
                block_has_warning,
            );

            state.position = next;
        }

        line_snapshots.push(LineSnapshot {
            line: line_num,
            state: state.clone(),
        });
    }

    // Rule 4: Missing Safety Framing (Warnings at EOF)
    let eof_line = lines.len().max(1);
    let eof_span = SourceSpan {
        start: source.len(),
        end: source.len(),
    };

    if !state.units_declared {
        violations.push(Violation {
            line: 1,
            span: SourceSpan { start: 0, end: 0 },
            severity: Severity::Warning,
            rule: RuleCode::MissingUnitsDeclaration,
            message: "Program does not explicitly declare units (G20 inches or G21 mm); defaulted to G21 mm".to_string(),
            block_text: String::new(),
        });
    }
    if !state.positioning_declared {
        violations.push(Violation {
            line: 1,
            span: SourceSpan { start: 0, end: 0 },
            severity: Severity::Warning,
            rule: RuleCode::MissingPositioningDeclaration,
            message: "Program does not explicitly declare positioning mode (G90 absolute or G91 incremental); defaulted to G90".to_string(),
            block_text: String::new(),
        });
    }
    if state.laser.is_on() {
        violations.push(Violation {
            line: eof_line,
            span: eof_span,
            severity: Severity::Warning,
            rule: RuleCode::LaserLeftOnAtEnd,
            message: "Program ends with laser still ON (missing M5 laser-off command)".to_string(),
            block_text: String::new(),
        });
    }
    if !saw_program_end {
        violations.push(Violation {
            line: eof_line,
            span: eof_span,
            severity: Severity::Warning,
            rule: RuleCode::MissingProgramEnd,
            message: "Program does not end with an explicit program-end code (M2 or M30)"
                .to_string(),
            block_text: String::new(),
        });
    }

    let error_count = violations
        .iter()
        .filter(|v| v.severity == Severity::Error)
        .count();
    let warning_count = violations
        .iter()
        .filter(|v| v.severity == Severity::Warning)
        .count();

    Ok(AuditReport {
        profile_name: profile.machine.name.clone(),
        passed: error_count == 0,
        error_count,
        warning_count,
        violations,
        telemetry: Telemetry {
            total_blocks: program.blocks.len(),
            bounding_box,
            rapid_distance_mm,
            cut_distance_mm,
            pierce_count,
            estimated_time_sec,
            max_power_seen,
            max_feedrate_seen_mm_min,
        },
        final_state: state,
        line_snapshots,
        toolpath,
    })
}

fn block_severity_flags(block_violations: &[Violation]) -> (bool, bool) {
    let has_error = block_violations
        .iter()
        .any(|v| v.severity == Severity::Error);
    let has_warning = block_violations
        .iter()
        .any(|v| v.severity == Severity::Warning);
    (has_error, has_warning)
}

#[allow(clippy::too_many_arguments)]
fn push_toolpath_segments(
    out: &mut Vec<ToolpathSegment>,
    line: usize,
    motion: MotionMode,
    prev: crate::state::Position,
    next: crate::state::Position,
    i_mm: Option<f64>,
    j_mm: Option<f64>,
    r_mm: Option<f64>,
    kind: SegmentKind,
    has_error: bool,
    has_warning: bool,
) {
    if matches!(motion, MotionMode::ArcCw | MotionMode::ArcCcw)
        && (i_mm.is_some() || j_mm.is_some())
    {
        let i = i_mm.unwrap_or(0.0);
        let j = j_mm.unwrap_or(0.0);
        let radius = i.hypot(j);
        if radius > 1e-6 {
            let cx = prev.x_mm + i;
            let cy = prev.y_mm + j;
            let start_angle = (prev.y_mm - cy).atan2(prev.x_mm - cx);
            let end_angle = (next.y_mm - cy).atan2(next.x_mm - cx);
            let mut sweep = match motion {
                MotionMode::ArcCw => start_angle - end_angle,
                MotionMode::ArcCcw => end_angle - start_angle,
                _ => 0.0,
            };
            if sweep <= 1e-9 {
                sweep += TAU;
            }
            let steps = ((sweep.to_degrees() / 10.0).ceil() as usize).clamp(8, 36);
            let mut sx = prev.x_mm;
            let mut sy = prev.y_mm;
            for step in 1..=steps {
                let frac = step as f64 / steps as f64;
                let angle = match motion {
                    MotionMode::ArcCw => start_angle - sweep * frac,
                    MotionMode::ArcCcw => start_angle + sweep * frac,
                    _ => start_angle,
                };
                let (ex, ey) = if step == steps {
                    (next.x_mm, next.y_mm)
                } else {
                    (cx + radius * angle.cos(), cy + radius * angle.sin())
                };
                out.push(ToolpathSegment {
                    line,
                    x1_mm: sx,
                    y1_mm: sy,
                    x2_mm: ex,
                    y2_mm: ey,
                    kind,
                    has_error,
                    has_warning,
                });
                sx = ex;
                sy = ey;
            }
            return;
        }
    }

    if matches!(motion, MotionMode::ArcCw | MotionMode::ArcCcw)
        && let Some(r_raw) = r_mm
    {
        let radius = r_raw.abs();
        let dx = next.x_mm - prev.x_mm;
        let dy = next.y_mm - prev.y_mm;
        let chord = dx.hypot(dy);
        if radius > 1e-6 && chord > 1e-6 && chord <= 2.0 * radius {
            let half = chord / 2.0;
            let h = (radius * radius - half * half).max(0.0).sqrt();
            let mx = (prev.x_mm + next.x_mm) / 2.0;
            let my = (prev.y_mm + next.y_mm) / 2.0;
            let ux = -dy / chord;
            let uy = dx / chord;
            let sign = match (motion, r_raw >= 0.0) {
                (MotionMode::ArcCcw, true) | (MotionMode::ArcCw, false) => 1.0,
                _ => -1.0,
            };
            let cx = mx + sign * h * ux;
            let cy = my + sign * h * uy;
            let start_angle = (prev.y_mm - cy).atan2(prev.x_mm - cx);
            let end_angle = (next.y_mm - cy).atan2(next.x_mm - cx);
            let mut sweep = match motion {
                MotionMode::ArcCw => start_angle - end_angle,
                MotionMode::ArcCcw => end_angle - start_angle,
                _ => 0.0,
            };
            if sweep <= 1e-9 {
                sweep += TAU;
            }
            let steps = ((sweep.to_degrees() / 10.0).ceil() as usize).clamp(8, 36);
            let mut sx = prev.x_mm;
            let mut sy = prev.y_mm;
            for step in 1..=steps {
                let frac = step as f64 / steps as f64;
                let angle = match motion {
                    MotionMode::ArcCw => start_angle - sweep * frac,
                    MotionMode::ArcCcw => start_angle + sweep * frac,
                    _ => start_angle,
                };
                let (ex, ey) = if step == steps {
                    (next.x_mm, next.y_mm)
                } else {
                    (cx + radius * angle.cos(), cy + radius * angle.sin())
                };
                out.push(ToolpathSegment {
                    line,
                    x1_mm: sx,
                    y1_mm: sy,
                    x2_mm: ex,
                    y2_mm: ey,
                    kind,
                    has_error,
                    has_warning,
                });
                sx = ex;
                sy = ey;
            }
            return;
        }
    }

    if (next.x_mm - prev.x_mm).hypot(next.y_mm - prev.y_mm) > 1e-6 {
        out.push(ToolpathSegment {
            line,
            x1_mm: prev.x_mm,
            y1_mm: prev.y_mm,
            x2_mm: next.x_mm,
            y2_mm: next.y_mm,
            kind,
            has_error,
            has_warning,
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn check_axis_bounds(
    axis: &str,
    value_mm: f64,
    min_mm: f64,
    max_mm: f64,
    line: usize,
    span: SourceSpan,
    block_text: &str,
    violations: &mut Vec<Violation>,
) {
    if value_mm < min_mm || value_mm > max_mm {
        violations.push(Violation {
            line,
            span,
            severity: Severity::Error,
            rule: RuleCode::TravelEnvelopeViolation,
            message: format!(
                "{axis}={value_mm:.2} mm is outside travel envelope [{min_mm:.2}, {max_mm:.2}] mm"
            ),
            block_text: block_text.to_string(),
        });
    }
}

fn compute_segment_distance(
    motion: MotionMode,
    prev: crate::state::Position,
    next: crate::state::Position,
    i_mm: Option<f64>,
    j_mm: Option<f64>,
    _k_mm: Option<f64>,
    r_mm: Option<f64>,
) -> f64 {
    let dx = next.x_mm - prev.x_mm;
    let dy = next.y_mm - prev.y_mm;
    let dz = next.z_mm - prev.z_mm;
    let linear_dist = (dx * dx + dy * dy + dz * dz).sqrt();

    if !matches!(motion, MotionMode::ArcCw | MotionMode::ArcCcw) {
        return linear_dist;
    }

    // Planar XY arc length from incremental center offset (I, J)
    if i_mm.is_some() || j_mm.is_some() {
        let i = i_mm.unwrap_or(0.0);
        let j = j_mm.unwrap_or(0.0);
        let radius = (i * i + j * j).sqrt();
        if radius > 1e-6 {
            let cx = prev.x_mm + i;
            let cy = prev.y_mm + j;
            let start_angle = (prev.y_mm - cy).atan2(prev.x_mm - cx);
            let end_angle = (next.y_mm - cy).atan2(next.x_mm - cx);
            let mut sweep = match motion {
                MotionMode::ArcCw => start_angle - end_angle,
                MotionMode::ArcCcw => end_angle - start_angle,
                _ => 0.0,
            };
            if sweep <= 1e-9 {
                sweep += TAU;
            }
            let arc_xy = radius * sweep;
            return (arc_xy * arc_xy + dz * dz).sqrt();
        }
    }

    // Fallback to radius-specified arc (R)
    if let Some(r_raw) = r_mm {
        let radius = r_raw.abs();
        let chord_xy = (dx * dx + dy * dy).sqrt();
        if radius > 1e-6 && chord_xy <= 2.0 * radius {
            let half_angle = (chord_xy / (2.0 * radius)).clamp(-1.0, 1.0).asin();
            let sweep = if r_raw >= 0.0 {
                2.0 * half_angle
            } else {
                TAU - 2.0 * half_angle
            };
            let arc_xy = radius * sweep;
            return (arc_xy * arc_xy + dz * dz).sqrt();
        }
    }

    linear_dist
}
