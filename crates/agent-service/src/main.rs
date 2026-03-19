use agent_core::{
    adapters::{pbs::PbsRepositoryAdapter, windows::WindowsPlatformAdapter},
    BackupEngine, NullProgressSink,
};
use anyhow::Result;
use clap::{Parser, Subcommand};
use common::{
    config::{BackupJobConfig, RepositoryConfig, RestoreJobConfig},
    rpc::{RpcRequest, RpcResponse},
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

fn sample_repo() -> RepositoryConfig {
    RepositoryConfig {
        server: "pbs.example.local".to_string(),
        datastore: "windows".to_string(),
        namespace: Some("prod".to_string()),
        auth_id: "agent@pbs!windows".to_string(),
        fingerprint_sha256: None,
    }
}

fn sample_backup_job() -> BackupJobConfig {
    BackupJobConfig {
        name: "default".to_string(),
        repository: sample_repo(),
        runtime: None,
        chunk_size: 4 * 1024 * 1024,
        volumes: vec![r"C:\".to_string()],
        include_file_archive: true,
        include_esp: true,
        schedule: Some("daily".to_string()),
    }
}

fn repository_adapter() -> PbsRepositoryAdapter {
    if env::var("PBS_RUN_REAL_BACKUP").ok().as_deref() == Some("1") {
        PbsRepositoryAdapter::live()
    } else {
        PbsRepositoryAdapter::default()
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
            let config = BackupJobConfig {
                name: "default".to_string(),
                repository: sample_repo(),
                runtime: None,
                chunk_size: 4 * 1024 * 1024,
                volumes: vec!["C:\\".to_string()],
                include_file_archive: true,
                include_esp: true,
                schedule: Some("daily".to_string()),
            };
            println!("{}", json(&config)?);
        }
        Command::SampleRestoreConfig => {
            let config = RestoreJobConfig {
                snapshot: "windows/host/2026-03-18T00:00:00Z".to_string(),
                repository: sample_repo(),
                runtime: None,
                destination: r"D:\restore".to_string(),
                offline: true,
                block_delta: true,
            };
            println!("{}", json(&config)?);
        }
        Command::SampleRpc => {
            let request = RpcRequest::StartBackup(BackupJobConfig {
                name: "default".to_string(),
                repository: sample_repo(),
                runtime: None,
                chunk_size: 4 * 1024 * 1024,
                volumes: vec!["C:\\".to_string()],
                include_file_archive: true,
                include_esp: true,
                schedule: None,
            });
            let response = RpcResponse::Accepted {
                job_id: "bootstrap".to_string(),
            };
            println!("{}", json(&request)?);
            println!("{}", json(&response)?);
        }
        Command::PlanBackup => {
            let engine = BackupEngine::new(WindowsPlatformAdapter::default(), repository_adapter());
            let plan = engine.plan(&sample_backup_job())?;
            println!("{}", json(&plan)?);
        }
        Command::RunBackup => {
            let mut engine =
                BackupEngine::new(WindowsPlatformAdapter::default(), repository_adapter());
            let mut sink = NullProgressSink;
            let result = engine.run(&sample_backup_job(), &mut sink)?;
            println!("{}", json(&result)?);
        }
    }
    Ok(())
}
