use agent_core::{
    adapters::{pbs::BlockingPbsRepositoryAdapter, windows::WindowsPlatformAdapter},
    BackupEngine, NullProgressSink,
};
use anyhow::Result;
use clap::{Parser, Subcommand};
use common::{
    config::BackupJobConfig,
    rpc::{authorize_rpc, CallerContext, RpcRequest, RpcResponse, ServiceRole},
    status::{JobProgress, JobState, ServiceStatus},
};
use common::{json, PROTOCOL_VERSION, SERVICE_PIPE_NAME};
use std::env;

#[derive(Debug, Parser)]
#[command(name = "agent-service", about = "Windows PBS service scaffold")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Status,
    SampleBackupConfig,
    SampleRestoreConfig,
    SampleRpc,
    PlanBackup,
    RunBackup,
}

fn repository_adapter() -> BlockingPbsRepositoryAdapter {
    if env::var("PBS_RUN_REAL_BACKUP").ok().as_deref() == Some("1") {
        BlockingPbsRepositoryAdapter::live()
    } else {
        BlockingPbsRepositoryAdapter::default()
    }
}

fn sample_repository() -> common::config::RepositoryConfig {
    common::config::RepositoryConfig {
        server: "pbs.example.local".to_string(),
        datastore: "windows".to_string(),
        namespace: Some("prod".to_string()),
        auth_id: "agent@pbs!windows".to_string(),
        fingerprint_sha256: None,
    }
}

fn sample_backup_job() -> common::config::BackupJobConfig {
    common::config::BackupJobConfig {
        name: "default".to_string(),
        repository: sample_repository(),
        runtime: None,
        chunk_size: 4 * 1024 * 1024,
        volumes: vec![r"C:\".to_string()],
        include_file_archive: true,
        include_esp: true,
        schedule: Some("daily".to_string()),
    }
}

fn sample_restore_job() -> common::config::RestoreJobConfig {
    common::config::RestoreJobConfig {
        snapshot: "windows/host/2026-03-18T00:00:00Z".to_string(),
        repository: sample_repository(),
        runtime: None,
        destination: r"D:\restore".to_string(),
        offline: true,
        block_delta: true,
    }
}

fn caller_context() -> CallerContext {
    let user_sid = env::var("PBS_SERVICE_CALLER_SID").unwrap_or_else(|_| "S-1-5-18".to_string());
    let roles = env::var("PBS_SERVICE_CALLER_ROLES")
        .ok()
        .map(|value| {
            value
                .split(',')
                .filter_map(|role| match role.trim().to_ascii_lowercase().as_str() {
                    "viewer" => Some(ServiceRole::Viewer),
                    "operator" => Some(ServiceRole::Operator),
                    "recovery" => Some(ServiceRole::Recovery),
                    _ => None,
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_else(|| vec![ServiceRole::Operator, ServiceRole::Viewer]);

    CallerContext { user_sid, roles }
}

fn dispatch_rpc(request: RpcRequest, caller: &CallerContext) -> RpcResponse {
    match authorize_rpc(&request, caller) {
        Ok(()) => match request {
            RpcRequest::Ping => RpcResponse::Pong,
            RpcRequest::GetStatus => RpcResponse::Status(ServiceStatus {
                protocol_version: PROTOCOL_VERSION,
                state: JobState::Idle,
                active_job: Some(JobProgress {
                    job_name: "bootstrap".to_string(),
                    state: JobState::Running,
                    completed_bytes: 0,
                    total_bytes: 0,
                    detail: Some(format!("ipc pipe: {SERVICE_PIPE_NAME}")),
                }),
                last_error: None,
            }),
            RpcRequest::StartBackup(_) => RpcResponse::Accepted {
                job_id: "bootstrap".to_string(),
            },
            RpcRequest::StartRestore(_) => RpcResponse::Accepted {
                job_id: "bootstrap".to_string(),
            },
            RpcRequest::BuildRecoveryMedia(_) => RpcResponse::Accepted {
                job_id: "bootstrap".to_string(),
            },
        },
        Err(err) => RpcResponse::Error {
            message: format!("{err:?}"),
        },
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Status => {
            let status = ServiceStatus {
                protocol_version: PROTOCOL_VERSION,
                state: JobState::Idle,
                active_job: Some(JobProgress {
                    job_name: "bootstrap".to_string(),
                    state: JobState::Running,
                    completed_bytes: 0,
                    total_bytes: 0,
                    detail: Some(format!("ipc pipe: {SERVICE_PIPE_NAME}")),
                }),
                last_error: None,
            };
            println!("{}", json(&status)?);
        }
        Command::SampleBackupConfig => {
            let config = sample_backup_job();
            println!("{}", json(&config)?);
        }
        Command::SampleRestoreConfig => {
            let config = sample_restore_job();
            println!("{}", json(&config)?);
        }
        Command::SampleRpc => {
            let request = RpcRequest::StartBackup(BackupJobConfig {
                schedule: None,
                ..sample_backup_job()
            });
            let caller = caller_context();
            let auth = authorize_rpc(&request, &caller);
            let response = dispatch_rpc(request.clone(), &caller);
            println!("{}", json(&request)?);
            println!("{}", json(&auth)?);
            println!("{}", json(&response)?);
        }
        Command::PlanBackup => {
            let caller = caller_context();
            let request = RpcRequest::StartBackup(sample_backup_job());
            let response = dispatch_rpc(request, &caller);
            if matches!(response, RpcResponse::Error { .. }) {
                println!("{}", json(&response)?);
                return Ok(());
            }
            let engine = BackupEngine::new(WindowsPlatformAdapter::default(), repository_adapter());
            let plan = engine.plan(&sample_backup_job())?;
            println!("{}", json(&plan)?);
        }
        Command::RunBackup => {
            let caller = caller_context();
            let request = RpcRequest::StartBackup(sample_backup_job());
            let response = dispatch_rpc(request, &caller);
            if matches!(response, RpcResponse::Error { .. }) {
                println!("{}", json(&response)?);
                return Ok(());
            }
            let mut engine =
                BackupEngine::new(WindowsPlatformAdapter::default(), repository_adapter());
            let mut sink = NullProgressSink;
            let result = engine.run(&sample_backup_job(), &mut sink)?;
            println!("{}", json(&result)?);
        }
    }
    Ok(())
}
