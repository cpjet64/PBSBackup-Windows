pub use pbs_compat::ArchiveRecord;
use pbs_compat::BackupObjectType;
use serde::{Deserialize, Serialize};

use crate::{error::BackupError, plan::SnapshotIdentity};
use common::config::{JobRuntimeConfig, RepositoryConfig};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ChunkUploadState {
    Uploaded,
    Reused,
}

pub trait ArchiveWriter: Send {
    fn write_chunk(&mut self, digest: [u8; 32], payload: &[u8]) -> Result<(), BackupError>;
    fn finish(self: Box<Self>) -> Result<ArchiveRecord, BackupError>;
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupResult {
    pub snapshot_path: String,
    pub archives: Vec<ArchiveRecord>,
    pub bytes_read: u64,
    pub bytes_uploaded: u64,
    pub uploaded_chunks: u64,
    pub reused_chunks: u64,
}

pub trait BackupSession: Send {
    fn upload_metadata_blob(
        &mut self,
        name: &str,
        payload: &[u8],
        object_type: BackupObjectType,
    ) -> Result<ArchiveRecord, BackupError>;
    fn open_fixed_index(
        &mut self,
        name: &str,
        image_size: u64,
        chunk_size: u64,
    ) -> Result<Box<dyn ArchiveWriter>, BackupError>;
    fn open_dynamic_index(
        &mut self,
        name: &str,
        size: u64,
    ) -> Result<Box<dyn ArchiveWriter>, BackupError>;
    fn finish(self: Box<Self>) -> Result<String, BackupError>;
    /// Perform local teardown for an in-flight session.
    ///
    /// The current PBS adapter does not expose a remote abort RPC, so callers
    /// should treat this as a best-effort cleanup hook rather than a cancel
    /// command on the server.
    fn abort(self: Box<Self>) -> Result<(), BackupError>;
}

pub trait RepositoryConnector: Send + Sync {
    fn open_backup_session(
        &self,
        snapshot: &SnapshotIdentity,
        repository: &RepositoryConfig,
        runtime: Option<&JobRuntimeConfig>,
    ) -> Result<Box<dyn BackupSession>, BackupError>;
}
