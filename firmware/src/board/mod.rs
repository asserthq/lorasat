mod board;
mod coils;
mod flash;
mod i2c;
mod radio;

pub(crate) use board::{BoardParts, init};
pub(crate) use coils::{CoilsParts, Tim3PwmChannel, Tim4PwmChannel};
#[cfg(any(feature = "erase-w25q64", feature = "inspect-w25q64"))]
pub(crate) use flash::{FlashHardware, init as init_flash};
pub(crate) use flash::{FlashParts, FlashSpiDevice};
pub(crate) use i2c::{BlockingI2cBus, I2cBus, I2cParts};
pub(crate) use radio::{RadioParts, RadioSpiDevice, Sx1262Parts};
