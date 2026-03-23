use bytes::Bytes;
use crc32fast::Hasher;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedChunker {
    chunk_size: usize,
    buffer: Vec<u8>,
}

impl FixedChunker {
    #[must_use]
    pub fn new(chunk_size: usize) -> Self {
        Self {
            chunk_size,
            buffer: Vec::new(),
        }
    }

    #[must_use]
    pub fn push(&mut self, input: &[u8]) -> Vec<Bytes> {
        self.buffer.extend_from_slice(input);
        let mut out = Vec::new();

        while self.buffer.len() >= self.chunk_size {
            let chunk = self.buffer.drain(..self.chunk_size).collect::<Vec<_>>();
            out.push(Bytes::from(chunk));
        }

        out
    }

    #[must_use]
    pub fn finish(&mut self) -> Option<Bytes> {
        if self.buffer.is_empty() {
            None
        } else {
            Some(Bytes::from(std::mem::take(&mut self.buffer)))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicChunkerConfig {
    pub min_size: usize,
    pub avg_size: usize,
    pub max_size: usize,
    pub window_size: usize,
}

impl Default for DynamicChunkerConfig {
    fn default() -> Self {
        Self {
            min_size: 64 * 1024,
            avg_size: 256 * 1024,
            max_size: 1024 * 1024,
            window_size: 64,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DynamicChunker {
    config: DynamicChunkerConfig,
    buffer: Vec<u8>,
    boundary_hint: bool,
}

impl DynamicChunker {
    #[must_use]
    pub fn new(config: DynamicChunkerConfig) -> Self {
        Self {
            config,
            buffer: Vec::new(),
            boundary_hint: false,
        }
    }

    #[must_use]
    pub fn push(&mut self, input: &[u8]) -> Vec<Bytes> {
        self.buffer.extend_from_slice(input);
        let mut out = Vec::new();

        loop {
            let Some(boundary) = self.next_boundary() else {
                break;
            };
            let chunk = self.buffer.drain(..boundary).collect::<Vec<_>>();
            out.push(Bytes::from(chunk));
        }

        out
    }

    pub fn suggest_boundary(&mut self) {
        self.boundary_hint = true;
    }

    #[must_use]
    pub fn finish(&mut self) -> Option<Bytes> {
        if self.buffer.is_empty() {
            None
        } else {
            Some(Bytes::from(std::mem::take(&mut self.buffer)))
        }
    }

    fn next_boundary(&mut self) -> Option<usize> {
        if self.buffer.len() < self.config.min_size {
            return None;
        }

        if self.boundary_hint {
            self.boundary_hint = false;
            return Some(self.config.min_size.min(self.buffer.len()));
        }

        let upper = self.config.max_size.min(self.buffer.len());
        let target_mask = u32::try_from(self.config.avg_size.saturating_sub(1)).unwrap_or(u32::MAX);

        for end in self.config.min_size..=upper {
            let window_start = end.saturating_sub(self.config.window_size);
            let mut hasher = Hasher::new();
            hasher.update(&self.buffer[window_start..end]);
            let fingerprint = hasher.finalize();
            if target_mask == 0 || fingerprint & target_mask == 0 {
                return Some(end);
            }
        }

        if self.buffer.len() >= self.config.max_size {
            Some(self.config.max_size)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_chunker_splits_and_flushes_tail() {
        let mut chunker = FixedChunker::new(4);
        let chunks = chunker.push(b"abcdefghij");
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0], Bytes::from_static(b"abcd"));
        assert_eq!(chunks[1], Bytes::from_static(b"efgh"));
        assert_eq!(chunker.finish(), Some(Bytes::from_static(b"ij")));
    }

    #[test]
    fn dynamic_chunker_respects_boundary_hint() {
        let mut chunker = DynamicChunker::new(DynamicChunkerConfig {
            min_size: 4,
            avg_size: 8,
            max_size: 16,
            window_size: 4,
        });
        chunker.suggest_boundary();
        let chunks = chunker.push(b"abcdefgh");
        assert_eq!(chunks, vec![Bytes::from_static(b"abcd")]);
        assert_eq!(chunker.finish(), Some(Bytes::from_static(b"efgh")));
    }
}
