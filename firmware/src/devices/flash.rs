use embassy_time::Delay;
use sat_drivers::flash::AsyncW25Q64;

use crate::board::{FlashParts, FlashSpiDevice};

pub(crate) type Flash = AsyncW25Q64<FlashSpiDevice, Delay>;

#[derive(Debug, defmt::Format)]
pub(crate) struct FlashInitError;

pub(crate) async fn init(parts: FlashParts) -> Result<Flash, FlashInitError> {
    AsyncW25Q64::new(parts.spi, Delay)
        .await
        .map_err(|_| FlashInitError)
}
