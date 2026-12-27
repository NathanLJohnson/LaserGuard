use serde::{Deserialize, Serialize};

/// Millimeters per inch (exact ISO conversion factor).
pub const MM_PER_INCH: f64 = 25.4;

/// Active linear unit system (`G20` inches vs `G21` millimeters).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Units {
    Inches,
    #[default]
    Millimeters,
}

impl Units {
    /// Convert a linear value (coordinate or feedrate) from active units to millimeters.
    #[must_use]
    pub fn to_mm(self, value: f64) -> f64 {
        match self {
            Self::Inches => value * MM_PER_INCH,
            Self::Millimeters => value,
        }
    }
}

/// Active arc center interpretation (`G91.1` incremental I/J/K vs `G90.1` absolute I/J/K).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum ArcCenterMode {
    #[default]
    Incremental,
    Absolute,
}

/// Active coordinate positioning mode (`G90` absolute vs `G91` incremental).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum PositioningMode {
    #[default]
    Absolute,
    Incremental,
}

/// Active modal motion group (`G0`, `G1`, `G2`, `G3`).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum MotionMode {
    #[default]
    Rapid,
    Linear,
    ArcCw,
    ArcCcw,
}

impl MotionMode {
    /// Returns `true` if this motion mode is a cutting/interpolated move (`G1`/`G2`/`G3`).
    #[must_use]
    pub const fn is_cutting(self) -> bool {
        matches!(self, Self::Linear | Self::ArcCw | Self::ArcCcw)
    }
}

/// Active laser emission state (`M3`/`M4` vs `M5`).
#[derive(Debug, Copy, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum LaserState {
    #[default]
    Off,
    /// Constant power laser on (`M3`).
    OnConstant,
    /// Dynamic / speed-proportional laser on (`M4`).
    OnDynamic,
}

impl LaserState {
    #[must_use]
    pub const fn is_on(self) -> bool {
        !matches!(self, Self::Off)
    }
}

/// Current axis coordinates in millimeters (and degrees for `A`).
#[derive(Debug, Copy, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Position {
    pub x_mm: f64,
    pub y_mm: f64,
    pub z_mm: f64,
    pub a_deg: f64,
}

/// Complete modal G-code machine state tracked block-by-block.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ModalState {
    pub units: Units,
    pub units_declared: bool,
    pub positioning: PositioningMode,
    pub positioning_declared: bool,
    #[serde(default)]
    pub arc_center_mode: ArcCenterMode,
    pub motion: MotionMode,
    pub laser: LaserState,
    pub power_s: f64,
    pub feedrate_mm_min: f64,
    pub air_assist_on: bool,
    pub is_homed: bool,
    pub rotary_used: bool,
    pub position: Position,
}

impl ModalState {
    /// Returns `true` only when the laser is enabled (`M3`/`M4`) AND commanded power `S > 0.0`.
    ///
    /// This avoids false positives on LaserGRBL/LightBurn dynamic-power travel moves (`M4 S0`)
    /// while still flagging active-beam rapids (`M3`/`M4` with `S > 0.0`).
    #[must_use]
    pub fn is_beam_emitting(&self) -> bool {
        self.laser.is_on() && self.power_s > 0.0
    }

    /// Compute the next axis position given optional raw axis words in current units.
    /// Linear axes (`X`, `Y`, `Z`) are converted to millimeters via `self.units`.
    /// Rotary axis `A` is always in degrees.
    #[must_use]
    pub fn resolve_target(
        &self,
        x: Option<f64>,
        y: Option<f64>,
        z: Option<f64>,
        a: Option<f64>,
    ) -> Position {
        let apply_linear = |current: f64, raw: Option<f64>| -> f64 {
            match raw {
                Some(val) => {
                    let mm = self.units.to_mm(val);
                    match self.positioning {
                        PositioningMode::Absolute => mm,
                        PositioningMode::Incremental => current + mm,
                    }
                }
                None => current,
            }
        };

        let apply_rotary = |current: f64, raw: Option<f64>| -> f64 {
            match raw {
                Some(deg) => match self.positioning {
                    PositioningMode::Absolute => deg,
                    PositioningMode::Incremental => current + deg,
                },
                None => current,
            }
        };

        Position {
            x_mm: apply_linear(self.position.x_mm, x),
            y_mm: apply_linear(self.position.y_mm, y),
            z_mm: apply_linear(self.position.z_mm, z),
            a_deg: apply_rotary(self.position.a_deg, a),
        }
    }
}
