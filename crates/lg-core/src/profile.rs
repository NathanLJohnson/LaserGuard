use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{LgError, Result};

/// Complete machine specification loaded from a TOML profile file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineProfile {
    pub machine: MachineInfo,
    pub envelope: TravelEnvelope,
    #[serde(default)]
    pub rotary: Option<RotaryConfig>,
    pub limits: SafetyLimits,
    /// When `true`, `G4 P<val>` dwell parameters are interpreted as milliseconds instead of seconds.
    #[serde(default)]
    pub dwell_in_millis: bool,
}

/// Identifying metadata and capabilities of a laser/CNC machine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineInfo {
    pub name: String,
    pub machine_type: String,
    pub power_watts: u32,
    pub has_rotary: bool,
}

/// Physical axis travel limits in millimeters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TravelEnvelope {
    pub x_min_mm: f64,
    pub x_max_mm: f64,
    pub y_min_mm: f64,
    pub y_max_mm: f64,
    pub z_min_mm: f64,
    pub z_max_mm: f64,
}

/// Optional rotary tube axis configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RotaryConfig {
    pub max_tube_length_mm: f64,
    pub chuck_clearance_min_mm: f64,
    #[serde(default = "default_true")]
    pub continuous_rotation: bool,
    #[serde(default)]
    pub a_min_deg: Option<f64>,
    #[serde(default)]
    pub a_max_deg: Option<f64>,
}

/// Operational feed, power, and interlock limits.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SafetyLimits {
    pub max_feedrate_mm_min: f64,
    #[serde(default = "default_rapid_feedrate")]
    pub rapid_feedrate_mm_min: f64,
    pub max_power_s_value: f64,
    #[serde(default)]
    pub require_air_assist_code: bool,
    #[serde(default = "default_air_assist_codes")]
    pub air_assist_codes: Vec<u32>,
    #[serde(default)]
    pub require_home_before_cut: bool,
}

const fn default_true() -> bool {
    true
}

const fn default_rapid_feedrate() -> f64 {
    60_000.0
}

fn default_air_assist_codes() -> Vec<u32> {
    vec![7, 8]
}

impl MachineProfile {
    /// Load and validate a `MachineProfile` from a TOML file on disk.
    pub fn from_path(path: &Path) -> Result<Self> {
        let content = std::fs::read_to_string(path).map_err(|source| LgError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let profile: Self = toml::from_str(&content).map_err(|source| LgError::ProfileParse {
            path: path.to_path_buf(),
            source,
        })?;
        profile.validate()?;
        Ok(profile)
    }

    /// Parse and validate a `MachineProfile` from a TOML string.
    pub fn from_toml_str(toml_str: &str) -> Result<Self> {
        let profile: Self = toml::from_str(toml_str).map_err(|source| LgError::ProfileParse {
            path: Path::new("<memory>").to_path_buf(),
            source,
        })?;
        profile.validate()?;
        Ok(profile)
    }

    /// Validate that all envelope bounds and safety limits are physically coherent.
    pub fn validate(&self) -> Result<()> {
        let invalid = |reason: &str| LgError::InvalidProfile {
            name: self.machine.name.clone(),
            reason: reason.to_string(),
        };

        if self.envelope.x_min_mm > self.envelope.x_max_mm {
            return Err(invalid("envelope.x_min_mm must be <= envelope.x_max_mm"));
        }
        if self.envelope.y_min_mm > self.envelope.y_max_mm {
            return Err(invalid("envelope.y_min_mm must be <= envelope.y_max_mm"));
        }
        if self.envelope.z_min_mm > self.envelope.z_max_mm {
            return Err(invalid("envelope.z_min_mm must be <= envelope.z_max_mm"));
        }
        if self.limits.max_feedrate_mm_min <= 0.0 {
            return Err(invalid("limits.max_feedrate_mm_min must be > 0"));
        }
        if self.limits.rapid_feedrate_mm_min <= 0.0 {
            return Err(invalid("limits.rapid_feedrate_mm_min must be > 0"));
        }
        if self.limits.max_power_s_value <= 0.0 {
            return Err(invalid("limits.max_power_s_value must be > 0"));
        }
        if let Some(rotary) = &self.rotary {
            if rotary.max_tube_length_mm <= 0.0 {
                return Err(invalid("rotary.max_tube_length_mm must be > 0"));
            }
            if rotary.chuck_clearance_min_mm < 0.0
                || rotary.chuck_clearance_min_mm >= rotary.max_tube_length_mm
            {
                return Err(invalid(
                    "rotary.chuck_clearance_min_mm must be in [0, max_tube_length_mm)",
                ));
            }
            if let (Some(a_min), Some(a_max)) = (rotary.a_min_deg, rotary.a_max_deg)
                && a_min > a_max
            {
                return Err(invalid("rotary.a_min_deg must be <= rotary.a_max_deg"));
            }
        }
        Ok(())
    }
}
