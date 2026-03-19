use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum BackupPhase {
    Discover,
    Snapshot,
    Metadata,
    Image,
    FileArchive,
    Esp,
    Manifest,
    Finish,
    Cleanup,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupProgressEvent {
    pub phase: BackupPhase,
    pub detail: Option<String>,
    pub completed_bytes: u64,
    pub total_bytes: u64,
}

pub trait ProgressSink {
    fn emit(&mut self, event: BackupProgressEvent);
    fn is_cancelled(&self) -> bool {
        false
    }
}

pub struct NullProgressSink;

impl ProgressSink for NullProgressSink {
    fn emit(&mut self, _event: BackupProgressEvent) {}
}
