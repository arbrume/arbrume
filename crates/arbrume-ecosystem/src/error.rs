//! Error type of the crate.

use std::path::Path;

use thiserror::Error;

/// What can go wrong when loading or running an ecosystem.
#[derive(Debug, Error)]
pub enum EcosystemError {
    /// A file could not be read or written.
    #[error("{path}: {reason}")]
    Io {
        /// The file.
        path: String,
        /// Why.
        reason: String,
    },
    /// A species preset is not valid.
    #[error("species preset: {0}")]
    Preset(String),
    /// An environment (terrain and abiotic maps) is not valid.
    #[error("environment: {0}")]
    Environment(String),
    /// The scene does not fit the simulation.
    #[error("scene: {0}")]
    Scene(String),
    /// No graphics card that can run the passes.
    #[error("no graphics card: {0}")]
    NoGpu(String),
    /// The graphics card rejected a shader or failed.
    #[error("graphics card: {0}")]
    Gpu(String),
}

impl EcosystemError {
    /// An input or output error on `path`.
    #[must_use]
    pub fn io(path: &Path, error: &dyn std::fmt::Display) -> Self {
        Self::Io {
            path: path.display().to_string(),
            reason: error.to_string(),
        }
    }
}
