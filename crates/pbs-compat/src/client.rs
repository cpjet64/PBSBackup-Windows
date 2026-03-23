use crate::config::PbsClientConfig;
use crate::error::{PbsError, Result};
use crate::protocol::SnapshotId;
use crate::transport::{NetworkTransportFactory, TransportFactory};
use crate::writer::BackupSession;
use std::sync::Arc;

pub struct PbsClient {
    config: PbsClientConfig,
    factory: Arc<dyn TransportFactory>,
}

impl PbsClient {
    #[must_use]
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
    use crate::config::PbsAuth;
    use crate::transport::{SessionRequest, SessionResponse, SessionTransport, TransportFactory};
    use async_trait::async_trait;
    use bytes::Bytes;
    use std::sync::Arc;
    use std::time::Duration;
    use tokio::runtime::Builder as TokioRuntimeBuilder;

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
