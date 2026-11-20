use core::convert::Infallible;

use embassy_embedded_hal::adapter::BlockingAsync;
use embedded_hal::i2c::{ErrorType, Operation};
use sat_drivers::sun_sensors::SunSensorsVeml6030;

#[derive(Clone, Copy)]
struct BlockingI2c;

impl ErrorType for BlockingI2c {
    type Error = Infallible;
}

impl embedded_hal::i2c::I2c for BlockingI2c {
    fn transaction(
        &mut self,
        _address: u8,
        _operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct AsyncI2c;

impl ErrorType for AsyncI2c {
    type Error = Infallible;
}

impl embedded_hal_async::i2c::I2c for AsyncI2c {
    async fn transaction(
        &mut self,
        _address: u8,
        _operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        Ok(())
    }
}

#[test]
fn accepts_three_blocking_buses_through_async_adapters() {
    let bus = || BlockingAsync::new(BlockingI2c);
    let _sensors = SunSensorsVeml6030::new(bus(), bus(), bus(), bus(), bus(), bus());
}

#[test]
fn accepts_async_first_bus_and_blocking_other_buses() {
    let blocking = || BlockingAsync::new(BlockingI2c);
    let _sensors = SunSensorsVeml6030::new(
        AsyncI2c,
        AsyncI2c,
        blocking(),
        blocking(),
        blocking(),
        blocking(),
    );
}
