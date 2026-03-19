use thiserror::Error;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("this operation is only supported on Windows")]
    UnsupportedPlatform,
    #[error("access denied: {0}")]
    AccessDenied(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("snapshot failed: {0}")]
    SnapshotFailed(String),
    #[error("read failed: {0}")]
    ReadFailed(String),
    #[error("operation failed: {0}")]
    OperationFailed(String),
}
