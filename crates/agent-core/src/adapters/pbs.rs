use std::{env, fs, sync::Arc, time::Duration};

use bytes::Bytes;
use common::config::{JobRuntimeConfig, RepositoryConfig};
use pbs_compat::{
    config::{PbsAuth, PbsClientConfig, TransferLimits},
    index::DynamicIndexEntry,
    protocol::snapshot_path,
    tls::parse_fingerprint,
    writer::{
        BackupSession as PbsBackupSession, BlobUpload, DynamicIndexSpec, DynamicIndexWriter,
        FixedIndexSpec, FixedIndexWriter,
    },
    BlobCodec, BlobCompression, BlobEncryption, SnapshotId,
    PbsClient,
};
use tokio::runtime::{Builder as TokioRuntimeBuilder, Runtime};

use crate::{
    cache::{CachedArchiveState, SpoolConfig},
    error::BackupError,
    plan::SnapshotIdentity,
    repository::{ArchiveRecord, ArchiveWriter, BackupSession, RepositoryConnector},
};

/// Blocking bridge from the engine's synchronous repository trait to the async PBS client.
pub enum BlockingPbsRepositoryAdapter {
    DryRun,
    Live,
}

impl BlockingPbsRepositoryAdapter {
    pub fn new() -> Self {
        Self::DryRun
    }

    pub fn live() -> Self {
        Self::Live
    }
}

impl Default for BlockingPbsRepositoryAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl RepositoryConnector for BlockingPbsRepositoryAdapter {
    fn open_backup_session(
        &self,
        snapshot: &SnapshotIdentity,
        repository: &RepositoryConfig,
        runtime: Option<&JobRuntimeConfig>,
    ) -> Result<Box<dyn BackupSession>, BackupError> {
        match self {
            Self::DryRun => Ok(Box::new(DryRunBackupSession {
                snapshot: snapshot.clone(),
                archives: Vec::new(),
            })),
            Self::Live => open_live_backup_session(snapshot, repository, runtime),
        }
    }
}

fn open_live_backup_session(
    snapshot: &SnapshotIdentity,
    repository: &RepositoryConfig,
    runtime: Option<&JobRuntimeConfig>,
) -> Result<Box<dyn BackupSession>, BackupError> {
    let runtime_handle = TokioRuntimeBuilder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| BackupError::Repository(format!("build runtime: {err}")))?;

    let client = runtime_handle.block_on(async {
        let config = pbs_client_config_from_repository(repository, runtime)?;
        PbsClient::new(config).map_err(BackupError::from)
    })?;
    let snapshot_id = SnapshotId::new(
        snapshot.backup_type.clone(),
        snapshot.backup_id.clone(),
        snapshot.backup_time,
    );
    let pbs_session = runtime_handle.block_on(async { client.start_backup(snapshot_id).await })?;

    Ok(Box::new(LiveBackupSession {
        runtime: Arc::new(runtime_handle),
        snapshot: snapshot.clone(),
        pbs_session: Some(pbs_session),
        spool: spool_config_from_runtime(runtime),
    }))
}

struct DryRunBackupSession {
    snapshot: SnapshotIdentity,
    archives: Vec<ArchiveRecord>,
}

struct DryRunArchiveWriter {
    filename: String,
    object_type: pbs_compat::BackupObjectType,
    logical_size: u64,
    digests: Vec<[u8; 32]>,
}

struct LiveBackupSession {
    runtime: Arc<Runtime>,
    snapshot: SnapshotIdentity,
    pbs_session: Option<PbsBackupSession>,
    spool: Option<SpoolConfig>,
}

struct CachedArchiveCore {
    runtime: Arc<Runtime>,
    state: CachedArchiveState,
}

enum CachedArchiveWriter {
    Fixed {
        core: CachedArchiveCore,
        inner: FixedIndexWriter,
        image_size: u64,
    },
    Dynamic {
        core: CachedArchiveCore,
        inner: DynamicIndexWriter,
        size: u64,
        entries: Vec<DynamicIndexEntry>,
    },
}

enum CachedArchiveKind {
    Fixed { image_size: u64, chunk_size: u64 },
    Dynamic { size: u64 },
}

