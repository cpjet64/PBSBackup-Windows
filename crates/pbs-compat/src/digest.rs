use sha2::{Digest, Sha256};

pub type ChunkDigest = [u8; 32];

pub fn chunk_digest_plain(data: &[u8]) -> ChunkDigest {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finalize().into()
}

pub fn chunk_digest_encrypted(data: &[u8], key: &[u8; 32]) -> ChunkDigest {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.update(key);
    hasher.finalize().into()
}

pub fn checksum_bytes(chunks: impl IntoIterator<Item = Vec<u8>>) -> ChunkDigest {
    let mut hasher = Sha256::new();
    for chunk in chunks {
        hasher.update(chunk);
    }
    hasher.finalize().into()
}
