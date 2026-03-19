use crate::error::{PbsError, Result};
use crate::protocol::SnapshotId;
use crate::transport::{NetworkTransportFactory, TransportFactory};
use crate::writer::BackupSession;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransferLimits {
    pub upload_bytes_per_sec: Option<u64>,
    pub download_bytes_per_sec: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PbsAuth {
    ApiToken {
        token_id: String,
        token_secret: String,
    },
    None,
}

impl PbsAuth {
    pub fn authorization_header(&self) -> Option<String> {
        match self {
            Self::ApiToken {
                token_id,
                token_secret,
            } => Some(format!("PBSAPIToken {token_id}:{token_secret}")),
            Self::None => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PbsClientConfig {
    pub base_url: String,
    pub datastore: String,
    pub namespace: Option<String>,
    pub auth: PbsAuth,
    pub fingerprint_sha256: Option<[u8; 32]>,
    pub timeout: Duration,
    pub transfer_limits: Option<TransferLimits>,
}

pub struct PbsClient {
    config: PbsClientConfig,
    factory: Arc<dyn TransportFactory>,
}

impl PbsClient {
    pub fn new(config: PbsClientConfig) -> Result<Self> {
        if config.base_url.trim().is_empty() {
            return Err(PbsError::InvalidConfig("base_url must not be empty".into()));
        }
        if config.datastore.trim().is_empty() {
            return Err(PbsError::InvalidConfig(
                "datastore must not be empty".into(),
            ));
        }

        Ok(Self {
            config,
            factory: Arc::new(NetworkTransportFactory),
        })
    }

    #[cfg(test)]
    pub(crate) fn with_factory(
        config: PbsClientConfig,
        factory: Arc<dyn TransportFactory>,
    ) -> Result<Self> {
        let mut client = Self::new(config)?;
        client.factory = factory;
        Ok(client)
    }

    pub async fn start_backup(&self, snapshot: SnapshotId) -> Result<BackupSession> {
        let transport = self.factory.connect(&self.config, &snapshot).await?;
        Ok(BackupSession::new(snapshot, transport))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{SessionRequest, SessionResponse, SessionTransport, TransportFactory};
    use async_trait::async_trait;
    use bytes::Bytes;
    use std::sync::Arc;
    use tokio::runtime::Builder as TokioRuntimeBuilder;

    #[test]
    fn auth_header_formats_api_token() {
        let auth = PbsAuth::ApiToken {
            token_id: "root@pam!token".into(),
            token_secret: "secret".into(),
        };
        assert_eq!(
            auth.authorization_header().as_deref(),
            Some("PBSAPIToken root@pam!token:secret")
        );
    }

    struct FakeFactory;

    struct FakeTransport;

    #[async_trait]
    impl SessionTransport for FakeTransport {
        async fn request(&mut self, _request: SessionRequest) -> Result<SessionResponse> {
            Ok(SessionResponse {
                status: 200,
                body: Bytes::new(),
            })
        }
    }

    #[async_trait]
    impl TransportFactory for FakeFactory {
        async fn connect(
            &self,
            _config: &PbsClientConfig,
            _snapshot: &SnapshotId,
        ) -> Result<Box<dyn SessionTransport>> {
            Ok(Box::new(FakeTransport))
        }
    }

    #[test]
    fn client_can_inject_transport_factory_for_tests() {
        let runtime = TokioRuntimeBuilder::new_current_thread()
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async {
            let client = PbsClient::with_factory(
                PbsClientConfig {
                    base_url: "https://pbs.example.local:8007".into(),
                    datastore: "windows".into(),
                    namespace: None,
                    auth: PbsAuth::None,
                    fingerprint_sha256: Some([7u8; 32]),
                    timeout: Duration::from_secs(5),
                    transfer_limits: None,
                },
                Arc::new(FakeFactory),
            )
            .expect("client");
            let session = client
                .start_backup(SnapshotId::new("host", "demo", 1))
                .await
                .expect("session");
            let summary = session.finish().await.expect("finish");
            assert_eq!(summary.snapshot.backup_type, "host");
            assert_eq!(summary.snapshot.backup_id, "demo");
        });
    }
}
