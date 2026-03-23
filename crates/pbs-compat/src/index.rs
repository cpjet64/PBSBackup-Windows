use crate::digest::{checksum_bytes, ChunkDigest};
use crate::error::PbsError;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};
use thiserror::Error;
use uuid::Uuid;

pub const FIXED_SIZED_CHUNK_INDEX_1_0: [u8; 8] = [47, 127, 65, 237, 145, 253, 15, 205];
pub const DYNAMIC_SIZED_CHUNK_INDEX_1_0: [u8; 8] = [28, 145, 78, 165, 25, 186, 179, 205];
const FIXED_INDEX_HEADER_LEN: usize = 4096;
const DYNAMIC_INDEX_HEADER_LEN: usize = 4096;

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_secs() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FixedIndex {
    pub uuid: Uuid,
    pub ctime: i64,
    pub size: u64,
    pub chunk_size: u64,
    pub digests: Vec<ChunkDigest>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DynamicIndexEntry {
    // PBS stores end offsets in the binary didx format. We keep the historical
    // `offset` field name here so other crates in the workspace do not need to change.
    pub offset: u64,
    pub digest: ChunkDigest,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct DynamicIndex {
    pub uuid: Uuid,
    pub ctime: i64,
    pub size: u64,
    pub entries: Vec<DynamicIndexEntry>,
}

#[derive(Debug, Error)]
pub enum IndexError {
    #[error("unsupported index magic")]
    UnsupportedMagic,
    #[error("invalid header")]
    InvalidHeader,
    #[error("checksum mismatch")]
    ChecksumMismatch,
}

impl From<IndexError> for PbsError {
    fn from(err: IndexError) -> Self {
        Self::Index(err.to_string())
    }
}

impl FixedIndex {
    #[must_use]
    pub fn new(size: u64, chunk_size: u64, digests: Vec<ChunkDigest>) -> Self {
        Self {
            uuid: Uuid::new_v4(),
            ctime: now_secs(),
            size,
            chunk_size,
            digests,
        }
    }

    #[must_use]
    pub fn checksum(&self) -> ChunkDigest {
        checksum_bytes(self.digests.iter().map(|digest| digest.to_vec()))
    }

    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(FIXED_INDEX_HEADER_LEN + self.digests.len() * 32);
        out.extend_from_slice(&FIXED_SIZED_CHUNK_INDEX_1_0);
        out.extend_from_slice(self.uuid.as_bytes());
        out.extend_from_slice(&self.ctime.to_le_bytes());
        out.extend_from_slice(&self.checksum());
        out.extend_from_slice(&self.size.to_le_bytes());
        out.extend_from_slice(&self.chunk_size.to_le_bytes());
        out.resize(FIXED_INDEX_HEADER_LEN, 0);
        for digest in &self.digests {
            out.extend_from_slice(digest);
        }
        out
    }

    /// Parse a fixed-size PBS index from bytes.
    ///
    /// # Errors
    ///
    /// Returns [`IndexError`] when the header is malformed, uses an unexpected magic, or the checksum does not match.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, IndexError> {
        if bytes.len() < FIXED_INDEX_HEADER_LEN {
            return Err(IndexError::InvalidHeader);
        }
        if bytes[..8] != FIXED_SIZED_CHUNK_INDEX_1_0 {
            return Err(IndexError::UnsupportedMagic);
        }

        let uuid = Uuid::from_slice(&bytes[8..24]).map_err(|_| IndexError::InvalidHeader)?;
        let ctime = i64::from_le_bytes(
            bytes[24..32]
                .try_into()
                .map_err(|_| IndexError::InvalidHeader)?,
        );
        let checksum: ChunkDigest = bytes[32..64]
            .try_into()
            .map_err(|_| IndexError::InvalidHeader)?;
        let size = u64::from_le_bytes(
            bytes[64..72]
                .try_into()
                .map_err(|_| IndexError::InvalidHeader)?,
        );
        let chunk_size = u64::from_le_bytes(
            bytes[72..80]
                .try_into()
                .map_err(|_| IndexError::InvalidHeader)?,
        );

        let body = &bytes[FIXED_INDEX_HEADER_LEN..];
        if body.len() % 32 != 0 {
            return Err(IndexError::InvalidHeader);
        }

        let digests = body
            .chunks_exact(32)
            .map(|chunk| chunk.try_into().expect("chunk size"))
            .collect::<Vec<_>>();

        let index = Self {
            uuid,
            ctime,
            size,
            chunk_size,
            digests,
        };

        if index.checksum() != checksum {
            return Err(IndexError::ChecksumMismatch);
        }

        Ok(index)
    }
}

impl DynamicIndex {
    #[must_use]
    pub fn new(size: u64, entries: Vec<DynamicIndexEntry>) -> Self {
        Self {
            uuid: Uuid::new_v4(),
            ctime: now_secs(),
            size,
            entries: normalize_entries(size, entries),
        }
    }

