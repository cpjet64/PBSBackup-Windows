use anyhow::Result;
use clap::{Parser, Subcommand};
use common::{
    json,
    status::{JobProgress, JobState, ServiceStatus},
    PROTOCOL_VERSION, SERVICE_PIPE_NAME,
};

#[derive(Debug, Parser)]
#[command(name = "agent-tray", about = "Windows PBS tray scaffold")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    Status,
    PipeName,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Status => {
            let status = ServiceStatus {
                protocol_version: PROTOCOL_VERSION,
                state: JobState::Idle,
                active_job: Some(JobProgress {
                    job_name: "tray".to_string(),
                    state: JobState::Queued,
                    completed_bytes: 0,
                    total_bytes: 0,
                    detail: Some("tray scaffold".to_string()),
                }),
                last_error: None,
            };
            println!("{}", json(&status)?);
        }
        Command::PipeName => {
            println!("{SERVICE_PIPE_NAME}");
        }
    }
    Ok(())
}
