use thiserror::Error;

#[derive(Debug, Error)]
pub enum BackupError {
    #[error("planning failed: {0}")]
    Planning(String),
    #[error("platform error: {0}")]
    Platform(String),
    #[error("repository error: {0}")]
    Repository(String),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("transport error: {0}")]
    Transport(String),
    #[error("http error: status {status}, body: {body}")]
    Http { status: u16, body: String },
    #[error("encoding error: {0}")]
    Encode(String),
    #[error("operation cancelled")]
    Cancel,
    #[error("unsupported operation: {0}")]
    Unsupported(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl From<anyhow::Error> for BackupError {
    fn from(value: anyhow::Error) -> Self {
        Self::Internal(value.to_string())
    }
}

impl From<pbs_compat::PbsError> for BackupError {
    fn from(value: pbs_compat::PbsError) -> Self {
        match value {
            pbs_compat::PbsError::InvalidConfig(message) => Self::Planning(message),
            pbs_compat::PbsError::Unsupported(message) => Self::Unsupported(message),
            pbs_compat::PbsError::Protocol(message) => Self::Protocol(message),
            pbs_compat::PbsError::Transport(message) => Self::Transport(message),
            pbs_compat::PbsError::Http { status, body } => Self::Http { status, body },
            pbs_compat::PbsError::Blob(value) => Self::Encode(value.to_string()),
            pbs_compat::PbsError::Index(value) => Self::Encode(value.to_string()),
        }
    }
}
