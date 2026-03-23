//! WinPE recovery-media boundary.
//!
//! The real ADK/DISM/BCDBoot implementation is not wired up yet; this module
//! only defines the configuration shape and failure boundary.
use serde::{Deserialize, Serialize};

use crate::error::{operation_not_implemented, PlatformError};

/// Describes a WinPE image build request.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WinPeImageBuilder {
    /// Output directory for recovery-media artifacts.
    pub output_dir: String,
    /// Target architecture for the image.
    pub architecture: String,
    /// Driver package paths to inject.
    pub drivers: Vec<String>,
}

impl WinPeImageBuilder {
    /// Build the WinPE image.
    pub fn build(&self) -> Result<(), PlatformError> {
        if cfg!(windows) {
            operation_not_implemented("WinPE image building")
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }
}
