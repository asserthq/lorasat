use embedded_hal_async::spi::SpiDevice;
use embedded_storage_async::nor_flash::{ErrorType, MultiwriteNorFlash, NorFlash, ReadNorFlash};
use w25::{NoPin, Q, W25};

use crate::flash::error::FlashError;

type Chip<SPI> = W25<Q, SPI, NoPin, NoPin>;

pub struct FlashW25q<SPI: SpiDevice> {
    w25: Chip<SPI>,
}

impl<SPI: SpiDevice> FlashW25q<SPI> {
    pub async fn new_autodetect(spi: SPI) -> Result<Self, FlashError> {
        let w25 = W25::<Q, _, _, _>::new_autodetect_no_pins(spi)
            .await
            .map_err(|_| FlashError::Init)?;

        Ok(Self { w25 })
    }

    pub async fn erase_chip(&mut self) -> Result<(), <Self as ErrorType>::Error> {
        self.w25.erase_chip().await
    }
}

impl<SPI: SpiDevice> ErrorType for FlashW25q<SPI> {
    type Error = <Chip<SPI> as ErrorType>::Error;
}

impl<SPI: SpiDevice> ReadNorFlash for FlashW25q<SPI> {
    const READ_SIZE: usize = Chip::<SPI>::READ_SIZE;

    async fn read(&mut self, offset: u32, bytes: &mut [u8]) -> Result<(), Self::Error> {
        ReadNorFlash::read(&mut self.w25, offset, bytes).await
    }

    fn capacity(&self) -> usize {
        ReadNorFlash::capacity(&self.w25)
    }
}

impl<SPI: SpiDevice> NorFlash for FlashW25q<SPI> {
    const WRITE_SIZE: usize = Chip::<SPI>::WRITE_SIZE;
    const ERASE_SIZE: usize = Chip::<SPI>::ERASE_SIZE;

    async fn write(&mut self, offset: u32, bytes: &[u8]) -> Result<(), Self::Error> {
        NorFlash::write(&mut self.w25, offset, bytes).await
    }

    async fn erase(&mut self, from: u32, to: u32) -> Result<(), Self::Error> {
        NorFlash::erase(&mut self.w25, from, to).await
    }
}

impl<SPI: SpiDevice> MultiwriteNorFlash for FlashW25q<SPI> {}
