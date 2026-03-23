use aes_gcm::aead::{AeadInPlace, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce, Tag};
use crc32fast::Hasher as Crc32;
use rand::{rngs::OsRng, RngCore};
use crate::error::PbsError;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub const UNCOMPRESSED_BLOB_MAGIC_1_0: [u8; 8] = [66, 171, 56, 7, 190, 131, 112, 161];
pub const COMPRESSED_BLOB_MAGIC_1_0: [u8; 8] = [49, 185, 88, 66, 111, 182, 163, 127];
pub const ENCRYPTED_BLOB_MAGIC_1_0: [u8; 8] = [123, 103, 133, 190, 34, 45, 76, 240];
pub const ENCR_COMPR_BLOB_MAGIC_1_0: [u8; 8] = [230, 89, 27, 191, 11, 191, 216, 11];

const DATA_BLOB_HEADER_LEN: usize = 12;
const IV_LEN: usize = 16;
const TAG_LEN: usize = 16;

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum BlobCompression {
    None,
    Zstd,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum BlobEncryption {
    None,
    Aes256Gcm,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum BlobKind {
    Raw,
    Compressed,
    RawEncrypted,
    CompressedEncrypted,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Blob {
    pub kind: BlobKind,
    pub crc32: u32,
    pub iv: Option<[u8; IV_LEN]>,
    pub tag: Option<[u8; TAG_LEN]>,
    pub payload: Vec<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct BlobCodec {
    pub compression: BlobCompression,
    pub encryption: BlobEncryption,
}

#[derive(Debug, Error)]
pub enum BlobError {
    #[error("unsupported blob magic")]
    UnsupportedMagic,
    #[error("blob is truncated")]
    Truncated,
    #[error("crc32 mismatch")]
    CrcMismatch,
    #[error("missing encryption key")]
    MissingKey,
    #[error("invalid key length")]
    InvalidKeyLength,
    #[error("encryption failure")]
    Encrypt,
    #[error("decryption failure")]
    Decrypt,
    #[error("compression failure")]
    Compression,
}

impl From<BlobError> for PbsError {
    fn from(err: BlobError) -> Self {
        Self::Blob(err.to_string())
    }
}

impl BlobCodec {
    #[must_use]
    pub fn new(compression: BlobCompression, encryption: BlobEncryption) -> Self {
        Self {
            compression,
            encryption,
        }
    }

    /// Encode raw bytes into a PBS blob.
    ///
    /// # Errors
    ///
    /// Returns [`BlobError`] when compression, encryption, or key validation fails.
    pub fn encode(&self, data: &[u8], key: Option<&[u8]>) -> Result<Blob, BlobError> {
        let mut payload = match self.compression {
            BlobCompression::None => data.to_vec(),
            BlobCompression::Zstd => {
                zstd::stream::encode_all(data, 0).map_err(|_| BlobError::Compression)?
            }
        };

        let (kind, iv, tag) = match self.encryption {
            BlobEncryption::None => (
                match self.compression {
                    BlobCompression::None => BlobKind::Raw,
                    BlobCompression::Zstd => BlobKind::Compressed,
                },
                None,
                None,
            ),
            BlobEncryption::Aes256Gcm => {
                let key = key.ok_or(BlobError::MissingKey)?;
                let key: &[u8; 32] = key.try_into().map_err(|_| BlobError::InvalidKeyLength)?;
                let cipher =
                    Aes256Gcm::new_from_slice(key).map_err(|_| BlobError::InvalidKeyLength)?;
                let mut iv_bytes = [0u8; IV_LEN];
                OsRng.fill_bytes(&mut iv_bytes);
                let nonce = Nonce::from_slice(&iv_bytes[..12]);
                let tag = cipher
                    .encrypt_in_place_detached(nonce, b"", &mut payload)
                    .map_err(|_| BlobError::Encrypt)?;
                let mut tag_bytes = [0u8; TAG_LEN];
                tag_bytes.copy_from_slice(tag.as_slice());
                (
                    match self.compression {
                        BlobCompression::None => BlobKind::RawEncrypted,
                        BlobCompression::Zstd => BlobKind::CompressedEncrypted,
                    },
                    Some(iv_bytes),
                    Some(tag_bytes),
                )
            }
        };

        let mut crc = Crc32::new();
        crc.update(&payload);

        Ok(Blob {
            kind,
            crc32: crc.finalize(),
            iv,
            tag,
            payload,
        })
    }

    /// Decode a PBS blob back into plaintext bytes.
    ///
    /// # Errors
    ///
    /// Returns [`BlobError`] when checksum validation, decryption, or decompression fails.
    pub fn decode(&self, blob: &Blob, key: Option<&[u8]>) -> Result<Vec<u8>, BlobError> {
        let mut crc = Crc32::new();
        crc.update(&blob.payload);
        if crc.finalize() != blob.crc32 {
            return Err(BlobError::CrcMismatch);
        }

        let mut data = blob.payload.clone();
        match blob.kind {
            BlobKind::Raw => {}
            BlobKind::Compressed => {
                data = zstd::stream::decode_all(data.as_slice())
                    .map_err(|_| BlobError::Compression)?;
            }
            BlobKind::RawEncrypted | BlobKind::CompressedEncrypted => {
                let key = key.ok_or(BlobError::MissingKey)?;
                let key: &[u8; 32] = key.try_into().map_err(|_| BlobError::InvalidKeyLength)?;
                let cipher =
                    Aes256Gcm::new_from_slice(key).map_err(|_| BlobError::InvalidKeyLength)?;
                let iv = blob.iv.ok_or(BlobError::Decrypt)?;
                let tag = blob.tag.ok_or(BlobError::Decrypt)?;
                let nonce = Nonce::from_slice(&iv[..12]);
                let tag = Tag::from_slice(&tag);
                cipher
                    .decrypt_in_place_detached(nonce, b"", &mut data, tag)
                    .map_err(|_| BlobError::Decrypt)?;
                if matches!(blob.kind, BlobKind::CompressedEncrypted) {
                    data = zstd::stream::decode_all(data.as_slice())
                        .map_err(|_| BlobError::Compression)?;
                }
            }
        }

        Ok(data)
    }
}

impl Blob {
    #[must_use]
    pub fn magic(&self) -> &'static [u8; 8] {
        match self.kind {
            BlobKind::Raw => &UNCOMPRESSED_BLOB_MAGIC_1_0,
            BlobKind::Compressed => &COMPRESSED_BLOB_MAGIC_1_0,
            BlobKind::RawEncrypted => &ENCRYPTED_BLOB_MAGIC_1_0,
            BlobKind::CompressedEncrypted => &ENCR_COMPR_BLOB_MAGIC_1_0,
        }
    }

    #[must_use]
    pub fn header_size(&self) -> usize {
        match self.kind {
            BlobKind::Raw | BlobKind::Compressed => DATA_BLOB_HEADER_LEN,
            BlobKind::RawEncrypted | BlobKind::CompressedEncrypted => {
                DATA_BLOB_HEADER_LEN + IV_LEN + TAG_LEN
            }
        }
    }

    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.header_size() + self.payload.len());
        out.extend_from_slice(self.magic());
        out.extend_from_slice(&self.crc32.to_le_bytes());
        if let Some(iv) = self.iv {
            out.extend_from_slice(&iv);
        }
        if let Some(tag) = self.tag {
            out.extend_from_slice(&tag);
        }
        out.extend_from_slice(&self.payload);
        out
    }

    /// Parse a PBS blob from its on-disk byte representation.
    ///
    /// # Errors
    ///
    /// Returns [`BlobError`] when the payload is truncated or uses an unknown magic value.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, BlobError> {
        if bytes.len() < DATA_BLOB_HEADER_LEN {
            return Err(BlobError::Truncated);
        }

        let magic: [u8; 8] = bytes[..8].try_into().map_err(|_| BlobError::Truncated)?;
        let crc32 = u32::from_le_bytes(bytes[8..12].try_into().map_err(|_| BlobError::Truncated)?);

        let kind = match magic {
            UNCOMPRESSED_BLOB_MAGIC_1_0 => BlobKind::Raw,
            COMPRESSED_BLOB_MAGIC_1_0 => BlobKind::Compressed,
            ENCRYPTED_BLOB_MAGIC_1_0 => BlobKind::RawEncrypted,
            ENCR_COMPR_BLOB_MAGIC_1_0 => BlobKind::CompressedEncrypted,
            _ => return Err(BlobError::UnsupportedMagic),
        };

        let mut offset = DATA_BLOB_HEADER_LEN;
        let (iv, tag) = if matches!(kind, BlobKind::RawEncrypted | BlobKind::CompressedEncrypted) {
            if bytes.len() < offset + IV_LEN + TAG_LEN {
                return Err(BlobError::Truncated);
            }
            let iv: [u8; IV_LEN] = bytes[offset..offset + IV_LEN]
                .try_into()
                .map_err(|_| BlobError::Truncated)?;
            offset += IV_LEN;
            let tag: [u8; TAG_LEN] = bytes[offset..offset + TAG_LEN]
                .try_into()
                .map_err(|_| BlobError::Truncated)?;
            offset += TAG_LEN;
            (Some(iv), Some(tag))
        } else {
            (None, None)
        };

        Ok(Self {
            kind,
            crc32,
            iv,
            tag,
            payload: bytes[offset..].to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_plain_zstd() {
        let codec = BlobCodec::new(BlobCompression::Zstd, BlobEncryption::None);
        let blob = codec.encode(b"hello world", None).expect("encode");
        let raw = codec.decode(&blob, None).expect("decode");
        assert_eq!(raw, b"hello world");
        let parsed = Blob::from_bytes(&blob.to_bytes()).expect("parse");
        assert_eq!(parsed.kind, BlobKind::Compressed);
        assert_eq!(parsed.magic(), &COMPRESSED_BLOB_MAGIC_1_0);
    }

    #[test]
    fn roundtrip_encrypted() {
        let codec = BlobCodec::new(BlobCompression::None, BlobEncryption::Aes256Gcm);
        let key = [7u8; 32];
        let blob = codec.encode(b"secret payload", Some(&key)).expect("encode");
        let raw = codec.decode(&blob, Some(&key)).expect("decode");
        assert_eq!(raw, b"secret payload");
        let parsed = Blob::from_bytes(&blob.to_bytes()).expect("parse");
        assert_eq!(parsed.kind, BlobKind::RawEncrypted);
        assert_eq!(parsed.iv.expect("iv").len(), IV_LEN);
        assert_eq!(parsed.magic(), &ENCRYPTED_BLOB_MAGIC_1_0);
    }

    #[test]
    fn detects_crc_mismatch() {
        let codec = BlobCodec::new(BlobCompression::None, BlobEncryption::None);
        let mut blob = codec.encode(b"payload", None).expect("encode");
        blob.payload[0] ^= 0xff;
        assert!(matches!(
            codec.decode(&blob, None),
            Err(BlobError::CrcMismatch)
        ));
    }
}
