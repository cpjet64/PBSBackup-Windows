use serde::{Deserialize, Serialize};

use crate::error::{operation_not_implemented, PlatformError};

/// Describes the disk layout needed for recovery-media boot wiring.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BootLayout {
    pub efi_partition: Option<String>,
    pub msr_partition: Option<String>,
    pub os_partition: Option<String>,
    pub recovery_partition: Option<String>,
}

/// Describes the one-shot recovery boot plan.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecoveryBootPlan {
    pub bcd_entry_name: String,
    pub wim_path: String,
    pub restore_plan_path: String,
}

/// Windows boot-management helper boundary.
pub struct BootManager;

impl BootManager {
    /// Detect the current boot layout.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] when the platform does not support the operation or when the Windows implementation is still stubbed.
    pub fn detect_layout() -> Result<BootLayout, PlatformError> {
        if cfg!(windows) {
            operation_not_implemented("boot layout detection")
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }

    /// Install a one-shot recovery plan.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] when the platform does not support the operation or when the Windows implementation is still stubbed.
    pub fn install_recovery_plan(_plan: &RecoveryBootPlan) -> Result<(), PlatformError> {
        if cfg!(windows) {
            operation_not_implemented("recovery plan installation")
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }
}
