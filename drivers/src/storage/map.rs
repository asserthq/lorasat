use core::ops::Range;

use embedded_storage_async::nor_flash::{MultiwriteNorFlash, NorFlash};
use sat_core::storage::MapStorage;
use sequential_storage::{
    cache::{Cache, Uncached},
    map::{Key, MapConfig, MapConfigError, MapStorage as NativeMap},
};

type UncachedMap<K> = Cache<Uncached, Uncached, Uncached, K>;

#[derive(Debug, Eq, PartialEq)]
pub enum SequentialMapConfigError {
    OutOfBounds,
    Map(MapConfigError),
}

#[derive(Debug)]
pub enum SequentialMapError<E> {
    BufferTooSmall { length: usize, required: usize },
    Backend(sequential_storage::Error<E>),
}

pub struct SequentialMap<K: Key, F: NorFlash, const BUFFER_SIZE: usize> {
    inner: NativeMap<K, F, UncachedMap<K>>,
    scratch: [u8; BUFFER_SIZE],
}

impl<K: Key, F: NorFlash, const BUFFER_SIZE: usize> SequentialMap<K, F, BUFFER_SIZE> {
    pub fn open(flash: F, range: Range<u32>) -> Result<Self, SequentialMapConfigError> {
        validate_range(&flash, &range)?;
        let config = MapConfig::<F>::try_new(range).map_err(SequentialMapConfigError::Map)?;
        Ok(Self::from_inner(NativeMap::new(
            flash,
            config,
            Cache::new_uncached(),
        )))
    }

    pub fn from_inner(inner: NativeMap<K, F, UncachedMap<K>>) -> Self {
        Self {
            inner,
            scratch: [0; BUFFER_SIZE],
        }
    }

    pub fn into_inner(self) -> F {
        self.inner.destroy().0
    }
}

pub fn open_map<K: Key, F: NorFlash, const BUFFER_SIZE: usize>(
    flash: F,
    range: Range<u32>,
) -> Result<SequentialMap<K, F, BUFFER_SIZE>, SequentialMapConfigError> {
    SequentialMap::open(flash, range)
}

fn validate_range<F: NorFlash>(
    flash: &F,
    range: &Range<u32>,
) -> Result<(), SequentialMapConfigError> {
    if range.start >= range.end || u64::from(range.end) > flash.capacity() as u64 {
        return Err(SequentialMapConfigError::OutOfBounds);
    }
    Ok(())
}

impl<K: Key, F: MultiwriteNorFlash, const BUFFER_SIZE: usize> MapStorage
    for SequentialMap<K, F, BUFFER_SIZE>
{
    type Key = K;
    type Error = SequentialMapError<F::Error>;

    async fn store(&mut self, key: &Self::Key, value: &[u8]) -> Result<(), Self::Error> {
        self.inner
            .store_item(&mut self.scratch, key, &value)
            .await
            .map_err(SequentialMapError::Backend)
    }

    async fn load(
        &mut self,
        key: &Self::Key,
        buffer: &mut [u8],
    ) -> Result<Option<usize>, Self::Error> {
        let Some(value) = self
            .inner
            .fetch_item::<&[u8]>(&mut self.scratch, key)
            .await
            .map_err(SequentialMapError::Backend)?
        else {
            return Ok(None);
        };

        if buffer.len() < value.len() {
            return Err(SequentialMapError::BufferTooSmall {
                length: buffer.len(),
                required: value.len(),
            });
        }
        buffer[..value.len()].copy_from_slice(value);
        Ok(Some(value.len()))
    }

    async fn remove(&mut self, key: &Self::Key) -> Result<bool, Self::Error> {
        let exists = self
            .inner
            .fetch_item::<&[u8]>(&mut self.scratch, key)
            .await
            .map_err(SequentialMapError::Backend)?
            .is_some();
        if exists {
            self.inner
                .remove_item(&mut self.scratch, key)
                .await
                .map_err(SequentialMapError::Backend)?;
        }
        Ok(exists)
    }
}
