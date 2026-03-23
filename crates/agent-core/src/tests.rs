use std::{
    io::Cursor,
    sync::{Arc, Mutex},
};

use common::config::{BackupJobConfig, RepositoryConfig};
use pbs_compat::BackupObjectType;

use crate::{
    adapters::pbs::BlockingPbsRepositoryAdapter,
    engine::BackupEngine,
    error::BackupError,
    naming::{archive_stem, sanitize_backup_id},
    plan::SnapshotIdentity,
    platform::{
        EspCapture, FileContentReader, FileEntryKind, FileEntryMetadata, FileEnumerator,
        FileTimestamps, MachineIdentity, PlatformDisk, PlatformInventory, PlatformPartition,
        PlatformProvider, PlatformVolume, SnapshotHandle,
    },
    progress::{BackupPhase, BackupProgressEvent, NullProgressSink, ProgressSink},
    repository::{ArchiveRecord, ArchiveWriter, BackupSession, RepositoryConnector},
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
    let engine = BackupEngine::new(FakePlatform::new(), BlockingPbsRepositoryAdapter::default());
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

#[test]
fn engine_run_emits_backup_artifacts() {
    let platform = FakePlatform::new();
    let repository = FakeRepository::default();
    let mut engine = BackupEngine::new(platform.clone(), repository.clone());
    let mut sink = NullProgressSink;
    let result = engine.run(&sample_job(), &mut sink).expect("run");

    assert!(result.snapshot_path.contains("windows/demo"));
    assert!(result
        .archives
        .iter()
        .any(|archive| archive.filename == "machine.json.blob"));
    assert!(result
        .archives
        .iter()
        .any(|archive| archive.filename == "disks.json.blob"));
    assert!(result
        .archives
        .iter()
        .any(|archive| archive.filename == "index.json.blob"));
    assert!(result
        .archives
        .iter()
        .any(|archive| archive.filename.ends_with(".img.fidx")));
    assert!(result
        .archives
        .iter()
        .any(|archive| archive.filename.ends_with(".winar.didx")));
    assert!(platform.snapshot_created());
    assert!(platform.privileges_acquired());
    assert!(repository.finished());
}

#[test]
fn engine_run_skips_optional_file_archive_and_esp() {
    let platform = FakePlatform::new();
    let repository = FakeRepository::default();
    let mut engine = BackupEngine::new(platform.clone(), repository.clone());
    let mut sink = NullProgressSink;
    let mut job = sample_job();
    job.include_file_archive = false;
    job.include_esp = false;

    let result = engine.run(&job, &mut sink).expect("run");

    assert!(result
        .archives
        .iter()
        .any(|archive| archive.filename == "machine.json.blob"));
    assert!(result
        .archives
        .iter()
        .any(|archive| archive.filename == "disks.json.blob"));
    assert!(result
        .archives
        .iter()
        .any(|archive| archive.filename == "index.json.blob"));
    assert!(result
        .archives
        .iter()
        .all(|archive| !archive.filename.ends_with(".winar.didx")));
    assert!(result
        .archives
        .iter()
        .all(|archive| archive.filename != "boot/esp.winar.didx"));
    assert!(platform.snapshot_created());
    assert!(platform.privileges_acquired());
    assert!(repository.finished());
}

#[test]
fn live_repository_requires_token_secret() {
    let adapter = BlockingPbsRepositoryAdapter::live();
    let snapshot = SnapshotIdentity {
        datastore: "store".to_string(),
        namespace: None,
        backup_type: "host".to_string(),
        backup_id: "demo".to_string(),
        backup_time: 1,
    };
    let repository = RepositoryConfig {
        server: "pbs.example.local".to_string(),
        datastore: "windows".to_string(),
        namespace: None,
        auth_id: "agent@pbs!windows".to_string(),
        fingerprint_sha256: None,
    };

    let result = adapter.open_backup_session(&snapshot, &repository, None);
    assert!(matches!(
        result,
        Err(BackupError::Planning(message)) if message.contains("PBS_REPOSITORY_TOKEN_SECRET")
    ));
}

#[derive(Clone, Default)]
struct FakeRepository {
    finished: Arc<Mutex<bool>>,
}

impl FakeRepository {
    fn finished(&self) -> bool {
        *self.finished.lock().expect("lock")
    }
}

impl RepositoryConnector for FakeRepository {
    fn open_backup_session(
        &self,
        snapshot: &SnapshotIdentity,
        repository: &RepositoryConfig,
        _runtime: Option<&common::config::JobRuntimeConfig>,
    ) -> Result<Box<dyn BackupSession>, BackupError> {
        Ok(Box::new(FakeBackupSession {
            snapshot: snapshot.clone(),
            datastore: repository.datastore.clone(),
            finished: Arc::clone(&self.finished),
            archives: Vec::new(),
        }))
    }
}

struct FakeBackupSession {
    snapshot: SnapshotIdentity,
    datastore: String,
    finished: Arc<Mutex<bool>>,
    archives: Vec<ArchiveRecord>,
}

impl BackupSession for FakeBackupSession {
    fn upload_metadata_blob(
        &mut self,
        name: &str,
        payload: &[u8],
        object_type: BackupObjectType,
    ) -> Result<ArchiveRecord, BackupError> {
        let record = ArchiveRecord {
            filename: name.to_string(),
            object_type,
            logical_size: payload.len() as u64,
        };
        self.archives.push(record.clone());
        Ok(record)
    }

    fn open_fixed_index(
        &mut self,
        name: &str,
        image_size: u64,
        _chunk_size: u64,
    ) -> Result<Box<dyn ArchiveWriter>, BackupError> {
        Ok(Box::new(FakeArchiveWriter {
            filename: name.to_string(),
            object_type: BackupObjectType::Image,
            logical_size: image_size,
            digests: Vec::new(),
        }))
    }

    fn open_dynamic_index(
        &mut self,
        name: &str,
        size: u64,
    ) -> Result<Box<dyn ArchiveWriter>, BackupError> {
        Ok(Box::new(FakeArchiveWriter {
            filename: name.to_string(),
            object_type: BackupObjectType::FileArchive,
            logical_size: size,
            digests: Vec::new(),
        }))
    }

    fn finish(self: Box<Self>) -> Result<String, BackupError> {
        *self.finished.lock().expect("lock") = true;
        Ok(format!(
            "{}/{}/{}",
            self.datastore, self.snapshot.backup_id, self.snapshot.backup_time
        ))
    }

    fn abort(self: Box<Self>) -> Result<(), BackupError> {
        Ok(())
    }
}

struct FakeArchiveWriter {
    filename: String,
    object_type: BackupObjectType,
    logical_size: u64,
    digests: Vec<[u8; 32]>,
}

impl ArchiveWriter for FakeArchiveWriter {
    fn write_chunk(&mut self, digest: [u8; 32], _payload: &[u8]) -> Result<(), BackupError> {
        self.digests.push(digest);
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<ArchiveRecord, BackupError> {
        Ok(ArchiveRecord {
            filename: self.filename,
            object_type: self.object_type,
            logical_size: self.logical_size,
        })
    }
}

#[derive(Clone)]
struct FakePlatform {
    snapshot_created: Arc<Mutex<bool>>,
    privileges_acquired: Arc<Mutex<bool>>,
}

impl FakePlatform {
    fn new() -> Self {
        Self {
            snapshot_created: Arc::new(Mutex::new(false)),
            privileges_acquired: Arc::new(Mutex::new(false)),
        }
    }

    fn snapshot_created(&self) -> bool {
        *self.snapshot_created.lock().expect("lock")
    }

    fn privileges_acquired(&self) -> bool {
        *self.privileges_acquired.lock().expect("lock")
    }
}

impl PlatformProvider for FakePlatform {
    fn machine_identity(&self) -> Result<MachineIdentity, BackupError> {
        Ok(MachineIdentity {
            hostname: "demo".to_string(),
            machine_id: Some("machine-id".to_string()),
            os_name: "Windows".to_string(),
        })
    }

    fn discover_inventory(
        &self,
        _requested_volumes: &[String],
    ) -> Result<PlatformInventory, BackupError> {
        Ok(PlatformInventory {
            disks: vec![PlatformDisk {
                disk_id: "disk0".to_string(),
                device_path: r"\\.\PHYSICALDRIVE0".to_string(),
                physical_sector_size: 512,
                size_bytes: 4096,
            }],
            partitions: vec![PlatformPartition {
                partition_id: "part0".to_string(),
                disk_index: 0,
                offset_bytes: 0,
                length_bytes: 4096,
                partition_type: None,
                volume_id: Some("volume0".to_string()),
                drive_letter: Some("C".to_string()),
                mount_points: vec![r"C:\".to_string()],
                is_esp: false,
                is_recovery: false,
            }],
            volumes: vec![PlatformVolume {
                volume_id: "volume0".to_string(),
                device_path: r"\\?\Volume{demo}\".to_string(),
                mount_points: vec![r"C:\".to_string()],
                filesystem: Some("NTFS".to_string()),
                label: Some("Demo".to_string()),
                is_snapshotable: true,
                is_esp: false,
                size_bytes: 4096,
            }],
        })
    }

    fn acquire_backup_privileges(&self) -> Result<(), BackupError> {
        *self.privileges_acquired.lock().expect("lock") = true;
        Ok(())
    }

    fn create_snapshot(
        &self,
        _volumes: &[PlatformVolume],
    ) -> Result<Box<dyn SnapshotHandle>, BackupError> {
        *self.snapshot_created.lock().expect("lock") = true;
        Ok(Box::new(FakeSnapshotHandle))
    }

    fn capture_esp(
        &self,
        inventory: &PlatformInventory,
    ) -> Result<Option<EspCapture>, BackupError> {
        Ok(inventory.volumes.first().cloned().map(|volume| EspCapture {
            volume,
            payload: b"esp".to_vec(),
        }))
    }
}

struct FakeSnapshotHandle;

impl SnapshotHandle for FakeSnapshotHandle {
    fn open_image_reader(
        &self,
        _volume_id: &str,
    ) -> Result<Box<dyn FileContentReader>, BackupError> {
        Ok(Box::new(Cursor::new(b"image-bytes".to_vec())))
    }

    fn open_file_enumerator(
        &self,
        _volume_id: &str,
    ) -> Result<Box<dyn FileEnumerator>, BackupError> {
        Ok(Box::new(FakeFileEnumerator::new()))
    }
}

struct FakeFileEnumerator {
    entries: Vec<FileEntryMetadata>,
    index: usize,
}

impl FakeFileEnumerator {
    fn new() -> Self {
        Self {
            entries: vec![FileEntryMetadata {
                path: "file.txt".to_string(),
                kind: FileEntryKind::File,
                size: 4,
                timestamps: FileTimestamps {
                    created_unix_secs: None,
                    accessed_unix_secs: None,
                    modified_unix_secs: None,
                },
                attributes: 0,
                security_descriptor: vec![],
                reparse_tag: None,
                reparse_data: None,
                alternate_streams: vec![],
            }],
            index: 0,
        }
    }
}

impl FileEnumerator for FakeFileEnumerator {
    fn next_entry(&mut self) -> Result<Option<FileEntryMetadata>, BackupError> {
        if self.index >= self.entries.len() {
            return Ok(None);
        }
        let entry = self.entries[self.index].clone();
        self.index += 1;
        Ok(Some(entry))
    }

    fn open_primary_stream(&self, _path: &str) -> Result<Box<dyn FileContentReader>, BackupError> {
        Ok(Box::new(Cursor::new(b"demo".to_vec())))
    }

    fn open_named_stream(
        &self,
        _path: &str,
        _stream: &str,
    ) -> Result<Box<dyn FileContentReader>, BackupError> {
        Ok(Box::new(Cursor::new(Vec::<u8>::new())))
    }
}
