use std::io::{Cursor, Read};

use serde::{Deserialize, Serialize};

use crate::error::{operation_not_implemented, read_not_implemented, PlatformError};

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileArchiveRequest {
    pub root: String,
    pub follow_reparse_points: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileTimestamps {
    pub created_unix_secs: Option<i64>,
    pub modified_unix_secs: Option<i64>,
    pub accessed_unix_secs: Option<i64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum FileEntryKind {
    File,
    Directory,
    Symlink,
    Junction,
    Other,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AlternateDataStream {
    pub name: String,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileEntryMetadata {
    pub path: String,
    pub kind: FileEntryKind,
    pub size: u64,
    pub timestamps: FileTimestamps,
    pub attributes: u32,
    pub security_descriptor: Vec<u8>,
    pub reparse_tag: Option<u32>,
    pub reparse_data: Option<Vec<u8>>,
    pub alternate_streams: Vec<AlternateDataStream>,
}

pub trait FileContentReader: Send {
    fn read_chunk(&mut self, buf: &mut [u8]) -> Result<usize, PlatformError>;
}

impl<T> FileContentReader for T
where
    T: Read + Send,
{
    fn read_chunk(&mut self, buf: &mut [u8]) -> Result<usize, PlatformError> {
        self.read(buf)
            .map_err(|err| PlatformError::ReadFailed(err.to_string()))
    }
}

#[derive(Debug)]
pub struct FileArchiveWalker {
    request: FileArchiveRequest,
}

impl FileArchiveWalker {
    /// Open a walker rooted at the requested filesystem path.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] when the platform does not support the operation or when the Windows implementation is still stubbed.
    pub fn open(request: FileArchiveRequest) -> Result<Self, PlatformError> {
        if cfg!(windows) {
            operation_not_implemented(format!("BackupRead enumeration for {}", request.root))
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }

    #[must_use]
    pub fn request(&self) -> &FileArchiveRequest {
        &self.request
    }

    /// Advance the archive walker.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] when the platform does not support the operation or when the Windows implementation is still stubbed.
    pub fn next_entry(&mut self) -> Result<Option<FileEntryMetadata>, PlatformError> {
        if cfg!(windows) {
            operation_not_implemented(format!(
                "file archive enumeration for {}",
                self.request.root
            ))
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }

    /// Open the primary file stream for a path.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] when the platform does not support the operation or when the Windows implementation is still stubbed.
    pub fn open_primary_stream(
        &self,
        path: &str,
    ) -> Result<Box<dyn FileContentReader>, PlatformError> {
        if cfg!(windows) {
            let _ = path;
            read_not_implemented("primary stream access")
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }

    /// Open a named alternate data stream for a path.
    ///
    /// # Errors
    ///
    /// Returns [`PlatformError`] when the platform does not support the operation or when the Windows implementation is still stubbed.
    pub fn open_named_stream(
        &self,
        path: &str,
        stream: &str,
    ) -> Result<Box<dyn FileContentReader>, PlatformError> {
        if cfg!(windows) {
            let _ = (path, stream);
            read_not_implemented("named stream access")
        } else {
            Err(PlatformError::UnsupportedPlatform)
        }
    }
}

#[must_use]
pub fn empty_reader() -> Box<dyn FileContentReader> {
    Box::new(Cursor::new(Vec::<u8>::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_reader_implements_file_content_reader() {
        let mut reader = empty_reader();
        let mut buf = [0u8; 8];
        assert_eq!(reader.read_chunk(&mut buf).expect("read"), 0);
    }

    #[test]
    fn file_archive_walker_is_stubbed_on_non_windows() {
        if cfg!(windows) {
            return;
        }
        let result = FileArchiveWalker::open(FileArchiveRequest {
            root: "C:\\".to_string(),
            follow_reparse_points: false,
        });
        assert!(matches!(result, Err(PlatformError::UnsupportedPlatform)));
    }
}
