use crate::config::{BackupJobConfig, RecoveryMediaConfig, RestoreJobConfig};
use crate::status::ServiceStatus;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub enum ServiceRole {
    Viewer,
    Operator,
    Recovery,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct CallerContext {
    pub user_sid: String,
    pub roles: Vec<ServiceRole>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum AuthorizationError {
    MissingRole {
        user_sid: String,
        required: ServiceRole,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", content = "data")]
pub enum RpcRequest {
    Ping,
    GetStatus,
    StartBackup(BackupJobConfig),
    StartRestore(RestoreJobConfig),
    BuildRecoveryMedia(RecoveryMediaConfig),
}

impl RpcRequest {
    pub fn required_role(&self) -> ServiceRole {
        match self {
            RpcRequest::Ping | RpcRequest::GetStatus => ServiceRole::Viewer,
            RpcRequest::StartBackup(_) | RpcRequest::StartRestore(_) => ServiceRole::Operator,
            RpcRequest::BuildRecoveryMedia(_) => ServiceRole::Recovery,
        }
    }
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

pub fn authorize_rpc(
    request: &RpcRequest,
    caller: &CallerContext,
) -> Result<(), AuthorizationError> {
    let required = request.required_role();
    if caller.roles.iter().any(|role| *role >= required) {
        Ok(())
    } else {
        Err(AuthorizationError::MissingRole {
            user_sid: caller.user_sid.clone(),
            required,
        })
    }
}
