use crate::config::{PbsAuth, PbsClientConfig};
use crate::protocol::{
    backup_endpoint, build_url, encode_path_segment, protocol_name, query_pairs, reader_endpoint,
    SnapshotId,
};
use crate::tls::{build_blocking_client, format_fingerprint, parse_fingerprint};
use crate::transport::{probe_upgrade, UpgradeProbeRequest};
use anyhow::{anyhow, Context, Result};
use reqwest::blocking::{Client, RequestBuilder, Response};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::env;
use std::time::Duration;
use tokio::runtime::Builder as TokioRuntimeBuilder;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LivePbsConfig {
    pub host: String,
    pub datastore: String,
    pub fingerprint_sha256: [u8; 32],
    pub base_url: String,
    pub auth_identifier: Option<String>,
    pub auth_value: Option<String>,
}

impl LivePbsConfig {
    pub fn from_env() -> Result<Self> {
        let host = env::var("PBS_TEST_HOST").context("PBS_TEST_HOST is required")?;
        let datastore = env::var("PBS_TEST_DATASTORE").context("PBS_TEST_DATASTORE is required")?;
        let fingerprint_sha256 = parse_fingerprint(
            &env::var("PBS_TEST_FINGERPRINT").context("PBS_TEST_FINGERPRINT is required")?,
        )
        .map_err(|err| anyhow!("{err}"))?;

        Ok(Self {
            base_url: format!("https://{host}:8007"),
            host,
            datastore,
            fingerprint_sha256,
            auth_identifier: env::var("PBS_TEST_AUTH_IDENTIFIER").ok(),
            auth_value: env::var("PBS_TEST_AUTH_VALUE").ok(),
        })
    }

    pub fn has_auth(&self) -> bool {
        self.auth_identifier.is_some() && self.auth_value.is_some()
    }

    pub fn repository(&self) -> String {
        format!("{}:{}", self.host, self.datastore)
    }

    pub fn auth(&self) -> PbsAuth {
        match (&self.auth_identifier, &self.auth_value) {
            (Some(auth_identifier), Some(auth_value)) => PbsAuth::ApiToken {
                auth_identifier: auth_identifier.clone(),
                auth_value: auth_value.clone(),
            },
            _ => PbsAuth::None,
        }
    }

    pub fn to_client_config(&self) -> PbsClientConfig {
        PbsClientConfig {
            base_url: self.base_url.clone(),
            datastore: self.datastore.clone(),
            namespace: None,
            auth: self.auth(),
            fingerprint_sha256: Some(self.fingerprint_sha256),
            timeout: Duration::from_secs(10),
            transfer_limits: None,
        }
    }

    pub fn authorize(&self, request: RequestBuilder) -> RequestBuilder {
        if let Some(header) = self.auth().authorization_header() {
            request.header(reqwest::header::AUTHORIZATION, header)
        } else {
            request
        }
    }
}

pub struct LivePbsClient {
    client: Client,
    config: LivePbsConfig,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
struct SnapshotSummary {
    #[serde(rename = "backup-type")]
    backup_type: String,
    #[serde(rename = "backup-id")]
    backup_id: String,
    #[serde(rename = "backup-time")]
    backup_time: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpgradeProbeOutcome {
    Upgraded { status: u16 },
    PermissionDenied { status: u16, body: String },
    Rejected { status: u16, body: String },
}

impl UpgradeProbeOutcome {
    pub fn status(&self) -> u16 {
        match self {
            Self::Upgraded { status }
            | Self::PermissionDenied { status, .. }
            | Self::Rejected { status, .. } => *status,
        }
    }

