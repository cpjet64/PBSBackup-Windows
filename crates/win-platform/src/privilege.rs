use serde::{Deserialize, Serialize};

use crate::error::PlatformError;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Privilege {
    Backup,
    Restore,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PrivilegeGuard {
    enabled: Vec<Privilege>,
}

impl PrivilegeGuard {
    pub fn enable(privileges: &[Privilege]) -> Result<Self, PlatformError> {
        if cfg!(windows) {
            Err(PlatformError::OperationFailed(
                "privilege enablement is not implemented yet".to_string(),
            ))
        } else {
            let _ = privileges;
            Err(PlatformError::UnsupportedPlatform)
        }
    }

    pub fn enabled_privileges(&self) -> &[Privilege] {
        &self.enabled
    }
}

pub fn enable(privileges: &[Privilege]) -> Result<PrivilegeGuard, PlatformError> {
    PrivilegeGuard::enable(privileges)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privilege_enable_is_stubbed_on_non_windows() {
        if cfg!(windows) {
            return;
        }
        let result = enable(&[Privilege::Backup, Privilege::Restore]);
        assert!(matches!(result, Err(PlatformError::UnsupportedPlatform)));
    }
}
