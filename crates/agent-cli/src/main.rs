use agent_core::{
    adapters::{pbs::BlockingPbsRepositoryAdapter, windows::WindowsPlatformAdapter},
    BackupEngine, NullProgressSink,
};
use anyhow::Result;
use clap::{Parser, Subcommand};
use common::config::{portable_file_name, AppError};
use pbs_compat::digest::chunk_digest_plain;
use pbs_compat::index::{DynamicIndex, DynamicIndexEntry, FixedIndex};
use pbs_compat::{
    protocol::{backup_endpoint, protocol_name, reader_endpoint, snapshot_path},
    Blob, BlobCodec, BlobCompression, BlobEncryption,
};
use recovery_spec::{
    InventoryItem, RestorePlan, SnapshotExportBundle, SnapshotManifest, SnapshotRecord,
    SnapshotSummary, WinPeRecoveryConfig, SNAPSHOT_BUNDLE_SCHEMA_VERSION,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Debug, Parser)]
#[command(name = "agent-cli", about = "Windows PBS CLI scaffold")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    BlobDemo,
    IndexDemo,
    PathDemo,
    PlanBackup,
    RunLocal,
    ExportPlan {
        #[arg(long = "snapshot-id")]
        snapshot_id: String,
        #[arg(long)]
        target: PathBuf,
        #[arg(long)]
        output: PathBuf,
    },
    ImportPlan {
        #[arg(long)]
        input: PathBuf,
    },
    #[command(name = "validate-winpe")]
    ValidateWinPe {
        #[arg(long, default_value = "winpe/pbs-recovery.json")]
        config: PathBuf,
        #[arg(long)]
        plan: Option<PathBuf>,
        #[arg(long, default_value = "winpe/payload")]
        payload_root: PathBuf,
        #[arg(long, default_value = "winpe/drivers")]
        driver_root: PathBuf,
        #[arg(long)]
        strict: bool,
    },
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

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::BlobDemo => {
            let codec = BlobCodec::new(BlobCompression::Zstd, BlobEncryption::None);
            let blob = codec.encode(b"pbs-agent", None)?;
            let roundtrip = codec.decode(&blob, None)?;
            println!("{}", String::from_utf8_lossy(&roundtrip));
        }
        Command::IndexDemo => {
            let digest_a = chunk_digest_plain(b"chunk-a");
            let digest_b = chunk_digest_plain(b"chunk-b");
            let fixed = FixedIndex::new(8, 4, vec![digest_a, digest_b]);
            let fixed_bytes = fixed.to_bytes();
            let fixed_roundtrip = FixedIndex::from_bytes(&fixed_bytes)?;
            let dynamic = DynamicIndex::new(
                8,
                vec![
                    DynamicIndexEntry {
                        offset: 0,
                        digest: digest_a,
                    },
                    DynamicIndexEntry {
                        offset: 4,
                        digest: digest_b,
                    },
                ],
            );
            let dynamic_bytes = dynamic.to_bytes();
            let dynamic_roundtrip = DynamicIndex::from_bytes(&dynamic_bytes)?;
            println!(
                "{} {}",
                fixed_roundtrip.digests.len(),
                dynamic_roundtrip.entries.len()
            );
        }
        Command::PathDemo => {
            let path = snapshot_path(
                "windows",
                Some("prod"),
                "host",
                "demo",
                "2026-03-18T00:00:00Z",
            );
            println!("{path}");
            println!("{}", backup_endpoint());
            println!("{}", reader_endpoint());
            println!("{}", protocol_name(false));
            let _ = Blob::from_bytes(
                &BlobCodec::new(BlobCompression::None, BlobEncryption::None)
                    .encode(b"demo", None)?
                    .to_bytes(),
            )?;
        }
        Command::PlanBackup => {
            let engine = BackupEngine::new(WindowsPlatformAdapter::default(), repository_adapter());
            let plan = engine.plan(&sample_backup_job())?;
            println!("{}", common::json(&plan)?);
        }
        Command::RunLocal => {
            let mut engine =
                BackupEngine::new(WindowsPlatformAdapter::default(), repository_adapter());
            let mut sink = NullProgressSink;
            let result = engine.run(&sample_backup_job(), &mut sink)?;
            println!("{}", common::json(&result)?);
        }
        Command::ExportPlan {
            snapshot_id,
            target,
            output,
        } => {
            let snapshot = parse_snapshot_id(&snapshot_id)?;
            let bundle = export_plan_bundle(snapshot, &target)?;
            if let Some(parent) = output.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&output, serde_json::to_vec_pretty(&bundle)?)?;
            println!("{}", output.display());
        }
        Command::ImportPlan { input } => {
            let bytes = fs::read(&input)?;
            let bundle: SnapshotExportBundle = serde_json::from_slice(&bytes)?;
            bundle.validate()?;
            println!("{}", serde_json::to_string_pretty(&bundle)?);
        }
        Command::ValidateWinPe {
            config,
            plan,
            payload_root,
            driver_root,
            strict,
        } => {
            let config = load_winpe_config(&config)?;
            config.validate_template()?;
            let plan_bundle = match plan {
                Some(path) => Some(load_plan_bundle(&path)?),
                None => None,
            };
            if let Some(bundle) = &plan_bundle {
                bundle.validate()?;
            }
            if strict {
                validate_payload_layout(&config, &payload_root, &driver_root)?;
            }

            let report = WinPeValidationReport::from_parts(
                config,
                plan_bundle,
                payload_root,
                driver_root,
                strict,
            );
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
    }
    Ok(())
}

