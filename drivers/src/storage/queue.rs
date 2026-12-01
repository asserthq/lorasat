use core::ops::Range;

use embedded_storage_async::nor_flash::{MultiwriteNorFlash, NorFlash};
use sat_core::storage::{QueueErrorKind, QueueMetadata, QueueStorage};
use sequential_storage::{
    cache::{Cache, Uncached},
    queue::{QueueConfig, QueueConfigError, QueueStorage as NativeQueue},
};

type UncachedQueue = Cache<Uncached, Uncached, Uncached>;

#[derive(Debug, Eq, PartialEq)]
pub enum SequentialQueueConfigError {
    OutOfBounds,
    Queue(QueueConfigError),
}

#[derive(Debug, PartialEq)]
pub enum SequentialQueueError<E> {
    Full,
    EntryTooLong { length: usize, maximum: usize },
    BufferTooSmall { length: usize, required: usize },
    Backend(sequential_storage::Error<E>),
}

impl<E> SequentialQueueError<E> {
    fn from_backend(error: sequential_storage::Error<E>, buffer_size: usize) -> Self {
        match error {
            sequential_storage::Error::FullStorage => Self::Full,
            sequential_storage::Error::BufferTooSmall(required) => Self::BufferTooSmall {
                length: buffer_size,
                required,
            },
            error => Self::Backend(error),
        }
    }
}

pub struct SequentialQueue<F: NorFlash, const BUFFER_SIZE: usize> {
    inner: NativeQueue<F, UncachedQueue>,
    scratch: [u8; BUFFER_SIZE],
}

impl<F: NorFlash, const BUFFER_SIZE: usize> SequentialQueue<F, BUFFER_SIZE> {
    pub fn open(flash: F, range: Range<u32>) -> Result<Self, SequentialQueueConfigError> {
        validate_range(&flash, &range)?;
        let config = QueueConfig::<F>::try_new(range).map_err(SequentialQueueConfigError::Queue)?;
        Ok(Self::from_inner(NativeQueue::new(
            flash,
            config,
            Cache::new_uncached(),
        )))
    }

    pub fn from_inner(inner: NativeQueue<F, UncachedQueue>) -> Self {
        Self {
            inner,
            scratch: [0; BUFFER_SIZE],
        }
    }

    pub fn into_inner(self) -> F {
        self.inner.destroy().0
    }

    fn entry_limit() -> usize {
        let word = F::READ_SIZE.max(F::WRITE_SIZE);
        let buffer_limit = BUFFER_SIZE / word * word;
        let page_limit = F::ERASE_SIZE
            .saturating_sub(2 * word)
            .saturating_sub(NativeQueue::<F, UncachedQueue>::item_overhead_size() as usize);
        buffer_limit.min(page_limit).min(u16::MAX as usize)
    }
}

pub fn open_queue<F: NorFlash, const BUFFER_SIZE: usize>(
    flash: F,
    range: Range<u32>,
) -> Result<SequentialQueue<F, BUFFER_SIZE>, SequentialQueueConfigError> {
    SequentialQueue::open(flash, range)
}

fn validate_range<F: NorFlash>(
    flash: &F,
    range: &Range<u32>,
) -> Result<(), SequentialQueueConfigError> {
    if range.start >= range.end || u64::from(range.end) > flash.capacity() as u64 {
        return Err(SequentialQueueConfigError::OutOfBounds);
    }
    Ok(())
}

impl<F: MultiwriteNorFlash, const BUFFER_SIZE: usize> QueueStorage
    for SequentialQueue<F, BUFFER_SIZE>
{
    type Error = SequentialQueueError<F::Error>;

    fn max_entry_size(&self) -> Option<usize> {
        Some(Self::entry_limit())
    }

    fn error_kind(error: &Self::Error) -> QueueErrorKind {
        match error {
            SequentialQueueError::Full => QueueErrorKind::Full,
            SequentialQueueError::EntryTooLong { .. } => QueueErrorKind::EntryTooLong,
            SequentialQueueError::BufferTooSmall { .. } => QueueErrorKind::BufferTooSmall,
            SequentialQueueError::Backend(error) => match error {
                sequential_storage::Error::FullStorage => QueueErrorKind::Full,
                sequential_storage::Error::BufferTooSmall(_) => QueueErrorKind::BufferTooSmall,
                sequential_storage::Error::Storage { .. } => QueueErrorKind::Media,
                sequential_storage::Error::Corrupted { .. } => QueueErrorKind::CorruptEntry,
                sequential_storage::Error::ItemTooBig => QueueErrorKind::EntryTooLong,
                _ => QueueErrorKind::Other,
            },
        }
    }

    async fn append(&mut self, entry: &[u8]) -> Result<(), Self::Error> {
        let maximum = Self::entry_limit();
        if entry.len() > maximum {
            return Err(SequentialQueueError::EntryTooLong {
                length: entry.len(),
                maximum,
            });
        }
        self.inner
            .push(entry, false)
            .await
            .map_err(|error| SequentialQueueError::from_backend(error, BUFFER_SIZE))
    }

    async fn peek(&mut self, buffer: &mut [u8]) -> Result<Option<QueueMetadata>, Self::Error> {
        let Some(entry) = self
            .inner
            .peek(&mut self.scratch)
            .await
            .map_err(|error| SequentialQueueError::from_backend(error, BUFFER_SIZE))?
        else {
            return Ok(None);
        };

        if buffer.len() < entry.len() {
            return Err(SequentialQueueError::BufferTooSmall {
                length: buffer.len(),
                required: entry.len(),
            });
        }
        buffer[..entry.len()].copy_from_slice(entry);
        Ok(Some(QueueMetadata::new(entry.len())))
    }

    async fn pop(&mut self) -> Result<bool, Self::Error> {
        self.inner
            .pop(&mut self.scratch)
            .await
            .map(|entry| entry.is_some())
            .map_err(|error| SequentialQueueError::from_backend(error, BUFFER_SIZE))
    }

    async fn clear(&mut self) -> Result<(), Self::Error> {
        self.inner
            .erase_all()
            .await
            .map_err(|error| SequentialQueueError::from_backend(error, BUFFER_SIZE))
    }
}
