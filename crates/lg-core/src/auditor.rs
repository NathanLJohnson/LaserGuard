use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::path::Path;

use gcode::{Code, Value};
use serde::{Deserialize, Serialize};

use crate::error::{LgError, Result};
use crate::profile::MachineProfile;
use crate::state::{
    ArcCenterMode, LaserState, ModalState, MotionMode, Position, PositioningMode, Units,
};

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
    #[serde(default)]
    pub total_dwell_sec: f64,
    pub max_power_seen: f64,
    pub max_feedrate_seen_mm_min: f64,
}

/// Classification of a 2D XY toolpath motion segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SegmentKind {
    Rapid,
    Cut,
    /// Out-of-bounds or laser-on-rapid (any `Error` violation on this line).
    Violation,
}

/// A single 2D XY polyline segment (in millimeters) for toolpath visualization.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ToolpathSegment {
    /// 1-indexed source line number.
    pub line_number: usize,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
    pub kind: SegmentKind,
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
    /// Raw G-code lines (0-indexed; index `i` corresponds to 1-indexed line `i + 1`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub source_lines: Vec<String>,
    /// Modal state snapshot after executing each source line (`len == source_lines.len()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line_states: Vec<ModalState>,
    /// Pre-computed 2D XY toolpath segments for canvas/GUI rendering.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub segments: Vec<ToolpathSegment>,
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
    p: Option<f64>,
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
                    'P' => self.p = Some(v),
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

    const fn has_arc_params(&self) -> bool {
        self.i.is_some() || self.j.is_some() || self.r.is_some()
    }
}

/// Resolved planar XY circular arc geometry shared by bounds checking, distance, and polylines.
#[derive(Debug, Clone, Copy)]
struct ArcGeometry {
    cx: f64,
    cy: f64,
    radius: f64,
    start_angle: f64,
    sweep: f64,
    cw: bool,
}

impl ArcGeometry {
    fn resolve(
        motion: MotionMode,
        arc_center_mode: ArcCenterMode,
        prev: Position,
        next: Position,
        i_mm: Option<f64>,
        j_mm: Option<f64>,
        r_mm: Option<f64>,
    ) -> Option<Self> {
        let cw = match motion {
            MotionMode::ArcCw => true,
            MotionMode::ArcCcw => false,
            _ => return None,
        };

        let chord = (next.x_mm - prev.x_mm).hypot(next.y_mm - prev.y_mm);

        if i_mm.is_some() || j_mm.is_some() {
            let (cx, cy) = match arc_center_mode {
                ArcCenterMode::Incremental => (
                    prev.x_mm + i_mm.unwrap_or(0.0),
                    prev.y_mm + j_mm.unwrap_or(0.0),
                ),
                ArcCenterMode::Absolute => (i_mm.unwrap_or(prev.x_mm), j_mm.unwrap_or(prev.y_mm)),
            };
            let radius = (prev.x_mm - cx).hypot(prev.y_mm - cy);
            if radius <= 1e-6 {
                return None;
            }
            let start_angle = (prev.y_mm - cy).atan2(prev.x_mm - cx);
            let end_angle = (next.y_mm - cy).atan2(next.x_mm - cx);
            let sweep = if chord <= 1e-6 {
                // Full 360-degree circle when start == end with non-zero radius.
                TAU
            } else {
                let raw = if cw {
                    (start_angle - end_angle).rem_euclid(TAU)
                } else {
                    (end_angle - start_angle).rem_euclid(TAU)
                };
                if raw <= 1e-9 { TAU } else { raw }
            };
            return Some(Self {
                cx,
                cy,
                radius,
                start_angle,
                sweep,
                cw,
            });
        }

        if let Some(r_raw) = r_mm {
            let radius = r_raw.abs();
            if radius <= 1e-6 || chord <= 1e-6 || chord > 2.0 * radius + 1e-6 {
                return None;
            }
            let half = (chord / 2.0).min(radius);
            let h = (radius * radius - half * half).max(0.0).sqrt();
            let dx = next.x_mm - prev.x_mm;
            let dy = next.y_mm - prev.y_mm;
            let mx = (prev.x_mm + next.x_mm) / 2.0;
            let my = (prev.y_mm + next.y_mm) / 2.0;
            let ux = -dy / chord;
            let uy = dx / chord;
            let sign = match (cw, r_raw >= 0.0) {
                (false, true) | (true, false) => 1.0,
                (true, true) | (false, false) => -1.0,
            };
            let cx = mx + sign * h * ux;
            let cy = my + sign * h * uy;
            let start_angle = (prev.y_mm - cy).atan2(prev.x_mm - cx);
            let end_angle = (next.y_mm - cy).atan2(next.x_mm - cx);
            let raw = if cw {
                (start_angle - end_angle).rem_euclid(TAU)
            } else {
                (end_angle - start_angle).rem_euclid(TAU)
            };
            let sweep = if raw <= 1e-9 { TAU } else { raw };
            return Some(Self {
                cx,
                cy,
                radius,
                start_angle,
                sweep,
                cw,
            });
        }

        None
    }

