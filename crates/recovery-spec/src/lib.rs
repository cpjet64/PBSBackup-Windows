use runtime_spec::JobRuntimeConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::PathBuf;
use thiserror::Error;
use uuid::Uuid;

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
    pub runtime: Option<JobRuntimeConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WinPeRepositoryConfig {
    pub url: String,
    pub datastore: String,
    pub namespace: String,
    pub credential: String,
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

pub const SNAPSHOT_BUNDLE_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotExportBundle {
    pub schema_version: u32,
    pub snapshot: SnapshotSummary,
    pub restore_plan: RestorePlan,
    pub manifest: SnapshotManifest,
    pub inventory: Vec<InventoryItem>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct InventoryItem {
    pub source_path: PathBuf,
    pub relative_path: PathBuf,
    pub size: u64,
    pub is_directory: bool,
}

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

impl WinPeRecoveryConfig {
    pub fn validate_template(&self) -> AppResult<()> {
        for (label, value) in [
            ("repository.url", self.repository.url.as_str()),
            ("repository.datastore", self.repository.datastore.as_str()),
            ("repository.namespace", self.repository.namespace.as_str()),
            ("repository.credential", self.repository.credential.as_str()),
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
            runtime
                .validate()
                .map_err(|err| AppError::Validation(err.to_string()))?;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_config() -> WinPeRecoveryConfig {
        WinPeRecoveryConfig {
            repository: WinPeRepositoryConfig {
                url: "https://pbs.example.local:8007".to_string(),
                datastore: "testing".to_string(),
                namespace: "prod".to_string(),
                credential: "repository-credential".to_string(),
                fingerprint: "97:c5:31:63:33:06:a9:89:26:1d:54:f6:9e:2a:0d:07:28:04:1e:35:96:1d:c3:40:75:30:0c:fd:ba:9e:21:ca".to_string(),
            },
            restore: WinPeRestoreConfig {
                allow_unattended: false,
                require_bitlocker_unlock: true,
                offline_required: true,
                default_target_disk: 0,
                default_target_partition: 1,
                boot_repair: true,
            },
            drivers: WinPeDriverConfig {
                storage: vec![PathBuf::from("storage.inf")],
                network: vec![PathBuf::from("network.inf")],
            },
            payload: WinPePayloadConfig {
                launcher: PathBuf::from("launcher.exe"),
                restore_tool: PathBuf::from("pbs-recover.exe"),
                plan_file: PathBuf::from("restore-plan.json"),
            },
            runtime: Some(JobRuntimeConfig::default()),
        }
    }

    #[test]
    fn winpe_config_validation_accepts_sample_config() {
        let config = sample_config();
        assert!(config.validate_template().is_ok());
    }

    #[test]
    fn snapshot_bundle_roundtrip_validates() {
        let snapshot_id = Uuid::new_v4();
        let bundle = SnapshotExportBundle {
            schema_version: SNAPSHOT_BUNDLE_SCHEMA_VERSION,
            snapshot: SnapshotSummary {
                snapshot_id,
                job_name: "demo".to_string(),
                created_at_unix: 1,
                item_count: 1,
                total_bytes: 42,
            },
            restore_plan: RestorePlan {
                snapshot_id,
                target: PathBuf::from(r"D:\restore"),
                offline_required: true,
                bitlocker_unlock_required: false,
            },
            manifest: SnapshotManifest {
                record: SnapshotRecord {
                    snapshot_id,
                    job_name: "demo".to_string(),
                    created_at_unix: 1,
                    artifacts: vec!["index.json.blob".to_string()],
                    item_count: 1,
                    total_bytes: 42,
                },
                machine: "demo".to_string(),
            },
            inventory: vec![InventoryItem {
                source_path: PathBuf::from(r"C:\"),
                relative_path: PathBuf::from("c"),
                size: 42,
                is_directory: false,
            }],
        };

        let serialized = serde_json::to_string(&bundle).expect("serialize");
        let decoded: SnapshotExportBundle = serde_json::from_str(&serialized).expect("deserialize");
        assert_eq!(decoded.schema_version, SNAPSHOT_BUNDLE_SCHEMA_VERSION);
        assert!(decoded.validate().is_ok());
    }
}
