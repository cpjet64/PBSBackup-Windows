pub mod backup_api;
pub mod boot;
pub mod disk;
pub mod error;
pub mod esp;
pub mod privilege;
pub mod vss;
pub mod winpe;

pub use backup_api::{
    empty_reader, AlternateDataStream, FileArchiveRequest, FileArchiveWalker, FileContentReader,
    FileEntryKind, FileEntryMetadata, FileTimestamps,
};
pub use boot::{BootLayout, BootManager, RecoveryBootPlan};
pub use disk::{Disk, DiskInventory, Partition, PartitionType, RawVolumeReader, Volume};
pub use error::PlatformError;
pub use esp::{locate_esp, EspSource};
pub use privilege::{enable as enable_privileges, Privilege, PrivilegeGuard};
pub use vss::{VssSnapshotRequest, VssSnapshotSet, VssVolumeSnapshot};
pub use winpe::WinPeImageBuilder;

pub fn platform_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else {
        "non-windows"
    }
}
