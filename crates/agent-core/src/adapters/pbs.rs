use std::{collections::VecDeque, env, fs, path::PathBuf, sync::Arc, time::Duration};

use bytes::Bytes;
use common::config::{JobRuntimeConfig, RepositoryConfig};
use pbs_compat::{
    parse_fingerprint, BlobCodec, BlobCompression, BlobEncryption, BlobUpload, DynamicIndexEntry,
    DynamicIndexSpec, FixedIndexSpec, PbsAuth, PbsClient, PbsClientConfig, SnapshotId,
    TransferLimits,
};
use tokio::runtime::{Builder as TokioRuntimeBuilder, Runtime};

use crate::{
    cache::SpoolConfig,
    error::BackupError,
    plan::SnapshotIdentity,
    repository::{ArchiveRecord, ArchiveWriter, BackupSession, RepositoryConnector},
};

pub enum PbsRepositoryAdapter {
    DryRun,
    Live,
}

impl PbsRepositoryAdapter {
    pub fn new() -> Self {
        Self::DryRun
    }

    pub fn live() -> Self {
        Self::Live
    }
}

impl Default for PbsRepositoryAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl RepositoryConnector for PbsRepositoryAdapter {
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
    pbs_session: Option<pbs_compat::BackupSession>,
    spool: Option<SpoolConfig>,
}

struct CachedArchiveState {
    spool: Option<SpoolConfig>,
    archive_dir: Option<PathBuf>,
    queued: VecDeque<crate::cache::SpoolChunk>,
    pending_bytes: u64,
    next_seq: u64,
    filename: String,
}

struct CachedFixedArchiveWriter {
    runtime: Arc<Runtime>,
    inner: pbs_compat::FixedIndexWriter,
    state: CachedArchiveState,
    image_size: u64,
}

