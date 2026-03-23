use std::time::{SystemTime, UNIX_EPOCH};

use common::config::BackupJobConfig;
use pbs_compat::digest::chunk_digest_plain;
use pbs_compat::protocol::BackupObjectType;

use crate::{
    error::BackupError,
    files::backup_file_archive,
    image::backup_image,
    manifest::{BackupManifestDraft, FileInfo},
    naming::archive_stem,
    plan::{
        derive_snapshot_id, BackupPlan, EspArchivePlan, FileArchivePlan, ImageArchivePlan,
        MetadataBlobPlan,
    },
    platform::{MachineIdentity, PlatformInventory, PlatformProvider, PlatformVolume},
    progress::{BackupPhase, BackupProgressEvent, ProgressSink},
    repository::{BackupResult, RepositoryConnector},
};

pub struct BackupEngine<P, R> {
    platform: P,
    repository: R,
}

impl<P, R> BackupEngine<P, R> {
    pub fn new(platform: P, repository: R) -> Self {
        Self {
            platform,
            repository,
        }
    }
}

impl<P: PlatformProvider, R: RepositoryConnector> BackupEngine<P, R> {
    pub fn plan(&self, job: &BackupJobConfig) -> Result<BackupPlan, BackupError> {
        job.validate()
            .map_err(|err| BackupError::Planning(err.to_string()))?;
        let identity = self.platform.machine_identity()?;
        let inventory = self.platform.discover_inventory(&job.volumes)?;
        let selected_volumes = select_volumes(&inventory, &job.volumes)?;
        let snapshot = derive_snapshot_id(job, &identity.hostname, now_secs());
        let metadata_blobs = build_metadata_blobs(&identity, &inventory)?;
        let image_archives = selected_volumes
            .iter()
            .map(|volume| ImageArchivePlan {
                archive_name: format!("volumes/{}.img.fidx", archive_stem(&volume.volume_id)),
                volume: volume.clone(),
                size_bytes: volume.size_bytes,
                chunk_size: job.chunk_size,
            })
            .collect::<Vec<_>>();
        let file_archives = if job.include_file_archive {
            selected_volumes
                .iter()
                .map(|volume| FileArchivePlan {
                    archive_name: format!("files/{}.winar.didx", archive_stem(&volume.volume_id)),
                    volume: volume.clone(),
                    root_path: volume
                        .mount_points
                        .first()
                        .cloned()
                        .unwrap_or_else(|| volume.device_path.clone()),
                })
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        let esp_archive = if job.include_esp {
            self.platform
                .capture_esp(&inventory)?
                .map(|esp| EspArchivePlan {
                    archive_name: "boot/esp.winar.didx".to_string(),
                    volume: esp.volume,
                    payload: esp.payload,
                })
        } else {
            None
        };

        Ok(BackupPlan {
            snapshot,
            selected_volumes,
            metadata_blobs,
            image_archives,
            file_archives,
            esp_archive,
        })
    }

    pub fn run(
        &mut self,
        job: &BackupJobConfig,
        sink: &mut dyn ProgressSink,
    ) -> Result<BackupResult, BackupError> {
        let plan = self.plan(job)?;
        sink.emit(BackupProgressEvent {
            phase: BackupPhase::Discover,
            detail: Some("discovering platform inventory".to_string()),
            completed_bytes: 0,
            total_bytes: 0,
        });
        if sink.is_cancelled() {
            return Err(BackupError::Cancel);
        }

        sink.emit(BackupProgressEvent {
            phase: BackupPhase::Snapshot,
            detail: Some("creating snapshot".to_string()),
            completed_bytes: 0,
            total_bytes: 0,
        });
        self.platform.acquire_backup_privileges()?;
        let snapshot = self.platform.create_snapshot(&plan.selected_volumes)?;
        let mut session = self.repository.open_backup_session(
            &plan.snapshot,
            &job.repository,
            job.runtime.as_ref(),
        )?;
        let mut archives = Vec::new();
        let mut manifest_files = Vec::new();
        let mut bytes_read = 0u64;
        let mut bytes_uploaded = 0u64;
        let mut uploaded_chunks = 0u64;
        let mut reused_chunks = 0u64;

        sink.emit(BackupProgressEvent {
            phase: BackupPhase::Metadata,
            detail: Some("uploading metadata blobs".to_string()),
            completed_bytes: 0,
            total_bytes: 0,
        });
        for blob in &plan.metadata_blobs {
            let record = session.upload_metadata_blob(
                &blob.name,
                &blob.payload,
                blob.object_type.clone(),
            )?;
            manifest_files.push(FileInfo {
                filename: blob.name.clone(),
                size: blob.payload.len() as u64,
                csum: hex_digest(&chunk_digest_plain(&blob.payload)),
                crypt_mode: "none".to_string(),
            });
            bytes_uploaded += blob.payload.len() as u64;
            archives.push(record);
        }

        sink.emit(BackupProgressEvent {
            phase: BackupPhase::Image,
            detail: Some("uploading image archives".to_string()),
            completed_bytes: 0,
            total_bytes: 0,
        });
        for archive in &plan.image_archives {
            let reader = snapshot.open_image_reader(&archive.volume.volume_id)?;
            let result = backup_image(
                &archive.archive_name,
                reader,
                archive.chunk_size,
                archive.size_bytes,
                session.as_mut(),
            )?;
            let index_bytes = result.index.to_bytes();
            manifest_files.push(FileInfo {
                filename: archive.archive_name.clone(),
                size: result.index.size,
                csum: hex_digest(&chunk_digest_plain(&index_bytes)),
                crypt_mode: "none".to_string(),
            });
            bytes_read += result.bytes_read;
            bytes_uploaded += result.bytes_read;
            uploaded_chunks += result.uploaded_chunks;
            reused_chunks += result.reused_chunks;
            archives.push(result.record);
        }

        sink.emit(BackupProgressEvent {
            phase: BackupPhase::FileArchive,
            detail: Some("uploading file archives".to_string()),
            completed_bytes: 0,
            total_bytes: 0,
        });
        for archive in &plan.file_archives {
            let mut enumerator = snapshot.open_file_enumerator(&archive.volume.volume_id)?;
            let result = backup_file_archive(
                &archive.archive_name,
                enumerator.as_mut(),
                job.chunk_size,
                session.as_mut(),
            )?;
            let index_bytes = result.index.to_bytes();
            manifest_files.push(FileInfo {
                filename: archive.archive_name.clone(),
                size: result.index.size,
                csum: hex_digest(&chunk_digest_plain(&index_bytes)),
                crypt_mode: "none".to_string(),
            });
            bytes_read += result.bytes_read;
            bytes_uploaded += result.bytes_read;
            uploaded_chunks += result.uploaded_chunks;
            reused_chunks += result.reused_chunks;
            archives.push(result.record);
        }

        if let Some(esp) = plan.esp_archive {
            sink.emit(BackupProgressEvent {
                phase: BackupPhase::Esp,
                detail: Some("capturing ESP".to_string()),
                completed_bytes: 0,
                total_bytes: 0,
            });
            let record = session.upload_metadata_blob(
                &esp.archive_name,
                &esp.payload,
                BackupObjectType::BootMetadata,
            )?;
            manifest_files.push(FileInfo {
                filename: esp.archive_name.clone(),
                size: esp.payload.len() as u64,
                csum: hex_digest(&chunk_digest_plain(&esp.payload)),
                crypt_mode: "none".to_string(),
            });
            bytes_uploaded += esp.payload.len() as u64;
            archives.push(record);
        }

        sink.emit(BackupProgressEvent {
            phase: BackupPhase::Manifest,
            detail: Some("assembling manifest".to_string()),
            completed_bytes: 0,
            total_bytes: 0,
        });
        let manifest = BackupManifestDraft::new(&plan.snapshot, manifest_files);
        let manifest_payload =
            serde_json::to_vec(&manifest).map_err(|err| BackupError::Encode(err.to_string()))?;
        let record = session.upload_metadata_blob(
            "index.json.blob",
            &manifest_payload,
            BackupObjectType::Metadata,
        )?;
        bytes_uploaded += manifest_payload.len() as u64;
        archives.push(record);

        sink.emit(BackupProgressEvent {
            phase: BackupPhase::Finish,
            detail: Some("committing snapshot".to_string()),
            completed_bytes: 0,
            total_bytes: 0,
        });
        let snapshot_path = session.finish()?;
        sink.emit(BackupProgressEvent {
            phase: BackupPhase::Cleanup,
            detail: Some("cleanup complete".to_string()),
            completed_bytes: 0,
            total_bytes: 0,
        });

        Ok(BackupResult {
            snapshot_path,
            archives,
            bytes_read,
            bytes_uploaded,
            uploaded_chunks,
            reused_chunks,
        })
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs() as i64)
        .unwrap_or(0)
}

fn select_volumes(
    inventory: &PlatformInventory,
    requested_volumes: &[String],
) -> Result<Vec<PlatformVolume>, BackupError> {
    let mut selected = Vec::new();
    for requested in requested_volumes {
        let volume = inventory
            .volumes
            .iter()
            .find(|volume| {
                &volume.volume_id == requested
                    || volume.mount_points.iter().any(|mount| mount == requested)
                    || volume.device_path == *requested
            })
            .ok_or_else(|| {
                BackupError::Planning(format!("requested volume not found: {requested}"))
            })?;
        selected.push(volume.clone());
    }
    if selected.is_empty() {
        return Err(BackupError::Planning("no volumes selected".to_string()));
    }
    Ok(selected)
}

fn build_metadata_blobs(
    identity: &MachineIdentity,
    inventory: &PlatformInventory,
) -> Result<Vec<MetadataBlobPlan>, BackupError> {
    let machine =
        serde_json::to_vec(identity).map_err(|err| BackupError::Encode(err.to_string()))?;
    let disks =
        serde_json::to_vec(inventory).map_err(|err| BackupError::Encode(err.to_string()))?;
    Ok(vec![
        MetadataBlobPlan {
            name: "machine.json.blob".to_string(),
            object_type: BackupObjectType::Metadata,
            payload: machine,
        },
        MetadataBlobPlan {
            name: "disks.json.blob".to_string(),
            object_type: BackupObjectType::Metadata,
            payload: disks,
        },
    ])
}

fn hex_digest(digest: &[u8; 32]) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
