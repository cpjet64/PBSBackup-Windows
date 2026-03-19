use std::io::Cursor;

use crate::{
    error::BackupError,
    platform::{
        EspCapture, FileContentReader, FileEntryKind, FileEntryMetadata, FileEnumerator,
        FileTimestamps, MachineIdentity, PlatformDisk, PlatformInventory, PlatformPartition,
        PlatformProvider, PlatformVolume, SnapshotHandle,
    },
};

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
        let hostname = std::env::var("COMPUTERNAME")
            .or_else(|_| std::env::var("HOSTNAME"))
            .unwrap_or_else(|_| "windows".to_string());
        Ok(MachineIdentity {
            hostname,
            machine_id: None,
            os_name: std::env::consts::OS.to_string(),
        })
    }

    fn discover_inventory(
        &self,
        requested_volumes: &[String],
    ) -> Result<PlatformInventory, BackupError> {
        let volumes = requested_volumes
            .iter()
            .map(|volume| PlatformVolume {
                volume_id: volume.clone(),
                device_path: volume.clone(),
                mount_points: vec![volume.clone()],
                filesystem: Some("ntfs".to_string()),
                label: Some(volume.clone()),
                is_snapshotable: true,
                is_esp: volume.eq_ignore_ascii_case("esp") || volume.contains("efi"),
                size_bytes: 0,
            })
            .collect::<Vec<_>>();
        Ok(PlatformInventory {
            disks: vec![PlatformDisk {
                disk_id: "disk0".to_string(),
                device_path: r"\\.\PhysicalDrive0".to_string(),
                physical_sector_size: 512,
                size_bytes: 0,
            }],
            partitions: vec![PlatformPartition {
                partition_id: "part0".to_string(),
                disk_index: 0,
                offset_bytes: 0,
                length_bytes: 0,
                partition_type: Some("basic".to_string()),
                volume_id: volumes.first().map(|volume| volume.volume_id.clone()),
                drive_letter: Some("C".to_string()),
                mount_points: volumes
                    .first()
                    .map(|volume| volume.mount_points.clone())
                    .unwrap_or_default(),
                is_esp: false,
                is_recovery: false,
            }],
            volumes,
        })
    }

    fn create_snapshot(
        &self,
        volumes: &[PlatformVolume],
    ) -> Result<Box<dyn SnapshotHandle>, BackupError> {
        let _ = volumes;
        Ok(Box::new(WindowsSnapshotHandle))
    }

    fn capture_esp(
        &self,
        inventory: &PlatformInventory,
    ) -> Result<Option<EspCapture>, BackupError> {
        Ok(inventory
            .volumes
            .iter()
            .find(|volume| volume.is_esp)
            .cloned()
            .map(|volume| EspCapture {
                volume,
                payload: Vec::new(),
            }))
    }
}

struct WindowsSnapshotHandle;

impl SnapshotHandle for WindowsSnapshotHandle {
    fn open_image_reader(
        &self,
        _volume_id: &str,
    ) -> Result<Box<dyn FileContentReader>, BackupError> {
        Ok(Box::new(Cursor::new(Vec::new())))
    }

    fn open_file_enumerator(
        &self,
        volume_id: &str,
    ) -> Result<Box<dyn FileEnumerator>, BackupError> {
        Ok(Box::new(WindowsFileEnumerator {
            volume_id: volume_id.to_string(),
            emitted: false,
        }))
    }
}

struct WindowsFileEnumerator {
    volume_id: String,
    emitted: bool,
}

impl FileEnumerator for WindowsFileEnumerator {
    fn next_entry(&mut self) -> Result<Option<FileEntryMetadata>, BackupError> {
        if self.emitted {
            return Ok(None);
        }
        self.emitted = true;
        Ok(Some(FileEntryMetadata {
            path: format!(r"{}\placeholder.txt", self.volume_id),
            kind: FileEntryKind::File,
            size: 0,
            timestamps: FileTimestamps {
                created: None,
                accessed: None,
                modified: None,
            },
            attributes: 0,
            security_descriptor: Vec::new(),
            reparse_tag: None,
            reparse_data: None,
            alternate_streams: Vec::new(),
        }))
    }

    fn open_primary_stream(&self, _path: &str) -> Result<Box<dyn FileContentReader>, BackupError> {
        Ok(Box::new(Cursor::new(Vec::new())))
    }

    fn open_named_stream(
        &self,
        _path: &str,
        _stream: &str,
    ) -> Result<Box<dyn FileContentReader>, BackupError> {
        Ok(Box::new(Cursor::new(Vec::new())))
    }
}
