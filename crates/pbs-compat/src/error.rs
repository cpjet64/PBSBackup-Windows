use thiserror::Error;

pub type Result<T> = std::result::Result<T, PbsError>;

#[derive(Debug, Error)]
pub enum PbsError {
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),
    #[error("unsupported operation: {0}")]
    Unsupported(String),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("transport error: {0}")]
    Transport(String),
    #[error("http error: status {status}, body: {body}")]
    Http { status: u16, body: String },
    #[error("blob error: {0}")]
    Blob(String),
    #[error("index error: {0}")]
    Index(String),
}
