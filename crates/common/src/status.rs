use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum JobState {
    Idle,
    Queued,
    Running,
    Succeeded,
    Failed { message: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct JobProgress {
    pub job_name: String,
    pub state: JobState,
    pub completed_bytes: u64,
    pub total_bytes: u64,
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ServiceStatus {
    pub protocol_version: u32,
    pub state: JobState,
    pub active_job: Option<JobProgress>,
    pub last_error: Option<String>,
}