fn parse_snapshot_id(snapshot_id: &str) -> Result<Uuid, AppError> {
    Uuid::parse_str(snapshot_id).map_err(|err| AppError::Validation(err.to_string()))
}

fn export_plan_bundle(snapshot_id: Uuid, target: &Path) -> Result<SnapshotExportBundle, AppError> {
    let job_name = portable_file_name(target).unwrap_or_else(|| "restore-target".to_string());
    let created_at_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| AppError::Validation(err.to_string()))?
        .as_secs();
    let total_bytes = target.metadata().map(|meta| meta.len()).unwrap_or(0);
    let summary = SnapshotSummary {
        snapshot_id,
        job_name: job_name.clone(),
        created_at_unix,
        item_count: 1,
        total_bytes,
    };
    let record = SnapshotRecord {
        snapshot_id,
        job_name: job_name.clone(),
        created_at_unix,
        artifacts: vec!["restore-plan.json".to_string()],
        item_count: 1,
        total_bytes,
    };
    let manifest = SnapshotManifest {
        record,
        machine: "pbsbackup-windows".to_string(),
    };
    let inventory = vec![InventoryItem {
        source_path: target.to_path_buf(),
        relative_path: PathBuf::from(job_name),
        size: total_bytes,
        is_directory: target.is_dir(),
    }];
    let bundle = SnapshotExportBundle {
        schema_version: SNAPSHOT_BUNDLE_SCHEMA_VERSION,
        snapshot: summary,
        restore_plan: RestorePlan {
            snapshot_id,
            target: target.to_path_buf(),
            offline_required: true,
            bitlocker_unlock_required: false,
        },
        manifest,
        inventory,
    };
    bundle
        .validate()
        .map_err(|err| AppError::Validation(err.to_string()))?;
    Ok(bundle)
}

fn load_winpe_config(path: &Path) -> Result<WinPeRecoveryConfig, AppError> {
    let bytes = fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(AppError::from)
}

fn load_plan_bundle(path: &Path) -> Result<SnapshotExportBundle, AppError> {
    let bytes = fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(AppError::from)
}

fn validate_payload_layout(
    config: &WinPeRecoveryConfig,
    payload_root: &Path,
    driver_root: &Path,
) -> Result<(), AppError> {
    for path in [
        &config.payload.launcher,
        &config.payload.restore_tool,
        &config.payload.plan_file,
    ] {
        let file_name = portable_file_name(path).ok_or_else(|| {
            AppError::Validation(format!("invalid payload path: {}", path.display()))
        })?;
        let candidate = payload_root.join(file_name);
        if !candidate.exists() {
            return Err(AppError::Validation(format!(
                "missing payload file: {}",
                candidate.display()
            )));
        }
    }

    for path in config
        .drivers
        .storage
        .iter()
        .chain(config.drivers.network.iter())
    {
        let file_name = portable_file_name(path).ok_or_else(|| {
            AppError::Validation(format!("invalid driver path: {}", path.display()))
        })?;
        let candidate = driver_root.join(file_name);
        if !candidate.exists() {
            return Err(AppError::Validation(format!(
                "missing driver path: {}",
                candidate.display()
            )));
        }
    }

    Ok(())
}

#[derive(serde::Serialize)]
struct WinPeValidationReport {
    config: WinPeRecoveryConfig,
    plan: Option<SnapshotExportBundle>,
    payload_root: PathBuf,
    driver_root: PathBuf,
    strict: bool,
}

impl WinPeValidationReport {
    fn from_parts(
        config: WinPeRecoveryConfig,
        plan: Option<SnapshotExportBundle>,
        payload_root: PathBuf,
        driver_root: PathBuf,
        strict: bool,
    ) -> Self {
        Self {
            config,
            plan,
            payload_root,
            driver_root,
            strict,
        }
    }
}