impl BackupSession for DryRunBackupSession {
    fn upload_metadata_blob(
        &mut self,
        name: &str,
        payload: &[u8],
        object_type: pbs_compat::BackupObjectType,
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
        Ok(Box::new(DryRunArchiveWriter {
            filename: name.to_string(),
            object_type: pbs_compat::BackupObjectType::Image,
            logical_size: image_size,
            digests: Vec::new(),
        }))
    }

    fn open_dynamic_index(
        &mut self,
        name: &str,
        size: u64,
    ) -> Result<Box<dyn ArchiveWriter>, BackupError> {
        Ok(Box::new(DryRunArchiveWriter {
            filename: name.to_string(),
            object_type: pbs_compat::BackupObjectType::FileArchive,
            logical_size: size,
            digests: Vec::new(),
        }))
    }

    fn finish(self: Box<Self>) -> Result<String, BackupError> {
        Ok(snapshot_path(
            &self.snapshot.datastore,
            self.snapshot.namespace.as_deref(),
            &self.snapshot.backup_type,
            &self.snapshot.backup_id,
            &self.snapshot.backup_time.to_string(),
        ))
    }

    fn abort(self: Box<Self>) -> Result<(), BackupError> {
        // Local teardown only; PBS has no separate remote abort endpoint in this adapter.
        Ok(())
    }
}

impl ArchiveWriter for DryRunArchiveWriter {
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

impl BackupSession for LiveBackupSession {
    fn upload_metadata_blob(
        &mut self,
        name: &str,
        payload: &[u8],
        object_type: pbs_compat::BackupObjectType,
    ) -> Result<ArchiveRecord, BackupError> {
        let runtime = Arc::clone(&self.runtime);
        let session = self.session_mut()?;
        let record = runtime.block_on(async {
                session
                    .upload_blob(BlobUpload {
                        filename: name.to_string(),
                        data: Bytes::copy_from_slice(payload),
                        codec: BlobCodec::new(BlobCompression::None, BlobEncryption::None),
                        key: None,
                    })
                    .await
            })
            .map_err(BackupError::from)?;
        Ok(ArchiveRecord {
            filename: record.filename,
            object_type,
            logical_size: record.logical_size,
        })
    }

    fn open_fixed_index(
        &mut self,
        name: &str,
        image_size: u64,
        chunk_size: u64,
    ) -> Result<Box<dyn ArchiveWriter>, BackupError> {
        self.open_cached_archive_writer(
            name,
            CachedArchiveKind::Fixed {
                image_size,
                chunk_size,
            },
        )
    }

    fn open_dynamic_index(
        &mut self,
        name: &str,
        size: u64,
    ) -> Result<Box<dyn ArchiveWriter>, BackupError> {
        self.open_cached_archive_writer(name, CachedArchiveKind::Dynamic { size })
    }

    fn finish(mut self: Box<Self>) -> Result<String, BackupError> {
        let session = self
            .pbs_session
            .take()
            .ok_or_else(|| BackupError::Repository("PBS session already finished".to_string()))?;
        let snapshot = self.snapshot.clone();
        self.runtime
            .block_on(async { session.finish().await })
            .map(|summary| {
                snapshot_path(
                    &snapshot.datastore,
                    snapshot.namespace.as_deref(),
                    &summary.snapshot.backup_type,
                    &summary.snapshot.backup_id,
                    &summary.snapshot.backup_time.to_string(),
                )
            })
            .map_err(BackupError::from)
    }

    fn abort(mut self: Box<Self>) -> Result<(), BackupError> {
        // Local teardown only; PBS has no separate remote abort endpoint in this adapter.
        if let Some(session) = self.pbs_session.take() {
            self.runtime
                .block_on(async { session.abort().await })
                .map_err(BackupError::from)?;
        }
        Ok(())
    }
}

impl LiveBackupSession {
    fn session_mut(&mut self) -> Result<&mut PbsBackupSession, BackupError> {
        self.pbs_session
            .as_mut()
            .ok_or_else(|| BackupError::Repository("PBS session already finished".to_string()))
    }