    /// Return all cardinal extremum points (`0°`, `90°`, `180°`, `270°`) traversed by this arc.
    /// Full 360° circles always yield all 4 cardinal points.
    fn cardinal_extrema(&self) -> Vec<(f64, f64)> {
        const CARDINALS: [f64; 4] = [0.0, FRAC_PI_2, PI, 3.0 * FRAC_PI_2];
        let full_circle = self.sweep >= TAU - 1e-9;
        let mut pts = Vec::with_capacity(4);

        for theta in CARDINALS {
            let inside = if full_circle {
                true
            } else {
                let delta = if self.cw {
                    (self.start_angle - theta).rem_euclid(TAU)
                } else {
                    (theta - self.start_angle).rem_euclid(TAU)
                };
                delta > 1e-9 && delta < self.sweep - 1e-9
            };
            if inside {
                pts.push((
                    self.cx + self.radius * theta.cos(),
                    self.cy + self.radius * theta.sin(),
                ));
            }
        }

        pts
    }

    /// Exact helical/planar arc length in millimeters.
    fn length_3d(&self, dz_mm: f64) -> f64 {
        (self.radius * self.sweep).hypot(dz_mm)
    }

    /// Discretize the arc into smooth polyline segments for 2D canvas/GUI rendering.
    fn push_segments(
        &self,
        out: &mut Vec<ToolpathSegment>,
        line_number: usize,
        prev: Position,
        next: Position,
        kind: SegmentKind,
    ) {
        let steps = ((self.sweep.to_degrees() / 10.0).ceil() as usize).clamp(8, 36);
        let mut sx = prev.x_mm;
        let mut sy = prev.y_mm;
        for step in 1..=steps {
            let frac = step as f64 / steps as f64;
            let angle = if self.cw {
                self.start_angle - self.sweep * frac
            } else {
                self.start_angle + self.sweep * frac
            };
            let (ex, ey) = if step == steps {
                (next.x_mm, next.y_mm)
            } else {
                (
                    self.cx + self.radius * angle.cos(),
                    self.cy + self.radius * angle.sin(),
                )
            };
            out.push(ToolpathSegment {
                line_number,
                x1: sx,
                y1: sy,
                x2: ex,
                y2: ey,
                kind,
            });
            sx = ex;
            sy = ey;
        }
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
    let source = source.strip_prefix('\u{feff}').unwrap_or(source);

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

    let source_lines: Vec<String> = source.lines().map(ToString::to_string).collect();
    let mut line_states: Vec<Option<ModalState>> = vec![None; source_lines.len()];
    let mut segments = Vec::new();
    let mut state = ModalState::default();
    let mut violations = Vec::new();

    let mut bounding_box: Option<BoundingBox> = None;
    let mut rapid_distance_mm = 0.0_f64;
    let mut cut_distance_mm = 0.0_f64;
    let mut pierce_count = 0_usize;
    let mut estimated_time_sec = 0.0_f64;
    let mut total_dwell_sec = 0.0_f64;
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
        let block_text = source_lines
            .get(line_idx)
            .map(|s| s.trim().to_string())
            .unwrap_or_default();

        let mut words = BlockWords::default();
        let mut g_codes: Vec<(u32, Option<u32>)> = Vec::new();
        let mut m_codes: Vec<u32> = Vec::new();

        for code in &block.codes {
            match code {
                Code::General(g) => {
                    g_codes.push((g.number.major(), g.number.minor().map(u32::from)));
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

        // 1. Units (G20/G21), Positioning (G90/G91), Arc Center Mode (G90.1/G91.1),
        //    Dwell (G4), Homing (G28/G30), Machine Coords (G53), and Motion Mode (G0-G3).
        let mut is_homing_block = false;
        let mut is_dwell_block = false;
        let mut is_machine_coords_block = false;
        for &(major, minor) in &g_codes {
            match (major, minor) {
                (20, None) => {
                    state.units = Units::Inches;
                    state.units_declared = true;
                }
                (21, None) => {
                    state.units = Units::Millimeters;
                    state.units_declared = true;
                }
                (90, None) => {
                    state.positioning = PositioningMode::Absolute;
                    state.positioning_declared = true;
                }
                (91, None) => {
                    state.positioning = PositioningMode::Incremental;
                    state.positioning_declared = true;
                }
                (90, Some(1)) => {
                    state.arc_center_mode = ArcCenterMode::Absolute;
                }
                (91, Some(1)) => {
                    state.arc_center_mode = ArcCenterMode::Incremental;
                }
                (4, None) => {
                    is_dwell_block = true;
                }
                (28, None) | (30, None) => {
                    state.is_homed = true;
                    is_homing_block = true;
                }
                (53, None) => {
                    is_machine_coords_block = true;
                }
                (0, None) => state.motion = MotionMode::Rapid,
                (1, None) => state.motion = MotionMode::Linear,
                (2, None) => state.motion = MotionMode::ArcCw,
                (3, None) => state.motion = MotionMode::ArcCcw,
                _ => {}
            }
        }

        // 2. Feedrate (F) and Power (S) words apply before motion and interlock checks.
        let was_emitting = state.is_beam_emitting();

        if let Some(raw_f) = words.f {
            let f_mm_min = state.units.to_mm(raw_f);
            state.feedrate_mm_min = f_mm_min;
            if f_mm_min > max_feedrate_seen_mm_min {
                max_feedrate_seen_mm_min = f_mm_min;
            }
            if f_mm_min < 0.0 {
                violations.push(Violation {
                    line: line_num,
                    span: block_span,
                    severity: Severity::Error,
                    rule: RuleCode::FeedrateExceeded,
                    message: format!("Negative feedrate F{f_mm_min:.1} mm/min is invalid"),
                    block_text: block_text.clone(),
                });
            } else if f_mm_min > profile.limits.max_feedrate_mm_min {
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
            if s_val < 0.0 {
                violations.push(Violation {
                    line: line_num,
                    span: block_span,
                    severity: Severity::Error,
                    rule: RuleCode::PowerLimitExceeded,
                    message: format!("Negative laser power S{s_val:.1} is invalid"),
                    block_text: block_text.clone(),
                });
            } else if s_val > profile.limits.max_power_s_value {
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
        for &m in &m_codes {
            if profile.limits.air_assist_codes.contains(&m) {
                state.air_assist_on = true;
            }
            match m {
                9 => state.air_assist_on = false,
                3 => state.laser = LaserState::OnConstant,
                4 => state.laser = LaserState::OnDynamic,
                5 => state.laser = LaserState::Off,
                2 | 30 => saw_program_end = true,
                _ => {}
            }
        }

        // Active beam emission transition: (M3 or M4) AND S > 0.0.
        let is_emitting = state.is_beam_emitting();
        if !was_emitting && is_emitting {
            pierce_count += 1;
            if profile.limits.require_home_before_cut && !state.is_homed {
                violations.push(Violation {
                    line: line_num,
                    span: block_span,
                    severity: Severity::Error,
                    rule: RuleCode::MissingHomeBeforeCut,
                    message: "Laser enabled (M3/M4 with S>0) before machine homing (G28/G30)"
                        .to_string(),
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
                        "Laser enabled (M3/M4 with S>0) without active air assist (expected one of M{:?})",
                        profile.limits.air_assist_codes
                    ),
                    block_text: block_text.clone(),
                });
            }
        }

        // 4a. G4 Pierce Dwell (P in seconds or millis per profile.dwell_in_millis; X in seconds).
        if is_dwell_block {
            let dwell_sec = if let Some(p_val) = words.p {
                if profile.dwell_in_millis {
                    (p_val / 1000.0).max(0.0)
                } else {
                    p_val.max(0.0)
                }
            } else if let Some(x_val) = words.x {
                x_val.max(0.0)
            } else {
                0.0
            };
            total_dwell_sec += dwell_sec;
            estimated_time_sec += dwell_sec;
            if let Some(slot) = line_states.get_mut(line_idx) {
                *slot = Some(state.clone());
            }
            continue;
        }

        // 4b. G28/G30 Safe Homing Retract (handles bare `G28` as well as `G28 G91 Z0`).
        if is_homing_block {
            if state.is_beam_emitting() {
                violations.push(Violation {
                    line: line_num,
                    span: block_span,
                    severity: Severity::Error,
                    rule: RuleCode::LaserOnDuringRapid,
                    message:
                        "Laser is actively firing (M3/M4 with S>0) during homing retract (G28/G30)"
                            .to_string(),
                    block_text: block_text.clone(),
                });
            }

            let prev = state.position;
            let intermediate = state.resolve_target(words.x, words.y, words.z, words.a);

            // Validate intermediate waypoint only for axes explicitly commanded on this block.
            if words.x.is_some() {
                check_axis_bounds(
                    "X",
                    intermediate.x_mm,
                    profile.envelope.x_min_mm,
                    profile.envelope.x_max_mm,
                    line_num,
                    block_span,
                    &block_text,
                    &mut violations,
                );
            }
            if words.y.is_some() {
                check_axis_bounds(
                    "Y",
                    intermediate.y_mm,
                    profile.envelope.y_min_mm,
                    profile.envelope.y_max_mm,
                    line_num,
                    block_span,
                    &block_text,
                    &mut violations,
                );
            }
            if words.z.is_some() {
                check_axis_bounds(
                    "Z",
                    intermediate.z_mm,
                    profile.envelope.z_min_mm,
                    profile.envelope.z_max_mm,
                    line_num,
                    block_span,
                    &block_text,
                    &mut violations,
                );
            }

            // Retract specified axes (or all X/Y/Z if bare G28) to machine home.
            let mut homed_pos = prev;
            if !words.has_motion_axes() {
                homed_pos.x_mm = profile.envelope.x_min_mm;
                homed_pos.y_mm = profile.envelope.y_min_mm;
                homed_pos.z_mm = profile.envelope.z_min_mm;
            } else {
                if words.x.is_some() {
                    homed_pos.x_mm = profile.envelope.x_min_mm;
                }
                if words.y.is_some() {
                    homed_pos.y_mm = profile.envelope.y_min_mm;
                }
                if words.z.is_some() {
                    homed_pos.z_mm = profile.envelope.z_min_mm;
                }
            }

            let dist = ((homed_pos.x_mm - prev.x_mm).powi(2)
                + (homed_pos.y_mm - prev.y_mm).powi(2)
                + (homed_pos.z_mm - prev.z_mm).powi(2))
            .sqrt();
            rapid_distance_mm += dist;
            estimated_time_sec += (dist / profile.limits.rapid_feedrate_mm_min) * 60.0;

            let has_error = violations[violations_before_block..]
                .iter()
                .any(|v| v.severity == Severity::Error);
            if (prev.x_mm, prev.y_mm) != (homed_pos.x_mm, homed_pos.y_mm) {
                segments.push(ToolpathSegment {
                    line_number: line_num,
                    x1: prev.x_mm,
                    y1: prev.y_mm,
                    x2: homed_pos.x_mm,
                    y2: homed_pos.y_mm,
                    kind: if has_error {
                        SegmentKind::Violation
                    } else {
                        SegmentKind::Rapid
                    },
                });
            }

            state.position = homed_pos;
            if let Some(slot) = line_states.get_mut(line_idx) {
                *slot = Some(state.clone());
            }
            continue;
        }

        // 4c. Standard motion (G0, G1, G2, G3, including full-circle arcs where X/Y may be omitted).
        let is_arc_motion = matches!(state.motion, MotionMode::ArcCw | MotionMode::ArcCcw);
        let has_motion = words.has_motion_axes() || (is_arc_motion && words.has_arc_params());

        if has_motion {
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
            let next = if is_machine_coords_block {
                // G53 applies absolute machine coordinates for this single block only.
                Position {
                    x_mm: words.x.map_or(prev.x_mm, |v| state.units.to_mm(v)),
                    y_mm: words.y.map_or(prev.y_mm, |v| state.units.to_mm(v)),
                    z_mm: words.z.map_or(prev.z_mm, |v| state.units.to_mm(v)),
                    a_deg: words.a.unwrap_or(prev.a_deg),
                }
            } else {
                state.resolve_target(words.x, words.y, words.z, words.a)
            };

            let i_mm = words.i.map(|v| state.units.to_mm(v));
            let j_mm = words.j.map(|v| state.units.to_mm(v));
            let r_mm = words.r.map(|v| state.units.to_mm(v));

            let arc = ArcGeometry::resolve(
                state.motion,
                state.arc_center_mode,
                prev,
                next,
                i_mm,
                j_mm,
                r_mm,
            );

            // Rule 1: Hard Travel Envelope Violations on endpoints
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

            // Rule 1b: Exact Swept Arc Cardinal Extrema Bounds Check (0°, 90°, 180°, 270°)
            let arc_extrema = arc.map(|a| a.cardinal_extrema()).unwrap_or_default();
            for &(ex, ey) in &arc_extrema {
                if ex < profile.envelope.x_min_mm || ex > profile.envelope.x_max_mm {
                    violations.push(Violation {
                        line: line_num,
                        span: block_span,
                        severity: Severity::Error,
                        rule: RuleCode::TravelEnvelopeViolation,
                        message: format!(
                            "Arc sweep reaches X={ex:.2} mm outside travel envelope [{:.2}, {:.2}] mm",
                            profile.envelope.x_min_mm, profile.envelope.x_max_mm
                        ),
                        block_text: block_text.clone(),
                    });
                }
                if ey < profile.envelope.y_min_mm || ey > profile.envelope.y_max_mm {
                    violations.push(Violation {
                        line: line_num,
                        span: block_span,
                        severity: Severity::Error,
                        rule: RuleCode::TravelEnvelopeViolation,
                        message: format!(
                            "Arc sweep reaches Y={ey:.2} mm outside travel envelope [{:.2}, {:.2}] mm",
                            profile.envelope.y_min_mm, profile.envelope.y_max_mm
                        ),
                        block_text: block_text.clone(),
                    });
                }
            }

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

            // Rule 2: Active Beam Emission Interlocks on motion ((M3 or M4) AND S > 0.0)
            if state.is_beam_emitting() {
                if state.motion == MotionMode::Rapid || is_machine_coords_block {
                    violations.push(Violation {
                        line: line_num,
                        span: block_span,
                        severity: Severity::Error,
                        rule: RuleCode::LaserOnDuringRapid,
                        message: "Laser is actively firing (M3/M4 with S>0) during a rapid positioning move (G0)"
                            .to_string(),
                        block_text: block_text.clone(),
                    });
                } else if state.motion.is_cutting() && state.feedrate_mm_min <= 0.0 {
                    violations.push(Violation {
                        line: line_num,
                        span: block_span,
                        severity: Severity::Error,
                        rule: RuleCode::LaserOnWithoutFeedrate,
                        message: "Cutting move with active laser (S>0) without a positive feedrate (F <= 0)"
                            .to_string(),
                        block_text: block_text.clone(),
                    });
                }
            }

            // Rule 5: Telemetry (bounding box including arc extrema, distance, cycle time)
            let bb = bounding_box
                .get_or_insert_with(|| BoundingBox::from_point(prev.x_mm, prev.y_mm, prev.z_mm));
            bb.include(next.x_mm, next.y_mm, next.z_mm);
            for &(ex, ey) in &arc_extrema {
                bb.include(ex, ey, next.z_mm);
            }

            let dz = next.z_mm - prev.z_mm;
            let dist = if let Some(arc_geom) = arc {
                arc_geom.length_3d(dz)
            } else {
                let dx = next.x_mm - prev.x_mm;
                let dy = next.y_mm - prev.y_mm;
                (dx * dx + dy * dy + dz * dz).sqrt()
            };

            let effective_rapid = state.motion == MotionMode::Rapid || is_machine_coords_block;
            if effective_rapid {
                rapid_distance_mm += dist;
                estimated_time_sec += (dist / profile.limits.rapid_feedrate_mm_min) * 60.0;
            } else {
                cut_distance_mm += dist;
                if state.feedrate_mm_min > 0.0 {
                    estimated_time_sec += (dist / state.feedrate_mm_min) * 60.0;
                }
            }

            let block_has_error = violations[violations_before_block..]
                .iter()
                .any(|v| v.severity == Severity::Error);
            let segment_kind = if block_has_error {
                SegmentKind::Violation
            } else if effective_rapid || !state.is_beam_emitting() {
                SegmentKind::Rapid
            } else {
                SegmentKind::Cut
            };

            if let Some(arc_geom) = arc {
                arc_geom.push_segments(&mut segments, line_num, prev, next, segment_kind);
            } else if (prev.x_mm, prev.y_mm) != (next.x_mm, next.y_mm) {
                segments.push(ToolpathSegment {
                    line_number: line_num,
                    x1: prev.x_mm,
                    y1: prev.y_mm,
                    x2: next.x_mm,
                    y2: next.y_mm,
                    kind: segment_kind,
                });
            }

            state.position = next;
        }

        if let Some(slot) = line_states.get_mut(line_idx) {
            *slot = Some(state.clone());
        }
    }

    // Forward-fill blank/comment lines so line_states.len() == source_lines.len() with O(1) lookup.
    let mut filled_states = Vec::with_capacity(source_lines.len());
    let mut running = ModalState::default();
    for slot in line_states {
        if let Some(s) = slot {
            running = s;
        }
        filled_states.push(running.clone());
    }

    // Rule 4: Missing Safety Framing (Warnings at EOF)
    let eof_line = source_lines.len().max(1);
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
            total_dwell_sec,
            max_power_seen,
            max_feedrate_seen_mm_min,
        },
        final_state: state,
        source_lines,
        line_states: filled_states,
        segments,
    })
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
