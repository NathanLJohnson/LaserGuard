use std::path::PathBuf;
use thiserror::Error;

/// Errors returned by `lg-core` when loading profiles or auditing G-code.
#[derive(Debug, Error)]
pub enum LgError {
    /// Failed to read a file from disk.
    #[error("failed to read file '{path}': {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },

    /// Failed to deserialize a TOML machine profile.
    #[error("failed to parse machine profile '{path}': {source}")]
    ProfileParse {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },

    /// Machine profile contains invalid or inconsistent bounds/limits.
    #[error("invalid machine profile '{name}': {reason}")]
    InvalidProfile { name: String, reason: String },

    /// Failed to parse G-code source.
    #[error("failed to parse G-code ({count} diagnostic(s)): {details}")]
    GcodeParse { count: usize, details: String },
}

pub type Result<T> = std::result::Result<T, LgError>;