struct CachedDynamicArchiveWriter {
    runtime: Arc<Runtime>,
    inner: pbs_compat::DynamicIndexWriter,
    state: CachedArchiveState,
    size: u64,
    entries: Vec<DynamicIndexEntry>,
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
        Ok(format!(
            "{}/{}/{}",
            self.snapshot.datastore, self.snapshot.backup_id, self.snapshot.backup_time
        ))
    }

    fn abort(self: Box<Self>) -> Result<(), BackupError> {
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
        let session = self
            .pbs_session
            .as_mut()
            .ok_or_else(|| BackupError::Repository("PBS session already finished".to_string()))?;
        let record = self
            .runtime
            .block_on(async {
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
        let session = self
            .pbs_session
            .as_mut()
            .ok_or_else(|| BackupError::Repository("PBS session already finished".to_string()))?;
        let inner = self.runtime.block_on(async {
            session
                .open_fixed_index(FixedIndexSpec {
                    filename: name.to_string(),
                    image_size,
                    chunk_size,
                    codec: BlobCodec::new(BlobCompression::None, BlobEncryption::None),
                    key: None,
                })
                .await
        })?;

        let archive_dir = self
            .spool
            .as_ref()
            .map(|spool| spool.ensure_archive_dir(&self.snapshot, name))
            .transpose()?;

        let mut writer = CachedFixedArchiveWriter {
            runtime: Arc::clone(&self.runtime),
            inner,
            state: CachedArchiveState::new(self.spool.clone(), archive_dir, name.to_string()),
            image_size,
        };
        writer.state.load_existing_pending()?;
        Ok(Box::new(writer))
    }

    fn open_dynamic_index(
        &mut self,
        name: &str,
        size: u64,
    ) -> Result<Box<dyn ArchiveWriter>, BackupError> {
        let session = self
            .pbs_session
            .as_mut()
            .ok_or_else(|| BackupError::Repository("PBS session already finished".to_string()))?;
        let inner = self.runtime.block_on(async {
            session
                .open_dynamic_index(DynamicIndexSpec {
                    filename: name.to_string(),
                    size,
                    codec: BlobCodec::new(BlobCompression::None, BlobEncryption::None),
                    key: None,
                })
                .await
        })?;

        let archive_dir = self
            .spool
            .as_ref()
            .map(|spool| spool.ensure_archive_dir(&self.snapshot, name))
            .transpose()?;

        let mut writer = CachedDynamicArchiveWriter {
            runtime: Arc::clone(&self.runtime),
            inner,
            state: CachedArchiveState::new(self.spool.clone(), archive_dir, name.to_string()),
            size,
            entries: Vec::new(),
        };
        writer.state.load_existing_pending()?;
        Ok(Box::new(writer))
    }

    fn finish(mut self: Box<Self>) -> Result<String, BackupError> {
        let session = self
            .pbs_session
            .take()
            .ok_or_else(|| BackupError::Repository("PBS session already finished".to_string()))?;
        self.runtime
            .block_on(async { session.finish().await })
            .map(|summary| {
                format!(
                    "{}/{}/{}",
                    self.snapshot.datastore,
                    summary.snapshot.backup_id,
                    summary.snapshot.backup_time
                )
            })
            .map_err(BackupError::from)
    }

    fn abort(mut self: Box<Self>) -> Result<(), BackupError> {
        if let Some(session) = self.pbs_session.take() {
            self.runtime
                .block_on(async { session.abort().await })
                .map_err(BackupError::from)?;
        }
        Ok(())
    }
}

impl ArchiveWriter for CachedFixedArchiveWriter {
    fn write_chunk(&mut self, digest: [u8; 32], payload: &[u8]) -> Result<(), BackupError> {
        if self.state.spool.is_none() {
            let result = self.runtime.block_on(async {
                self.inner
                    .write_chunk(Bytes::copy_from_slice(payload))
                    .await
            })?;
            if result.digest != digest {
                return Err(BackupError::Repository(format!(
                    "cached chunk digest mismatch for {}",
                    self.state.filename
                )));
            }
        } else {
            let spool = self
                .state
                .spool
                .clone()
                .ok_or_else(|| BackupError::Repository("missing archive spool".into()))?;
            if let Some(max_bytes) = spool.max_bytes {
                if payload.len() as u64 > max_bytes {
                    return Err(BackupError::Repository(format!(
                        "payload for {} exceeds configured spool size",
                        self.state.filename
                    )));
                }
                while !self.state.queued.is_empty()
                    && self
                        .state
                        .pending_bytes
                        .saturating_add(payload.len() as u64)
                        > max_bytes
                {
                    self.flush_one()?;
                }
            }
            self.state.stage_chunk(digest, payload, &spool)?;
        }
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<ArchiveRecord, BackupError> {
        let mut this = self;
        this.flush_all()?;
        let CachedFixedArchiveWriter {
            runtime,
            inner,
            state,
            image_size,
            ..
        } = *this;
        let index = runtime.block_on(async { inner.close().await })?;
        Ok(ArchiveRecord {
            filename: state.filename,
            object_type: pbs_compat::BackupObjectType::Image,
            logical_size: image_size.max(index.size),
        })
    }
}

impl CachedFixedArchiveWriter {
    fn flush_one(&mut self) -> Result<(), BackupError> {
        let chunk = self.state.take_next_chunk()?;
        let payload =
            fs::read(&chunk.path).map_err(|err| BackupError::Repository(err.to_string()))?;
        let result = self.runtime.block_on(async {
            self.inner
                .write_chunk(Bytes::copy_from_slice(&payload))
                .await
        })?;
        if result.digest != chunk.digest {
            return Err(BackupError::Repository(format!(
                "cached chunk digest mismatch for {}",
                self.state.filename
            )));
        }
        if let Some(spool) = &self.state.spool {
            spool.remove_chunk_file(&chunk.path)?;
        }
        Ok(())
    }

    fn flush_all(&mut self) -> Result<(), BackupError> {
        while !self.state.queued.is_empty() {
            self.flush_one()?;
        }
        self.state.clear_archive_dir()
    }
}

impl ArchiveWriter for CachedDynamicArchiveWriter {
    fn write_chunk(&mut self, digest: [u8; 32], payload: &[u8]) -> Result<(), BackupError> {
        if self.state.spool.is_none() {
            let result = self.runtime.block_on(async {
                self.inner
                    .write_chunk(Bytes::copy_from_slice(payload))
                    .await
            })?;
            if result.digest != digest {
                return Err(BackupError::Repository(format!(
                    "cached chunk digest mismatch for {}",
                    self.state.filename
                )));
            }
            let end_offset = self
                .entries
                .last()
                .map(|entry| entry.offset)
                .unwrap_or(0)
                .saturating_add(payload.len() as u64);
            self.entries.push(DynamicIndexEntry {
                offset: end_offset,
                digest,
            });
        } else {
            let spool = self
                .state
                .spool
                .clone()
                .ok_or_else(|| BackupError::Repository("missing archive spool".into()))?;
            if let Some(max_bytes) = spool.max_bytes {
                if payload.len() as u64 > max_bytes {
                    return Err(BackupError::Repository(format!(
                        "payload for {} exceeds configured spool size",
                        self.state.filename
                    )));
                }
                while !self.state.queued.is_empty()
                    && self
                        .state
                        .pending_bytes
                        .saturating_add(payload.len() as u64)
                        > max_bytes
                {
                    self.flush_one()?;
                }
            }
            self.state.stage_chunk(digest, payload, &spool)?;
        }
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<ArchiveRecord, BackupError> {
        let mut this = self;
        this.flush_all()?;
        let CachedDynamicArchiveWriter {
            runtime,
            inner,
            state,
            size,
            ..
        } = *this;
        let index = runtime.block_on(async { inner.close().await })?;
        Ok(ArchiveRecord {
            filename: state.filename,
            object_type: pbs_compat::BackupObjectType::FileArchive,
            logical_size: size.max(index.size),
        })
    }
}

impl CachedDynamicArchiveWriter {
    fn flush_one(&mut self) -> Result<(), BackupError> {
        let chunk = self.state.take_next_chunk()?;
        let payload =
            fs::read(&chunk.path).map_err(|err| BackupError::Repository(err.to_string()))?;
        let result = self.runtime.block_on(async {
            self.inner
                .write_chunk(Bytes::copy_from_slice(&payload))
                .await
        })?;
        if result.digest != chunk.digest {
            return Err(BackupError::Repository(format!(
                "cached chunk digest mismatch for {}",
                self.state.filename
            )));
        }
        let end_offset = self
            .entries
            .last()
            .map(|entry| entry.offset)
            .unwrap_or(0)
            .saturating_add(payload.len() as u64);
        self.entries.push(DynamicIndexEntry {
            offset: end_offset,
            digest: chunk.digest,
        });
        if let Some(spool) = &self.state.spool {
            spool.remove_chunk_file(&chunk.path)?;
        }
        Ok(())
    }

    fn flush_all(&mut self) -> Result<(), BackupError> {
        while !self.state.queued.is_empty() {
            self.flush_one()?;
        }
        self.state.clear_archive_dir()
    }
}

impl CachedArchiveState {
    fn new(spool: Option<SpoolConfig>, archive_dir: Option<PathBuf>, filename: String) -> Self {
        Self {
            spool,
            archive_dir,
            queued: VecDeque::new(),
            pending_bytes: 0,
            next_seq: 0,
            filename,
        }
    }

    fn load_existing_pending(&mut self) -> Result<(), BackupError> {
        if let Some(spool) = &self.spool {
            if let Some(dir) = &self.archive_dir {
                for chunk in spool.load_chunks(dir)? {
                    self.pending_bytes += chunk.len;
                    self.next_seq = self.next_seq.max(chunk.seq + 1);
                    self.queued.push_back(chunk);
                }
            }
        }
        Ok(())
    }

    fn stage_chunk(
        &mut self,
        digest: [u8; 32],
        payload: &[u8],
        spool: &SpoolConfig,
    ) -> Result<(), BackupError> {
        let Some(dir) = self.archive_dir.clone() else {
            return Ok(());
        };
        let path = spool.write_chunk_file(&dir, self.next_seq, payload)?;
        self.queued.push_back(crate::cache::SpoolChunk {
            seq: self.next_seq,
            path,
            len: payload.len() as u64,
            digest,
        });
        self.pending_bytes += payload.len() as u64;
        self.next_seq += 1;
        Ok(())
    }

    fn take_next_chunk(&mut self) -> Result<crate::cache::SpoolChunk, BackupError> {
        let chunk = self
            .queued
            .pop_front()
            .ok_or_else(|| BackupError::Repository("no cached chunk available to flush".into()))?;
        self.pending_bytes = self.pending_bytes.saturating_sub(chunk.len);
        Ok(chunk)
    }

    fn clear_archive_dir(&self) -> Result<(), BackupError> {
        if let Some(dir) = &self.archive_dir {
            if dir.exists() {
                fs::remove_dir_all(dir).map_err(|err| BackupError::Repository(err.to_string()))?;
            }
        }
        Ok(())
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
        Ok(token_secret) => PbsAuth::ApiToken {
            token_id: repository.auth_id.clone(),
            token_secret,
        },
        Err(_) => PbsAuth::None,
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

    #[test]
    fn dry_run_adapter_preserves_behavior() {
        let adapter = PbsRepositoryAdapter::default();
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
        assert_eq!(result, "store/demo/1");
    }
}
