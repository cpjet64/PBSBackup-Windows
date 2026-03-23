use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use thiserror::Error;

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

#[derive(Debug, Error, PartialEq, Eq)]
pub enum RuntimeSpecError {
    #[error("runtime.local_cache.dir must not be empty")]
    EmptyCacheDir,
    #[error("runtime.local_cache.max_bytes must be greater than zero when set")]
    EmptyCacheSize,
    #[error("{0} must be greater than zero when set")]
    ZeroLimit(&'static str),
}

pub type RuntimeSpecResult<T> = Result<T, RuntimeSpecError>;

impl JobRuntimeConfig {
    pub fn validate(&self) -> RuntimeSpecResult<()> {
        if let Some(cache) = &self.local_cache {
            if cache.dir.as_os_str().is_empty() {
                return Err(RuntimeSpecError::EmptyCacheDir);
            }
            if matches!(cache.max_bytes, Some(0)) {
                return Err(RuntimeSpecError::EmptyCacheSize);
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
                    return Err(RuntimeSpecError::ZeroLimit(label));
                }
            }
        }

        Ok(())
    }
}
