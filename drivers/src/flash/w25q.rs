use embedded_hal::digital::OutputPin;
use embedded_hal_async::spi::SpiDevice;
use w25::{Q, W25};

use crate::flash::error::FlashError;

pub struct FlashW25q<SPI, HOLD, WP>
where
    SPI: SpiDevice,
    HOLD: OutputPin,
    WP: OutputPin,
{
    w25: W25<Q, SPI, HOLD, WP>,
}

impl<SPI, HOLD, WP> FlashW25q<SPI, HOLD, WP>
where
    SPI: SpiDevice,
    HOLD: OutputPin,
    WP: OutputPin,
{
    pub async fn new_autodetect(spi: SPI) -> Result<Self, FlashError> {
        let w25 = W25::new_autodetect(spi, hold, wp)
            .await
            .map_err(|_| FlashError::Init)?;

        Self { w25 }
    }
}
