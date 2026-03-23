pub use runtime_spec::{
    JobRuntimeConfig, LocalCacheConfig, RuntimeSpecError, TransferLimitsConfig,
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use thiserror::Error;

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
            runtime
                .validate()
                .map_err(|err| AppError::Validation(err.to_string()))?;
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
            runtime
                .validate()
                .map_err(|err| AppError::Validation(err.to_string()))?;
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

pub fn portable_file_name(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy();
    let name = raw
        .rsplit(['/', '\\'])
        .next()
        .filter(|segment| !segment.is_empty())?;
    Some(name.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn backup_runtime_validation_rejects_zero_cache_and_limits() {
        let config = JobRuntimeConfig {
            local_cache: Some(LocalCacheConfig {
                dir: PathBuf::from("cache"),
                max_bytes: Some(0),
            }),
            transfer_limits: Some(TransferLimitsConfig {
                upload_bytes_per_sec: Some(0),
                download_bytes_per_sec: Some(1),
            }),
        };
        assert!(matches!(
            config.validate(),
            Err(RuntimeSpecError::EmptyCacheSize)
        ));
    }

    #[test]
    fn backup_job_validation_accepts_empty_runtime() {
        let config = BackupJobConfig {
            name: "default".to_string(),
            repository: RepositoryConfig {
                server: "pbs.example.local".to_string(),
                datastore: "windows".to_string(),
                namespace: None,
                auth_id: "agent@pbs!windows".to_string(),
                fingerprint_sha256: None,
            },
            runtime: None,
            chunk_size: 1024,
            volumes: vec![r"C:\".to_string()],
            include_file_archive: true,
            include_esp: true,
            schedule: None,
        };
        assert!(config.validate().is_ok());
    }

    #[test]
    fn restore_job_validation_rejects_zero_limits() {
        let config = RestoreJobConfig {
            snapshot: "windows/host/2026-03-18T00:00:00Z".to_string(),
            repository: RepositoryConfig {
                server: "pbs.example.local".to_string(),
                datastore: "windows".to_string(),
                namespace: None,
                auth_id: "agent@pbs!windows".to_string(),
                fingerprint_sha256: None,
            },
            runtime: Some(JobRuntimeConfig {
                local_cache: None,
                transfer_limits: Some(TransferLimitsConfig {
                    upload_bytes_per_sec: Some(1),
                    download_bytes_per_sec: Some(0),
                }),
            }),
            destination: r"D:\restore".to_string(),
            offline: true,
            block_delta: true,
        };
        assert!(matches!(
            config.validate(),
            Err(AppError::Validation(message)) if message.contains("download_bytes_per_sec")
        ));
    }
}
