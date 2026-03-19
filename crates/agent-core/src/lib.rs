mod cache;
mod engine;
mod error;
mod files;
mod image;
mod manifest;
mod naming;
mod plan;
mod platform;
mod progress;
mod repository;
mod winar;

pub mod adapters;

#[cfg(test)]
mod tests;

pub use cache::{SpoolChunk, SpoolConfig};
pub use engine::BackupEngine;
pub use error::BackupError;
pub use manifest::{BackupManifestDraft, FileInfo};
pub use naming::archive_stem;
pub use plan::{
    BackupPlan, EspArchivePlan, FileArchivePlan, ImageArchivePlan, MetadataBlobPlan,
    SnapshotIdentity,
};
pub use platform::{
    AlternateDataStream, EspCapture, FileContentReader, FileEntryKind, FileEntryMetadata,
    FileEnumerator, FileTimestamps, MachineIdentity, PlatformDisk, PlatformInventory,
    PlatformPartition, PlatformProvider, PlatformVolume, SnapshotHandle,
};
pub use progress::{BackupPhase, BackupProgressEvent, NullProgressSink, ProgressSink};
pub use repository::{
    ArchiveRecord, ArchiveWriter, BackupResult, BackupSession, ChunkUploadState,
    RepositoryConnector,
};
