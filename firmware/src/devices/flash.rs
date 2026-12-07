use sat_drivers::flash::{FlashError, FlashW25q};

use crate::board::{FlashParts, FlashSpiDevice};

pub(crate) type Flash = FlashW25q<FlashSpiDevice>;

pub(crate) async fn init(parts: FlashParts) -> Result<Flash, FlashError> {
    Flash::new_autodetect(parts.spi).await
}

#[cfg(any(feature = "erase-w25q64", feature = "inspect-w25q64"))]
pub async fn init_for_maintenance() -> Result<Flash, FlashError> {
    use embassy_stm32::{Config, rcc::Sysclk};

    let mut config = Config::default();
    config.rcc.hsi = true;
    config.rcc.sys = Sysclk::HSI;
    let p = embassy_stm32::init(config);
    let parts = crate::board::init_flash(crate::board::FlashHardware {
        spi: p.SPI1,
        sck: p.PA5,
        mosi: p.PA7,
        miso: p.PA6,
        tx_dma: p.DMA2_CH3,
        rx_dma: p.DMA2_CH0,
        nss: p.PA4,
    });
    init(parts).await
}
