use serde::{Deserialize, Serialize};

use crate::plan::SnapshotIdentity;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub struct FileInfo {
    pub filename: String,
    pub size: u64,
    pub csum: String,
    pub crypt_mode: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub struct BackupManifestDraft {
    pub backup_type: String,
    pub backup_id: String,
    pub backup_time: i64,
    pub files: Vec<FileInfo>,
    #[serde(default = "empty_value")]
    pub unprotected: serde_json::Value,
    pub signature: Option<String>,
}

impl BackupManifestDraft {
    pub fn new(snapshot: &SnapshotIdentity, files: Vec<FileInfo>) -> Self {
        Self {
            backup_type: snapshot.backup_type.clone(),
            backup_id: snapshot.backup_id.clone(),
            backup_time: snapshot.backup_time,
            files,
            unprotected: serde_json::json!({}),
            signature: None,
        }
    }
}

fn empty_value() -> serde_json::Value {
    serde_json::json!({})
}
