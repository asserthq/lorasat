use core::fmt::Debug;

use heapless::{Deque, LinearMap, Vec};
use sat_core::storage::{MapStorage, QueueErrorKind, QueueMetadata, QueueStorage};

#[derive(Clone, Debug, Eq, PartialEq, defmt::Format)]
pub enum RamStorageError {
    Full,
    EntryTooLong { length: usize, maximum: usize },
    BufferTooSmall { length: usize, required: usize },
}

pub struct RamQueueStorage<const ENTRY_SIZE: usize, const DEPTH: usize> {
    entries: Deque<Vec<u8, ENTRY_SIZE>, DEPTH>,
}

impl<const ENTRY_SIZE: usize, const DEPTH: usize> RamQueueStorage<ENTRY_SIZE, DEPTH> {
    pub const fn new() -> Self {
        Self {
            entries: Deque::new(),
        }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

impl<const ENTRY_SIZE: usize, const DEPTH: usize> Default for RamQueueStorage<ENTRY_SIZE, DEPTH> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const ENTRY_SIZE: usize, const DEPTH: usize> QueueStorage
    for RamQueueStorage<ENTRY_SIZE, DEPTH>
{
    type Error = RamStorageError;

    fn max_entry_size(&self) -> Option<usize> {
        Some(ENTRY_SIZE)
    }

    fn error_kind(error: &Self::Error) -> QueueErrorKind {
        match error {
            RamStorageError::Full => QueueErrorKind::Full,
            RamStorageError::EntryTooLong { .. } => QueueErrorKind::EntryTooLong,
            RamStorageError::BufferTooSmall { .. } => QueueErrorKind::BufferTooSmall,
        }
    }

    async fn append(&mut self, entry: &[u8]) -> Result<(), Self::Error> {
        let entry = Vec::from_slice(entry).map_err(|_| RamStorageError::EntryTooLong {
            length: entry.len(),
            maximum: ENTRY_SIZE,
        })?;
        self.entries
            .push_back(entry)
            .map_err(|_| RamStorageError::Full)
    }

    async fn peek(&mut self, buffer: &mut [u8]) -> Result<Option<QueueMetadata>, Self::Error> {
        let Some(entry) = self.entries.front() else {
            return Ok(None);
        };
        if buffer.len() < entry.len() {
            return Err(RamStorageError::BufferTooSmall {
                length: buffer.len(),
                required: entry.len(),
            });
        }

        buffer[..entry.len()].copy_from_slice(entry);
        Ok(Some(QueueMetadata::new(entry.len())))
    }

    async fn pop(&mut self) -> Result<bool, Self::Error> {
        Ok(self.entries.pop_front().is_some())
    }

    async fn clear(&mut self) -> Result<(), Self::Error> {
        self.entries.clear();
        Ok(())
    }
}

pub struct RamMapStorage<K, const VALUE_SIZE: usize, const KEYS: usize> {
    entries: LinearMap<K, Vec<u8, VALUE_SIZE>, KEYS>,
}

impl<K, const VALUE_SIZE: usize, const KEYS: usize> RamMapStorage<K, VALUE_SIZE, KEYS> {
    pub const fn new() -> Self {
        Self {
            entries: LinearMap::new(),
        }
    }
}

impl<K, const VALUE_SIZE: usize, const KEYS: usize> Default for RamMapStorage<K, VALUE_SIZE, KEYS> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K, const VALUE_SIZE: usize, const KEYS: usize> MapStorage
    for RamMapStorage<K, VALUE_SIZE, KEYS>
where
    K: Clone + Debug + Eq,
{
    type Key = K;
    type Error = RamStorageError;

    async fn store(&mut self, key: &Self::Key, value: &[u8]) -> Result<(), Self::Error> {
        let value = Vec::from_slice(value).map_err(|_| RamStorageError::EntryTooLong {
            length: value.len(),
            maximum: VALUE_SIZE,
        })?;
        self.entries
            .insert(key.clone(), value)
            .map(|_| ())
            .map_err(|_| RamStorageError::Full)
    }

    async fn load(
        &mut self,
        key: &Self::Key,
        buffer: &mut [u8],
    ) -> Result<Option<usize>, Self::Error> {
        let Some(value) = self.entries.get(key) else {
            return Ok(None);
        };
        if buffer.len() < value.len() {
            return Err(RamStorageError::BufferTooSmall {
                length: buffer.len(),
                required: value.len(),
            });
        }

        buffer[..value.len()].copy_from_slice(value);
        Ok(Some(value.len()))
    }

    async fn remove(&mut self, key: &Self::Key) -> Result<bool, Self::Error> {
        Ok(self.entries.remove(key).is_some())
    }
}