    fn open_cached_archive_writer(
        &mut self,
        name: &str,
        kind: CachedArchiveKind,
    ) -> Result<Box<dyn ArchiveWriter>, BackupError> {
        let runtime = Arc::clone(&self.runtime);
        let snapshot = self.snapshot.clone();
        let spool = self.spool.clone();
        let session = self.session_mut()?;
        let archive_name = name.to_string();

        let archive_dir = spool
            .as_ref()
            .map(|spool_cfg| spool_cfg.ensure_archive_dir(&snapshot, name))
            .transpose()?;

        let mut writer = match kind {
            CachedArchiveKind::Fixed {
                image_size,
                chunk_size,
            } => {
                let inner = runtime.block_on(async {
                    session
                        .open_fixed_index(FixedIndexSpec {
                            filename: archive_name.clone(),
                            image_size,
                            chunk_size,
                            codec: BlobCodec::new(BlobCompression::None, BlobEncryption::None),
                            key: None,
                        })
                        .await
                })?;
                CachedArchiveWriter::Fixed {
                    core: CachedArchiveCore {
                        runtime: Arc::clone(&self.runtime),
                        state: CachedArchiveState::new(
                            self.spool.clone(),
                            archive_dir,
                            archive_name.clone(),
                        ),
                    },
                    inner,
                    image_size,
                }
            }
            CachedArchiveKind::Dynamic { size } => {
                let inner = runtime.block_on(async {
                    session
                        .open_dynamic_index(DynamicIndexSpec {
                            filename: archive_name.clone(),
                            size,
                            codec: BlobCodec::new(BlobCompression::None, BlobEncryption::None),
                            key: None,
                        })
                        .await
                })?;
                CachedArchiveWriter::Dynamic {
                    core: CachedArchiveCore {
                        runtime,
                        state: CachedArchiveState::new(spool, archive_dir, archive_name.clone()),
                    },
                    inner,
                    size,
                    entries: Vec::new(),
                }
            }
        };
        writer.core_mut().state.load_existing_pending()?;
        Ok(Box::new(writer))
    }
}

impl CachedArchiveWriter {
    fn core_mut(&mut self) -> &mut CachedArchiveCore {
        match self {
            Self::Fixed { core, .. } | Self::Dynamic { core, .. } => core,
        }
    }

    fn write_chunk_through(
        core: &CachedArchiveCore,
        payload: &[u8],
        write: impl FnOnce(Bytes) -> Result<[u8; 32], BackupError>,
    ) -> Result<[u8; 32], BackupError> {
        let _ = core;
        write(Bytes::copy_from_slice(payload))
    }

    fn write_or_stage(
        core: &mut CachedArchiveCore,
        digest: [u8; 32],
        payload: &[u8],
        spool: &SpoolConfig,
        mut flush: impl FnMut(&mut CachedArchiveCore) -> Result<(), BackupError>,
    ) -> Result<(), BackupError> {
        if let Some(max_bytes) = spool.max_bytes {
            if payload.len() as u64 > max_bytes {
                return Err(BackupError::Repository(format!(
                    "payload for {} exceeds configured spool size",
                    core.state.filename
                )));
            }
            while !core.state.queued.is_empty()
                && core
                    .state
                    .pending_bytes
                    .saturating_add(payload.len() as u64)
                    > max_bytes
            {
                flush(core)?;
            }
        }
        core.state.stage_chunk(digest, payload, spool)?;
        Ok(())
    }

    fn flush_one_fixed(
        core: &mut CachedArchiveCore,
        inner: &mut FixedIndexWriter,
    ) -> Result<(), BackupError> {
        let chunk = core.state.take_next_chunk()?;
        let payload =
            fs::read(&chunk.path).map_err(|err| BackupError::Repository(err.to_string()))?;
        let digest = Self::write_chunk_through(core, &payload, |bytes| {
            core.runtime
                .block_on(async { inner.write_chunk(bytes).await })
                .map(|result| result.digest)
                .map_err(BackupError::from)
        })?;
        if digest != chunk.digest {
            return Err(BackupError::Repository(format!(
                "cached chunk digest mismatch for {}",
                core.state.filename
            )));
        }
        if let Some(spool) = &core.state.spool {
            spool.remove_chunk_file(&chunk.path)?;
        }
        Ok(())
    }

