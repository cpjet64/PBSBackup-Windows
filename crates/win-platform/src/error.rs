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

pub(crate) fn operation_not_implemented<T>(
    operation: impl Into<String>,
) -> Result<T, PlatformError> {
    if cfg!(windows) {
        Err(PlatformError::OperationFailed(format!(
            "{} is not implemented yet",
            operation.into()
        )))
    } else {
        Err(PlatformError::UnsupportedPlatform)
    }
}

pub(crate) fn read_not_implemented<T>(operation: impl Into<String>) -> Result<T, PlatformError> {
    if cfg!(windows) {
        Err(PlatformError::ReadFailed(format!(
            "{} is not implemented yet",
            operation.into()
        )))
    } else {
        Err(PlatformError::UnsupportedPlatform)
    }
}

pub(crate) fn snapshot_not_implemented<T>(
    operation: impl Into<String>,
) -> Result<T, PlatformError> {
    if cfg!(windows) {
        Err(PlatformError::SnapshotFailed(format!(
            "{} is not implemented yet",
            operation.into()
        )))
    } else {
        Err(PlatformError::UnsupportedPlatform)
    }
}