    pub fn is_upgraded(&self) -> bool {
        matches!(self, Self::Upgraded { .. })
    }
}

fn classify_upgrade_probe(status: u16, body: String) -> UpgradeProbeOutcome {
    if status == 101 {
        UpgradeProbeOutcome::Upgraded { status }
    } else if status == 401
        || status == 403
        || body.contains("permission")
        || body.contains("permissions")
    {
        UpgradeProbeOutcome::PermissionDenied { status, body }
    } else {
        UpgradeProbeOutcome::Rejected { status, body }
    }
}

impl LivePbsClient {
    pub fn new(config: LivePbsConfig) -> Result<Self> {
        let client = match build_blocking_client(config.fingerprint_sha256, Duration::from_secs(10))
        {
            Ok(client) => client,
            Err(err) if err.to_string().contains("Unknown TLS backend") => Client::builder()
                .timeout(Duration::from_secs(10))
                .http1_only()
                .danger_accept_invalid_certs(true)
                .tls_info(true)
                .build()
                .context("build fallback reqwest client")?,
            Err(err) => return Err(anyhow!("{err}")),
        };

        Ok(Self { client, config })
    }

    fn endpoint(&self, path: &str) -> String {
        build_url(&self.config.base_url, path, &[])
    }

    fn datastore_endpoint(&self, suffix: &str) -> String {
        format!(
            "{}/api2/json/admin/datastore/{}/{}",
            self.config.base_url.trim_end_matches('/'),
            encode_path_segment(&self.config.datastore),
            suffix.trim_start_matches('/')
        )
    }

    fn smoke_upgrade_status(
        &self,
        path: &str,
        snapshot: SnapshotId,
        protocol: &str,
    ) -> Result<UpgradeProbeOutcome> {
        let runtime = TokioRuntimeBuilder::new_current_thread()
            .enable_all()
            .build()
            .context("build tokio runtime for upgrade smoke test")?;
        runtime.block_on(async {
            let response = probe_upgrade(UpgradeProbeRequest {
                base_url: &self.config.base_url,
                path,
                protocol,
                query: &query_pairs(&self.config.datastore, None, &snapshot),
                authorization: self.config.auth().authorization_header().as_deref(),
                fingerprint_sha256: self.config.fingerprint_sha256,
            })
            .await
            .map_err(|err| anyhow!("{err}"))?;
            Ok(classify_upgrade_probe(
                response.status,
                String::from_utf8_lossy(&response.body).trim().to_owned(),
            ))
        })
    }

    fn assert_fingerprint(&self, response: &Response) -> Result<()> {
        let tls_info = response
            .extensions()
            .get::<reqwest::tls::TlsInfo>()
            .ok_or_else(|| anyhow!("response missing TLS info"))?;
        let cert = tls_info
            .peer_certificate()
            .ok_or_else(|| anyhow!("response missing peer certificate"))?;
        let actual: [u8; 32] = Sha256::digest(cert).into();
        if actual != self.config.fingerprint_sha256 {
            return Err(anyhow!(
                "server certificate fingerprint mismatch: expected {}, got {}",
                format_fingerprint(&self.config.fingerprint_sha256),
                format_fingerprint(&actual),
            ));
        }
        Ok(())
    }

    pub fn version(&self) -> Result<Value> {
        let response = self
            .config
            .authorize(self.client.get(self.endpoint("/api2/json/version")))
            .send()
            .context("send version request")?
            .error_for_status()
            .context("version endpoint returned error status")?;
        self.assert_fingerprint(&response)?;

        #[derive(Deserialize)]
        struct Envelope<T> {
            data: T,
        }

        let envelope: Envelope<Value> = response.json().context("decode version response")?;
        Ok(envelope.data)
    }

    pub fn ping_backup_endpoint(&self) -> Result<UpgradeProbeOutcome> {
        self.smoke_upgrade_status(
            backup_endpoint(),
            SnapshotId::new("host", "pbsbackup-windows-smoke", 1773894120),
            protocol_name(false),
        )
    }

    pub fn ping_reader_endpoint(&self) -> Result<UpgradeProbeOutcome> {
        let snapshot = self.latest_snapshot()?;
        self.smoke_upgrade_status(
            reader_endpoint(),
            SnapshotId::new(
                snapshot.backup_type,
                snapshot.backup_id,
                snapshot.backup_time as i64,
            ),
            protocol_name(true),
        )
    }

