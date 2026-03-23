#![cfg(test)]

use anyhow::{anyhow, Context, Result};
use bytes::Bytes;
use pbs_compat::digest::chunk_digest_plain;
use pbs_compat::writer::BlobUpload;
use pbs_compat::{
    live_test_guard, tls::parse_fingerprint, BlobCodec, BlobCompression, BlobEncryption, PbsAuth,
    PbsClient, PbsClientConfig, SnapshotId,
};
use std::env;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::runtime::Builder as TokioRuntimeBuilder;

fn write_config_from_env() -> Result<PbsClientConfig> {
    let host = env::var("PBS_WRITE_TEST_HOST").context("PBS_WRITE_TEST_HOST is required")?;
    let datastore = env::var("PBS_WRITE_TEST_DATASTORE").unwrap_or_else(|_| "testing".to_string());
    let fingerprint = parse_fingerprint(
        &env::var("PBS_WRITE_TEST_FINGERPRINT")
            .context("PBS_WRITE_TEST_FINGERPRINT is required")?,
    )?;
    let auth_identifier = env::var("PBS_WRITE_TEST_AUTH_IDENTIFIER")
        .context("PBS_WRITE_TEST_AUTH_IDENTIFIER is required")?;
    let auth_value =
        env::var("PBS_WRITE_TEST_AUTH_VALUE").context("PBS_WRITE_TEST_AUTH_VALUE is required")?;
    let namespace = env::var("PBS_WRITE_TEST_NAMESPACE").ok();

    Ok(PbsClientConfig {
        base_url: format!("https://{host}:8007"),
        datastore,
        namespace,
        auth: PbsAuth::ApiToken {
            auth_identifier,
            auth_value,
        },
        fingerprint_sha256: Some(fingerprint),
        timeout: Duration::from_secs(20),
        transfer_limits: None,
    })
}

fn write_snapshot_id() -> SnapshotId {
    let backup_id = env::var("PBS_WRITE_TEST_BACKUP_ID")
        .unwrap_or_else(|_| "pbsbackup-windows-write-smoke".to_string());
    let backup_time = env::var("PBS_WRITE_TEST_BACKUP_TIME")
        .ok()
        .and_then(|value| value.parse::<i64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|value| value.as_secs() as i64)
                .unwrap_or(0)
        });

    SnapshotId::new("host", backup_id, backup_time)
}

#[test]
#[ignore]
fn live_write_smoke_uploads_a_small_snapshot() -> Result<()> {
    live_test_guard()?;
    assert!(
        env::var("PBS_RUN_LIVE_WRITE").ok().as_deref() == Some("1"),
        "set PBS_RUN_LIVE_WRITE=1 for the write smoke lane"
    );

    let config = write_config_from_env()?;
    let snapshot = write_snapshot_id();
    let runtime = TokioRuntimeBuilder::new_current_thread()
        .enable_all()
        .build()
        .context("build tokio runtime")?;

    runtime.block_on(async move {
        let client = PbsClient::new(config)?;
        let mut session = client.start_backup(snapshot.clone()).await?;

        let record = session
            .upload_blob(BlobUpload {
                filename: "smoke.json.blob".to_string(),
                data: Bytes::from_static(br#"{"smoke":"pbsbackup-windows"}"#),
                codec: BlobCodec::new(BlobCompression::None, BlobEncryption::None),
                key: None,
            })
            .await?;
        let smoke_csum = chunk_digest_plain(br#"{"smoke":"pbsbackup-windows"}"#);
        let manifest = serde_json::to_vec(&serde_json::json!({
            "backup-type": snapshot.backup_type,
            "backup-id": snapshot.backup_id,
            "backup-time": snapshot.backup_time,
            "files": [
                {
                    "filename": record.filename,
                    "size": record.logical_size,
                    "csum": smoke_csum.iter().map(|byte| format!("{byte:02x}")).collect::<String>(),
                    "crypt-mode": "none",
                }
            ],
            "unprotected": {},
            "signature": null
        }))?;
        let manifest_record = session
            .upload_blob(BlobUpload {
                filename: "index.json.blob".to_string(),
                data: Bytes::from(manifest),
                codec: BlobCodec::new(BlobCompression::None, BlobEncryption::None),
                key: None,
            })
            .await?;
        let summary = session.finish().await?;

        assert_eq!(summary.snapshot.backup_type, snapshot.backup_type);
        assert_eq!(summary.snapshot.backup_id, snapshot.backup_id);
        assert_eq!(summary.snapshot.backup_time, snapshot.backup_time);
        assert!(summary
            .archives
            .iter()
            .any(|archive| archive.filename == "smoke.json.blob"));
        assert!(summary
            .archives
            .iter()
            .any(|archive| archive.filename == "index.json.blob"));
        assert_eq!(manifest_record.filename, "index.json.blob");
        Ok::<(), anyhow::Error>(())
    })?;

    Ok(())
}

#[test]
#[ignore]
fn live_write_smoke_requires_explicit_env() -> Result<()> {
    live_test_guard()?;
    match env::var("PBS_RUN_LIVE_WRITE").ok().as_deref() {
        Some("1") => Ok(()),
        _ => Err(anyhow!("PBS_RUN_LIVE_WRITE=1 is required")),
    }
}
