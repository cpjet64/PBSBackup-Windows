use clap::Parser;
use common::config::AppError;
use recovery_spec::{SnapshotExportBundle, WinPeRecoveryConfig};
use serde::Serialize;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(author, version, about)]
struct Cli {
    #[arg(long, default_value = "winpe/pbs-recovery.json")]
    config: PathBuf,
    #[arg(long)]
    plan: Option<PathBuf>,
    #[arg(long)]
    strict: bool,
    #[arg(long)]
    dry_run: bool,
}

fn main() -> Result<(), AppError> {
    let cli = Cli::parse();
    let config = load_config(&cli.config)?;
    config
        .validate_template()
        .map_err(|err| AppError::Validation(err.to_string()))?;

    let plan_path = cli
        .plan
        .clone()
        .unwrap_or_else(|| config.payload.plan_file.clone());
    let plan = load_plan(&plan_path)?;
    plan.validate()
        .map_err(|err| AppError::Validation(err.to_string()))?;

    if cli.strict {
        validate_runtime_layout(&config)?;
    }

    let report = LauncherReport {
        config_path: cli.config,
        plan_path,
        strict: cli.strict,
        dry_run: cli.dry_run,
        config,
        plan,
    };

    if cli.dry_run {
        println!("{}", serde_json::to_string_pretty(&report)?);
        return Ok(());
    }

    println!("{}", serde_json::to_string_pretty(&report)?);
    interactive_menu(&report)?;
    Ok(())
}

fn load_config(path: &Path) -> Result<WinPeRecoveryConfig, AppError> {
    let bytes = fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(AppError::from)
}

fn load_plan(path: &Path) -> Result<SnapshotExportBundle, AppError> {
    let bytes = fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(AppError::from)
}

fn validate_runtime_layout(config: &WinPeRecoveryConfig) -> Result<(), AppError> {
    for path in [
        &config.payload.launcher,
        &config.payload.restore_tool,
        &config.payload.plan_file,
    ] {
        if !path.exists() {
            return Err(AppError::Validation(format!(
                "missing runtime payload path: {}",
                path.display()
            )));
        }
    }

    for path in config
        .drivers
        .storage
        .iter()
        .chain(config.drivers.network.iter())
    {
        if !path.exists() {
            return Err(AppError::Validation(format!(
                "missing runtime driver path: {}",
                path.display()
            )));
        }
    }

    Ok(())
}

fn interactive_menu(report: &LauncherReport) -> Result<(), AppError> {
    loop {
        println!();
        println!("PBS recovery launcher");
        println!("1) Show config");
        println!("2) Show plan");
        println!("3) Exit");
        print!("Selection: ");
        io::stdout().flush()?;

        let mut line = String::new();
        io::stdin().read_line(&mut line)?;
        match line.trim() {
            "1" => println!("{}", serde_json::to_string_pretty(&report.config)?),
            "2" => println!("{}", serde_json::to_string_pretty(&report.plan)?),
            "3" => break,
            _ => println!("Unknown selection"),
        }
    }
    Ok(())
}

#[derive(Debug, Serialize)]
struct LauncherReport {
    config_path: PathBuf,
    plan_path: PathBuf,
    strict: bool,
    dry_run: bool,
    config: WinPeRecoveryConfig,
    plan: SnapshotExportBundle,
}
