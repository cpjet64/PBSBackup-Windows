use serde::{Deserialize, Serialize};
use std::io::Read;

use crate::error::BackupError;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MachineIdentity {
    pub hostname: String,
    pub machine_id: Option<String>,
    pub os_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlatformDisk {
    pub disk_id: String,
    pub device_path: String,
    pub physical_sector_size: u64,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlatformPartition {
    pub partition_id: String,
    pub disk_index: u32,
    pub offset_bytes: u64,
    pub length_bytes: u64,
    pub partition_type: Option<String>,
    pub volume_id: Option<String>,
    pub drive_letter: Option<String>,
    pub mount_points: Vec<String>,
    pub is_esp: bool,
    pub is_recovery: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlatformVolume {
    pub volume_id: String,
    pub device_path: String,
    pub mount_points: Vec<String>,
    pub filesystem: Option<String>,
    pub label: Option<String>,
    pub is_snapshotable: bool,
    pub is_esp: bool,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlatformInventory {
    pub disks: Vec<PlatformDisk>,
    pub partitions: Vec<PlatformPartition>,
    pub volumes: Vec<PlatformVolume>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EspCapture {
    pub volume: PlatformVolume,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileTimestamps {
    pub created: Option<i64>,
    pub accessed: Option<i64>,
    pub modified: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum FileEntryKind {
    File,
    Directory,
    Symlink,
    Junction,
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AlternateDataStream {
    pub name: String,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileEntryMetadata {
    pub path: String,
    pub kind: FileEntryKind,
    pub size: u64,
    pub timestamps: FileTimestamps,
    pub attributes: u32,
    pub security_descriptor: Vec<u8>,
    pub reparse_tag: Option<u32>,
    pub reparse_data: Option<Vec<u8>>,
    pub alternate_streams: Vec<AlternateDataStream>,
}

pub trait FileContentReader: Read + Send {}
impl<T: Read + Send> FileContentReader for T {}

pub trait FileEnumerator: Send {
    fn next_entry(&mut self) -> Result<Option<FileEntryMetadata>, BackupError>;
    fn open_primary_stream(&self, path: &str) -> Result<Box<dyn FileContentReader>, BackupError>;
    fn open_named_stream(
        &self,
        path: &str,
        stream: &str,
    ) -> Result<Box<dyn FileContentReader>, BackupError>;
}

pub trait SnapshotHandle: Send {
    fn open_image_reader(&self, volume_id: &str)
        -> Result<Box<dyn FileContentReader>, BackupError>;
    fn open_file_enumerator(&self, volume_id: &str)
        -> Result<Box<dyn FileEnumerator>, BackupError>;
}

pub trait PlatformProvider: Send + Sync {
    fn machine_identity(&self) -> Result<MachineIdentity, BackupError>;
    fn discover_inventory(
        &self,
        requested_volumes: &[String],
    ) -> Result<PlatformInventory, BackupError>;
    fn create_snapshot(
        &self,
        volumes: &[PlatformVolume],
    ) -> Result<Box<dyn SnapshotHandle>, BackupError>;
    fn capture_esp(&self, inventory: &PlatformInventory)
        -> Result<Option<EspCapture>, BackupError>;
}
