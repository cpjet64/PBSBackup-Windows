use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransferLimits {
    pub upload_bytes_per_sec: Option<u64>,
    pub download_bytes_per_sec: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PbsAuth {
    ApiToken {
        auth_identifier: String,
        auth_value: String,
    },
    None,
}

impl PbsAuth {
    #[must_use]
    pub fn authorization_header(&self) -> Option<String> {
        match self {
            Self::ApiToken {
                auth_identifier,
                auth_value,
            } => Some(format!("PBSAPIToken {auth_identifier}:{auth_value}")),
            Self::None => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PbsClientConfig {
    pub base_url: String,
    pub datastore: String,
    pub namespace: Option<String>,
    pub auth: PbsAuth,
    pub fingerprint_sha256: Option<[u8; 32]>,
    pub timeout: Duration,
    pub transfer_limits: Option<TransferLimits>,
}
