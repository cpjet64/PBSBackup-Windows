use pbs_compat::digest::chunk_digest_plain;
use pbs_compat::index::{DynamicIndex, DynamicIndexEntry};

use crate::{
    error::BackupError,
    repository::{ArchiveRecord, BackupSession},
    winar::encode_archive,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileArchiveBackupResult {
    pub record: ArchiveRecord,
    pub index: DynamicIndex,
    pub bytes_read: u64,
    pub uploaded_chunks: u64,
    pub reused_chunks: u64,
}

pub fn backup_file_archive(
    archive_name: &str,
    enumerator: &mut dyn crate::platform::FileEnumerator,
    chunk_size: u64,
    session: &mut dyn BackupSession,
) -> Result<FileArchiveBackupResult, BackupError> {
    let archive = encode_archive(enumerator)?;
    let mut bytes_read = 0u64;
    let mut uploaded_chunks = 0u64;
    let reused_chunks = 0u64;
    let mut entries = Vec::new();
    let mut writer = session.open_dynamic_index(archive_name, archive.len() as u64)?;

    for (offset, chunk) in archive.chunks(chunk_size as usize).enumerate() {
        bytes_read += chunk.len() as u64;
        let digest = chunk_digest_plain(chunk);
        writer.write_chunk(digest, chunk)?;
        uploaded_chunks += 1;
        entries.push(DynamicIndexEntry {
            offset: (offset as u64) * chunk_size,
            digest,
        });
    }

    let index = DynamicIndex::new(bytes_read, entries);
    let record = writer.finish()?;
    Ok(FileArchiveBackupResult {
        record,
        index,
        bytes_read,
        uploaded_chunks,
        reused_chunks,
    })
}