    #[must_use]
    pub fn checksum(&self) -> ChunkDigest {
        checksum_bytes(self.entries.iter().map(|entry| {
            let mut buf = Vec::with_capacity(40);
            buf.extend_from_slice(&entry.offset.to_le_bytes());
            buf.extend_from_slice(&entry.digest);
            buf
        }))
    }

    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(DYNAMIC_INDEX_HEADER_LEN + self.entries.len() * 40);
        out.extend_from_slice(&DYNAMIC_SIZED_CHUNK_INDEX_1_0);
        out.extend_from_slice(self.uuid.as_bytes());
        out.extend_from_slice(&self.ctime.to_le_bytes());
        out.extend_from_slice(&self.checksum());
        out.resize(DYNAMIC_INDEX_HEADER_LEN, 0);
        for entry in &self.entries {
            out.extend_from_slice(&entry.offset.to_le_bytes());
            out.extend_from_slice(&entry.digest);
        }
        out
    }

    /// Parse a dynamic PBS index from bytes.
    ///
    /// # Errors
    ///
    /// Returns [`IndexError`] when the header is malformed, uses an unexpected magic, or the checksum does not match.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, IndexError> {
        if bytes.len() < DYNAMIC_INDEX_HEADER_LEN {
            return Err(IndexError::InvalidHeader);
        }
        if bytes[..8] != DYNAMIC_SIZED_CHUNK_INDEX_1_0 {
            return Err(IndexError::UnsupportedMagic);
        }

        let uuid = Uuid::from_slice(&bytes[8..24]).map_err(|_| IndexError::InvalidHeader)?;
        let ctime = i64::from_le_bytes(
            bytes[24..32]
                .try_into()
                .map_err(|_| IndexError::InvalidHeader)?,
        );
        let checksum: ChunkDigest = bytes[32..64]
            .try_into()
            .map_err(|_| IndexError::InvalidHeader)?;

        let body = &bytes[DYNAMIC_INDEX_HEADER_LEN..];
        if body.len() % 40 != 0 {
            return Err(IndexError::InvalidHeader);
        }

        let entries = body
            .chunks_exact(40)
            .map(|chunk| DynamicIndexEntry {
                offset: u64::from_le_bytes(chunk[..8].try_into().expect("offset")),
                digest: chunk[8..40].try_into().expect("digest"),
            })
            .collect::<Vec<_>>();
        let size = entries.last().map(|entry| entry.offset).unwrap_or(0);
        let index = Self {
            uuid,
            ctime,
            size,
            entries,
        };

        if index.checksum() != checksum {
            return Err(IndexError::ChecksumMismatch);
        }

        Ok(index)
    }
}

fn normalize_entries(size: u64, entries: Vec<DynamicIndexEntry>) -> Vec<DynamicIndexEntry> {
    if entries.is_empty() || entries[0].offset != 0 {
        return entries;
    }

    let mut normalized = Vec::with_capacity(entries.len());
    for (index, entry) in entries.iter().enumerate() {
        let end_offset = entries
            .get(index + 1)
            .map(|next| next.offset)
            .unwrap_or(size);
        normalized.push(DynamicIndexEntry {
            offset: end_offset,
            digest: entry.digest,
        });
    }
    normalized
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::digest::chunk_digest_plain;

    #[test]
    fn fixed_index_roundtrip() {
        let index = FixedIndex::new(
            8,
            4,
            vec![chunk_digest_plain(b"aaaa"), chunk_digest_plain(b"bbbb")],
        );
        let encoded = index.to_bytes();
        let decoded = FixedIndex::from_bytes(&encoded).expect("decode");
        assert_eq!(decoded.size, 8);
        assert_eq!(decoded.chunk_size, 4);
        assert_eq!(decoded.digests.len(), 2);
    }

    #[test]
    fn dynamic_index_roundtrip_uses_end_offsets() {
        let index = DynamicIndex::new(
            8,
            vec![
                DynamicIndexEntry {
                    offset: 0,
                    digest: chunk_digest_plain(b"aaaa"),
                },
                DynamicIndexEntry {
                    offset: 4,
                    digest: chunk_digest_plain(b"bbbb"),
                },
            ],
        );
        let encoded = index.to_bytes();
        let decoded = DynamicIndex::from_bytes(&encoded).expect("decode");
        assert_eq!(decoded.size, 8);
        assert_eq!(decoded.entries[0].offset, 4);
        assert_eq!(decoded.entries[1].offset, 8);
    }

    #[test]
    fn preserves_already_normalized_entries() {
        let index = DynamicIndex::new(
            8,
            vec![
                DynamicIndexEntry {
                    offset: 4,
                    digest: chunk_digest_plain(b"aaaa"),
                },
                DynamicIndexEntry {
                    offset: 8,
                    digest: chunk_digest_plain(b"bbbb"),
                },
            ],
        );
        assert_eq!(index.entries[0].offset, 4);
        assert_eq!(index.entries[1].offset, 8);
    }
}
