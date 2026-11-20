use embassy_embedded_hal::{adapter::BlockingAsync, shared_bus::asynch::i2c::I2cDevice};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, mutex::Mutex};
use static_cell::StaticCell;

use crate::board::{BlockingI2cBus, I2cBus, I2cParts};

type I2c1Mutex = Mutex<CriticalSectionRawMutex, I2cBus>;
type AsyncFromBlockingI2c = BlockingAsync<BlockingI2cBus>;
type BlockingI2cMutex = Mutex<CriticalSectionRawMutex, AsyncFromBlockingI2c>;

pub(crate) type SharedI2cDevice = I2cDevice<'static, CriticalSectionRawMutex, I2cBus>;
pub(crate) type SharedBlockingI2cDevice =
    I2cDevice<'static, CriticalSectionRawMutex, AsyncFromBlockingI2c>;

static I2C1: StaticCell<I2c1Mutex> = StaticCell::new();
static I2C2: StaticCell<BlockingI2cMutex> = StaticCell::new();
static I2C3: StaticCell<BlockingI2cMutex> = StaticCell::new();

pub(crate) struct SharedI2cBuses {
    bus1: &'static I2c1Mutex,
    bus2: &'static BlockingI2cMutex,
    bus3: &'static BlockingI2cMutex,
}

impl SharedI2cBuses {
    pub(crate) fn init(parts: I2cParts) -> Self {
        let bus1 = I2C1.init(Mutex::new(parts.bus1));
        let bus2 = I2C2.init(Mutex::new(BlockingAsync::new(parts.bus2)));
        let bus3 = I2C3.init(Mutex::new(BlockingAsync::new(parts.bus3)));

        Self { bus1, bus2, bus3 }
    }

    pub(crate) fn bus1(&self) -> SharedI2cDevice {
        I2cDevice::new(self.bus1)
    }

    /// I2C2 has no DMA stream available. Its async API wraps blocking
    /// transactions, so accesses must remain short.
    pub(crate) fn bus2(&self) -> SharedBlockingI2cDevice {
        I2cDevice::new(self.bus2)
    }

    /// I2C3 has no DMA stream available. Its async API wraps blocking
    /// transactions, so accesses must remain short.
    pub(crate) fn bus3(&self) -> SharedBlockingI2cDevice {
        I2cDevice::new(self.bus3)
    }
}