    fn flush_one_dynamic(
        core: &mut CachedArchiveCore,
        inner: &mut DynamicIndexWriter,
        entries: &mut Vec<DynamicIndexEntry>,
    ) -> Result<(), BackupError> {
        let chunk = core.state.take_next_chunk()?;
        let payload =
            fs::read(&chunk.path).map_err(|err| BackupError::Repository(err.to_string()))?;
        let digest = Self::write_chunk_through(core, &payload, |bytes| {
            core.runtime
                .block_on(async { inner.write_chunk(bytes).await })
                .map(|result| result.digest)
                .map_err(BackupError::from)
        })?;
        if digest != chunk.digest {
            return Err(BackupError::Repository(format!(
                "cached chunk digest mismatch for {}",
                core.state.filename
            )));
        }
        let end_offset = entries
            .last()
            .map(|entry| entry.offset)
            .unwrap_or(0)
            .saturating_add(payload.len() as u64);
        entries.push(DynamicIndexEntry {
            offset: end_offset,
            digest: chunk.digest,
        });
        if let Some(spool) = &core.state.spool {
            spool.remove_chunk_file(&chunk.path)?;
        }
        Ok(())
    }

    fn flush_all_fixed(
        core: &mut CachedArchiveCore,
        inner: &mut FixedIndexWriter,
    ) -> Result<(), BackupError> {
        while !core.state.queued.is_empty() {
            Self::flush_one_fixed(core, inner)?;
        }
        core.state.clear_archive_dir()
    }

    fn flush_all_dynamic(
        core: &mut CachedArchiveCore,
        inner: &mut DynamicIndexWriter,
        entries: &mut Vec<DynamicIndexEntry>,
    ) -> Result<(), BackupError> {
        while !core.state.queued.is_empty() {
            Self::flush_one_dynamic(core, inner, entries)?;
        }
        core.state.clear_archive_dir()
    }
}

impl ArchiveWriter for CachedArchiveWriter {
    fn write_chunk(&mut self, digest: [u8; 32], payload: &[u8]) -> Result<(), BackupError> {
        match self {
            Self::Fixed { core, inner, .. } => {
                if core.state.spool.is_none() {
                    let written = Self::write_chunk_through(core, payload, |bytes| {
                        core.runtime
                            .block_on(async { inner.write_chunk(bytes).await })
                            .map(|result| result.digest)
                            .map_err(BackupError::from)
                    })?;
                    if written != digest {
                        return Err(BackupError::Repository(format!(
                            "cached chunk digest mismatch for {}",
                            core.state.filename
                        )));
                    }
                    return Ok(());
                }
                let spool = core
                    .state
                    .spool
                    .clone()
                    .ok_or_else(|| BackupError::Repository("missing archive spool".into()))?;
                Self::write_or_stage(core, digest, payload, &spool, |core| {
                    Self::flush_one_fixed(core, inner)
                })
            }
            Self::Dynamic {
                core,
                inner,
                entries,
                ..
            } => {
                if core.state.spool.is_none() {
                    let written = Self::write_chunk_through(core, payload, |bytes| {
                        core.runtime
                            .block_on(async { inner.write_chunk(bytes).await })
                            .map(|result| result.digest)
                            .map_err(BackupError::from)
                    })?;
                    if written != digest {
                        return Err(BackupError::Repository(format!(
                            "cached chunk digest mismatch for {}",
                            core.state.filename
                        )));
                    }
                    return Ok(());
                }
                let spool = core
                    .state
                    .spool
                    .clone()
                    .ok_or_else(|| BackupError::Repository("missing archive spool".into()))?;
                Self::write_or_stage(core, digest, payload, &spool, |core| {
                    Self::flush_one_dynamic(core, inner, entries)
                })
            }
        }
    }

