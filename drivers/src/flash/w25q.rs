use embedded_hal::digital::OutputPin;
use embedded_hal_async::spi::SpiDevice;
use w25::{NoPin, Q, W25};

use crate::flash::error::FlashError;

pub struct FlashW25q<SPI: SpiDevice> {
    w25: W25<Q, SPI, NoPin, NoPin>,
}

impl<SPI: SpiDevice> FlashW25q<SPI> {
    pub async fn new_autodetect(spi: SPI) -> Result<Self, FlashError> {
        let w25 = W25::<Q, _, _, _>::new_autodetect_no_pins(spi)
            .await
            .map_err(|_| FlashError::Init)?;

        Ok(Self { w25 })
    }
}
