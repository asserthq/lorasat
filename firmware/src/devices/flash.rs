use embassy_time::Delay;
use sat_drivers::flash::{FlashError, FlashW25q};

use crate::board::{FlashParts, FlashSpiDevice};

pub(crate) type Flash = FlashW25q;

#[derive(Debug, defmt::Format)]
pub(crate) enum FlashInitError {}

impl From<FlashError> for AdcsInitError {
    fn from(_: FlashError) -> Self {
        Self {}
    }
}

pub(crate) async fn init(parts: FlashParts) -> Result<Flash, FlashInitError> {
    Flash::new_autodetect(parts.spi).await?
}
