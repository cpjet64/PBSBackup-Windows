use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use thiserror::Error;
use uuid::Uuid;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("configuration error: {0}")]
    Config(String),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Serialization(#[from] serde_json::Error),
    #[error("validation error: {0}")]
    Validation(String),
}

pub type AppResult<T> = Result<T, AppError>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RepositoryConfig {
    pub server: String,
    pub datastore: String,
    pub namespace: Option<String>,
    pub auth_id: String,
    pub fingerprint_sha256: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct LocalCacheConfig {
    pub dir: PathBuf,
    pub max_bytes: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransferLimitsConfig {
    pub upload_bytes_per_sec: Option<u64>,
    pub download_bytes_per_sec: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct JobRuntimeConfig {
    pub local_cache: Option<LocalCacheConfig>,
    pub transfer_limits: Option<TransferLimitsConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BackupJobConfig {
    pub name: String,
    pub repository: RepositoryConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<JobRuntimeConfig>,
    pub chunk_size: u64,
    pub volumes: Vec<String>,
    pub include_file_archive: bool,
    pub include_esp: bool,
    pub schedule: Option<String>,
}

impl BackupJobConfig {
    pub fn validate(&self) -> AppResult<()> {
        if let Some(runtime) = &self.runtime {
            runtime.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestoreJobConfig {
    pub snapshot: String,
    pub repository: RepositoryConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<JobRuntimeConfig>,
    pub destination: String,
    pub offline: bool,
    pub block_delta: bool,
}

impl RestoreJobConfig {
    pub fn validate(&self) -> AppResult<()> {
        if let Some(runtime) = &self.runtime {
            runtime.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RecoveryMediaConfig {
    pub output_dir: String,
    pub include_usb_image: bool,
    pub include_iso_image: bool,
    pub drivers: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RestorePlan {
    pub snapshot_id: Uuid,
    pub target: PathBuf,
    pub offline_required: bool,
    pub bitlocker_unlock_required: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WinPeRecoveryConfig {
    pub repository: WinPeRepositoryConfig,
    pub restore: WinPeRestoreConfig,
    pub drivers: WinPeDriverConfig,
    pub payload: WinPePayloadConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub runtime: Option<JobRuntimeConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WinPeRepositoryConfig {
    pub url: String,
    pub datastore: String,
    pub namespace: String,
    pub token: String,
    pub fingerprint: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WinPeRestoreConfig {
    pub allow_unattended: bool,
    pub require_bitlocker_unlock: bool,
    pub offline_required: bool,
    pub default_target_disk: u32,
    pub default_target_partition: u32,
    pub boot_repair: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WinPeDriverConfig {
    pub storage: Vec<PathBuf>,
    pub network: Vec<PathBuf>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WinPePayloadConfig {
    pub launcher: PathBuf,
    pub restore_tool: PathBuf,
    pub plan_file: PathBuf,
}

impl WinPeRecoveryConfig {
    pub fn validate_template(&self) -> AppResult<()> {
        for (label, value) in [
            ("repository.url", self.repository.url.as_str()),
            ("repository.datastore", self.repository.datastore.as_str()),
            ("repository.namespace", self.repository.namespace.as_str()),
            ("repository.token", self.repository.token.as_str()),
            (
                "repository.fingerprint",
                self.repository.fingerprint.as_str(),
            ),
        ] {
            if value.trim().is_empty() {
                return Err(AppError::Validation(format!("{label} must not be empty")));
            }
        }

        if self.restore.default_target_partition == 0 {
            return Err(AppError::Validation(
                "restore.default_target_partition must be greater than zero".to_string(),
            ));
        }

        if let Some(runtime) = &self.runtime {
            runtime.validate()?;
        }

        for (label, path) in [
            ("payload.launcher", &self.payload.launcher),
            ("payload.restore_tool", &self.payload.restore_tool),
            ("payload.plan_file", &self.payload.plan_file),
        ] {
            if path.as_os_str().is_empty() {
                return Err(AppError::Validation(format!("{label} must not be empty")));
            }
        }

        Ok(())
    }
}

impl JobRuntimeConfig {
    pub fn validate(&self) -> AppResult<()> {
        if let Some(cache) = &self.local_cache {
            if cache.dir.as_os_str().is_empty() {
                return Err(AppError::Validation(
                    "runtime.local_cache.dir must not be empty".to_string(),
                ));
            }
            if matches!(cache.max_bytes, Some(0)) {
                return Err(AppError::Validation(
                    "runtime.local_cache.max_bytes must be greater than zero when set".to_string(),
                ));
            }
        }

        if let Some(limits) = &self.transfer_limits {
            for (label, value) in [
                (
                    "runtime.transfer_limits.upload_bytes_per_sec",
                    limits.upload_bytes_per_sec,
                ),
                (
                    "runtime.transfer_limits.download_bytes_per_sec",
                    limits.download_bytes_per_sec,
                ),
            ] {
                if matches!(value, Some(0)) {
                    return Err(AppError::Validation(format!(
                        "{label} must be greater than zero when set"
                    )));
                }
            }
        }

        Ok(())
    }
}

pub const SNAPSHOT_BUNDLE_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotSummary {
    pub snapshot_id: Uuid,
    pub job_name: String,
    pub created_at_unix: u64,
    pub item_count: usize,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotRecord {
    pub snapshot_id: Uuid,
    pub job_name: String,
    pub created_at_unix: u64,
    pub artifacts: Vec<String>,
    pub item_count: usize,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotManifest {
    pub record: SnapshotRecord,
    pub machine: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotExportBundle {
    pub schema_version: u32,
    pub snapshot: SnapshotSummary,
    pub restore_plan: RestorePlan,
    pub manifest: SnapshotManifest,
    pub inventory: Vec<InventoryItem>,
}

impl SnapshotExportBundle {
    pub fn validate(&self) -> AppResult<()> {
        if self.schema_version != SNAPSHOT_BUNDLE_SCHEMA_VERSION {
            return Err(AppError::Validation(format!(
                "unsupported snapshot bundle schema version: {}",
                self.schema_version
            )));
        }

        let record = &self.manifest.record;
        if self.snapshot.snapshot_id != record.snapshot_id
            || self.snapshot.job_name != record.job_name
            || self.snapshot.created_at_unix != record.created_at_unix
            || self.snapshot.item_count != record.item_count
            || self.snapshot.total_bytes != record.total_bytes
        {
            return Err(AppError::Validation(
                "snapshot summary does not match manifest record".to_string(),
            ));
        }

        if self.restore_plan.snapshot_id != record.snapshot_id {
            return Err(AppError::Validation(
                "restore plan points at a different snapshot".to_string(),
            ));
        }

        let mut seen = HashSet::new();
        for item in &self.inventory {
            let key = item.relative_path.to_string_lossy().to_string();
            if !seen.insert(key.clone()) {
                return Err(AppError::Validation(format!(
                    "duplicate inventory path in bundle: {key}"
                )));
            }
        }

        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct MachineIdentity {
    pub machine_id: Uuid,
    pub hostname: String,
    pub platform: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InventoryItem {
    pub source_path: PathBuf,
    pub relative_path: PathBuf,
    pub size: u64,
    pub is_directory: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct JobManifest {
    pub machine: MachineIdentity,
    pub job_name: String,
    pub inventory: Vec<InventoryItem>,
}

impl JobManifest {
    pub fn total_bytes(&self) -> u64 {
        self.inventory.iter().map(|item| item.size).sum()
    }
}

pub fn portable_file_name(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy();
    let name = raw
        .rsplit(['/', '\\'])
        .next()
        .filter(|segment| !segment.is_empty())?;
    Some(name.to_string())
}
