use common::config::BackupJobConfig;
use pbs_compat::BackupObjectType;
use serde::{Deserialize, Serialize};

use crate::platform::PlatformVolume;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotIdentity {
    pub datastore: String,
    pub namespace: Option<String>,
    pub backup_type: String,
    pub backup_id: String,
    pub backup_time: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MetadataBlobPlan {
    pub name: String,
    pub object_type: BackupObjectType,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImageArchivePlan {
    pub archive_name: String,
    pub volume: PlatformVolume,
    pub size_bytes: u64,
    pub chunk_size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileArchivePlan {
    pub archive_name: String,
    pub volume: PlatformVolume,
    pub root_path: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EspArchivePlan {
    pub archive_name: String,
    pub volume: PlatformVolume,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupPlan {
    pub snapshot: SnapshotIdentity,
    pub selected_volumes: Vec<PlatformVolume>,
    pub metadata_blobs: Vec<MetadataBlobPlan>,
    pub image_archives: Vec<ImageArchivePlan>,
    pub file_archives: Vec<FileArchivePlan>,
    pub esp_archive: Option<EspArchivePlan>,
}

impl BackupPlan {
    pub fn is_empty(&self) -> bool {
        self.metadata_blobs.is_empty()
            && self.image_archives.is_empty()
            && self.file_archives.is_empty()
            && self.esp_archive.is_none()
    }
}

pub fn derive_snapshot_id(
    job: &BackupJobConfig,
    hostname: &str,
    timestamp: i64,
) -> SnapshotIdentity {
    SnapshotIdentity {
        datastore: job.repository.datastore.clone(),
        namespace: job.repository.namespace.clone(),
        backup_type: "host".to_string(),
        backup_id: crate::naming::sanitize_backup_id(hostname),
        backup_time: timestamp,
    }
}