    fn finish(self: Box<Self>) -> Result<ArchiveRecord, BackupError> {
        match *self {
            Self::Fixed {
                mut core,
                mut inner,
                image_size,
            } => {
                Self::flush_all_fixed(&mut core, &mut inner)?;
                let index = core.runtime.block_on(async { inner.close().await })?;
                Ok(ArchiveRecord {
                    filename: core.state.filename,
                    object_type: pbs_compat::BackupObjectType::Image,
                    logical_size: image_size.max(index.size),
                })
            }
            Self::Dynamic {
                mut core,
                mut inner,
                size,
                mut entries,
            } => {
                Self::flush_all_dynamic(&mut core, &mut inner, &mut entries)?;
                let index = core.runtime.block_on(async { inner.close().await })?;
                Ok(ArchiveRecord {
                    filename: core.state.filename,
                    object_type: pbs_compat::BackupObjectType::FileArchive,
                    logical_size: size.max(index.size),
                })
            }
        }
    }
}

fn spool_config_from_runtime(runtime: Option<&JobRuntimeConfig>) -> Option<SpoolConfig> {
    let runtime = runtime?;
    let cache = runtime.local_cache.as_ref()?;
    Some(SpoolConfig {
        root: cache.dir.clone(),
        max_bytes: cache.max_bytes,
    })
}

fn pbs_client_config_from_repository(
    repository: &RepositoryConfig,
    runtime: Option<&JobRuntimeConfig>,
) -> Result<PbsClientConfig, BackupError> {
    let base_url = if repository.server.contains("://") {
        repository.server.trim_end_matches('/').to_string()
    } else if repository.server.contains(':') {
        format!("https://{}", repository.server)
    } else {
        format!("https://{}:8007", repository.server)
    };

    let fingerprint_sha256 = repository
        .fingerprint_sha256
        .as_deref()
        .map(parse_fingerprint)
        .transpose()
        .map_err(BackupError::from)?;

    let auth = match env::var("PBS_REPOSITORY_TOKEN_SECRET") {
        Ok(auth_value) => PbsAuth::ApiToken {
            auth_identifier: repository.auth_id.clone(),
            auth_value,
        },
        Err(_) => {
            return Err(BackupError::Planning(
                "missing PBS_REPOSITORY_TOKEN_SECRET for live PBS access".to_string(),
            ))
        }
    };

    Ok(PbsClientConfig {
        base_url,
        datastore: repository.datastore.clone(),
        namespace: repository.namespace.clone(),
        auth,
        fingerprint_sha256,
        timeout: Duration::from_secs(30),
        transfer_limits: transfer_limits_from_runtime(runtime),
    })
}

fn transfer_limits_from_runtime(runtime: Option<&JobRuntimeConfig>) -> Option<TransferLimits> {
    let limits = runtime?.transfer_limits.as_ref()?;
    Some(TransferLimits {
        upload_bytes_per_sec: limits.upload_bytes_per_sec,
        download_bytes_per_sec: limits.download_bytes_per_sec,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use common::config::RepositoryConfig;
    use std::env;

    #[test]
    fn dry_run_adapter_preserves_behavior() {
        let adapter = BlockingPbsRepositoryAdapter::default();
        let snapshot = SnapshotIdentity {
            datastore: "store".to_string(),
            namespace: None,
            backup_type: "host".to_string(),
            backup_id: "demo".to_string(),
            backup_time: 1,
        };
        let session = adapter
            .open_backup_session(
                &snapshot,
                &RepositoryConfig {
                    server: "pbs.example.local".to_string(),
                    datastore: "windows".to_string(),
                    namespace: None,
                    auth_id: "agent@pbs!windows".to_string(),
                    fingerprint_sha256: None,
                },
                None,
            )
            .expect("dry-run session");
        let result = session.finish().expect("finish");
        assert_eq!(result, "store/host/demo/1");
    }

    #[test]
    fn live_repository_requires_token_secret() {
        let key = "PBS_REPOSITORY_TOKEN_SECRET";
        let previous = env::var(key).ok();
        env::remove_var(key);

        let result = pbs_client_config_from_repository(
            &RepositoryConfig {
                server: "pbs.example.local".to_string(),
                datastore: "windows".to_string(),
                namespace: None,
                auth_id: "agent@pbs!windows".to_string(),
                fingerprint_sha256: None,
            },
            None,
        );

        match previous {
            Some(value) => env::set_var(key, value),
            None => {}
        }

        assert!(result.is_err(), "missing token secret should fail closed");
    }
}
