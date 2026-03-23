use crate::{
    error::BackupError,
    platform::{
        EspCapture, MachineIdentity, PlatformInventory, PlatformProvider, PlatformVolume,
        SnapshotHandle,
    },
};
use win_platform::Privilege;

pub struct WindowsPlatformAdapter;

impl WindowsPlatformAdapter {
    pub fn new() -> Self {
        Self
    }
}

impl Default for WindowsPlatformAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl PlatformProvider for WindowsPlatformAdapter {
    fn machine_identity(&self) -> Result<MachineIdentity, BackupError> {
        Err(BackupError::Unsupported(
            "Windows platform adapter is a placeholder until VSS and disk discovery are implemented"
                .to_string(),
        ))
    }

    fn discover_inventory(
        &self,
        requested_volumes: &[String],
    ) -> Result<PlatformInventory, BackupError> {
        let _ = requested_volumes;
        Err(BackupError::Unsupported(
            "Windows platform adapter is a placeholder until VSS and disk discovery are implemented"
                .to_string(),
        ))
    }

    fn acquire_backup_privileges(&self) -> Result<(), BackupError> {
        win_platform::enable_privileges(&[Privilege::Backup, Privilege::Restore])
            .map(|_| ())
            .map_err(|err| BackupError::Platform(err.to_string()))
    }

    fn create_snapshot(
        &self,
        volumes: &[PlatformVolume],
    ) -> Result<Box<dyn SnapshotHandle>, BackupError> {
        let _ = volumes;
        Err(BackupError::Unsupported(
            "Windows platform adapter is a placeholder until VSS and snapshot access are implemented"
                .to_string(),
        ))
    }

    fn capture_esp(
        &self,
        inventory: &PlatformInventory,
    ) -> Result<Option<EspCapture>, BackupError> {
        let _ = inventory;
        Err(BackupError::Unsupported(
            "Windows platform adapter is a placeholder until ESP capture is implemented"
                .to_string(),
        ))
    }
}
