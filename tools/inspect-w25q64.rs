#![no_std]
#![no_main]

use core::future::pending;
use defmt::{Debug2Format, info, warn};
use embassy_executor::Spawner;
use embassy_time::{Duration, with_timeout};
use embedded_storage_async::nor_flash::{
    ErrorType, NorFlash, NorFlashError, NorFlashErrorKind, ReadNorFlash,
};
use firmware_lib::{CLIENT_QUEUE_END, CLIENT_QUEUE_START, init_for_maintenance};
use sat_subsystems::payload::{MAX_CLIENT_RECORD_SIZE, client_record_codec};
use sequential_storage::{
    cache::Cache,
    queue::{QueueConfig, QueueStorage},
};

const READ_TIMEOUT: Duration = Duration::from_secs(2);

// Even queue iteration can attempt automatic on-flash repair on corruption.
struct ReadOnly<F>(F);

#[derive(Debug)]
enum InspectError<E> {
    Device(E),
    ReadTimedOut,
    MutationDenied,
}

impl<E: NorFlashError> NorFlashError for InspectError<E> {
    fn kind(&self) -> NorFlashErrorKind {
        match self {
            Self::Device(error) => error.kind(),
            _ => NorFlashErrorKind::Other,
        }
    }
}

impl<F: NorFlash> ErrorType for ReadOnly<F> {
    type Error = InspectError<F::Error>;
}

impl<F: NorFlash> ReadNorFlash for ReadOnly<F> {
    const READ_SIZE: usize = F::READ_SIZE;

    async fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Self::Error> {
        with_timeout(READ_TIMEOUT, self.0.read(offset, bytes))
            .await
            .map_err(|_| InspectError::ReadTimedOut)?
            .map_err(InspectError::Device)
    }

    fn capacity(&self) -> usize {
        self.0.capacity()
    }
}

impl<F: NorFlash> NorFlash for ReadOnly<F> {
    const WRITE_SIZE: usize = F::WRITE_SIZE;
    const ERASE_SIZE: usize = F::ERASE_SIZE;

    async fn write(&mut self, _: u32, _: &[u8]) -> Result<(), Self::Error> {
        Err(InspectError::MutationDenied)
    }

    async fn erase(&mut self, _: u32, _: u32) -> Result<(), Self::Error> {
        Err(InspectError::MutationDenied)
    }
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let flash = ReadOnly(
        with_timeout(READ_TIMEOUT, init_for_maintenance())
            .await
            .expect("W25Q64 detection timed out")
            .expect("W25Q64 detection failed"),
    );
    assert!(CLIENT_QUEUE_END as usize <= flash.capacity());

    info!(
        "Inspecting W25Q64 ASP queue 0x{:08x}..0x{:08x} (read only)",
        CLIENT_QUEUE_START, CLIENT_QUEUE_END
    );
    let config = QueueConfig::try_new(CLIENT_QUEUE_START..CLIENT_QUEUE_END)
        .expect("Invalid W25Q64 queue range");
    let mut queue = QueueStorage::new(flash, config, Cache::new_uncached());

    let result = async {
        let mut iter = queue.iter().await?;
        let mut buffer = [0; MAX_CLIENT_RECORD_SIZE];
        let mut count = 0u32;
        while let Some(entry) = iter.next(&mut buffer).await? {
            count += 1;
            match client_record_codec::decode(&entry) {
                Ok(record) => info!(
                    "#{} CSP {}:{}, received at {} ms (satellite uptime), {} bytes: {=[u8]:x}",
                    count,
                    record.source.addr().get(),
                    record.source.port(),
                    record.received_at_ms,
                    record.payload.len(),
                    record.payload
                ),
                Err(error) => warn!(
                    "#{} invalid ASP record: {:?}; raw: {=[u8]:x}",
                    count,
                    Debug2Format(&error),
                    &*entry
                ),
            }
        }
        Ok::<_, sequential_storage::Error<_>>(count)
    }
    .await;

    match result {
        Ok(count) => info!("Inspection complete: {} record(s)", count),
        Err(error) => warn!("Inspection stopped: {:?}", Debug2Format(&error)),
    }
    pending::<()>().await;
}
