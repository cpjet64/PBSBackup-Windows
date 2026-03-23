use crate::blob::BlobCodec;
use crate::digest::{chunk_digest_encrypted, chunk_digest_plain, ChunkDigest};
use crate::error::{PbsError, Result};
use crate::index::{DynamicIndex, DynamicIndexEntry, FixedIndex};
use crate::protocol::{
    blob_endpoint, dynamic_chunk_endpoint, dynamic_close_endpoint, dynamic_index_endpoint,
    finish_endpoint, fixed_chunk_endpoint, fixed_close_endpoint, fixed_index_endpoint,
    validate_suffix, BackupObjectType, SnapshotId,
};
use crate::transport::{SessionRequest, SessionResponse, SessionTransport};
use crate::ArchiveRecord;
use bytes::Bytes;
use http::Method;
use std::sync::{Arc, Mutex};
use tokio::sync::Mutex as AsyncMutex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobUpload {
    pub filename: String,
    pub data: Bytes,
    pub codec: BlobCodec,
    pub key: Option<[u8; 32]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedIndexSpec {
    pub filename: String,
    pub image_size: u64,
    pub chunk_size: u64,
    pub codec: BlobCodec,
    pub key: Option<[u8; 32]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicIndexSpec {
    pub filename: String,
    pub size: u64,
    pub codec: BlobCodec,
    pub key: Option<[u8; 32]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkWriteResult {
    pub digest: ChunkDigest,
    pub logical_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupSummary {
    pub snapshot: SnapshotId,
    pub archives: Vec<ArchiveRecord>,
}

enum ArchiveWriterState {
    Fixed { digests: Vec<ChunkDigest> },
    Dynamic { entries: Vec<DynamicIndexEntry> },
}

#[derive(Clone)]
struct ArchiveWriterCore {
    transport: Arc<AsyncMutex<Box<dyn SessionTransport>>>,
    archives: Arc<Mutex<Vec<ArchiveRecord>>>,
}

pub struct BackupSession {
    snapshot: SnapshotId,
    core: ArchiveWriterCore,
}

pub struct FixedIndexWriter {
    core: ArchiveWriterCore,
    spec: FixedIndexSpec,
    writer_id: u64,
    state: ArchiveWriterState,
}

pub struct DynamicIndexWriter {
    core: ArchiveWriterCore,
    spec: DynamicIndexSpec,
    writer_id: u64,
    state: ArchiveWriterState,
}

impl BackupSession {
    pub(crate) fn new(snapshot: SnapshotId, transport: Box<dyn SessionTransport>) -> Self {
        Self {
            snapshot,
            core: ArchiveWriterCore {
                transport: Arc::new(AsyncMutex::new(transport)),
                archives: Arc::new(Mutex::new(Vec::new())),
            },
        }
    }

    pub async fn upload_blob(&mut self, upload: BlobUpload) -> Result<ArchiveRecord> {
        validate_suffix(&upload.filename, ".blob")?;
        let encoded = upload
            .codec
            .encode(&upload.data, upload.key.as_ref().map(|key| key.as_slice()))?
            .to_bytes();
        let response = self
            .request(SessionRequest {
                method: Method::POST,
                path: blob_endpoint().into(),
                query: vec![
                    ("file-name".into(), upload.filename.clone()),
                    ("encoded-size".into(), encoded.len().to_string()),
                ],
                content_type: Some("application/octet-stream".into()),
                body: Bytes::from(encoded),
            })
            .await?;
        expect_success(response)?;

        let record = ArchiveRecord {
            filename: upload.filename,
            object_type: BackupObjectType::Metadata,
            logical_size: upload.data.len() as u64,
        };
        self.core.register_archive(record.clone())?;
        Ok(record)
    }

    pub async fn open_fixed_index(&mut self, spec: FixedIndexSpec) -> Result<FixedIndexWriter> {
        validate_suffix(&spec.filename, ".fidx")?;
        let response = self
            .request(SessionRequest {
                method: Method::POST,
                path: fixed_index_endpoint().into(),
                query: vec![
                    ("archive-name".into(), spec.filename.clone()),
                    ("size".into(), spec.image_size.to_string()),
                    ("chunk-size".into(), spec.chunk_size.to_string()),
                ],
                content_type: None,
                body: Bytes::new(),
            })
            .await?;
        let writer_id = parse_writer_id(expect_success(response)?)?;
        Ok(FixedIndexWriter {
            core: self.core.clone(),
            spec,
            writer_id,
            state: ArchiveWriterState::new_fixed(),
        })
    }

    pub async fn open_dynamic_index(
        &mut self,
        spec: DynamicIndexSpec,
    ) -> Result<DynamicIndexWriter> {
        validate_suffix(&spec.filename, ".didx")?;
        let response = self
            .request(SessionRequest {
                method: Method::POST,
                path: dynamic_index_endpoint().into(),
                query: vec![("archive-name".into(), spec.filename.clone())],
                content_type: None,
                body: Bytes::new(),
            })
            .await?;
        let writer_id = parse_writer_id(expect_success(response)?)?;
        Ok(DynamicIndexWriter {
            core: self.core.clone(),
            spec,
            writer_id,
            state: ArchiveWriterState::new_dynamic(),
        })
    }

    pub async fn finish(self) -> Result<BackupSummary> {
        let response = self
            .request(SessionRequest {
                method: Method::POST,
                path: finish_endpoint().into(),
                query: Vec::new(),
                content_type: None,
                body: Bytes::new(),
            })
            .await?;
        expect_success(response)?;

        Ok(BackupSummary {
            snapshot: self.snapshot,
            archives: self
                .core
                .archives
                .lock()
                .map_err(|_| PbsError::Protocol("archives lock poisoned".into()))?
                .clone(),
        })
    }

    /// Drop the local session handle. PBS does not currently expose a separate remote abort RPC.
    pub async fn abort(self) -> Result<()> {
        Ok(())
    }

    async fn request(&self, request: SessionRequest) -> Result<SessionResponse> {
        self.core.request(request).await
    }
}

impl ArchiveWriterCore {
    async fn request(&self, request: SessionRequest) -> Result<SessionResponse> {
        self.transport.lock().await.request(request).await
    }

    fn register_archive(&self, record: ArchiveRecord) -> Result<()> {
        self.archives
            .lock()
            .map_err(|_| PbsError::Protocol("archives lock poisoned".into()))?
            .push(record);
        Ok(())
    }
}

impl ArchiveWriterState {
    fn new_fixed() -> Self {
        Self::Fixed {
            digests: Vec::new(),
        }
    }

    fn new_dynamic() -> Self {
        Self::Dynamic {
            entries: Vec::new(),
        }
    }

    fn push_digest(&mut self, digest: ChunkDigest) {
        match self {
            Self::Fixed { digests } => digests.push(digest),
            Self::Dynamic { .. } => {}
        }
    }

    fn push_dynamic_entry(&mut self, offset: u64, digest: ChunkDigest) {
        match self {
            Self::Fixed { .. } => {}
            Self::Dynamic { entries } => entries.push(DynamicIndexEntry { offset, digest }),
        }
    }

    fn finish_fixed(self, image_size: u64, chunk_size: u64) -> FixedIndex {
        match self {
            Self::Fixed { digests } => FixedIndex::new(image_size, chunk_size, digests),
            Self::Dynamic { .. } => unreachable!("fixed writer used with dynamic state"),
        }
    }

    fn finish_dynamic(self, size: u64) -> DynamicIndex {
        match self {
            Self::Dynamic { entries } => DynamicIndex::new(size, entries),
            Self::Fixed { .. } => unreachable!("dynamic writer used with fixed state"),
        }
    }

    fn last_dynamic_offset(&self) -> u64 {
        match self {
            Self::Fixed { .. } => 0,
            Self::Dynamic { entries } => entries.last().map(|entry| entry.offset).unwrap_or(0),
        }
    }
}

impl FixedIndexWriter {
    pub async fn write_chunk(&mut self, plaintext: Bytes) -> Result<ChunkWriteResult> {
        let digest = match self.spec.key {
            Some(key) => chunk_digest_encrypted(&plaintext, &key),
            None => chunk_digest_plain(&plaintext),
        };
        let encoded = self
            .spec
            .codec
            .encode(&plaintext, self.spec.key.as_ref().map(|key| key.as_slice()))?
            .to_bytes();
        let response = self
            .request(SessionRequest {
                method: Method::POST,
                path: fixed_chunk_endpoint().into(),
                query: vec![
                    ("wid".into(), self.writer_id.to_string()),
                    ("digest".into(), hex_digest(&digest)),
                ],
                content_type: Some("application/octet-stream".into()),
                body: Bytes::from(encoded),
            })
            .await?;
        expect_success(response)?;
        self.append_known_chunk(digest, plaintext.len()).await?;
        Ok(ChunkWriteResult {
            digest,
            logical_bytes: plaintext.len(),
        })
    }

    pub async fn append_known_chunk(
        &mut self,
        digest: ChunkDigest,
        _logical_bytes: usize,
    ) -> Result<()> {
        let response = self
            .request(SessionRequest {
                method: Method::PUT,
                path: fixed_index_endpoint().into(),
                query: vec![
                    ("wid".into(), self.writer_id.to_string()),
                    ("digest".into(), hex_digest(&digest)),
                ],
                content_type: None,
                body: Bytes::new(),
            })
            .await?;
        expect_success(response)?;
        self.state.push_digest(digest);
        Ok(())
    }

    pub async fn close(self) -> Result<FixedIndex> {
        let response = self
            .request(SessionRequest {
                method: Method::POST,
                path: fixed_close_endpoint().into(),
                query: vec![("wid".into(), self.writer_id.to_string())],
                content_type: None,
                body: Bytes::new(),
            })
            .await?;
        expect_success(response)?;

        let index = self
            .state
            .finish_fixed(self.spec.image_size, self.spec.chunk_size);
        self.core.register_archive(ArchiveRecord {
            filename: self.spec.filename,
            object_type: BackupObjectType::Image,
            logical_size: index.size,
        })?;
        Ok(index)
    }

    async fn request(&self, request: SessionRequest) -> Result<SessionResponse> {
        self.core.request(request).await
    }
}

impl DynamicIndexWriter {
    pub async fn write_chunk(&mut self, plaintext: Bytes) -> Result<ChunkWriteResult> {
        let digest = match self.spec.key {
            Some(key) => chunk_digest_encrypted(&plaintext, &key),
            None => chunk_digest_plain(&plaintext),
        };
        let encoded = self
            .spec
            .codec
            .encode(&plaintext, self.spec.key.as_ref().map(|key| key.as_slice()))?
            .to_bytes();
        let response = self
            .request(SessionRequest {
                method: Method::POST,
                path: dynamic_chunk_endpoint().into(),
                query: vec![
                    ("wid".into(), self.writer_id.to_string()),
                    ("digest".into(), hex_digest(&digest)),
                ],
                content_type: Some("application/octet-stream".into()),
                body: Bytes::from(encoded),
            })
            .await?;
        expect_success(response)?;

        let end_offset = self
            .state
            .last_dynamic_offset()
            .saturating_add(plaintext.len() as u64);
        self.append_known_chunk(end_offset, digest).await?;
        Ok(ChunkWriteResult {
            digest,
            logical_bytes: plaintext.len(),
        })
    }

    pub async fn append_known_chunk(&mut self, end_offset: u64, digest: ChunkDigest) -> Result<()> {
        let response = self
            .request(SessionRequest {
                method: Method::PUT,
                path: dynamic_index_endpoint().into(),
                query: vec![
                    ("wid".into(), self.writer_id.to_string()),
                    ("offset".into(), end_offset.to_string()),
                    ("digest".into(), hex_digest(&digest)),
                ],
                content_type: None,
                body: Bytes::new(),
            })
            .await?;
        expect_success(response)?;
        self.state.push_dynamic_entry(end_offset, digest);
        Ok(())
    }

    pub async fn close(self) -> Result<DynamicIndex> {
        let response = self
            .request(SessionRequest {
                method: Method::POST,
                path: dynamic_close_endpoint().into(),
                query: vec![("wid".into(), self.writer_id.to_string())],
                content_type: None,
                body: Bytes::new(),
            })
            .await?;
        expect_success(response)?;

        let index = self.state.finish_dynamic(self.spec.size);
        self.core.register_archive(ArchiveRecord {
            filename: self.spec.filename,
            object_type: BackupObjectType::FileArchive,
            logical_size: index.size,
        })?;
        Ok(index)
    }

    async fn request(&self, request: SessionRequest) -> Result<SessionResponse> {
        self.core.request(request).await
    }
}

fn expect_success(response: SessionResponse) -> Result<Bytes> {
    if (200..300).contains(&response.status) {
        Ok(response.body)
    } else {
        Err(PbsError::Http {
            status: response.status,
            body: String::from_utf8_lossy(&response.body).trim().to_string(),
        })
    }
}

fn parse_writer_id(body: Bytes) -> Result<u64> {
    if body.is_empty() {
        return Ok(0);
    }

    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&body) {
        if let Some(id) = value
            .get("data")
            .and_then(|entry| entry.as_u64())
            .or_else(|| value.as_u64())
        {
            return Ok(id);
        }
    }

    let text = String::from_utf8_lossy(&body);
    text.trim()
        .parse::<u64>()
        .map_err(|_| PbsError::Protocol(format!("unable to parse writer id from `{text}`")))
}

fn hex_digest(digest: &ChunkDigest) -> String {
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blob::{BlobCompression, BlobEncryption};
    use crate::transport::{SessionResponse, SessionTransport};
    use async_trait::async_trait;
    use std::sync::{Arc, Mutex};
    use tokio::runtime::Builder as TokioRuntimeBuilder;

    #[derive(Clone, Default)]
    struct FakeTransport {
        requests: Arc<Mutex<Vec<SessionRequest>>>,
        responses: Arc<Mutex<Vec<SessionResponse>>>,
    }

    impl FakeTransport {
        fn new(responses: Vec<SessionResponse>) -> Self {
            Self {
                requests: Arc::new(Mutex::new(Vec::new())),
                responses: Arc::new(Mutex::new(responses.into_iter().rev().collect())),
            }
        }
    }

    #[async_trait]
    impl SessionTransport for FakeTransport {
        async fn request(&mut self, request: SessionRequest) -> Result<SessionResponse> {
            self.requests.lock().expect("requests").push(request);
            self.responses
                .lock()
                .expect("responses")
                .pop()
                .ok_or_else(|| PbsError::Transport("missing fake response".into()))
        }
    }

    #[test]
    fn upload_blob_encodes_payload_and_records_archive() {
        let runtime = TokioRuntimeBuilder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");

        runtime.block_on(async {
            let transport = FakeTransport::new(vec![SessionResponse {
                status: 200,
                body: Bytes::new(),
            }]);
            let requests = Arc::clone(&transport.requests);
            let mut session =
                BackupSession::new(SnapshotId::new("host", "test", 1), Box::new(transport));
            let record = session
                .upload_blob(BlobUpload {
                    filename: "machine.json.blob".into(),
                    data: Bytes::from_static(br#"{"machine":"test"}"#),
                    codec: BlobCodec::new(BlobCompression::Zstd, BlobEncryption::None),
                    key: None,
                })
                .await
                .expect("blob upload");

            assert_eq!(record.filename, "machine.json.blob");
            let sent = requests.lock().expect("requests");
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0].path, "blob");
        });
    }

    #[test]
    fn fixed_writer_builds_index_from_uploaded_chunks() {
        let runtime = TokioRuntimeBuilder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");

        runtime.block_on(async {
            let transport = FakeTransport::new(vec![
                SessionResponse {
                    status: 200,
                    body: Bytes::from_static(b"7"),
                },
                SessionResponse {
                    status: 200,
                    body: Bytes::new(),
                },
                SessionResponse {
                    status: 200,
                    body: Bytes::new(),
                },
                SessionResponse {
                    status: 200,
                    body: Bytes::new(),
                },
            ]);
            let mut session =
                BackupSession::new(SnapshotId::new("host", "test", 1), Box::new(transport));
            let mut writer = session
                .open_fixed_index(FixedIndexSpec {
                    filename: "volumes/c.img.fidx".into(),
                    image_size: 4,
                    chunk_size: 4,
                    codec: BlobCodec::new(BlobCompression::None, BlobEncryption::None),
                    key: None,
                })
                .await
                .expect("open fixed");
            writer
                .write_chunk(Bytes::from_static(b"abcd"))
                .await
                .expect("write chunk");
            let index = writer.close().await.expect("close");
            assert_eq!(index.size, 4);
            assert_eq!(index.chunk_size, 4);
            assert_eq!(index.digests.len(), 1);
        });
    }

    #[test]
    fn dynamic_writer_tracks_end_offsets() {
        let runtime = TokioRuntimeBuilder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");

        runtime.block_on(async {
            let transport = FakeTransport::new(vec![
                SessionResponse {
                    status: 200,
                    body: Bytes::from_static(b"{\"data\":11}"),
                },
                SessionResponse {
                    status: 200,
                    body: Bytes::new(),
                },
                SessionResponse {
                    status: 200,
                    body: Bytes::new(),
                },
                SessionResponse {
                    status: 200,
                    body: Bytes::new(),
                },
                SessionResponse {
                    status: 200,
                    body: Bytes::new(),
                },
                SessionResponse {
                    status: 200,
                    body: Bytes::new(),
                },
            ]);

            let mut session =
                BackupSession::new(SnapshotId::new("host", "test", 1), Box::new(transport));
            let mut writer = session
                .open_dynamic_index(DynamicIndexSpec {
                    filename: "files/c.winar.didx".into(),
                    size: 7,
                    codec: BlobCodec::new(BlobCompression::None, BlobEncryption::None),
                    key: None,
                })
                .await
                .expect("open dynamic");
            writer
                .write_chunk(Bytes::from_static(b"abc"))
                .await
                .expect("chunk 1");
            writer
                .write_chunk(Bytes::from_static(b"defg"))
                .await
                .expect("chunk 2");
            let index = writer.close().await.expect("close");
            assert_eq!(index.size, 7);
            assert_eq!(index.entries[0].offset, 3);
            assert_eq!(index.entries[1].offset, 7);
        });
    }
}
