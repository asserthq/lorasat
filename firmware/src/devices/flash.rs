use sat_drivers::flash::{FlashError, FlashW25q};

use crate::board::{FlashParts, FlashSpiDevice};

pub(crate) type Flash = FlashW25q<FlashSpiDevice>;

pub(crate) async fn init(parts: FlashParts) -> Result<Flash, FlashError> {
    Flash::new_autodetect(parts.spi).await
}
