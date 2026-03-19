use std::io::Read;

use pbs_compat::{chunk_digest_plain, FixedIndex};

use crate::{
    error::BackupError,
    repository::{ArchiveRecord, BackupSession},
};

pub fn backup_image(
    archive_name: &str,
    mut reader: Box<dyn Read + Send>,
    chunk_size: u64,
    image_size: u64,
    session: &mut dyn BackupSession,
) -> Result<(ArchiveRecord, FixedIndex, u64, u64, u64), BackupError> {
    let mut buf = vec![0u8; chunk_size as usize];
    let mut digests = Vec::new();
    let mut bytes_read = 0u64;
    let mut uploaded_chunks = 0u64;
    let reused_chunks = 0u64;
    let mut writer = session.open_fixed_index(archive_name, image_size, chunk_size)?;

    loop {
        let read = reader
            .read(&mut buf)
            .map_err(|err| BackupError::Encode(err.to_string()))?;
        if read == 0 {
            break;
        }
        bytes_read += read as u64;
        let chunk = &buf[..read];
        let digest = chunk_digest_plain(chunk);
        writer.write_chunk(digest, chunk)?;
        uploaded_chunks += 1;
        digests.push(digest);
    }

    let index = FixedIndex::new(bytes_read, chunk_size, digests);
    let record = writer.finish()?;
    Ok((record, index, bytes_read, uploaded_chunks, reused_chunks))
}
