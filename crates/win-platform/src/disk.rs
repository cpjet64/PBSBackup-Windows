use serde::{Deserialize, Serialize};

use crate::error::PlatformError;
use crate::vss::VssVolumeSnapshot;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum PartitionType {
    EfiSystem,
    MicrosoftReserved,
    BasicData,
    Recovery,
    Unknown(String),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Partition {
    pub index: u32,
    pub disk_index: u32,
    pub offset_bytes: u64,
    pub length_bytes: u64,
    pub partition_type: Option<PartitionType>,
    pub filesystem: Option<String>,
    pub label: Option<String>,
    pub volume_guid_path: Option<String>,
    pub drive_letter: Option<String>,
    pub mount_points: Vec<String>,
    pub device_path: Option<String>,
    pub is_esp: bool,
    pub is_recovery: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Disk {
    pub index: u32,
    pub disk_id: String,
    pub device_path: String,
    pub size_bytes: u64,
    pub physical_sector_size: u32,
    pub gpt: bool,
    pub partitions: Vec<Partition>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Volume {
    pub guid_path: String,
    pub device_path: String,
    pub mount_points: Vec<String>,
    pub drive_letter: Option<String>,
    pub filesystem: Option<String>,
    pub label: Option<String>,
    pub is_snapshotable: bool,
    pub is_esp: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiskInventory {
    pub disks: Vec<Disk>,
    pub volumes: Vec<Volume>,
    pub esp_volume: Option<Volume>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawVolumeReader {
    pub source_path: String,
    logical_len: u64,
}

impl DiskInventory {
    pub fn discover() -> Result<Self, PlatformError> {
        if cfg!(windows) {
            Err(PlatformError::OperationFailed(
                "disk discovery is not implemented yet".to_string(),
            ))
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }

    pub fn find_volume(&self, path: &str) -> Option<&Volume> {
        self.volumes.iter().find(|volume| {
            volume.guid_path.eq_ignore_ascii_case(path)
                || volume.device_path.eq_ignore_ascii_case(path)
                || volume
                    .drive_letter
                    .as_deref()
                    .is_some_and(|drive| drive.eq_ignore_ascii_case(path))
                || volume
                    .mount_points
                    .iter()
                    .any(|mount| mount.eq_ignore_ascii_case(path))
        })
    }
}

impl RawVolumeReader {
    pub fn open(volume: &Volume) -> Result<Self, PlatformError> {
        if cfg!(windows) {
            Err(PlatformError::ReadFailed(format!(
                "raw volume reader is not implemented yet for {}",
                volume.device_path
            )))
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }

    pub fn open_snapshot(snapshot: &VssVolumeSnapshot) -> Result<Self, PlatformError> {
        if cfg!(windows) {
            Err(PlatformError::ReadFailed(format!(
                "snapshot raw reader is not implemented yet for {}",
                snapshot.snapshot_device_path
            )))
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }

    pub fn len(&self) -> u64 {
        self.logical_len
    }

    pub fn read_at(&mut self, _offset: u64, _buf: &mut [u8]) -> Result<usize, PlatformError> {
        if cfg!(windows) {
            Err(PlatformError::ReadFailed(format!(
                "raw reads are not implemented yet for {}",
                self.source_path
            )))
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_volume() -> Volume {
        Volume {
            guid_path: "\\\\?\\Volume{abc}\\".to_string(),
            device_path: "\\\\.\\C:".to_string(),
            mount_points: vec!["C:\\".to_string()],
            drive_letter: Some("C:\\".to_string()),
            filesystem: Some("NTFS".to_string()),
            label: Some("System".to_string()),
            is_snapshotable: true,
            is_esp: false,
        }
    }

    #[test]
    fn finds_volume_by_known_paths() {
        let inventory = DiskInventory {
            disks: Vec::new(),
            volumes: vec![sample_volume()],
            esp_volume: None,
        };

        assert!(inventory.find_volume("C:\\").is_some());
        assert!(inventory.find_volume("\\\\.\\C:").is_some());
        assert!(inventory.find_volume("\\\\?\\Volume{abc}\\").is_some());
    }

    #[test]
    fn raw_volume_reader_is_stubbed_on_non_windows() {
        if cfg!(windows) {
            return;
        }
        let result = RawVolumeReader::open(&sample_volume());
        assert!(matches!(result, Err(PlatformError::UnsupportedPlatform)));
    }
}
