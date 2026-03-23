use serde::{Deserialize, Serialize};

use crate::{
    error::BackupError,
    platform::{FileEntryMetadata, FileEnumerator},
};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct WinarRecord {
    pub metadata: FileEntryMetadata,
    pub payload: Vec<u8>,
}

pub fn encode_archive(enumerator: &mut dyn FileEnumerator) -> Result<Vec<u8>, BackupError> {
    let mut out = Vec::new();
    out.extend_from_slice(b"WINAR\0");
    out.extend_from_slice(&1u32.to_le_bytes());

    while let Some(entry) = enumerator.next_entry()? {
        let mut payload = Vec::new();
        if matches!(entry.kind, crate::platform::FileEntryKind::File) {
            let mut reader = enumerator.open_primary_stream(&entry.path)?;
            let mut buf = [0u8; 8 * 1024];
            loop {
                let read = reader
                    .read_chunk(&mut buf)
                    .map_err(|err| BackupError::Encode(err.to_string()))?;
                if read == 0 {
                    break;
                }
                payload.extend_from_slice(&buf[..read]);
            }
        }

        let record = WinarRecord {
            metadata: entry,
            payload,
        };
        let record_bytes =
            serde_json::to_vec(&record).map_err(|err| BackupError::Encode(err.to_string()))?;
        out.extend_from_slice(&(record_bytes.len() as u64).to_le_bytes());
        out.extend_from_slice(&record_bytes);
    }

    Ok(out)
}
