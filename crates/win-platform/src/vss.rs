use serde::{Deserialize, Serialize};

use crate::error::PlatformError;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct VssSnapshotRequest {
    pub volumes: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct VssVolumeSnapshot {
    pub original_volume: String,
    pub snapshot_device_path: String,
    pub snapshot_id: String,
    pub mount_points: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct VssSnapshotSet {
    pub snapshot_set_id: String,
    pub volumes: Vec<VssVolumeSnapshot>,
}

impl VssSnapshotSet {
    pub fn create(request: VssSnapshotRequest) -> Result<Self, PlatformError> {
        if cfg!(windows) {
            Err(PlatformError::SnapshotFailed(format!(
                "VSS snapshot creation is not implemented yet for volumes: {}",
                request.volumes.join(", ")
            )))
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }

    pub fn volume(&self, path: &str) -> Option<&VssVolumeSnapshot> {
        self.volumes.iter().find(|snapshot| {
            snapshot.original_volume.eq_ignore_ascii_case(path)
                || snapshot
                    .mount_points
                    .iter()
                    .any(|mount| mount.eq_ignore_ascii_case(path))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_snapshot_by_original_volume_or_mount_point() {
        let set = VssSnapshotSet {
            snapshot_set_id: "set-1".to_string(),
            volumes: vec![VssVolumeSnapshot {
                original_volume: "\\\\?\\Volume{abc}\\".to_string(),
                snapshot_device_path: "\\\\?\\GLOBALROOT\\Device\\HarddiskVolumeShadowCopy1"
                    .to_string(),
                snapshot_id: "snap-1".to_string(),
                mount_points: vec!["C:\\".to_string()],
            }],
        };

        assert_eq!(
            set.volume("C:\\")
                .map(|snapshot| snapshot.snapshot_id.as_str()),
            Some("snap-1")
        );
        assert_eq!(
            set.volume("\\\\?\\Volume{abc}\\")
                .map(|snapshot| snapshot.snapshot_id.as_str()),
            Some("snap-1")
        );
    }

    #[test]
    fn snapshot_create_is_stubbed_on_non_windows() {
        if cfg!(windows) {
            return;
        }
        let result = VssSnapshotSet::create(VssSnapshotRequest {
            volumes: vec!["C:\\".to_string()],
        });
        assert!(matches!(result, Err(PlatformError::UnsupportedPlatform)));
    }
}
