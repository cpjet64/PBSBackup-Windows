use serde::{Deserialize, Serialize};

use crate::disk::{DiskInventory, Volume};
use crate::error::PlatformError;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct EspSource {
    pub volume: Volume,
    pub root_path: String,
}

pub fn locate_esp(inventory: &DiskInventory) -> Result<EspSource, PlatformError> {
    let volume = inventory
        .esp_volume
        .clone()
        .or_else(|| {
            inventory
                .volumes
                .iter()
                .find(|volume| volume.is_esp)
                .cloned()
        })
        .ok_or_else(|| PlatformError::NotFound("EFI System Partition".to_string()))?;

    let root_path = volume
        .mount_points
        .first()
        .cloned()
        .unwrap_or_else(|| volume.guid_path.clone());

    Ok(EspSource { volume, root_path })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn esp_volume() -> Volume {
        Volume {
            guid_path: "\\\\?\\Volume{esp}\\".to_string(),
            device_path: "\\\\.\\PhysicalDrive0\\Partition1".to_string(),
            mount_points: vec!["S:\\".to_string()],
            drive_letter: Some("S:\\".to_string()),
            filesystem: Some("FAT32".to_string()),
            label: Some("EFI".to_string()),
            is_snapshotable: false,
            is_esp: true,
        }
    }

    #[test]
    fn finds_esp_from_inventory() {
        let inventory = DiskInventory {
            disks: Vec::new(),
            volumes: vec![esp_volume()],
            esp_volume: None,
        };

        let esp = locate_esp(&inventory).expect("esp source");
        assert_eq!(esp.root_path, "S:\\");
        assert!(esp.volume.is_esp);
    }

    #[test]
    fn returns_not_found_without_esp() {
        let inventory = DiskInventory {
            disks: Vec::new(),
            volumes: Vec::new(),
            esp_volume: None,
        };

        assert!(matches!(
            locate_esp(&inventory),
            Err(PlatformError::NotFound(_))
        ));
    }
}
