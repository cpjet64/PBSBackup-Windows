use crate::error::{PbsError, Result};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum BackupObjectType {
    Image,
    FileArchive,
    Metadata,
    BootMetadata,
    Log,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SnapshotId {
    pub backup_type: String,
    pub backup_id: String,
    pub backup_time: i64,
}

impl SnapshotId {
    pub fn new(
        backup_type: impl Into<String>,
        backup_id: impl Into<String>,
        backup_time: i64,
    ) -> Self {
        Self {
            backup_type: backup_type.into(),
            backup_id: backup_id.into(),
            backup_time,
        }
    }
}

pub fn backup_endpoint() -> &'static str {
    "/api2/json/backup"
}

pub fn reader_endpoint() -> &'static str {
    "/api2/json/reader"
}

pub fn blob_endpoint() -> &'static str {
    "blob"
}

pub fn fixed_index_endpoint() -> &'static str {
    "fixed_index"
}

pub fn fixed_chunk_endpoint() -> &'static str {
    "fixed_chunk"
}

pub fn fixed_close_endpoint() -> &'static str {
    "fixed_close"
}

pub fn dynamic_index_endpoint() -> &'static str {
    "dynamic_index"
}

pub fn dynamic_chunk_endpoint() -> &'static str {
    "dynamic_chunk"
}

pub fn dynamic_close_endpoint() -> &'static str {
    "dynamic_close"
}

pub fn finish_endpoint() -> &'static str {
    "finish"
}

pub fn protocol_name(reader: bool) -> &'static str {
    if reader {
        "proxmox-backup-reader-protocol-v1"
    } else {
        "proxmox-backup-protocol-v1"
    }
}

pub fn snapshot_path(
    datastore: &str,
    namespace: Option<&str>,
    backup_type: &str,
    backup_id: &str,
    timestamp: &str,
) -> String {
    let mut path = String::from(datastore);
    if let Some(namespace) = namespace {
        if !namespace.is_empty() {
            path.push('/');
            path.push_str(namespace.trim_matches('/'));
        }
    }
    path.push('/');
    path.push_str(backup_type);
    path.push('/');
    path.push_str(backup_id);
    path.push('/');
    path.push_str(timestamp);
    path
}

pub fn query_pairs(
    datastore: &str,
    namespace: Option<&str>,
    snapshot: &SnapshotId,
) -> Vec<(String, String)> {
    let mut query = vec![
        ("store".into(), datastore.to_string()),
        ("backup-type".into(), snapshot.backup_type.clone()),
        ("backup-id".into(), snapshot.backup_id.clone()),
        ("backup-time".into(), snapshot.backup_time.to_string()),
    ];

    if let Some(namespace) = namespace {
        if !namespace.is_empty() {
            query.push(("ns".into(), namespace.to_string()));
        }
    }

    query
}

pub fn build_url(base_url: &str, path: &str, query: &[(String, String)]) -> String {
    let mut url = format!(
        "{}/{}",
        base_url.trim_end_matches('/'),
        path.trim_start_matches('/')
    );
    if !query.is_empty() {
        url.push('?');
        for (index, (key, value)) in query.iter().enumerate() {
            if index > 0 {
                url.push('&');
            }
            write!(
                &mut url,
                "{}={}",
                encode_query_component(key),
                encode_query_component(value)
            )
            .expect("write query string");
        }
    }
    url
}

pub fn encode_query_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char);
            }
            _ => {
                write!(&mut out, "%{:02X}", byte).expect("write percent escape");
            }
        }
    }
    out
}

pub fn encode_path_segment(value: &str) -> String {
    encode_query_component(value)
}

pub fn validate_suffix(name: &str, suffix: &str) -> Result<()> {
    if name.ends_with(suffix) {
        Ok(())
    } else {
        Err(PbsError::Protocol(format!(
            "archive name `{name}` must end with `{suffix}`"
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_names_match_expectations() {
        assert_eq!(backup_endpoint(), "/api2/json/backup");
        assert_eq!(reader_endpoint(), "/api2/json/reader");
        assert_eq!(blob_endpoint(), "blob");
        assert_eq!(fixed_index_endpoint(), "fixed_index");
        assert_eq!(dynamic_index_endpoint(), "dynamic_index");
        assert_eq!(protocol_name(false), "proxmox-backup-protocol-v1");
        assert_eq!(protocol_name(true), "proxmox-backup-reader-protocol-v1");
    }

    #[test]
    fn builds_snapshot_paths() {
        let path = snapshot_path(
            "windows",
            Some("prod"),
            "host",
            "demo",
            "2026-03-18T00:00:00Z",
        );
        assert_eq!(path, "windows/prod/host/demo/2026-03-18T00:00:00Z");
    }

    #[test]
    fn builds_backup_query_urls() {
        let snapshot = SnapshotId::new("host", "demo", 1773894120);
        let url = build_url(
            "https://pbs.example.local:8007",
            backup_endpoint(),
            &query_pairs("windows", Some("prod"), &snapshot),
        );
        assert!(url.contains("store=windows"));
        assert!(url.contains("backup-type=host"));
        assert!(url.contains("backup-id=demo"));
        assert!(url.contains("backup-time=1773894120"));
        assert!(url.contains("ns=prod"));
    }

    #[test]
    fn validates_archive_suffixes() {
        validate_suffix("machine.json.blob", ".blob").expect("blob suffix");
        assert!(validate_suffix("machine.json", ".blob").is_err());
    }
}
