use common::config::{BackupJobConfig, RepositoryConfig};

use crate::{
    adapters::{pbs::PbsRepositoryAdapter, windows::WindowsPlatformAdapter},
    engine::BackupEngine,
    naming::{archive_stem, sanitize_backup_id},
    progress::{BackupPhase, BackupProgressEvent, NullProgressSink, ProgressSink},
};

fn sample_job() -> BackupJobConfig {
    BackupJobConfig {
        name: "default".to_string(),
        repository: RepositoryConfig {
            server: "pbs.example.local".to_string(),
            datastore: "windows".to_string(),
            namespace: Some("prod".to_string()),
            auth_id: "agent@pbs!windows".to_string(),
            fingerprint_sha256: None,
        },
        runtime: None,
        chunk_size: 1024,
        volumes: vec![r"C:\".to_string()],
        include_file_archive: true,
        include_esp: true,
        schedule: None,
    }
}

#[test]
fn naming_helpers_are_stable() {
    assert_eq!(sanitize_backup_id("My Host"), "my-host");
    assert_eq!(archive_stem(r"C:\"), "c");
}

#[test]
fn engine_can_plan() {
    let engine = BackupEngine::new(
        WindowsPlatformAdapter::default(),
        PbsRepositoryAdapter::default(),
    );
    let plan = engine.plan(&sample_job()).expect("plan");
    assert_eq!(plan.snapshot.backup_type, "host");
    assert!(!plan.selected_volumes.is_empty());
    assert!(!plan.metadata_blobs.is_empty());
    assert!(!plan.image_archives.is_empty());
}

#[test]
fn null_progress_sink_compiles() {
    let mut sink = NullProgressSink;
    sink.emit(BackupProgressEvent {
        phase: BackupPhase::Discover,
        detail: Some("ok".to_string()),
        completed_bytes: 0,
        total_bytes: 0,
    });
}
