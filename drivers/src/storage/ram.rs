use core::fmt::Debug;

use heapless::{LinearMap, Vec};
use sat_core::storage::{MapStorage, QueueErrorKind, QueueMetadata, QueueStorage};

#[derive(Clone, Debug, Eq, PartialEq, defmt::Format)]
pub enum RamStorageError {
    Full,
    EntryTooLong { length: usize, maximum: usize },
    BufferTooSmall { length: usize, required: usize },
    CorruptEntry,
}

const LENGTH_SIZE: usize = core::mem::size_of::<u32>();

struct RamBlock<const ENTRY_SIZE: usize> {
    data: [u8; ENTRY_SIZE],
    overhead: [u8; LENGTH_SIZE],
}

impl<const ENTRY_SIZE: usize> RamBlock<ENTRY_SIZE> {
    const fn new() -> Self {
        Self {
            data: [0; ENTRY_SIZE],
            overhead: [0; LENGTH_SIZE],
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RamStorageStats {
    pub capacity_bytes: usize,
    pub used_bytes: usize,
    pub free_bytes: usize,
    pub records: usize,
}

pub struct RamQueueStorage<const ENTRY_SIZE: usize, const BLOCK_COUNT: usize> {
    blocks: [RamBlock<ENTRY_SIZE>; BLOCK_COUNT],
    head: usize,
    used: usize,
    records: usize,
}

impl<const ENTRY_SIZE: usize, const BLOCK_COUNT: usize> RamQueueStorage<ENTRY_SIZE, BLOCK_COUNT> {
    const BLOCK_SIZE: usize = ENTRY_SIZE + LENGTH_SIZE;
    pub const CAPACITY_BYTES: usize = Self::BLOCK_SIZE * BLOCK_COUNT;

    pub const fn new() -> Self {
        assert!(
            ENTRY_SIZE <= u32::MAX as usize,
            "RAM entry length must fit a u32"
        );
        let _ = Self::CAPACITY_BYTES;
        Self {
            blocks: [const { RamBlock::<ENTRY_SIZE>::new() }; BLOCK_COUNT],
            head: 0,
            used: 0,
            records: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.records
    }

    pub fn is_empty(&self) -> bool {
        self.records == 0
    }

    pub fn stats(&self) -> RamStorageStats {
        RamStorageStats {
            capacity_bytes: Self::CAPACITY_BYTES,
            used_bytes: self.used,
            free_bytes: Self::CAPACITY_BYTES - self.used,
            records: self.records,
        }
    }

    fn advance(position: usize, length: usize) -> usize {
        let remaining = Self::CAPACITY_BYTES - position;
        if length < remaining {
            position + length
        } else {
            length - remaining
        }
    }

    fn segment(&self, position: usize) -> &[u8] {
        let block = &self.blocks[position / Self::BLOCK_SIZE];
        let offset = position % Self::BLOCK_SIZE;
        if offset < ENTRY_SIZE {
            &block.data[offset..]
        } else {
            &block.overhead[offset - ENTRY_SIZE..]
        }
    }

    fn segment_mut(&mut self, position: usize) -> &mut [u8] {
        let block = &mut self.blocks[position / Self::BLOCK_SIZE];
        let offset = position % Self::BLOCK_SIZE;
        if offset < ENTRY_SIZE {
            &mut block.data[offset..]
        } else {
            &mut block.overhead[offset - ENTRY_SIZE..]
        }
    }

    fn write_at(&mut self, mut position: usize, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let target = self.segment_mut(position);
            let copied = bytes.len().min(target.len());
            target[..copied].copy_from_slice(&bytes[..copied]);
            bytes = &bytes[copied..];
            position = Self::advance(position, copied);
        }
    }

    fn read_at(&self, mut position: usize, mut buffer: &mut [u8]) {
        while !buffer.is_empty() {
            let source = self.segment(position);
            let copied = buffer.len().min(source.len());
            let (part, remaining) = buffer.split_at_mut(copied);
            part.copy_from_slice(&source[..copied]);
            buffer = remaining;
            position = Self::advance(position, copied);
        }
    }

    fn front_length(&self) -> Result<Option<usize>, RamStorageError> {
        if self.is_empty() {
            return Ok(None);
        }
        if self.used < LENGTH_SIZE {
            return Err(RamStorageError::CorruptEntry);
        }
        let mut header = [0; LENGTH_SIZE];
        self.read_at(self.head, &mut header);
        let length = usize::try_from(u32::from_le_bytes(header))
            .map_err(|_| RamStorageError::CorruptEntry)?;
        if length > ENTRY_SIZE || length > self.used - LENGTH_SIZE {
            return Err(RamStorageError::CorruptEntry);
        }
        Ok(Some(length))
    }
}

impl<const ENTRY_SIZE: usize, const BLOCK_COUNT: usize> Default
    for RamQueueStorage<ENTRY_SIZE, BLOCK_COUNT>
{
    fn default() -> Self {
        Self::new()
    }
}

impl<const ENTRY_SIZE: usize, const BLOCK_COUNT: usize> QueueStorage
    for RamQueueStorage<ENTRY_SIZE, BLOCK_COUNT>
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
            RamStorageError::CorruptEntry => QueueErrorKind::CorruptEntry,
        }
    }

    async fn append(&mut self, entry: &[u8]) -> Result<(), Self::Error> {
        if entry.len() > ENTRY_SIZE {
            return Err(RamStorageError::EntryTooLong {
                length: entry.len(),
                maximum: ENTRY_SIZE,
            });
        }
        let required = LENGTH_SIZE + entry.len();
        if required > Self::CAPACITY_BYTES - self.used {
            return Err(RamStorageError::Full);
        }

        let tail = Self::advance(self.head, self.used);
        self.write_at(tail, &(entry.len() as u32).to_le_bytes());
        self.write_at(Self::advance(tail, LENGTH_SIZE), entry);
        self.used += required;
        self.records += 1;
        Ok(())
    }

    async fn peek(&mut self, buffer: &mut [u8]) -> Result<Option<QueueMetadata>, Self::Error> {
        let Some(length) = self.front_length()? else {
            return Ok(None);
        };
        if buffer.len() < length {
            return Err(RamStorageError::BufferTooSmall {
                length: buffer.len(),
                required: length,
            });
        }
        self.read_at(Self::advance(self.head, LENGTH_SIZE), &mut buffer[..length]);
        Ok(Some(QueueMetadata::new(length)))
    }

    async fn pop(&mut self) -> Result<bool, Self::Error> {
        let Some(length) = self.front_length()? else {
            return Ok(false);
        };
        let consumed = LENGTH_SIZE + length;
        self.head = Self::advance(self.head, consumed);
        self.used -= consumed;
        self.records -= 1;
        if self.is_empty() {
            self.head = 0;
        }
        Ok(true)
    }

    async fn clear(&mut self) -> Result<(), Self::Error> {
        self.head = 0;
        self.used = 0;
        self.records = 0;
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
