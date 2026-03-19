use crate::config::{BackupJobConfig, RecoveryMediaConfig, RestoreJobConfig};
use crate::status::ServiceStatus;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "data")]
pub enum RpcRequest {
    Ping,
    GetStatus,
    StartBackup(BackupJobConfig),
    StartRestore(RestoreJobConfig),
    BuildRecoveryMedia(RecoveryMediaConfig),
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "data")]
pub enum RpcResponse {
    Pong,
    Status(ServiceStatus),
    Accepted { job_id: String },
    Completed,
    Error { message: String },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::RepositoryConfig, json};

    fn repo() -> RepositoryConfig {
        RepositoryConfig {
            server: "pbs.example.local".to_string(),
            datastore: "windows".to_string(),
            namespace: Some("prod".to_string()),
            auth_id: "agent@pbs!windows".to_string(),
            fingerprint_sha256: None,
        }
    }

    #[test]
    fn request_roundtrip_json() {
        let request = RpcRequest::StartRestore(RestoreJobConfig {
            snapshot: "snap".to_string(),
            repository: repo(),
            runtime: None,
            destination: r"D:\restore".to_string(),
            offline: true,
            block_delta: false,
        });
        let encoded = serde_json::to_string(&request).expect("encode");
        let decoded: RpcRequest = serde_json::from_str(&encoded).expect("decode");
        assert_eq!(request, decoded);
    }

    #[test]
    fn common_json_helper_formats() {
        let response = RpcResponse::Completed;
        let pretty = json(&response).expect("json");
        assert!(pretty.contains("Completed"));
    }
}
