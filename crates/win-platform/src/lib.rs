//! Windows platform abstractions used by the backup and recovery workspace.

pub mod backup_api;
pub mod boot;
pub mod disk;
pub mod error;
pub mod esp;
pub mod privilege;
pub mod vss;
pub mod winpe;

#[allow(unused_imports)]
pub use backup_api::{empty_reader, FileArchiveRequest, FileArchiveWalker};
#[allow(unused_imports)]
pub use boot::{BootLayout, BootManager, RecoveryBootPlan};
#[allow(unused_imports)]
pub use disk::{Disk, DiskInventory, Partition, PartitionType, RawVolumeReader, Volume};
#[allow(unused_imports)]
pub use error::PlatformError;
#[allow(unused_imports)]
pub use esp::{locate_esp, EspSource};
#[allow(unused_imports)]
pub use privilege::{enable as enable_privileges, Privilege, PrivilegeGuard};
#[allow(unused_imports)]
pub use vss::{VssSnapshotRequest, VssSnapshotSet, VssVolumeSnapshot};
#[allow(unused_imports)]
pub use winpe::WinPeImageBuilder;

pub fn platform_name() -> &'static str {
    if cfg!(windows) {
        "windows"
    } else {
        "non-windows"
    }
}
