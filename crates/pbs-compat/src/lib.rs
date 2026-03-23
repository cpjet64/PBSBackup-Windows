//! PBS protocol, formats, and client helpers for the Windows agent workspace.

pub mod blob;
pub mod chunker;
pub mod config;
pub mod client;
pub mod digest;
pub mod error;
pub mod index;
pub mod live;
pub mod protocol;
pub mod tls;
pub mod transport;
pub mod writer;

use serde::{Deserialize, Serialize};

#[allow(unused_imports)]
pub use blob::{
    Blob, BlobCodec, BlobCompression, BlobEncryption, BlobError, BlobKind,
    COMPRESSED_BLOB_MAGIC_1_0, ENCRYPTED_BLOB_MAGIC_1_0, ENCR_COMPR_BLOB_MAGIC_1_0,
    UNCOMPRESSED_BLOB_MAGIC_1_0,
};
#[allow(unused_imports)]
pub use config::{PbsAuth, PbsClientConfig, TransferLimits};
#[allow(unused_imports)]
pub use client::PbsClient;
#[allow(unused_imports)]
pub use error::{PbsError, Result as PbsResult};
#[allow(unused_imports)]
pub use live::{
    live_smoke_guard, live_test_guard, LivePbsClient, LivePbsConfig, UpgradeProbeOutcome,
};
#[allow(unused_imports)]
pub use protocol::{BackupObjectType, SnapshotId};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveRecord {
    pub filename: String,
    pub object_type: BackupObjectType,
    pub logical_size: u64,
}