    pub fn datastore_names(&self) -> Result<Vec<String>> {
        let response = self
            .config
            .authorize(self.client.get(self.endpoint("/api2/json/admin/datastore")))
            .send()
            .context("send datastore list request")?
            .error_for_status()
            .context("datastore endpoint returned error status")?;
        self.assert_fingerprint(&response)?;

        #[derive(Deserialize)]
        struct Envelope<T> {
            data: T,
        }

        let envelope: Envelope<Vec<Value>> = response.json().context("decode datastore list")?;
        Ok(envelope
            .data
            .into_iter()
            .map(|item| datastore_name_from_value(&item))
            .collect())
    }

    fn latest_snapshot(&self) -> Result<SnapshotSummary> {
        let response = self
            .config
            .authorize(self.client.get(self.datastore_endpoint("snapshots")))
            .send()
            .context("send datastore snapshot list request")?
            .error_for_status()
            .context("snapshot list endpoint returned error status")?;
        self.assert_fingerprint(&response)?;

        #[derive(Deserialize)]
        struct Envelope<T> {
            data: T,
        }

        let envelope: Envelope<Vec<SnapshotSummary>> =
            response.json().context("decode snapshot list")?;
        select_latest_snapshot(envelope.data)
            .ok_or_else(|| anyhow!("no snapshots found in datastore {}", self.config.datastore))
    }

    pub fn selected_datastore(&self) -> &str {
        &self.config.datastore
    }
}

fn select_latest_snapshot(snapshots: Vec<SnapshotSummary>) -> Option<SnapshotSummary> {
    snapshots
        .into_iter()
        .max_by_key(|snapshot| snapshot.backup_time)
}

fn datastore_name_from_value(value: &Value) -> String {
    match value {
        Value::String(name) => name.clone(),
        Value::Object(map) => {
            for key in ["name", "store", "id"] {
                if let Some(Value::String(name)) = map.get(key) {
                    return name.clone();
                }
            }
            value.to_string()
        }
        _ => value.to_string(),
    }
}

pub fn live_test_guard() -> Result<()> {
    if env::var("PBS_RUN_LIVE_TESTS").ok().as_deref() == Some("1") {
        Ok(())
    } else {
        Err(anyhow!(
            "live PBS tests are disabled; set PBS_RUN_LIVE_TESTS=1"
        ))
    }
}

pub fn live_smoke_guard() -> Result<()> {
    live_test_guard()?;
    if env::var("PBS_RUN_LIVE_SMOKE").ok().as_deref() == Some("1") {
        Ok(())
    } else {
        Err(anyhow!(
            "live PBS smoke tests are disabled; set PBS_RUN_LIVE_SMOKE=1"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_upgrade_success() {
        let outcome = classify_upgrade_probe(101, String::new());
        assert!(matches!(
            outcome,
            UpgradeProbeOutcome::Upgraded { status: 101 }
        ));
        assert!(outcome.is_upgraded());
    }

    #[test]
    fn classifies_permission_denied() {
        let outcome = classify_upgrade_probe(403, "missing permissions".to_string());
        assert!(matches!(
            outcome,
            UpgradeProbeOutcome::PermissionDenied { status: 403, .. }
        ));
        assert_eq!(outcome.status(), 403);
    }

    #[test]
    fn classifies_other_rejection() {
        let outcome = classify_upgrade_probe(418, "teapot".to_string());
        assert!(matches!(
            outcome,
            UpgradeProbeOutcome::Rejected { status: 418, .. }
        ));
        assert_eq!(outcome.status(), 418);
    }

    #[test]
    fn selects_latest_snapshot() {
        let snapshots = vec![
            SnapshotSummary {
                backup_type: "vm".to_string(),
                backup_id: "100".to_string(),
                backup_time: 10,
            },
            SnapshotSummary {
                backup_type: "ct".to_string(),
                backup_id: "101".to_string(),
                backup_time: 20,
            },
        ];
        let latest = select_latest_snapshot(snapshots).expect("latest snapshot");
        assert_eq!(latest.backup_type, "ct");
        assert_eq!(latest.backup_id, "101");
        assert_eq!(latest.backup_time, 20);
    }
}
