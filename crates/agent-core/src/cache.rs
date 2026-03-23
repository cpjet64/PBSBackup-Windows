use std::fs;
use std::path::{Path, PathBuf};
use std::collections::VecDeque;

use pbs_compat::digest::chunk_digest_plain;
use serde::{Deserialize, Serialize};

use crate::{error::BackupError, plan::SnapshotIdentity};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpoolConfig {
    pub root: PathBuf,
    pub max_bytes: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SpoolChunk {
    pub seq: u64,
    pub path: PathBuf,
    pub len: u64,
    pub digest: [u8; 32],
}

#[derive(Clone, Debug)]
pub struct CachedArchiveState {
    pub spool: Option<SpoolConfig>,
    pub archive_dir: Option<PathBuf>,
    pub queued: VecDeque<SpoolChunk>,
    pub pending_bytes: u64,
    pub next_seq: u64,
    pub filename: String,
}

impl SpoolConfig {
    pub fn archive_dir(&self, snapshot: &SnapshotIdentity, archive_name: &str) -> PathBuf {
        let mut dir = self.root.clone();
        dir.push(crate::naming::sanitize_backup_id(&snapshot.backup_type));
        dir.push(crate::naming::sanitize_backup_id(&snapshot.backup_id));
        dir.push(snapshot.backup_time.to_string());
        dir.push(crate::naming::archive_stem(archive_name));
        dir
    }

    pub fn ensure_archive_dir(
        &self,
        snapshot: &SnapshotIdentity,
        archive_name: &str,
    ) -> Result<PathBuf, BackupError> {
        let dir = self.archive_dir(snapshot, archive_name);
        fs::create_dir_all(&dir).map_err(|err| BackupError::Repository(err.to_string()))?;
        Ok(dir)
    }

    pub fn load_chunks(&self, dir: &Path) -> Result<Vec<SpoolChunk>, BackupError> {
        let mut chunks = Vec::new();
        for entry in fs::read_dir(dir).map_err(|err| BackupError::Repository(err.to_string()))? {
            let entry = entry.map_err(|err| BackupError::Repository(err.to_string()))?;
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("bin") {
                continue;
            }
            let seq = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| stem.strip_prefix("chunk-"))
                .and_then(|value| value.parse::<u64>().ok())
                .ok_or_else(|| {
                    BackupError::Repository(format!(
                        "invalid spool chunk filename: {}",
                        path.display()
                    ))
                })?;
            let len = fs::metadata(&path)
                .map_err(|err| BackupError::Repository(err.to_string()))?
                .len();
            let payload =
                fs::read(&path).map_err(|err| BackupError::Repository(err.to_string()))?;
            chunks.push(SpoolChunk {
                seq,
                path,
                len,
                digest: chunk_digest_plain(&payload),
            });
        }
        chunks.sort_by_key(|chunk| chunk.seq);
        Ok(chunks)
    }

    pub fn chunk_path(&self, dir: &Path, seq: u64) -> PathBuf {
        dir.join(format!("chunk-{seq:08}.bin"))
    }

    pub fn write_chunk_file(
        &self,
        dir: &Path,
        seq: u64,
        payload: &[u8],
    ) -> Result<PathBuf, BackupError> {
        let path = self.chunk_path(dir, seq);
        fs::write(&path, payload).map_err(|err| BackupError::Repository(err.to_string()))?;
        Ok(path)
    }

    pub fn remove_chunk_file(&self, path: &Path) -> Result<(), BackupError> {
        if path.exists() {
            fs::remove_file(path).map_err(|err| BackupError::Repository(err.to_string()))?;
        }
        Ok(())
    }
}

impl CachedArchiveState {
    pub fn new(spool: Option<SpoolConfig>, archive_dir: Option<PathBuf>, filename: String) -> Self {
        Self {
            spool,
            archive_dir,
            queued: VecDeque::new(),
            pending_bytes: 0,
            next_seq: 0,
            filename,
        }
    }

    pub fn load_existing_pending(&mut self) -> Result<(), BackupError> {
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

    pub fn stage_chunk(
        &mut self,
        digest: [u8; 32],
        payload: &[u8],
        spool: &SpoolConfig,
    ) -> Result<(), BackupError> {
        let Some(dir) = self.archive_dir.clone() else {
            return Ok(());
        };
        let path = spool.write_chunk_file(&dir, self.next_seq, payload)?;
        self.queued.push_back(SpoolChunk {
            seq: self.next_seq,
            path,
            len: payload.len() as u64,
            digest,
        });
        self.pending_bytes += payload.len() as u64;
        self.next_seq += 1;
        Ok(())
    }

    pub fn take_next_chunk(&mut self) -> Result<SpoolChunk, BackupError> {
        let chunk = self
            .queued
            .pop_front()
            .ok_or_else(|| BackupError::Repository("no cached chunk available to flush".into()))?;
        self.pending_bytes = self.pending_bytes.saturating_sub(chunk.len);
        Ok(chunk)
    }

    pub fn clear_archive_dir(&self) -> Result<(), BackupError> {
        if let Some(dir) = &self.archive_dir {
            if dir.exists() {
                fs::remove_dir_all(dir).map_err(|err| BackupError::Repository(err.to_string()))?;
            }
        }
        Ok(())
    }
}
